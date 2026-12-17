//! `klc lsp`: a Language Server Protocol server over stdin and stdout.
//!
//! Each change of a document runs the whole front end on its text (lexer,
//! parser, names, the checker, the ownership and borrow checks: everything
//! `klc build` runs before lowering) with ide.rs recording what the
//! checker resolves. From that:
//! - diagnostics, published after each batch of changes (a note with a
//!   place becomes relatedInformation, one without goes into the message
//!   as `= note: ...`);
//! - hover: what a name is (a local's type, a function's signature, a
//!   struct, a register's access mode, width and address), else the type
//!   of the expression under the cursor;
//! - go to definition and find references, through the recorded uses;
//! - completion: names in scope, keywords, and after `.` a struct's
//!   fields, `len`/`cap`, an enum's variants, a device's registers, a
//!   register's fields and a module's `pub` items (with their doc
//!   comments); after `use `, the modules there are;
//! - document symbols: the outline of the file's items;
//! - formatting (milestone Z): `klc fmt` of the whole document, or of the
//!   lines of a range, as the edits that change only the lines that change;
//!   none for a document with syntax errors (its diagnostics say why);
//! - milestone L: rename and prepareRename (lsp_rename.rs: every file of
//!   the program, refused with a message when it can't be done safely),
//!   signature help (lsp_sig.rs, also on text that doesn't parse) and quick
//!   fixes (lsp_fix.rs: code actions from the diagnostics' fixes). A
//!   refusal or a panic in these is an error response with a message, not
//!   the server's end.
//!
//! A program's modules (`use NAME;`) are read from the open documents
//! first, then from the disk, so a change to a module is seen by the
//! documents that use it. A problem in a module is reported on that
//! module's document when it is open, else at the `use` that brings it in
//! (with the place in relatedInformation). A document without `fn main` is
//! checked as a module.
//!
//! Positions are UTF-16 (LSP's default). The target, which decides the
//! checks a program must pass (only Linux's whitelisted registers under
//! klausscpu-linux, `interrupt` only bare metal), comes from the
//! initialization options (`{"target": "x86_64-linux"}`) or a
//! `workspace/didChangeConfiguration` with `{"settings": {"kl": {"target":
//! ...}}}`; the default is x86_64-linux. A library's items (`use board;`)
//! are shown from a copy of its text in klc's cache directory.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;

use crate::ast::{self, Item};
use crate::diag::{Source, Span};
use crate::driver;
use crate::ide::{Def, Index};
use crate::json::{n, obj, s, Json};
use crate::lexer::{Tok, Token};
use crate::target::Target;
use crate::types::{Type, TypeDisplay, View};

#[path = "lsp_fix.rs"]
mod fix;
#[path = "lsp_iter.rs"]
mod iter;
#[path = "lsp_lifetimes.rs"]
mod lifetimes;
#[path = "lsp_log.rs"]
mod session;
#[path = "lsp_rename.rs"]
mod rename;
#[path = "lsp_sig.rs"]
mod sig;
#[path = "lsp_traits.rs"]
mod traits;
#[cfg(test)]
#[path = "lsp_tests.rs"]
mod tests;

pub fn main(args: &[String]) -> ExitCode {
    // (Hidden, self-hosting SH6a0: a session log given again, lsp_log.rs.)
    if let [r, file, ..] = args
        && r == "--replay"
    {
        return session::replay(file);
    }
    let (tx, rx) = mpsc::channel::<Option<Json>>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut input = stdin.lock();
        loop {
            match read_message(&mut input) {
                Ok(Some(m)) => {
                    if tx.send(Some(m)).is_err() {
                        return;
                    }
                }
                Ok(None) => continue, // unparsable: skipped
                Err(_) => {
                    let _ = tx.send(None);
                    return;
                }
            }
        }
    });
    let mut server = Server::new(Box::new(std::io::stdout()));
    loop {
        // Take every message waiting, then analyse what changed once.
        let Ok(first) = rx.recv() else { return ExitCode::from(1) };
        let mut batch = vec![first];
        while let Ok(m) = rx.try_recv() {
            batch.push(m);
        }
        for m in batch {
            let Some(m) = m else {
                // stdin closed without `exit`.
                server.eof();
                return ExitCode::from(1);
            };
            if let Some(code) = server.handle(&m) {
                return code;
            }
        }
        server.publish_dirty();
    }
}

/// One message: `Content-Length` headers, a blank line, the JSON body.
/// Err at the end of the input; Ok(None) for a body that isn't JSON.
fn read_message(r: &mut impl BufRead) -> std::io::Result<Option<Json>> {
    let mut len: Option<usize> = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line)? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let line = line.trim_end();
        if line.is_empty() {
            if len.is_some() {
                break;
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            len = v.trim().parse().ok();
        }
    }
    let mut body = vec![0; len.unwrap()];
    r.read_exact(&mut body)?;
    Ok(std::str::from_utf8(&body).ok().and_then(|t| Json::parse(t).ok()))
}

/// Line starts of a text, for UTF-16 positions.
struct Lines {
    starts: Vec<usize>,
}

impl Lines {
    fn new(text: &str) -> Lines {
        let mut starts = vec![0];
        starts.extend(text.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i + 1));
        Lines { starts }
    }

    /// Byte offset to (line, UTF-16 column), both 0-based.
    fn pos(&self, text: &str, off: usize) -> (usize, usize) {
        let mut off = off.min(text.len());
        while !text.is_char_boundary(off) {
            off -= 1;
        }
        let line = match self.starts.binary_search(&off) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let col = text[self.starts[line]..off].encode_utf16().count();
        (line, col)
    }

    /// (line, UTF-16 column) to a byte offset, clamped to the line.
    fn offset(&self, text: &str, line: usize, col: usize) -> usize {
        let Some(&start) = self.starts.get(line) else { return text.len() };
        let end = self.starts.get(line + 1).map_or(text.len(), |e| e - 1);
        let mut units = 0;
        for (i, c) in text[start..end].char_indices() {
            if units >= col {
                return start + i;
            }
            units += c.len_utf16();
        }
        end
    }
}

/// What one analysis of a document's text found.
struct Analysis {
    /// The document's URI, as the client gave it.
    uri: String,
    /// The open documents when it was made.
    open: Vec<OpenDoc>,
    /// The open program this document is a module of, when it was checked
    /// with that program's modules (for their devices): that program's
    /// analysis gives this document's diagnostics.
    program: Option<String>,
    src: Source,
    lines: Lines,
    module: ast::Module,
    index: Index,
    diags: Vec<crate::diag::Diag>,
    /// Declarations: each item's name (and its fields, variants,
    /// registers), as what it defines.
    decls: Vec<(Span, Def)>,
}

impl Analysis {
    fn text(&self) -> &str {
        &self.src.files[0].text
    }

    /// Is position `pos` in the document (not a library)?
    fn in_main(&self, pos: u32) -> bool {
        (pos as usize) <= self.text().len()
    }
}

/// An open document: its path, URI and text (shared, not copied, by the
/// analyses that read it).
#[derive(Clone)]
struct OpenDoc {
    path: PathBuf,
    uri: String,
    text: Rc<String>,
}

thread_local! {
    /// Paths made canonical (only those that could be).
    static CANONICAL: RefCell<HashMap<PathBuf, PathBuf>> = RefCell::new(HashMap::new());
}

/// `p` made canonical, remembered: a document's analysis asks often.
fn canonical(p: &Path) -> Option<PathBuf> {
    if let Some(c) = CANONICAL.with(|m| m.borrow().get(p).cloned()) {
        return Some(c);
    }
    let c = std::fs::canonicalize(p).ok()?;
    CANONICAL.with(|m| m.borrow_mut().insert(p.to_path_buf(), c.clone()));
    Some(c)
}

/// Is `a` the file `b`?
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((canonical(a), canonical(b)), (Some(x), Some(y)) if x == y)
}

/// Does the text declare a `fn main` (not a method), as parsed? (A program,
/// not a module; a comment or string saying `fn main` doesn't count.)
fn has_main(text: &str) -> bool {
    if !text.contains("main") {
        return false;
    }
    let mut d = crate::diag::Diags::default();
    let toks = crate::lexer::lex(text, 0, &mut d);
    crate::parser::parse(toks, &mut d).items.iter().any(|i| matches!(i, Item::Fn(f) if f.name.name == "main" && f.method.is_none()))
}

/// Analyse a document's text. `context`: the names of the other modules
/// of the open program this document is a module of (`program`), loaded
/// for their devices.
fn analyze(uri: &str, text: &str, target: Target, open: &[OpenDoc], context: &[String], program: Option<String>) -> Analysis {
    let path = uri_to_path(uri);
    crate::ide::start();
    // A module's text: its open document's, else the file's.
    let read = |p: &Path| open.iter().find(|d| same_file(&d.path, p)).map(|d| Ok(d.text.as_ref().clone())).or_else(|| driver::read_file(p));
    let files = crate::modules::Files { library: &driver::library, read: &read, context };
    let front = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        session::analysis();
        session::crash(text);
        crate::jlib::with_all(|| driver::front_end(path.clone(), text.to_string(), target, target.default_mmio(), &files, true))
    }));
    let index = crate::ide::take();
    let (src, module, diags) = match front {
        Ok(f) => (f.src, f.module, f.diags.list),
        Err(_) => {
            session::panicked();
            let d = crate::diag::Diag::error(Span::new(0, 0), "klc's checker failed on this file (an internal error); please report it");
            (Source::new(path, text.to_string()), ast::Module::default(), vec![d])
        }
    };
    let lines = Lines::new(text);
    let mut a = Analysis { uri: uri.to_string(), open: open.to_vec(), program, src, lines, module, index, diags, decls: Vec::new() };
    a.decls = declarations(&a);
    a
}

/// The declarations of the items, matched to the checker's ids.
fn declarations(a: &Analysis) -> Vec<(Span, Def)> {
    let ix = &a.index;
    let mut out = Vec::new();
    for item in &a.module.items {
        match item {
            Item::Trait(t) => {
                if let Some(id) = ix.traits.defs.iter().position(|d| d.span == t.name.span) {
                    out.push((t.name.span, Def::Trait(crate::types::TraitId(id))));
                }
            }
            Item::Impl(i) => {
                for gp in &i.generics {
                    if let Some(p) = ix.params.iter().position(|x| x.span == gp.name.span) {
                        out.push((gp.name.span, Def::Param(p)));
                    }
                }
            }
            Item::Fn(f) => {
                if let Some(id) = ix.funcs.iter().position(|g| g.span == f.name.span) {
                    out.push((f.name.span, Def::Func(id)));
                }
                // Its type parameters, and its `impl`'s (milestone U).
                let impl_ps = f.method.as_ref().map(|m| m.generics.as_slice()).unwrap_or_default();
                for gp in f.generics.iter().chain(impl_ps) {
                    if let Some(p) = ix.params.iter().position(|x| x.span == gp.name.span) {
                        out.push((gp.name.span, Def::Param(p)));
                    }
                }
            }
            Item::Struct(sd) => {
                for gp in &sd.generics {
                    if let Some(p) = ix.params.iter().position(|x| x.span == gp.name.span) {
                        out.push((gp.name.span, Def::Param(p)));
                    }
                }
                if let Some(id) = ix.struct_spans.iter().position(|s| *s == sd.name.span) {
                    out.push((sd.name.span, Def::Struct(id)));
                    for (i, f) in sd.fields.iter().enumerate() {
                        if ix.structs[id].fields.get(i).is_some_and(|(n, _)| *n == f.name.name) {
                            out.push((f.name.span, Def::Field(id, i)));
                        }
                    }
                }
            }
            Item::Enum(ed) => {
                for gp in &ed.generics {
                    if let Some(p) = ix.params.iter().position(|x| x.span == gp.name.span) {
                        out.push((gp.name.span, Def::Param(p)));
                    }
                }
                if let Some(id) = ix.enum_spans.iter().position(|s| *s == ed.name.span) {
                    out.push((ed.name.span, Def::Enum(id)));
                    for (i, v) in ed.variants.iter().enumerate() {
                        if ix.enums[id].variants.get(i).is_some_and(|x| x.name == v.name.name) {
                            out.push((v.name.span, Def::Variant(id, i)));
                        }
                    }
                }
            }
            Item::Device(dd) => {
                if let Some(id) = ix.device_spans.iter().position(|s| *s == dd.name.span) {
                    out.push((dd.name.span, Def::Device(id)));
                    for r in &dd.regs {
                        let Some(&rid) = ix.devices[id].regs.iter().find(|&&k| ix.regs[k].name == r.name.name) else { continue };
                        out.push((r.name.span, Def::Reg(rid)));
                        for f in &r.fields {
                            if let Some(fi) = ix.regs[rid].field(&f.name.name) {
                                out.push((f.name.span, Def::RegField(rid, fi)));
                            }
                        }
                    }
                }
            }
            Item::Global(g) => {
                if let Some(id) = ix.globals.iter().position(|x| x.span == g.name.span) {
                    out.push((g.name.span, Def::Global(id)));
                }
            }
            Item::Interrupt(_) | Item::Every(_) => {}
        }
    }
    out
}

struct Doc {
    text: Rc<String>,
    version: Option<f64>,
    analysis: Option<Analysis>,
    /// Changed since its diagnostics were published.
    dirty: bool,
}

pub struct Server {
    /// `KLC_LSP_LOG`'s session log (SH6a0, lsp_log.rs).
    log: Option<session::Log>,
    out: Box<dyn Write>,
    docs: HashMap<String, Doc>,
    target: Target,
    shutdown: bool,
    /// The client takes a WorkspaceEdit's `documentChanges` (with each
    /// open document's version): rename answers so (milestone L).
    doc_changes: bool,
}

/// LSP's SymbolKind and CompletionItemKind numbers used here.
mod kind {
    pub const SYM_MODULE: f64 = 2.0;
    pub const SYM_PROPERTY: f64 = 7.0;
    pub const SYM_FIELD: f64 = 8.0;
    pub const SYM_ENUM: f64 = 10.0;
    pub const SYM_METHOD: f64 = 6.0;
    pub const SYM_CLASS: f64 = 5.0;
    pub const SYM_INTERFACE: f64 = 11.0;
    pub const SYM_FUNCTION: f64 = 12.0;
    pub const SYM_VARIABLE: f64 = 13.0;
    pub const SYM_CONSTANT: f64 = 14.0;
    pub const SYM_ENUM_MEMBER: f64 = 22.0;
    pub const SYM_STRUCT: f64 = 23.0;
    pub const SYM_EVENT: f64 = 24.0;
    pub const SYM_TYPE_PARAMETER: f64 = 26.0;
    pub const CI_METHOD: f64 = 2.0;
    pub const CI_FUNCTION: f64 = 3.0;
    pub const CI_FIELD: f64 = 5.0;
    pub const CI_VARIABLE: f64 = 6.0;
    pub const CI_MODULE: f64 = 9.0;
    pub const CI_PROPERTY: f64 = 10.0;
    pub const CI_KEYWORD: f64 = 14.0;
    pub const CI_ENUM_MEMBER: f64 = 20.0;
    pub const CI_CONSTANT: f64 = 21.0;
    pub const CI_STRUCT: f64 = 22.0;
    pub const CI_INTERFACE: f64 = 8.0;
    pub const CI_TYPE_PARAMETER: f64 = 25.0;
    pub const CI_ENUM: f64 = 13.0;
    pub const CI_TYPE: f64 = 25.0;
}

const KEYWORDS: &[&str] = &[
    "fn", "let", "var", "if", "else", "while", "loop", "for", "in", "break", "continue", "return", "struct", "as", "true", "false", "defer", "null", "const",
    "enum", "match", "box", "unsafe", "raw", "use", "pub", "device", "reg", "interrupt", "shared", "every", "critical", "wait", "until", "change", "from", "within",
    "test", "union",
];
const TYPES: &[&str] = &["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f64", "bool", "str", "String", "Option", "Result"];

/// The methods of `Option<T>` and `Result<T, E>` (milestone O).
const OPTION_METHODS: &[&str] = &["is_some", "is_none", "unwrap", "expect", "unwrap_or"];
const RESULT_METHODS: &[&str] = &["is_ok", "is_err", "unwrap", "unwrap_err", "expect", "unwrap_or"];

/// What a built-in is, for completion and signature help: its signature
/// and the first paragraph of its description, from klc doc's table
/// (src/doc_builtins.rs, milestone G), so the two say the same.
fn builtin_doc(name: &str) -> String {
    match crate::doc_builtins::lsp(name) {
        Some((sig, doc)) => format!("{sig}\n\n{}", crate::doc_builtins::first_paragraph(&doc)),
        None => String::new(),
    }
}

/// A built-in's hover: its signature as Kl, then its whole description.
fn builtin_hover(name: &str) -> String {
    match crate::doc_builtins::lsp(name) {
        Some((sig, doc)) => format!("{}\n\n{doc}", md_code(sig)),
        None => String::new(),
    }
}

fn uri_to_path(uri: &str) -> String {
    let Some(rest) = uri.strip_prefix("file://") else { return uri.to_string() };
    let b = rest.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn path_to_uri(path: &str) -> String {
    let mut out = String::from("file://");
    for &b in path.as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Where a library's text is copied, so an editor can show it: a
/// directory per content (`library_copy`).
fn library_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("klc").join("lib")
}

fn md_code(code: &str) -> String {
    format!("```kl\n{code}\n```")
}

impl Server {
    pub fn new(out: Box<dyn Write>) -> Server {
        Server { log: session::Log::from_env(), out, docs: HashMap::new(), target: Target::X86_64Linux, shutdown: false, doc_changes: false }
    }

    /// Every document's diagnostics published again (the tests' re-ask;
    /// logged, SH6a0).
    pub fn mark_dirty(&mut self) {
        if let Some(l) = self.log.as_mut() {
            l.event("d", self.target);
        }
        for d in self.docs.values_mut() {
            d.dirty = true;
        }
    }

    /// The input ended without `exit` (logged, SH6a0).
    pub fn eof(&mut self) {
        if let Some(l) = self.log.as_mut() {
            l.event("eof", self.target);
            l.exit(1);
        }
    }

    fn send(&mut self, mut msg: Json) {
        // (Hidden, SH6a0: `KLC_LSP_FAULT`'s `write:` death, the answer
        // replaced by a request death's.)
        if msg.get("method").is_null()
            && !msg.get("id").is_null()
            && let Some(method) = session::written()
        {
            let _ = std::panic::catch_unwind(|| panic!("KLC_LSP_FAULT: write {method}"));
            session::panicked();
            let e = obj(vec![("code", n(-32803)), ("message", s(&format!("klc lsp failed on `{method}` (an internal error); please report it")))]);
            msg = obj(vec![("jsonrpc", s("2.0")), ("id", msg.get("id").clone()), ("error", e)]);
        }
        let body = msg.to_string();
        if let Some(l) = self.log.as_mut() {
            l.sent(&body);
        }
        let _ = write!(self.out, "Content-Length: {}\r\n\r\n{body}", body.len());
        let _ = self.out.flush();
    }

    fn reply(&mut self, id: &Json, result: Json) {
        self.send(obj(vec![("jsonrpc", s("2.0")), ("id", id.clone()), ("result", result)]));
    }

    fn error(&mut self, id: &Json, code: i32, msg: &str) {
        let e = obj(vec![("code", n(code)), ("message", s(msg))]);
        self.send(obj(vec![("jsonrpc", s("2.0")), ("id", id.clone()), ("error", e)]));
    }

    fn notify(&mut self, method: &str, params: Json) {
        self.send(obj(vec![("jsonrpc", s("2.0")), ("method", s(method)), ("params", params)]));
    }

    fn set_target(&mut self, t: &Json) {
        if let Some(t) = t.str().and_then(Target::from_name)
            && t != self.target
        {
            self.target = t;
            for d in self.docs.values_mut() {
                d.analysis = None;
                d.dirty = true;
            }
        }
    }

    /// Handle one message; Some(code) to exit.
    pub fn handle(&mut self, m: &Json) -> Option<ExitCode> {
        if let Some(l) = self.log.as_mut() {
            l.message(m, self.target);
        }
        let r = self.handle_message(m);
        session::written();
        if let Some(l) = self.log.as_mut() {
            l.after();
        }
        r
    }

    fn handle_message(&mut self, m: &Json) -> Option<ExitCode> {
        let method = m.get("method").str().unwrap_or("");
        let id = m.get("id");
        let p = m.get("params");
        if id.is_null() {
            self.notification(method, p);
            if method == "exit" {
                let code = if self.shutdown { 0 } else { 1 };
                if let Some(l) = self.log.as_mut() {
                    l.exit(code);
                }
                return Some(ExitCode::from(code));
            }
            return None;
        }
        if method.is_empty() {
            return None; // a response to a request of ours (none are sent)
        }
        // (Hidden, SH6a0: `KLC_LSP_FAULT`'s request, answered as a request
        // that panics in `catch_unwind` is, below.)
        if session::request(method) {
            let _ = std::panic::catch_unwind(|| panic!("KLC_LSP_FAULT: request {method}"));
            session::panicked();
            self.error(id, -32803, &format!("klc lsp failed on `{method}` (an internal error); please report it"));
            return None;
        }
        // Milestone L: a request that can be refused with a message, or
        // fails with one (an internal error, not the server's end).
        type Tool = fn(&mut Server, &Json) -> Result<Json, String>;
        let tool: Option<Tool> = match method {
            "textDocument/prepareRename" => Some(Server::prepare_rename),
            "textDocument/rename" => Some(Server::rename),
            "textDocument/signatureHelp" => Some(|sv: &mut Server, p: &Json| Ok(sv.at(p, sig::signature_help))),
            "textDocument/codeAction" => Some(|sv: &mut Server, p: &Json| Ok(sv.code_actions(p))),
            _ => None,
        };
        if let Some(f) = tool {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self, p)))
                .unwrap_or_else(|_| {
                    session::panicked();
                    Err(format!("klc lsp failed on `{method}` (an internal error); please report it"))
                });
            match r {
                Ok(r) => self.reply(id, r),
                // RequestFailed: the client shows the message.
                Err(msg) => self.error(id, -32803, &msg),
            }
            return None;
        }
        let result = match method {
            "initialize" => {
                self.set_target(p.get("initializationOptions").get("target"));
                self.doc_changes = matches!(p.get("capabilities").get("workspace").get("workspaceEdit").get("documentChanges"), Json::Bool(true));
                Some(self.capabilities())
            }
            "shutdown" => {
                self.shutdown = true;
                Some(Json::Null)
            }
            "textDocument/hover" => Some(self.at(p, Self::hover)),
            "textDocument/definition" => Some(self.at(p, Self::definition)),
            "textDocument/implementation" => Some(self.at(p, Self::implementation)),
            "textDocument/references" => Some(self.at(p, Self::references)),
            "textDocument/completion" => Some(self.at(p, Self::completion)),
            "textDocument/formatting" => Some(self.formatting(p, false)),
            "textDocument/rangeFormatting" => Some(self.formatting(p, true)),
            "workspace/symbol" => Some(self.workspace_symbols(p)),
            // Lifetimes and labels (milestone LT3a).
            "textDocument/semanticTokens/full" => {
                let uri = p.get("textDocument").get("uri").str().unwrap_or("").to_string();
                Some(self.with_analysis(&uri, |a, _| lifetimes::semantic_tokens(a)).unwrap_or(Json::Null))
            }
            "textDocument/documentSymbol" => {
                let uri = p.get("textDocument").get("uri").str().unwrap_or("").to_string();
                Some(self.with_analysis(&uri, |a, _| symbols(a)).unwrap_or(Json::Arr(Vec::new())))
            }
            _ => None,
        };
        match result {
            Some(r) => self.reply(id, r),
            None => self.error(id, -32601, &format!("klc lsp doesn't support `{method}`")),
        }
        None
    }

    fn capabilities(&self) -> Json {
        let sync = obj(vec![("openClose", Json::Bool(true)), ("change", n(1)), ("save", obj(vec![("includeText", Json::Bool(false))]))]);
        let caps = obj(vec![
            ("textDocumentSync", sync),
            ("hoverProvider", Json::Bool(true)),
            ("definitionProvider", Json::Bool(true)),
            ("implementationProvider", Json::Bool(true)),
            ("referencesProvider", Json::Bool(true)),
            ("completionProvider", obj(vec![("triggerCharacters", Json::Arr(vec![s(".")]))])),
            ("documentSymbolProvider", Json::Bool(true)),
            ("workspaceSymbolProvider", Json::Bool(true)),
            ("documentFormattingProvider", Json::Bool(true)),
            ("documentRangeFormattingProvider", Json::Bool(true)),
            ("renameProvider", obj(vec![("prepareProvider", Json::Bool(true))])),
            ("signatureHelpProvider", obj(vec![("triggerCharacters", Json::Arr(vec![s("("), s(",")])), ("retriggerCharacters", Json::Arr(vec![s(")")]))])),
            ("codeActionProvider", obj(vec![("codeActionKinds", Json::Arr(vec![s("quickfix")]))])),
            // Lifetimes and labels (milestone LT3a).
            (
                "semanticTokensProvider",
                obj(vec![
                    ("legend", obj(vec![("tokenTypes", Json::Arr(lifetimes::TOKEN_TYPES.iter().map(|x| s(*x)).collect())), ("tokenModifiers", Json::Arr(lifetimes::TOKEN_MODIFIERS.iter().map(|x| s(*x)).collect()))])),
                    ("full", Json::Bool(true)),
                ]),
            ),
        ]);
        obj(vec![("capabilities", caps), ("serverInfo", obj(vec![("name", s("klc")), ("version", s(env!("CARGO_PKG_VERSION")))]))])
    }

    /// `textDocument/formatting` and (`range`) `rangeFormatting`: the
    /// edits `klc fmt` makes, one per changed run of lines; for a range,
    /// only the runs that touch its lines, if those alone keep the
    /// document's tokens (else none).
    fn formatting(&mut self, p: &Json, range: bool) -> Json {
        let none = Json::Arr(Vec::new());
        let uri = p.get("textDocument").get("uri").str().unwrap_or("").to_string();
        let Some(doc) = self.docs.get(&uri) else { return none };
        let text = doc.text.clone();
        // The document's line endings are kept (CR LF or LF).
        let new = match crate::fmt::format_with(&text, &uri_to_path(&uri), crate::fmt::uses_crlf(&text)) {
            Ok(t) => t,
            Err(crate::fmt::Error::Syntax(_)) => return none,
            Err(e) => {
                let msg = format!("klc fmt: the document is left as it is: {}", e.message());
                self.notify("window/showMessage", obj(vec![("type", n(2)), ("message", s(msg))]));
                return none;
            }
        };
        let (a, b) = (crate::fmt::lines_of(&text), crate::fmt::lines_of(&new));
        let hunks = if range {
            let r = p.get("range");
            let line = |q: &Json| q.get("line").num().unwrap_or(0.0) as usize;
            let (first, last) = (line(r.get("start")), line(r.get("end")));
            let at_line_start = r.get("end").get("character").num() == Some(0.0);
            match crate::fmt::range_hunks(&a, &b, first, last, at_line_start) {
                Some(h) => h,
                None => return none,
            }
        } else {
            crate::fmt::hunks(&a, &b)
        };
        // Byte offsets of the lines' starts.
        let mut starts = vec![0];
        for l in &a {
            starts.push(starts.last().unwrap() + l.len());
        }
        let lines = Lines::new(&text);
        let pos = |off: usize| {
            let (l, c) = lines.pos(&text, off);
            obj(vec![("line", n(l as f64)), ("character", n(c as f64))])
        };
        let edits = hunks
            .iter()
            .map(|&(ai, na, bj, nb)| {
                let range = obj(vec![("start", pos(starts[ai])), ("end", pos(starts[ai + na]))]);
                obj(vec![("range", range), ("newText", s(b[bj..bj + nb].concat()))])
            })
            .collect();
        Json::Arr(edits)
    }

    /// `workspace/symbol` (milestone U's review, N9): the declarations of
    /// every module of the open documents' last analyses (the user's own
    /// files, not klc's libraries) whose name contains the query, in any
    /// case; a generic item once (never an instance).
    fn workspace_symbols(&mut self, p: &Json) -> Json {
        let query = p.get("query").str().unwrap_or("").to_lowercase();
        let mut uris: Vec<String> = self.docs.keys().cloned().collect();
        uris.sort();
        let mut seen: Vec<String> = Vec::new();
        let mut out = Vec::new();
        for u in uris {
            let found = self.with_analysis(&u, |a, _| workspace_items(a, &query)).unwrap_or_default();
            for (key, sym) in found {
                if !seen.contains(&key) {
                    seen.push(key);
                    out.push(sym);
                }
            }
        }
        Json::Arr(out)
    }

    fn notification(&mut self, method: &str, p: &Json) {
        let td = p.get("textDocument");
        let uri = td.get("uri").str().unwrap_or("").to_string();
        match method {
            "textDocument/didOpen" => {
                let text = td.get("text").str().unwrap_or("").to_string();
                self.docs.insert(uri, Doc { text: Rc::new(text), version: td.get("version").num(), analysis: None, dirty: true });
                self.invalidate();
            }
            "textDocument/didChange" => {
                let Some(doc) = self.docs.get_mut(&uri) else { return };
                for c in p.get("contentChanges").arr() {
                    let new = c.get("text").str().unwrap_or("");
                    let r = c.get("range");
                    if r.is_null() {
                        doc.text = Rc::new(new.to_string());
                    } else {
                        let lines = Lines::new(&doc.text);
                        let at = |q: &Json| lines.offset(&doc.text, q.get("line").num().unwrap_or(0.0) as usize, q.get("character").num().unwrap_or(0.0) as usize);
                        let (lo, hi) = (at(r.get("start")), at(r.get("end")));
                        Rc::make_mut(&mut doc.text).replace_range(lo..hi.max(lo), new);
                    }
                }
                doc.version = td.get("version").num();
                self.invalidate();
            }
            "textDocument/didSave" => {
                if let Some(doc) = self.docs.get_mut(&uri) {
                    doc.dirty = true;
                }
            }
            "textDocument/didClose" => {
                if self.docs.remove(&uri).is_some() {
                    self.notify("textDocument/publishDiagnostics", obj(vec![("uri", s(uri)), ("diagnostics", Json::Arr(Vec::new()))]));
                    self.invalidate();
                }
            }
            "workspace/didChangeConfiguration" => {
                let st = p.get("settings");
                let t = if st.get("kl").is_null() { st.get("target") } else { st.get("kl").get("target") };
                self.set_target(&t.clone());
            }
            _ => {}
        }
    }

    /// A document changed, was opened or closed: it may be a module of the
    /// others, so every analysis is redone, and every document's
    /// diagnostics published again.
    fn invalidate(&mut self) {
        for d in self.docs.values_mut() {
            d.analysis = None;
            d.dirty = true;
        }
    }

    /// The open documents, in order of their URIs (KF11: `docs` is a
    /// HashMap, and this order picks the first failure `programs_using`
    /// reports and the text read for a file open under two URIs).
    fn open_docs(&self) -> Vec<OpenDoc> {
        let mut open: Vec<OpenDoc> = self.docs.iter().map(|(u, d)| OpenDoc { path: PathBuf::from(uri_to_path(u)), uri: u.clone(), text: Rc::clone(&d.text) }).collect();
        open.sort_by(|x, y| x.uri.cmp(&y.uri));
        open
    }

    /// Analyse a document if its text changed; run `f` on the analysis.
    /// A document without `fn main` that an open program uses as a module
    /// is checked with that program's other modules, for their devices
    /// (a module may use `Board` because the program says `use board;`).
    fn with_analysis<R>(&mut self, uri: &str, f: impl FnOnce(&Analysis, &str) -> R) -> Option<R> {
        let target = self.target;
        if self.docs.get(uri)?.analysis.is_none() {
            let (context, program) = self.program_of(uri);
            let open = self.open_docs();
            let doc = self.docs.get_mut(uri)?;
            session::document(true);
            doc.analysis = Some(analyze(uri, &doc.text, target, &open, &context, program));
            session::document(false);
        }
        Some(f(self.docs[uri].analysis.as_ref().unwrap(), uri))
    }

    /// The open program (a document with `fn main`) that uses the
    /// document `uri` as a module, if it has no `fn main` itself: the
    /// program's URI and its other modules' names.
    fn program_of(&mut self, uri: &str) -> (Vec<String>, Option<String>) {
        if self.docs.get(uri).is_none_or(|d| has_main(&d.text)) {
            return (Vec::new(), None);
        }
        let me = PathBuf::from(uri_to_path(uri));
        let mut candidates: Vec<String> = self.docs.iter().filter(|(u, d)| *u != uri && has_main(&d.text)).map(|(u, _)| u.clone()).collect();
        candidates.sort();
        for p in candidates {
            // A program's analysis never looks for a program (it has
            // `fn main`), so this doesn't recurse.
            let found = self.with_analysis(&p, |a, _| {
                let mods = &a.module.mods.list;
                let mine = mods.iter().skip(1).position(|m| m.disk.as_ref().is_some_and(|d| same_file(d, &me)))?;
                Some(mods.iter().enumerate().skip(1).filter(|(i, _)| *i != mine + 1).map(|(_, m)| m.name.clone()).collect::<Vec<String>>())
            });
            if let Some(Some(context)) = found {
                return (context, Some(p));
            }
        }
        (Vec::new(), None)
    }

    /// Publish the diagnostics of every document that changed: each
    /// document's own problems, and those its modules' open documents
    /// show for it.
    pub fn publish_dirty(&mut self) {
        if let Some(l) = self.log.as_mut() {
            l.event("p", self.target);
        }
        self.publish();
        if let Some(l) = self.log.as_mut() {
            l.after();
        }
    }

    fn publish(&mut self) {
        // (In order of their URIs: `docs` is a HashMap, KF8.)
        let mut dirty: Vec<String> = self.docs.iter().filter(|(_, d)| d.dirty).map(|(u, _)| u.clone()).collect();
        dirty.sort();
        if dirty.is_empty() {
            return;
        }
        let mut uris: Vec<String> = self.docs.keys().cloned().collect();
        uris.sort();
        // (the document shown on, the one analysed, where, the diagnostic)
        let mut found: Vec<(String, String, String, Json)> = Vec::new();
        for u in &uris {
            if let Some(list) = self.with_analysis(u, |a, _| diagnostics(a)) {
                found.extend(list.into_iter().map(|(on, at, d)| (on, u.clone(), at, d)));
            }
        }
        let programs: HashMap<String, Option<String>> = self.docs.iter().map(|(u, d)| (u.clone(), d.analysis.as_ref().and_then(|a| a.program.clone()))).collect();
        for uri in dirty {
            // A module of an open program: the program's analysis says
            // what is wrong with it (in the program's context). Else the
            // document's own analysis first: a problem another document's
            // analysis finds at the same place, with the same message, is
            // the same problem.
            let program = programs.get(&uri).cloned().flatten();
            found.sort_by_key(|(_, from, _, _)| *from != uri);
            let mut seen: Vec<&str> = Vec::new();
            let mut out = Vec::new();
            for (_, _, at, d) in found.iter().filter(|(on, from, _, _)| *on == uri && (program.is_none() || *from != uri)) {
                if !seen.contains(&at.as_str()) {
                    seen.push(at);
                    out.push(d.clone());
                }
            }
            // klc's own copy of a library (where go to definition leads):
            // checked as part of every program, not as one of its own
            // (the J-b tools review's NIT 5), so no diagnostics.
            if Path::new(&uri_to_path(&uri)).starts_with(library_dir()) {
                out.clear();
            }
            let version = self.docs[&uri].version;
            self.docs.get_mut(&uri).unwrap().dirty = false;
            let mut params = vec![("uri", s(uri)), ("diagnostics", Json::Arr(out))];
            if let Some(v) = version {
                params.push(("version", n(v)));
            }
            self.notify("textDocument/publishDiagnostics", obj(params));
        }
    }

    /// A request at a position: `f` gets the analysis and the offset.
    fn at(&mut self, p: &Json, f: fn(&Analysis, &str, usize, &Target) -> Json) -> Json {
        let uri = p.get("textDocument").get("uri").str().unwrap_or("").to_string();
        let pos = p.get("position");
        let (line, col) = (pos.get("line").num().unwrap_or(0.0) as usize, pos.get("character").num().unwrap_or(0.0) as usize);
        let target = self.target;
        self.with_analysis(&uri, |a, uri| {
            let off = a.lines.offset(a.text(), line, col);
            f(a, uri, off, &target)
        })
        .unwrap_or(Json::Null)
    }

    fn hover(a: &Analysis, _uri: &str, off: usize, _: &Target) -> Json {
        // An operation running the program's implementation (milestone W's
        // review): `==`, `<`, `print`, `drop`...
        let op = traits::op_at(a, off);
        // A lifetime (milestone LT3a): its binder and bounds.
        if let Some((span, text)) = lifetimes::hover(a, off) {
            return obj(vec![("contents", obj(vec![("kind", s("markdown")), ("value", s(text))])), ("range", range(a, span))]);
        }
        let (span, text) = if let Some((span, answers)) = op {
            (span, traits::op_hover(a, span, &answers))
        } else if let Some((span, def)) = def_at(a, off) {
            let mut t = describe(a, &def);
            if t.is_empty() {
                return Json::Null;
            }
            // `Self` in a trait's declaration (milestone W's review).
            if let Def::Trait(tr) = def
                && a.text().get(span.lo as usize..span.hi as usize) == Some("Self")
            {
                let tn = a.index.traits.name(tr);
                t = format!("{}\n\nthe type implementing trait `{tn}` (in an `impl`, the type it is for)\n\n---\n\n{t}", md_code(&format!("Self: {tn}")));
            }
            // A trait's method (milestone W): its trait, and what answers
            // the call.
            if let Def::Func(f) = def
                && let Some(role) = traits::method_role(a, f, span)
            {
                t = format!("{t}\n\n{role}");
            }
            // `x.into()` (milestone I): the `From` it is.
            if let Some((g, i)) = traits::conversion_at(a, span, &def) {
                let short = a.index.funcs.get(g).map_or(String::new(), |s| s.name.rsplit('.').next().unwrap_or(&s.name).to_string());
                t = format!("{t}\n\nconverts with `{short}` of {}", traits::impl_words(a, i));
            }
            // An associated item (milestone I): what it is here.
            if let Some(here) = traits::assoc_here(a, span, &def) {
                t = format!("{t}\n\n{here}");
            }
            // What builds a `collect`'s target (milestone E).
            if let Some((_, n)) = a.index.notes.iter().find(|(sp, _)| *sp == span) {
                t = format!("{t}\n\n{n}");
            }
            // R9's parameter (milestone LT3b, LD456): its line, at its
            // uses too.
            if let Def::Local(decl) = def
                && decl != span
                && let Some((_, n)) = a.index.notes.iter().find(|(sp, _)| *sp == decl)
            {
                t = format!("{t}\n\n{n}");
            }
            // A borrowing iterator's built-in method (milestone LT3b, H1,
            // LD451): the call's instance first, then the generic form.
            if let Def::Builtin(b) = def
                && let Some(inst) = iter::builtin_instance(a, span, b)
            {
                // (`s.bytes() -> iter.Bytes` is its own generic form: the
                // built review's NIT 2.)
                let same = crate::doc_builtins::lsp(b).is_some_and(|(sig, _)| inst.starts_with(&md_code(sig)));
                t = if same { format!("{inst}\n\n{}", t.split_once("\n\n").map_or("", |x| x.1)) } else { format!("{inst}\n\n---\n\ngeneric form:\n\n{t}") };
            }
            // A use of a generic item: the type arguments it gives
            // (milestone U), `T = i64`.
            // (Not on `Self`, nor a parameter given itself: `T = T`.)
            let on_self = a.text().get(span.lo as usize..span.hi as usize) == Some("Self");
            if let Some((_, targs)) = a.index.insts.iter().find(|(sp, _)| *sp == span).filter(|_| !on_self) {
                // (A trait's parameter whose name a shown type has too, `T`
                // of `Into<T>` beside a function's `T`, is `Into.T`: the
                // verification's NIT 18.)
                // (Nor a parameter of the same name, `A = A` in `impl<A>
                // Pair<A>`: milestone LT3b, the built review's NIT 1.)
                let same_name = |p: usize, ty: &Type| matches!(ty, Type::Param(q) if a.index.params.get(*q).map(|x| &x.name) == a.index.params.get(p).map(|x| &x.name));
                let shown: Vec<(usize, String, String)> = targs.iter().filter(|(p, ty)| *ty != Type::Param(*p) && !same_name(*p, ty)).map(|(p, ty)| (*p, a.index.params.get(*p).map_or("?".to_string(), |x| x.name.clone()), show(a, ty))).collect();
                let each: Vec<String> = shown
                    .iter()
                    .map(|(p, n, ty)| {
                        let clash = shown.iter().any(|(_, _, t2)| t2 == n);
                        match a.index.params.get(*p).map(|x| x.of) {
                            Some(crate::types::ParamOf::TraitParam(t)) if clash => format!("{}.{n} = {ty}", a.index.traits.name(t)),
                            _ => format!("{n} = {ty}"),
                        }
                    })
                    .collect();
                if !each.is_empty() {
                    t = format!("{t}\n\n{}", md_code(&each.join(", ")));
                }
            }
            (span, t)
        } else if let Some(x) = traits::self_hover(a, off) {
            x
        } else if let Some((span, sid)) = closure_at(a, off) {
            (span, closure_text(a, sid))
        } else if let Some((span, ty)) = smallest_expr(a, off) {
            (span, md_code(&show(a, &ty)))
        } else {
            return Json::Null;
        };
        obj(vec![("contents", obj(vec![("kind", s("markdown")), ("value", s(text))])), ("range", range(a, span))])
    }

    fn definition(a: &Analysis, _uri: &str, off: usize, _: &Target) -> Json {
        // A lifetime's declaration, a label's loop (milestone LT3a).
        if let Some(j) = lifetimes::definition(a, off) {
            return j;
        }
        // An operation: the implementation it runs (milestone W's review).
        if let Some((_, answers)) = traits::op_at(a, off) {
            let spans = traits::op_targets(a, &answers);
            return match spans.as_slice() {
                [one] => location(a, *one),
                _ => Json::Arr(spans.into_iter().map(|sp| location(a, sp)).collect()),
            };
        }
        let Some((_, def)) = def_at(a, off) else { return Json::Null };
        // A prelude trait (`T: PartialEq`, `impl Display`): its declaration
        // in klc's copy of lib/prelude.kl.
        if let Def::Builtin(n) = def
            && let Some(t) = crate::types::TraitId::prelude_named(n)
            && let Some(td) = a.index.traits.defs.get(t.0)
        {
            return location(a, td.span);
        }
        // A sort or `retain` (milestone J-b): lib/slice.kl's function it
        // calls (the J-b tools review's NIT 5). (Not its declaration:
        // `sort` and `sort_unstable` call one function.)
        // `unzip` (milestone E): lib/iter.kl's `unzip_of` (the E tools
        // review's n5).
        // LT2's built-in methods (milestone LT3b, H7, LD457): the library
        // code that makes them.
        if let Def::Builtin(b) = def
            && let Some(sp) = iter::definition(a, b)
        {
            return location(a, sp);
        }
        if let Def::Builtin("unzip") = def
            && let Some(sig) = a.index.funcs.iter().find(|x| x.name == "$iter.unzip_of" || x.name == "iter.unzip_of")
        {
            return location(a, sig.span);
        }
        if let Def::Builtin(b) = def
            && let Some(f) = crate::jlib::slice_fn(b).or_else(|| crate::jlib::dyn_fn(b))
            && let Some(sig) = a.index.funcs.iter().find(|x| x.name == format!("{}.{f}", crate::modules::SLICE) || x.name == format!("slice.{f}"))
        {
            return location(a, sig.span);
        }
        // Milestone I: `x.into()` goes to the `From`'s `from`; an
        // associated item's use to the `impl` that gives it there.
        let (span, _) = def_at(a, off).unwrap();
        if let Some((g, _)) = traits::conversion_at(a, span, &def)
            && let Some(sig) = a.index.funcs.get(g)
        {
            return location(a, sig.span);
        }
        if let Some(sp) = traits::assoc_target(a, span, &def) {
            return location(a, sp);
        }
        // A use of a closure held in a local (milestone J, plan §30.9): the
        // closure expression.
        if let Def::Local(decl) = def
            && span != decl
            && let Some(l) = a.index.local(decl)
            && let Type::Struct(id) = l.ty
            && let Some(c) = a.index.structs.get(id).and_then(|st| st.closure.as_ref())
            && a.in_main(c.span.lo)
        {
            return location(a, c.span);
        }
        match def_span(a, &def) {
            Some(sp) => location(a, sp),
            None => Json::Null,
        }
    }

    /// Go to implementation (milestone W, plan §25.13): lsp_traits.rs.
    fn implementation(a: &Analysis, _uri: &str, off: usize, _: &Target) -> Json {
        Json::Arr(traits::implementations(a, off).into_iter().map(|sp| location(a, sp)).collect())
    }

    fn references(a: &Analysis, _uri: &str, off: usize, _: &Target) -> Json {
        // A lifetime's, within its binder; a label's (milestone LT3a).
        if let Some(j) = lifetimes::references(a, off) {
            return j;
        }
        // On an operator (`==`) that runs the program's function: that
        // function's (milestone W's review).
        let op_fn = || traits::op_at(a, off).and_then(|(_, ans)| ans.iter().find_map(|(_, f)| *f)).map(|f| (Span::new(0, 0), Def::Func(f)));
        let Some((_, def)) = def_at(a, off).or_else(op_fn).or_else(|| rename::import_at(a, off)) else { return Json::Null };
        // A trait's method (milestone W): the trait's declaration, each
        // `impl`'s method, every call of any of them, and the operations
        // that run them (`==` for an `eq`, `print` for a `fmt`).
        let fns = traits::family(a, &def);
        let family: Vec<Def> = fns.iter().map(|&f| Def::Func(f)).collect();
        let mut spans: Vec<Span> = a.index.uses.iter().chain(&a.decls).filter(|(_, d)| *d == def || family.contains(d)).map(|(sp, _)| *sp).collect();
        for d in family.iter().chain(std::iter::once(&def)) {
            if let Some(sp) = def_span(a, d) {
                spans.push(sp);
            }
        }
        match &def {
            Def::Func(f) if fns.is_empty() => spans.extend(traits::op_uses(a, &[*f])),
            _ => spans.extend(traits::op_uses(a, &fns)),
        }
        // A trait brought in by `use m.{Shape}`: that entry too.
        spans.extend(import_spans(a, &def));
        // A struct's or an enum's `impl` headers, as rename finds them (KF10).
        spans.extend(rename::impl_headers(a, &def));
        // Not klc's internal modules' (the prelude's, lib/cmp.kl's) uses of
        // what isn't declared there (`panic`, a bound).
        let internal = |sp: &Span| a.module.mods.list.get(a.module.mods.at(sp.lo)).is_some_and(|m| crate::modules::internal(&m.name) && !a.in_main(sp.lo));
        if !def_span(a, &def).is_some_and(|d| internal(&d)) && !family.iter().any(|d| def_span(a, d).is_some_and(|d| internal(&d))) {
            spans.retain(|sp| !internal(sp));
        }
        // A use written with more than the name (`m.f`, `*Two<'a, 'b>`):
        // the name's own token, as rename edits it (`occurrences`, KF10).
        let spans = rename::name_tokens(a, &def, spans);
        Json::Arr(spans.into_iter().map(|sp| location(a, sp)).collect())
    }

    fn completion(a: &Analysis, uri: &str, off: usize, target: &Target) -> Json {
        Json::Arr(complete(a, uri, off, *target))
    }
}

/// The `use m.{x}` entries (of every module) that bring in the item
/// `def` (milestone W's review).
fn import_spans(a: &Analysis, def: &Def) -> Vec<Span> {
    let ix = &a.index;
    let key = match def {
        Def::Trait(t) => ix.traits.defs.get(t.0).map(|td| td.name.clone()),
        Def::Func(id) => ix.funcs.get(*id).filter(|f| f.method.is_none() && f.trait_fn.is_none()).map(|f| f.name.clone()),
        Def::Struct(id) => ix.structs.get(*id).map(|x| x.name.clone()),
        Def::Enum(id) => ix.enums.get(*id).map(|x| x.name.clone()),
        Def::Global(id) => ix.globals.get(*id).map(|x| x.name.clone()),
        _ => None,
    };
    let Some(k) = key else { return Vec::new() };
    a.module.mods.list.iter().flat_map(|m| m.imports.values().filter(|(key, _)| *key == k).map(|(_, sp)| *sp)).collect()
}

// ---- positions ---------------------------------------------------------------

/// The range of a span, in its own file (the document or a library).
fn range(a: &Analysis, sp: Span) -> Json {
    let pos = |p: (usize, usize)| obj(vec![("line", n(p.0 as f64)), ("character", n(p.1 as f64))]);
    if a.in_main(sp.lo) {
        let t = a.text();
        let hi = (sp.hi as usize).max(sp.lo as usize);
        return obj(vec![("start", pos(a.lines.pos(t, sp.lo as usize))), ("end", pos(a.lines.pos(t, hi)))]);
    }
    let f = a.src.file(sp.lo);
    let lines = Lines::new(&f.text);
    let rel = |p: u32| (p as usize).saturating_sub(f.base);
    obj(vec![("start", pos(lines.pos(&f.text, rel(sp.lo)))), ("end", pos(lines.pos(&f.text, rel(sp.hi.max(sp.lo)))))])
}

/// The context modules an analysis was made with (for a probe of the same
/// document): those of its program, beside the ones it uses.
fn probe_context(a: &Analysis) -> Vec<String> {
    if a.program.is_none() {
        return Vec::new();
    }
    let used: Vec<&str> = a.module.mods.list[0].uses.iter().map(|(n, _, _)| n.as_str()).collect();
    a.module.mods.list.iter().skip(1).filter(|m| !used.contains(&m.name.as_str())).map(|m| m.name.clone()).collect()
}

/// The URI of the file holding position `pos`: the document, a module's
/// file (its open document's URI if it is open), or a built-in library's
/// copy on disk.
fn file_uri(a: &Analysis, pos: u32) -> String {
    if a.in_main(pos) {
        return a.uri.clone();
    }
    let m = a.module.mods.at(pos);
    if let Some(disk) = a.module.mods.list.get(m).and_then(|m| m.disk.as_ref()) {
        if let Some(d) = a.open.iter().find(|d| same_file(&d.path, disk)) {
            return d.uri.clone();
        }
        let abs = canonical(disk).unwrap_or_else(|| disk.clone());
        return path_to_uri(&abs.to_string_lossy());
    }
    let f = a.src.file(pos);
    let name = f.path.rsplit('/').next().unwrap_or("lib.kl").to_string();
    path_to_uri(&library_copy(&name, &f.text).to_string_lossy())
}

/// The copy of klc's library `name` with text `text`, written if it isn't
/// there: in a directory named after a hash of the text (milestone W's
/// review, R10), so that klcs of other versions (each with its own
/// libraries) never rewrite each other's copies, and written whole (a
/// temporary file renamed) so a reader never sees half of one.
fn library_copy(name: &str, text: &str) -> PathBuf {
    // FNV-1a, 64 bits: the same on every run and build.
    let h = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    let dir = library_dir().join(format!("{h:016x}"));
    let path = dir.join(name);
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join(format!(".{name}.{}", std::process::id()));
        if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    path
}

/// A Location of a span: the document, a module's file, or a built-in
/// library's copy on disk.
fn location(a: &Analysis, sp: Span) -> Json {
    obj(vec![("uri", s(file_uri(a, sp.lo))), ("range", range(a, sp))])
}

fn contains(sp: Span, off: usize) -> bool {
    (sp.lo as usize) <= off && off <= (sp.hi as usize)
}

/// The name under the cursor and what it refers to (the smallest).
fn def_at(a: &Analysis, off: usize) -> Option<(Span, Def)> {
    a.index
        .uses
        .iter()
        .chain(&a.decls)
        .filter(|(sp, _)| a.in_main(sp.lo) && contains(*sp, off))
        .min_by_key(|(sp, _)| (sp.hi - sp.lo, std::cmp::Reverse(sp.lo)))
        .cloned()
}

/// The smallest expression containing the cursor, and its type.
fn smallest_expr(a: &Analysis, off: usize) -> Option<(Span, Type)> {
    a.index
        .exprs
        .iter()
        .filter(|(sp, t)| a.in_main(sp.lo) && contains(*sp, off) && !matches!(t, Type::Error | Type::Unit | Type::Never))
        .min_by_key(|(sp, _)| sp.hi - sp.lo)
        .cloned()
}

// ---- describing definitions -----------------------------------------------

fn show(a: &Analysis, t: &Type) -> String {
    // klc's internal modules as users write them (`cmp.Ordering`).
    crate::modules::shown_key(&TypeDisplay { ty: t, defs: a.index.defs() }.to_string()).into_owned()
}

fn side(s: &Option<crate::device::Side>) -> String {
    match s {
        Some(s) if s.width == s.ty.bits() => s.ty.name().to_string(),
        Some(s) => format!("u{} (a {} value, {} bits)", s.width, s.ty.name(), s.width),
        None => "no value (fields or trigger only)".to_string(),
    }
}

/// The register's modes as declared: `RW u16`, `W u16, R u32`, `R`.
fn reg_modes(r: &crate::device::RegDef) -> String {
    let short = |s: &Option<crate::device::Side>| match s {
        Some(s) if s.width == s.ty.bits() => format!(" {}", s.ty.name()),
        Some(s) if !s.ty.signed() => format!(" u{}", s.width),
        Some(s) => format!(" {}", s.ty.name()),
        None => String::new(),
    };
    match (r.readable, r.writable) {
        (true, true) if r.read == r.write => format!("RW{}", short(&r.read)),
        (true, true) => format!("W{}, R{}", short(&r.write), short(&r.read)),
        (true, false) => format!("R{}", short(&r.read)),
        (false, true) => format!("W{}", short(&r.write)),
        (false, false) => String::new(),
    }
}

fn reg_attrs(r: &crate::device::RegDef) -> Vec<&'static str> {
    let mut v = Vec::new();
    for (on, w) in [(r.consuming, "consuming"), (r.trigger, "trigger"), (r.shadowed, "shadowed"), (r.linux, "linux"), (r.waitable, "waitable")] {
        if on {
            v.push(w);
        }
    }
    v
}

fn field_bits(f: &crate::device::FieldDef) -> String {
    if f.width == 1 { format!("bit {}", f.lo) } else { format!("bits {}..{}", f.lo + f.width - 1, f.lo) }
}

/// Markdown for a definition.
fn describe(a: &Analysis, def: &Def) -> String {
    let ix = &a.index;
    match def {
        // Milestone I: an associated type or constant, as its trait
        // declares it, with its doc comment.
        Def::AssocType(t, k) | Def::AssocConst(t, k) => {
            let Some((decl, span)) = traits::assoc_decl(a, def) else { return String::new() };
            let what = if matches!(def, Def::AssocType(..)) { "associated type" } else { "associated constant" };
            let _ = k;
            with_doc(format!("{}\n\n{what} of trait `{}`", md_code(&decl), ix.traits.name(*t)), &doc_comment(a, span))
        }
        // Milestone W: the trait's declaration and doc comment.
        Def::Trait(t) => {
            let Some(td) = ix.traits.defs.get(t.0) else { return String::new() };
            let decl = traits::trait_decl(a, *t).unwrap_or_default();
            with_doc(md_code(&decl), &doc_comment(a, td.span))
        }
        Def::Local(decl) => {
            let Some(l) = ix.local(*decl) else { return String::new() };
            let ty = show(a, &l.ty);
            let (code, what) = match l.kind {
                "param" => (format!("{}: {ty}", l.name), "parameter"),
                "for" => (format!("{}: {ty}", l.name), "loop variable"),
                "match" => (format!("{}: {ty}", l.name), "bound by a `match` arm"),
                "if let" => (format!("{}: {ty}", l.name), "bound by `if let`"),
                "while let" => (format!("{}: {ty}", l.name), "bound by `while let`"),
                "let-else" => (format!("let {}: {ty}", l.name), "bound by `let ... else`"),
                "var-else" => (format!("var {}: {ty}", l.name), "bound by `var ... else`"),
                k => (format!("{k} {}: {ty}", l.name), "local variable"),
            };
            // A closure (milestone J): what it is.
            let what = match &l.ty {
                Type::Struct(id) if ix.structs.get(*id).is_some_and(|st| st.closure.is_some()) => format!("{what}\n\n{}", closure_text(a, *id)),
                // A view struct, or a view of one (milestone V-b).
                t if view_struct_value(a, t).is_some() => format!("{what}\n\n{}", view_struct_value(a, t).unwrap()),
                // A view instance (milestone V-a).
                t => match view_instance_text(a, t) {
                    Some(v) => format!("{what}\n\n{v}"),
                    None => what.to_string(),
                },
            };
            // A type a program can't write yet (milestone LT3b, LD453).
            let what = if iter::unwritable(a, &l.ty) { format!("{what}\n\n{}", iter::UNWRITABLE) } else { what };
            // Where it is dropped (milestone A).
            match ix.drops.iter().find(|(d, _)| *d == l.decl) {
                Some((_, t)) => format!("{}\n\n{what}\n\n{t}", md_code(&code)),
                None => format!("{}\n\n{what}", md_code(&code)),
            }
        }
        Def::Global(id) => {
            let Some(g) = ix.globals.get(*id) else { return String::new() };
            let ty = g.ty.as_ref().map_or("?".to_string(), |t| show(a, t));
            let kw = match (g.shared, g.mutable, g.extern_) {
                (true, _, _) => "shared var",
                (false, true, true) => "extern var",
                (false, false, true) => "extern let",
                (false, true, false) => "var",
                (false, false, false) => "let",
            };
            // An inherent constant (milestone I, IB2: keyed `Type::NAME`;
            // the tools review's T8): as its `impl` writes it, of its type.
            if let Some((owner, name)) = g.name.split_once("::") {
                let owner = crate::modules::shown_key(owner);
                return with_doc(format!("{}\n\ninherent constant of `{owner}`", md_code(&format!("let {name}: {ty}"))), &doc_comment(a, g.span));
            }
            // Milestone H (review): its attributes, as written.
            let attrs: String = g.attrs.iter().map(|x| format!("{x}\n")).collect();
            // A C global (milestone Q2): its C name, and `unsafe`.
            let what = if g.extern_ { format!("C global `{}`: every use needs `unsafe`", crate::names::c_symbol(&g.name)) } else { "top-level variable".to_string() };
            with_doc(format!("{}\n\n{what}", md_code(&format!("{attrs}{kw} {}: {ty}", g.name))), &doc_comment(a, g.span))
        }
        Def::Func(id) => {
            let Some(f) = ix.funcs.get(*id) else { return String::new() };
            let sym = crate::names::c_symbol(&f.name);
            let what = match f.abi {
                crate::ast::FnAbi::Kl => String::new(),
                crate::ast::FnAbi::Intrinsic => "\n\nan intrinsic: klc makes each call's code".to_string(),
                crate::ast::FnAbi::Extern(_) => format!("\n\nC function `{sym}`: calls need `unsafe`"),
                crate::ast::FnAbi::Export(_) => format!("\n\nC calls it as `{sym}`"),
            };
            let what = if f.test { format!("{what}\n\na test: `klc test` runs it") } else { what };
            let what = match &f.method {
                Some(m) if m.recv.is_some() => format!("{what}\n\nmethod of `{}`", owner_name(a, m.owner)),
                Some(m) => format!("{what}\n\nassociated function of `{}`", owner_name(a, m.owner)),
                None => what,
            };
            // A method of an `impl` with bounds exists only where they
            // hold: the header says which (milestone U's review, M9).
            let what = match &f.method {
                Some(m) if f.impl_generics > 0 && f.generics[..f.impl_generics].iter().any(|&p| ix.params.get(p).is_some_and(|q| !q.written.is_empty())) => {
                    format!("{what}\n\nin `{}`", impl_header(a, &f.generics[..f.impl_generics], owner_name(a, m.owner)))
                }
                _ => what,
            };
            // What it does with its closures (milestone J, plan §30.9).
            let what = what + &closure_params(a, *id, &f.generics);
            // What its result views (milestone V-b, plan §37.14).
            // (And whether it stores across its parameter's parts, LT1x.)
            let what = ix.held.iter().filter(|(sp, _)| *sp == f.span).fold(what, |w, (_, t)| format!("{w}\n\n{t}"));
            // Its lifetimes, the elided ones named as Kl would write them
            // (milestone LT1, §38.7.4; LT3a).
            let (sig, what) = match lifetimes::signature(a, f) {
                Some((sig, t)) if !t.is_empty() => (sig, format!("{what}\n\n{t}")),
                Some((sig, _)) => (sig, what),
                None => (signature(a, f), what),
            };
            with_doc(md_code(&sig) + &what, &doc_comment(a, f.span))
        }
        Def::Struct(id) => {
            let st = &ix.structs[*id];
            // Milestone Q2: bitfields with their width, the unnamed ones too.
            let mut fields: Vec<String> = Vec::new();
            for (k, (n, t)) in st.fields.iter().enumerate() {
                for (_, pt, w) in st.pads.iter().filter(|p| p.0 == k) {
                    fields.push(format!("    _: {} bits {w},", show(a, pt)));
                }
                // (Milestone LT1b-2: a two-lifetime declaration's fields as
                // written, each view with its lifetime.)
                let shown = two_lts(a, &st.name).and_then(|d| d.1.get(k).cloned()).unwrap_or_else(|| show(a, t));
                match st.bit_width(k) {
                    Some(w) => fields.push(format!("    {n}: {shown} bits {w},")),
                    None => fields.push(format!("    {n}: {shown},")),
                }
            }
            for (_, pt, w) in st.pads.iter().filter(|p| p.0 >= st.fields.len()) {
                fields.push(format!("    _: {} bits {w},", show(a, pt)));
            }
            let doc = ix.struct_spans.get(*id).map_or(String::new(), |sp| doc_comment(a, *sp));
            // Milestone H: its representation, and its size and alignment.
            let repr = match (st.packed, st.align) {
                (Some(1), _) => "#[repr(packed)]\n".to_string(),
                (Some(n), _) => format!("#[repr(packed({n}))]\n"),
                (None, Some(n)) => format!("#[repr(align({n}))]\n"),
                _ => String::new(),
            };
            let word = if st.union { "union" } else { "struct" };
            // One of klc's libraries' (milestone LT3b, LD453): as its file
            // writes it, and its module.
            let (written, lib) = match st.name.strip_prefix('$').and_then(|r| r.split_once('.')) {
                Some((m, n)) => (n.to_string(), format!("\n\nin klc's library `{m}` (lib/{m}.kl): named `{m}.{n}` with `use {m};`")),
                None => (st.name.clone(), String::new()),
            };
            let code = format!("{}{lib}", md_code(&format!("{repr}{word} {written}{} {{\n{}\n}}", marked_generics(a, &st.name, st.views, &st.params), fields.join("\n"))));
            // What its `str` fields hold (milestone V-b, plan §37.14).
            let kind = view_struct_line(st.views, st.fields.iter().any(|(_, t)| *t == Type::Str), "struct", &two_lts(a, &st.name).map_or_else(|| mark_name(a, &st.name), |d| d.0.join(", '")));
            // A generic struct's size is its instances' (milestone U).
            if !st.params.is_empty() {
                return with_doc(format!("{code}\n\ngeneric: each use names its type arguments{kind}"), &doc);
            }
            let (size, align) = crate::types::size_align(&Type::Struct(*id), &ix.defs());
            with_doc(format!("{code}\n\nsize {size}, align {align}{kind}"), &doc)
        }
        // A range's `start` or `end` (milestone Q2).
        Def::Field(id, i) if ix.structs[*id].generic.is_some() => {
            let st = &ix.structs[*id];
            let (n, t) = &st.fields[*i];
            let what = if *i == 0 { "its first value" } else { "the value it stops before" };
            format!("{}\n\nfield of the built-in `{}`: {what}", md_code(&format!("{n}: {}", show(a, t))), st.name)
        }
        // A tuple's element (milestone Q).
        Def::Field(id, i) if ix.structs[*id].tuple => {
            let st = &ix.structs[*id];
            let (n, t) = &st.fields[*i];
            format!("{}\n\nelement {n} of the tuple `{}`", md_code(&format!(".{n}: {}", show(a, t))), st.name)
        }
        Def::Field(id, i) => {
            let st = &ix.structs[*id];
            let (n, t) = &st.fields[*i];
            // Milestone Q2: a union's field, a bitfield's width.
            let bits = st.bit_width(*i).map_or(String::new(), |w| format!(" bits {w}"));
            let what = match (st.union, st.bit_width(*i).is_some()) {
                (true, _) => "field of union",
                (false, true) => "bitfield of struct",
                (false, false) => "field of struct",
            };
            format!("{}\n\n{what} `{}`", md_code(&format!("{n}: {}{bits}", show(a, t))), st.name)
        }
        Def::Enum(id) => {
            let e = &ix.enums[*id];
            let two = two_lts(a, &e.name);
            let vs: Vec<String> = e.variants.iter().enumerate().map(|(i, v)| match two.as_ref().and_then(|d| d.1.get(i)).filter(|_| !v.fields.is_empty()) {
                // (Milestone LT1b-2: its values as written.)
                Some(fs) => format!("    {}({fs}) = {},", v.name, v.value),
                None => format!("    {},", variant_text(a, v)),
            }).collect();
            let doc = ix.enum_spans.get(*id).map_or(String::new(), |sp| doc_comment(a, *sp));
            let kind = view_struct_line(e.views, e.variants.iter().any(|v| v.fields.contains(&Type::Str)), "enum", &two_lts(a, &e.name).map_or_else(|| mark_name(a, &e.name), |d| d.0.join(", '")));
            with_doc(md_code(&format!("enum {}{}: {} {{\n{}\n}}", e.name, marked_generics(a, &e.name, e.views, &e.params), e.tag.name(), vs.join("\n"))) + &kind, &doc)
        }
        // `Some(x)` in a pattern: a built-in enum's variant (milestone O).
        // (Its tag is an implementation detail: not shown.)
        Def::Variant(id, i) if ix.enums[*id].generic.is_some() => {
            let e = &ix.enums[*id];
            let v = &e.variants[*i];
            let text = if v.fields.is_empty() { v.name.clone() } else { format!("{}({})", v.name, v.fields.iter().map(|t| show(a, t)).collect::<Vec<_>>().join(", ")) };
            format!("{}\n\nvariant of `{}`", md_code(&text), e.name)
        }
        Def::Variant(id, i) => {
            let e = &ix.enums[*id];
            format!("{}\n\nvariant of enum `{}`", md_code(&format!("{}.{}", e.name, variant_text(a, &e.variants[*i]))), e.name)
        }
        Def::Device(id) => {
            let d = &ix.devices[*id];
            let base = a.module.items.iter().find_map(|it| match it {
                Item::Device(dd) if dd.name.name == d.name => Some(dd.base.0),
                _ => None,
            });
            let mut out = md_code(&format!("device {}{}", d.name, base.map_or(String::new(), |b| format!(" at 0x{b:X}"))));
            out.push_str("\n\n| register | access | address |\n|---|---|---|\n");
            for &r in &d.regs {
                let rd = &ix.regs[r];
                out.push_str(&format!("| `{}` | `{}` | 0x{:X} |\n", rd.name, reg_modes(rd), rd.addr));
            }
            out
        }
        Def::Reg(r) => {
            let rd = &ix.regs[*r];
            let mut out = md_code(&format!("reg {} : {}", rd.full_name, reg_modes(rd)));
            out.push_str(&format!("\n\nat 0x{:X}", rd.addr));
            match (rd.readable, rd.writable) {
                (true, true) => out.push_str(&format!("; read: {}; write: {}", side(&rd.read), side(&rd.write))),
                (true, false) => out.push_str(&format!("; read-only: {}", side(&rd.read))),
                (false, true) => out.push_str(&format!("; write-only: {}", side(&rd.write))),
                _ => {}
            }
            let attrs = reg_attrs(rd);
            if !attrs.is_empty() {
                out.push_str(&format!("\n\n{}", attrs.iter().map(|a| format!("`{a}`")).collect::<Vec<_>>().join(" ")));
            }
            if !rd.fields.is_empty() {
                out.push_str("\n\n| field | bits | type |\n|---|---|---|\n");
                for f in &rd.fields {
                    out.push_str(&format!("| `{}` | {} | `{}` |\n", f.name, field_bits(f), show(a, &f.ty)));
                }
            }
            out
        }
        Def::RegField(r, i) => {
            let rd = &ix.regs[*r];
            let f = &rd.fields[*i];
            let access = match (rd.readable, rd.writable) {
                (true, true) => "read and written (read-modify-write of the register)",
                (true, false) => "read-only",
                (false, true) => "write-only",
                _ => "",
            };
            format!(
                "{}\n\nfield of `{}` ({}), {access}",
                md_code(&format!("{}.{}: {} -> {}", rd.full_name, f.name, field_bits(f), show(a, &f.ty))),
                rd.full_name,
                reg_modes(rd)
            )
        }
        // A prelude trait (milestone W's review): its declaration too.
        Def::Builtin(b) => match crate::types::TraitId::prelude_named(b).and_then(|t| traits::trait_decl(a, t)) {
            Some(decl) => format!("{}\n\n{}", md_code(&decl), builtin_hover(b)),
            None => builtin_hover(b),
        },
        // A type parameter (milestone U): its bounds and its item.
        Def::Param(p) => {
            let Some(pd) = ix.params.get(*p) else { return String::new() };
            let bounds = traits::bounds_text(a, *p);
            let mut code = if bounds.is_empty() { pd.name.clone() } else { format!("{}: {bounds}", pd.name) };
            // A trait's parameter (milestone I; the tools review's T21): its
            // default.
            if let crate::types::ParamOf::TraitParam(t) = pd.of
                && let Some(td) = ix.traits.defs.get(t.0)
                && let Some(k) = td.params.iter().position(|q| q == p)
                && let Some(Some(d)) = td.defaults.get(k)
            {
                code = format!("{code} = {}", show(a, d));
            }
            // A trait's `Self` (milestone W): the type implementing it.
            if let crate::types::ParamOf::Trait(t) = pd.of {
                return format!("{}\n\nthe type implementing trait `{}` (in an `impl`, the type it is for){}", md_code(&format!("Self: {}", ix.traits.name(t))), ix.traits.name(t), view_line(a, *p));
            }
            let admits = matches!(ix.view_verdicts.get(p), Some(None));
            let role = match ix.verdicts.iter().find(|v| v.1 == *p) {
                Some((_, _, true, None)) => "\n\nonly called: it may be a closure that holds views".to_string(),
                // (It may be one through V-a: the built tools review's
                // MINOR 3.)
                Some((_, _, true, Some(w))) if admits => format!("\n\nkept, not only called ({w})"),
                Some((_, _, true, Some(w))) => format!("\n\nkept, not only called ({w}): a closure given for it can't hold views"),
                Some((_, _, false, None)) => "\n\nonly passed on as a result: it may be `()`".to_string(),
                _ => String::new(),
            };
            format!("{}\n\na type parameter of {}{role}{}", md_code(&code), param_owner(a, pd), view_line(a, *p))
        }
    }
}

/// Whether a type parameter admits views (milestone V-a, plan §32.12), in
/// a program with a closure or an `Fn` bound.
fn view_line(a: &Analysis, p: usize) -> String {
    match a.index.view_verdicts.get(&p) {
        Some(None) => "\n\nmay be a view: given an iterator or a value holding a closure that holds views, it only moves, calls, views and returns it".to_string(),
        Some(Some(w)) => format!("\n\nkeeps it, so it can't be a view: {w}"),
        None => String::new(),
    }
}

/// A local whose type is a view struct or a view of one (milestone V-b,
/// plan §37.14): what it views.
fn view_struct_value(a: &Analysis, t: &Type) -> Option<String> {
    let d = a.index.defs();
    if let Some(s) = crate::types::viewed_struct(t, &d) {
        let shown = show(a, &s);
        let kind = if matches!(s, Type::Tagged(_) | Type::Enum(_)) { "enum" } else { "struct" };
        return Some(format!("a view of a `{shown}`, a view {kind}: it holds the loan of the place it views and the loans of what it holds"));
    }
    if crate::types::view_struct(t, &d) {
        let kind = if matches!(t, Type::Tagged(_) | Type::Enum(_)) { "enum" } else { "struct" };
        return Some(format!("a view {kind}: it holds the loans of what its views view, and lives where views live"));
    }
    None
}

/// A local whose type is a view instance (milestone V-a, plan §32.12):
/// the closures it holds and what they view.
fn view_instance_text(a: &Analysis, t: &Type) -> Option<String> {
    let ix = &a.index;
    let d = ix.defs();
    // A view of one (`&m`, VA32): the loan of the place and the instance's.
    if let Type::Ptr(inner, View::Mut | View::Const) = t
        && crate::types::view_instance(inner, &d)
    {
        return view_instance_text(a, inner).map(|s| format!("a view of {}; it holds the loans of the place it views and of what that holds", s.replacen("a view: it holds", "a view that holds", 1)));
    }
    if !crate::types::view_instance(t, &d) {
        return None;
    }
    let mut cs = Vec::new();
    crate::types::held_closures(t, &d, &mut cs);
    let mut parts = Vec::new();
    let mut viewed = Vec::new();
    for c in cs {
        let Some(cl) = ix.structs.get(c).and_then(|st| st.closure.as_ref()) else { continue };
        let views: Vec<String> = cl
            .captures
            .iter()
            .filter_map(|x| match x.mode {
                crate::types::CaptureMode::View(View::Mut) => Some(format!("`{}` (writable)", x.name)),
                crate::types::CaptureMode::View(_) => Some(format!("`{}` (read-only)", x.name)),
                _ => None,
            })
            .collect();
        for x in &cl.captures {
            if matches!(x.mode, crate::types::CaptureMode::View(_)) && !viewed.contains(&x.name) {
                viewed.push(x.name.clone());
            }
        }
        parts.push(if views.is_empty() { format!("`{}`", cl.shown) } else { format!("`{}`, which views {}", cl.shown, views.join(", ")) });
    }
    // The borrowing iterators it holds (milestone LT3b, H4, LD454),
    // before its closures.
    let its = iter::held_iterators(a, t);
    let held_its = crate::types::borrowing_iters_all(t, &a.index.defs()).len();
    let parts: Vec<String> = its.into_iter().chain(parts).collect();
    let mut out = if parts.is_empty() { "a view: its type arguments hold views".to_string() } else { format!("a view: it holds {}", parts.join("; ")) };
    match held_its {
        0 => {}
        1 => out.push_str("; while it may be used, the sequence it iterates can't be changed or freed"),
        _ => out.push_str("; while it may be used, the sequences they iterate can't be changed or freed"),
    }
    if !viewed.is_empty() {
        let names: Vec<String> = viewed.iter().map(|n| format!("`{n}`")).collect();
        out.push_str(&format!("; while it may be used, {} can't be changed but as its closures do", names.join(", ")));
    }
    Some(out)
}

/// The closure whose head (`|x|`, `move ||`) is at `off` (milestone J).
fn closure_at(a: &Analysis, off: usize) -> Option<(Span, usize)> {
    a.index.structs.iter().enumerate().find_map(|(i, st)| st.closure.as_ref().filter(|c| a.in_main(c.span.lo) && contains(c.span, off)).map(|c| (c.span, i)))
}

/// A closure as hover shows it (plan §30.9): its type and kind, what it
/// captures and how, and whether it is a view closure.
fn closure_text(a: &Analysis, sid: usize) -> String {
    use crate::types::CaptureMode;
    let ix = &a.index;
    let d = ix.defs();
    let Some(c) = ix.structs.get(sid).and_then(|st| st.closure.as_ref()) else { return String::new() };
    let t = Type::Struct(sid);
    let ps: Vec<String> = c.params.iter().map(|p| show(a, p)).collect();
    let ret = if c.ret == Type::Unit { String::new() } else { format!(" -> {}", show(a, &c.ret)) };
    let mut out = md_code(&format!("{}: {}({}){ret}", c.shown, c.kind.name(), ps.join(", ")));
    let caps: Vec<String> = c
        .captures
        .iter()
        .map(|x| {
            let how = match x.mode {
                CaptureMode::Copy => "by copy",
                CaptureMode::StaticStr => "by copy (a static `str`)",
                CaptureMode::Move => "by move",
                CaptureMode::View(View::Mut) => "by a writable view",
                CaptureMode::View(_) => "by a read-only view",
            };
            format!("`{}` {how}", x.name)
        })
        .collect();
    out.push_str(&if caps.is_empty() { "\n\ncaptures nothing: it is also a function value".to_string() } else { format!("\n\ncaptures {}", caps.join(", ")) });
    if crate::types::view_like(&t, &d) {
        out.push_str("\n\na view closure: it lives where views live; a function may call it, and klc's adapters (or generic code that only moves it on) may keep it, becoming views themselves");
    }
    out
}

/// A function's closure parameters as the verdicts say (milestone J):
/// "`f` is only called: it may be a closure that holds views".
fn closure_params(a: &Analysis, f: usize, gens: &[usize]) -> String {
    let ix = &a.index;
    let mut out = String::new();
    for (_, p, call, why) in ix.verdicts.iter().filter(|v| v.0 == f && gens.contains(&v.1)) {
        let n = ix.params.get(*p).map_or("?", |x| x.name.as_str());
        match (call, why) {
            (true, None) => out.push_str(&format!("\n\n`{n}` is only called: it may be a closure that holds views")),
            (true, Some(w)) if matches!(ix.view_verdicts.get(p), Some(None)) => out.push_str(&format!("\n\n`{n}` is kept ({w}), and may be a view: a closure holding views makes what keeps it a view")),
            (true, Some(w)) => out.push_str(&format!("\n\n`{n}` is kept ({w}): a closure given for it can't hold views")),
            (false, None) => out.push_str(&format!("\n\n`{n}` is only passed on as a result: it may be `()`")),
            _ => {}
        }
    }
    out
}

/// The `///` comment lines just above the item whose name is at `name`,
/// without the slashes.
/// What a type parameter belongs to, in words: "`max`", "`impl<T> Stack<T>`".
fn param_owner(a: &Analysis, pd: &crate::types::ParamDef) -> String {
    let ix = &a.index;
    use crate::types::ParamOf;
    match pd.of {
        ParamOf::Func(f) => ix.funcs.get(f).map_or("a function".into(), |s| format!("`{}`", s.name)),
        ParamOf::Struct(s) => format!("`{}`", ix.structs[s].name),
        ParamOf::Enum(e) => format!("`{}`", ix.enums[e].name),
        ParamOf::Impl(sp) => {
            let ps: Vec<usize> = ix.params.iter().enumerate().filter(|(_, q)| q.of == pd.of).map(|(i, _)| i).collect();
            let f = a.src.file(sp.lo);
            let ty = f.text.get(sp.lo as usize - f.base..sp.hi as usize - f.base).unwrap_or("").to_string();
            format!("`{}`", impl_header(a, &ps, &ty))
        }
        // Milestone W.
        ParamOf::Trait(t) => format!("trait `{}`", ix.traits.name(t)),
        ParamOf::TraitImpl(i) => ix.traits.impls.get(i).map_or("an `impl`".into(), |im| format!("`impl {} for {}`", ix.traits.name(im.trait_), crate::types::type_name(&im.ty, ix.defs(), crate::types::Form::Shown))),
        // Milestone I.
        ParamOf::TraitParam(t) => format!("trait `{}`", ix.traits.name(t)),
        ParamOf::Projection(p) => ix.params.get(p).map_or("an item".into(), |q| param_owner(a, q)),
    }
}

/// An `impl` block's header as declared: `impl<A: PartialEq, B> Pair<A, B>`,
/// from its type parameters `ps` and its type's name.
fn impl_header(a: &Analysis, ps: &[usize], ty: &str) -> String {
    let names: Vec<&str> = ps.iter().filter_map(|&p| a.index.params.get(p)).map(|q| q.name.as_str()).collect();
    format!("impl{} {ty}<{}>", generics_text(a, ps), names.join(", "))
}

/// A struct's or enum's generics with its view mark, as its declaration
/// names it (milestone V-b): `<'a>`, `<'src, T>`.
fn marked_generics(a: &Analysis, name: &str, views: bool, ps: &[usize]) -> String {
    let g = generics_text(a, ps);
    if !views {
        return g;
    }
    // (Milestone LT1b-2: both of two lifetimes.)
    let m = match two_lts(a, name) {
        Some((ls, _)) => ls.join(", '"),
        None => mark_name(a, name),
    };
    if g.is_empty() { format!("<'{m}>") } else { format!("<'{m}, {}", &g[1..]) }
}

/// Milestone LT1b-2: the two lifetimes of the struct or enum `name` as its
/// declaration in this document writes them, and its fields' types (an
/// enum's variants' values, joined) as written. None for any other.
fn two_lts(a: &Analysis, name: &str) -> Option<(Vec<String>, Vec<String>)> {
    a.module.items.iter().find_map(|it| match it {
        Item::Struct(s) if s.name.name == name && s.lifetimes.len() == 2 => Some((s.lifetimes.iter().map(|l| l.name.name.clone()).collect(), s.fields.iter().map(|f| crate::parser::type_text(&f.ty)).collect())),
        Item::Enum(e) if e.name.name == name && e.lifetimes.len() == 2 => Some((
            e.lifetimes.iter().map(|l| l.name.name.clone()).collect(),
            e.variants.iter().map(|v| v.fields.as_ref().map_or(String::new(), |fs| fs.iter().map(crate::parser::type_text).collect::<Vec<_>>().join(", "))).collect(),
        )),
        _ => None,
    })
}

/// The name of the view mark of the struct or enum `name` as its
/// declaration in this document writes it (`a` if not found).
fn mark_name(a: &Analysis, name: &str) -> String {
    a.module
        .items
        .iter()
        .find_map(|it| match it {
            Item::Struct(s) if s.name.name == name => s.views.as_ref().map(|m| m.name.clone()),
            Item::Enum(e) if e.name.name == name => e.views.as_ref().map(|m| m.name.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "a".to_string())
}

/// The hover's line on what a struct's (or enum's: `kind`) `str` and view
/// fields hold (milestone V-b, plan §37.14).
fn view_struct_line(views: bool, strs: bool, kind: &str, mark: &str) -> String {
    match (views, strs) {
        (true, true) => format!("\n\na view {kind} (`<'{mark}>`): its `str` and view fields may view what it doesn't own, and it lives where views live (in locals, parameters and temporaries)"),
        (true, false) => format!("\n\na view {kind} (`<'{mark}>`): its view fields may view what it doesn't own, and it lives where views live (in locals, parameters and temporaries)"),
        (false, true) => "\n\nits `str` fields hold static text".to_string(),
        (false, false) => String::new(),
    }
}

/// A type parameter list as declared: `<T: PartialOrd + Copy, U>`
/// (milestone U); empty for none.
fn generics_text(a: &Analysis, ps: &[usize]) -> String {
    if ps.is_empty() {
        return String::new();
    }
    let ix = &a.index;
    let each: Vec<String> = ps
        .iter()
        .filter_map(|&p| ix.params.get(p).map(|pd| (p, pd)))
        .map(|(p, pd)| if pd.written.is_empty() { pd.name.clone() } else { format!("{}: {}", pd.name, traits::bounds_text(a, p)) })
        .collect();
    format!("<{}>", each.join(", "))
}

fn doc_comment(a: &Analysis, name: Span) -> String {
    let f = a.src.file(name.lo);
    let rel = (name.lo as usize).saturating_sub(f.base).min(f.text.len());
    let line_start = f.text[..rel].rfind('\n').map_or(0, |i| i + 1);
    let mut lines: Vec<&str> = Vec::new();
    // Attributes (milestone H) may stand between the comment and the item.
    let above = f.text[..line_start].lines().rev().skip_while(|l| l.trim_start().starts_with("#["));
    for l in above {
        match l.trim_start().strip_prefix("///") {
            Some(d) => lines.push(d.strip_prefix(' ').unwrap_or(d)),
            None => break,
        }
    }
    lines.reverse();
    lines.join("\n")
}

/// A hover's markdown with an item's doc comment after it.
fn with_doc(md: String, doc: &str) -> String {
    if doc.is_empty() { md } else { format!("{md}\n\n{doc}") }
}

fn variant_text(a: &Analysis, v: &crate::types::VariantDef) -> String {
    if v.fields.is_empty() {
        format!("{} = {}", v.name, v.value)
    } else {
        let fs: Vec<String> = v.fields.iter().map(|t| show(a, t)).collect();
        format!("{}({}) = {}", v.name, fs.join(", "), v.value)
    }
}

fn signature(a: &Analysis, f: &crate::ide::Sig) -> String {
    let mut ps: Vec<String> = f.params.iter().map(|(n, t)| format!("{n}: {}", show(a, t))).collect();
    // A method's receiver as declared (milestone R; a trait's, W).
    if let Some(r) = f.method.as_ref().and_then(|m| m.recv).or(f.recv)
        && !ps.is_empty()
    {
        ps[0] = r.written().to_string();
    }
    if f.variadic {
        ps.push("...".into()); // milestone Q2
    }
    let ret = if matches!(f.ret, Type::Unit) { String::new() } else { format!(" -> {}", show(a, &f.ret)) };
    let abi = match f.abi {
        crate::ast::FnAbi::Kl | crate::ast::FnAbi::Intrinsic => "",
        crate::ast::FnAbi::Extern(_) => "extern ",
        crate::ast::FnAbi::Export(_) => "export ",
    };
    let uns = if f.unsafe_ { "unsafe " } else { "" };
    let public = if f.method.as_ref().is_some_and(|m| m.public) { "pub " } else { "" };
    let test = if f.test { "test " } else { "" };
    // Milestone U: its own type parameters (a method's `impl`'s show in
    // its types, `Stack<T>`).
    let gens = generics_text(a, &f.generics[f.impl_generics.min(f.generics.len())..]);
    format!("{public}{uns}{abi}{test}fn {}{gens}({}){ret}", f.name, ps.join(", "))
}

/// The name of a struct or enum that has methods.
fn owner_name(a: &Analysis, o: crate::names::Owner) -> &str {
    match o {
        crate::names::Owner::Struct(id) => &a.index.structs[id].name,
        crate::names::Owner::Enum(id) => &a.index.enums[id].name,
    }
}

/// The functions of the type `o` that code at `pos` may use (a private
/// one only in its own module): its methods (`recv`) or its associated
/// functions, as completion items.
fn type_functions(a: &Analysis, o: crate::names::Owner, recv: bool, pos: u32) -> Vec<Json> {
    type_functions_where(a, o, recv, pos, &|_| true)
}

/// `type_functions`, of those `keep` keeps (milestone U: an instance's
/// methods whose `impl`'s bounds its arguments meet).
fn type_functions_where(a: &Analysis, o: crate::names::Owner, recv: bool, pos: u32, keep: &dyn Fn(&crate::ide::Sig) -> bool) -> Vec<Json> {
    let here = a.module.mods.at(pos);
    let mut fs: Vec<&crate::ide::Sig> = a
        .index
        .funcs
        .iter()
        .filter(|f| f.method.as_ref().is_some_and(|m| m.owner == o && m.recv.is_some() == recv && (m.public || a.module.mods.at(f.span.lo) == here)) && keep(f))
        .collect();
    fs.sort_by_key(|f| f.span.lo);
    fs.iter().map(|f| item(&f.method.as_ref().unwrap().name, kind::CI_FUNCTION, signature(a, f), &doc_comment(a, f.span))).collect()
}

/// Where a definition is declared.
fn def_span(a: &Analysis, def: &Def) -> Option<Span> {
    let ix = &a.index;
    match def {
        Def::Local(sp) => Some(*sp),
        Def::Global(id) => ix.globals.get(*id).map(|g| g.span),
        Def::Func(id) => ix.funcs.get(*id).map(|f| f.span),
        Def::Struct(id) => ix.struct_spans.get(*id).copied(),
        Def::Enum(id) => ix.enum_spans.get(*id).copied(),
        Def::Device(id) => ix.device_spans.get(*id).copied(),
        Def::Field(..) | Def::Variant(..) | Def::Reg(_) | Def::RegField(..) => a.decls.iter().find(|(_, d)| d == def).map(|(sp, _)| *sp),
        Def::Builtin(_) => None,
        Def::Param(p) => ix.params.get(*p).map(|x| x.span),
        Def::Trait(t) => ix.traits.defs.get(t.0).map(|x| x.span),
        Def::AssocType(t, k) => ix.traits.defs.get(t.0)?.assoc.get(*k).map(|x| x.span),
        Def::AssocConst(t, k) => ix.traits.defs.get(t.0)?.consts.get(*k).map(|x| x.span),
    }
}

// ---- diagnostics ---------------------------------------------------------

/// The analysis's diagnostics: for each, the URI of the document it is
/// shown on, a key of where (to merge those of several analyses), and the
/// Diagnostic. A problem in a module whose document is open is shown on
/// it; one in another module at the `use` that brings the module in, with
/// the place in relatedInformation.
fn diagnostics(a: &Analysis) -> Vec<(String, String, Json)> {
    let mut sorted: Vec<&crate::diag::Diag> = a.diags.iter().collect();
    sorted.sort_by_key(|d| d.span.lo);
    sorted.into_iter().map(|d| diagnostic(a, d)).collect()
}

/// One diagnostic: the URI of the document it is shown on, a key of
/// where, and the Diagnostic (`diagnostics`).
fn diagnostic(a: &Analysis, d: &crate::diag::Diag) -> (String, String, Json) {
    let mut msg = d.msg.clone();
    let mut related = Vec::new();
    for (sp, note) in &d.notes {
        match sp {
            Some(sp) => related.push(obj(vec![("location", location(a, *sp)), ("message", s(note.clone()))])),
            None => msg.push_str(&format!("\n= note: {note}")),
        }
    }
    for h in &d.helps {
        msg.push_str(&format!("\n= help: {h}"));
    }
    let file = file_uri(a, d.span.lo);
    let shown_there = a.in_main(d.span.lo) || a.open.iter().any(|o| o.uri == file);
    let (on, span) = if shown_there {
        (file, d.span)
    } else {
        // Each problem of a module that isn't open, at the `use` that
        // brings it in: the message says where it is.
        related.insert(0, obj(vec![("location", location(a, d.span)), ("message", s("the problem is here"))]));
        let (f, line, col) = a.src.locate(d.span.lo);
        msg = format!("{}:{line}:{col}: {msg}", f.path.rsplit('/').next().unwrap_or(&f.path));
        let m = a.module.mods.at(d.span.lo);
        let via = a.module.mods.list.get(m).and_then(|m| m.via).unwrap_or_default();
        // An error of a generic module's instance is caused by a call of
        // this document's own: there (the outermost "is made here" in
        // this document), not at the `use` (milestone U's review, M10).
        let made = d.notes.iter().rev().find_map(|(sp, note)| sp.filter(|sp| note.contains("is made here") && a.in_main(sp.lo)));
        (a.uri.clone(), made.unwrap_or(via))
    };
    let r = range(a, span);
    let severity = if d.warning { 2 } else { 1 };
    // Where, how bad and what: two problems at one place are two.
    let key = format!("{r} {severity} {msg}");
    let mut fields = vec![("range", r), ("severity", n(severity)), ("source", s("klc")), ("message", s(msg))];
    if !related.is_empty() {
        fields.push(("relatedInformation", Json::Arr(related)));
    }
    (on, key, obj(fields))
}

// ---- document symbols ------------------------------------------------------

/// The declarations of the user's modules in analysis `a` whose name
/// contains `query` (lower case), as SymbolInformation, each with a key of
/// where it is (`Server::workspace_symbols`).
fn workspace_items(a: &Analysis, query: &str) -> Vec<(String, Json)> {
    let ix = &a.index;
    let mods = &a.module.mods;
    // Not klc's libraries: they aren't the workspace's.
    let mine = |sp: Span| a.in_main(sp.lo) || mods.list.get(mods.at(sp.lo)).is_some_and(|m| !m.builtin);
    let mut out = Vec::new();
    let mut add = |name: &str, kind: f64, sp: Span| {
        let short = name.rsplit('.').next().unwrap_or(name);
        if sp.hi <= sp.lo || !mine(sp) || !(name.to_lowercase().contains(query) || short.to_lowercase().contains(query)) {
            return;
        }
        let loc = location(a, sp);
        let key = loc.to_string();
        let mut f = vec![("name", s(crate::names::shown(name))), ("kind", n(kind)), ("location", loc)];
        let owner = name.rfind('.').map(|i| &name[..i]).filter(|o| !o.is_empty());
        if let Some(o) = owner {
            f.push(("containerName", s(crate::names::shown(o))));
        }
        out.push((key, obj(f)));
    };
    for f in &ix.funcs {
        if f.name.is_empty() || f.test || matches!(f.abi, crate::ast::FnAbi::Intrinsic) {
            continue;
        }
        add(&f.name, if f.method.is_some() || f.trait_fn.is_some() { kind::SYM_METHOD } else { kind::SYM_FUNCTION }, f.span);
    }
    for (i, st) in ix.structs.iter().enumerate() {
        if st.tuple || st.generic.is_some() || st.inst.is_some() {
            continue;
        }
        if let Some(&sp) = ix.struct_spans.get(i) {
            add(&st.name, kind::SYM_STRUCT, sp);
        }
    }
    for (i, e) in ix.enums.iter().enumerate() {
        if e.generic.is_some() || e.inst.is_some() {
            continue;
        }
        if let Some(&sp) = ix.enum_spans.get(i) {
            add(&e.name, kind::SYM_ENUM, sp);
        }
    }
    for g in &ix.globals {
        // (An inherent constant, keyed `Type::NAME`, as `Type.NAME`.)
        add(&crate::names::shown(&g.name), if g.mutable { kind::SYM_VARIABLE } else { kind::SYM_CONSTANT }, g.span);
    }
    // The program's traits (milestone W's review; the prelude's are klc's).
    for td in ix.traits.defs.iter().skip(crate::types::TraitId::PRELUDE.len()) {
        add(&td.name, kind::SYM_INTERFACE, td.span);
    }
    out
}

fn symbol(a: &Analysis, name: &str, detail: String, kind: f64, full: Span, sel: Span, children: Vec<Json>) -> Json {
    let mut f = vec![("name", s(name)), ("kind", n(kind)), ("range", range(a, full.to(sel))), ("selectionRange", range(a, sel))];
    if !detail.is_empty() {
        f.push(("detail", s(detail)));
    }
    if !children.is_empty() {
        f.push(("children", Json::Arr(children)));
    }
    obj(f)
}

fn type_text(a: &Analysis, te: &ast::TypeExpr) -> String {
    a.src.files[0].text.get(te.span.lo as usize..te.span.hi as usize).unwrap_or("").to_string()
}

/// A declared type parameter list, `<T: Copy, E>`; empty for none (the
/// outline's details, milestone U's review, N4).
fn written_generics(gs: &[ast::GenericParam]) -> String {
    if gs.is_empty() {
        return String::new();
    }
    // (A library trait as written, `ops.Add`, not its key `$ops.Add`: the
    // tools review's T7.)
    let each: Vec<String> = gs.iter().map(|g| if g.bounds.is_empty() { g.name.name.clone() } else { format!("{}: {}", g.name.name, g.bounds.iter().map(|b| crate::modules::shown_key(&crate::parser::bound_text(b)).into_owned()).collect::<Vec<_>>().join(" + ")) }).collect();
    format!("<{}>", each.join(", "))
}

fn symbols(a: &Analysis) -> Json {
    let mut out = Vec::new();
    for item in &a.module.items {
        match item {
            // A trait's or an `impl`'s method: under it (milestone W's review).
            Item::Fn(f) if a.in_main(f.name.span.lo) && f.method.as_ref().is_some_and(|m| m.trait_.is_some()) => {}
            Item::Fn(f) if a.in_main(f.name.span.lo) => {
                let mut ps: Vec<String> = f.params.iter().map(|p| format!("{}: {}", p.name.name, type_text(a, &p.ty))).collect();
                if let Some((r, _)) = f.method.as_ref().and_then(|m| m.recv)
                    && !ps.is_empty()
                {
                    ps[0] = r.written().to_string();
                }
                let ret = f.ret.as_ref().map_or(String::new(), |t| format!(" -> {}", type_text(a, t)));
                let (name, k) = match f.method {
                    Some(_) => (crate::names::shown(&f.name.name), kind::SYM_METHOD),
                    // A test (milestone P), marked as one.
                    None if f.test.is_some() => (format!("test {}", f.name.name), kind::SYM_FUNCTION),
                    None => (f.name.name.clone(), kind::SYM_FUNCTION),
                };
                let at = f.test.map_or(f.name.span, |t| t.to(f.name.span));
                out.push(symbol(a, &name, format!("fn{}({}){ret}", written_generics(&f.generics), ps.join(", ")), k, f.body.span, at, Vec::new()));
            }
            Item::Struct(sd) if a.in_main(sd.name.span.lo) => {
                // Milestone Q2: no unnamed bitfields; a union is one.
                let ch: Vec<Json> = sd
                    .fields
                    .iter()
                    .filter(|f| f.name.name != "_" || f.bits.is_none())
                    .map(|f| symbol(a, &f.name.name, type_text(a, &f.ty), kind::SYM_FIELD, f.ty.span, f.name.span, Vec::new()))
                    .collect();
                let end = sd.fields.last().map_or(sd.name.span, |f| f.bits.map_or(f.ty.span, |b| b.1));
                let word = if sd.union.is_some() { "union" } else { "struct" };
                out.push(symbol(a, &sd.name.name, format!("{word}{}", written_generics(&sd.generics)), kind::SYM_STRUCT, end, sd.name.span, ch));
            }
            Item::Enum(ed) if a.in_main(ed.name.span.lo) => {
                let ch: Vec<Json> = ed.variants.iter().map(|v| symbol(a, &v.name.name, String::new(), kind::SYM_ENUM_MEMBER, v.name.span, v.name.span, Vec::new())).collect();
                let end = ed.variants.last().map_or(ed.name.span, |v| v.name.span);
                out.push(symbol(a, &ed.name.name, format!("enum{}", written_generics(&ed.generics)), kind::SYM_ENUM, end, ed.name.span, ch));
            }
            Item::Device(dd) if a.in_main(dd.name.span.lo) => {
                let mut regs = Vec::new();
                let mut end = dd.name.span;
                for r in &dd.regs {
                    let fs: Vec<Json> = r.fields.iter().map(|f| symbol(a, &f.name.name, String::new(), kind::SYM_FIELD, f.span, f.name.span, Vec::new())).collect();
                    let rend = r.fields.last().map_or(r.offset.1, |f| f.span).to(r.offset.1);
                    end = end.to(rend);
                    let modes = r.modes.iter().map(|(m, t, _)| format!("{m:?}{}", t.as_ref().map_or(String::new(), |t| format!(" {}", type_text(a, t))))).collect::<Vec<_>>().join(", ");
                    regs.push(symbol(a, &r.name.name, modes, kind::SYM_PROPERTY, rend, r.name.span, fs));
                }
                out.push(symbol(a, &dd.name.name, format!("device at 0x{:X}", dd.base.0), kind::SYM_MODULE, end, dd.name.span, regs));
            }
            Item::Global(g) if a.in_main(g.name.span.lo) => {
                let k = if g.mutable { kind::SYM_VARIABLE } else { kind::SYM_CONSTANT };
                let detail = g.ty.as_ref().map_or(String::new(), |t| type_text(a, t));
                // An inherent constant (milestone I): `V.ZERO`, as a method
                // is `V.mk`.
                out.push(symbol(a, &crate::names::shown(&g.name.name), detail, k, g.init.span, g.name.span, Vec::new()));
            }
            Item::Interrupt(d) if a.in_main(d.span.lo) => {
                out.push(symbol(a, &format!("interrupt {}.{}", d.device.name, d.source.name), String::new(), kind::SYM_EVENT, d.body.span, d.span, Vec::new()));
            }
            Item::Every(e) if a.in_main(e.span.lo) => {
                out.push(symbol(a, &format!("every {} {}", e.period.0, e.unit.name), String::new(), kind::SYM_EVENT, e.body.span, e.span, Vec::new()));
            }
            // Milestone W: a trait with its methods; an `impl` with its.
            Item::Trait(t) if a.in_main(t.name.span.lo) => {
                // Its associated types and constants first (milestone I,
                // plan §28.10).
                let mut ch: Vec<Json> = t.assoc.iter().map(|x| symbol(a, &x.name.name, format!("type{}", if x.bounds.is_empty() { String::new() } else { format!(": {}", x.bounds.iter().map(|b| crate::modules::shown_key(&crate::parser::bound_text(b)).into_owned()).collect::<Vec<_>>().join(" + ")) }), kind::SYM_TYPE_PARAMETER, x.span, x.name.span, Vec::new())).collect();
                ch.extend(t.consts.iter().map(|c| symbol(a, &c.name.name, type_text(a, &c.ty), kind::SYM_CONSTANT, c.span, c.name.span, Vec::new())));
                ch.extend(t.methods.iter().map(|m| method_symbol(a, m)));
                let supers: Vec<String> = t.supers.iter().map(crate::parser::bound_text).collect();
                let detail = if supers.is_empty() { "trait".to_string() } else { format!("trait: {}", supers.join(" + ")) };
                out.push(symbol(a, &t.name.name, detail, kind::SYM_INTERFACE, t.span, t.name.span, ch));
            }
            Item::Impl(i) if a.in_main(i.span.lo) => {
                let mut ch: Vec<Json> = i.assoc.iter().map(|(n, t)| symbol(a, &n.name, format!("type = {}", type_text(a, t)), kind::SYM_TYPE_PARAMETER, n.span.to(t.span), n.span, Vec::new())).collect();
                ch.extend(i.consts.iter().map(|c| symbol(a, &c.name.name, type_text(a, &c.ty), kind::SYM_CONSTANT, c.span, c.name.span, Vec::new())));
                ch.extend(i.methods.iter().map(|m| method_symbol(a, m)));
                let name = format!("impl {} for {}", crate::modules::shown_key(&crate::parser::bound_text(&i.trait_)), type_text(a, &i.head));
                out.push(symbol(a, &name, written_generics(&i.generics), kind::SYM_CLASS, i.span, i.trait_.span, ch));
            }
            _ => {}
        }
    }
    Json::Arr(out)
}

/// A trait's or an `impl`'s method in the outline (milestone W): its name
/// and its signature as written, its whole declaration its range.
fn method_symbol(a: &Analysis, name: &ast::Ident) -> Json {
    let f = a.module.items.iter().find_map(|it| match it {
        Item::Fn(f) if f.name.span == name.span => Some(f),
        _ => None,
    });
    let Some(f) = f else { return symbol(a, &name.name, String::new(), kind::SYM_METHOD, name.span, name.span, Vec::new()) };
    let mut ps: Vec<String> = f.params.iter().map(|p| format!("{}: {}", p.name.name, type_text(a, &p.ty))).collect();
    if let Some((r, _)) = f.method.as_ref().and_then(|m| m.recv)
        && !ps.is_empty()
    {
        ps[0] = r.written().to_string();
    }
    let ret = f.ret.as_ref().map_or(String::new(), |t| format!(" -> {}", type_text(a, t)));
    let end = if f.body.span.hi > f.name.span.hi { f.body.span } else { f.name.span };
    symbol(a, &name.name, format!("fn{}({}){ret}", written_generics(&f.generics), ps.join(", ")), kind::SYM_METHOD, end, f.name.span, Vec::new())
}

// ---- completion ------------------------------------------------------------

fn item(label: &str, kind: f64, detail: String, doc: &str) -> Json {
    let mut f = vec![("label", s(label)), ("kind", n(kind))];
    if !detail.is_empty() {
        f.push(("detail", s(detail)));
    }
    if !doc.is_empty() {
        f.push(("documentation", s(doc)));
    }
    obj(f)
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The locals visible at `off`, innermost (latest) first per name.
fn visible_locals(a: &Analysis, off: usize) -> Vec<&crate::ide::Local> {
    let mut v: Vec<&crate::ide::Local> =
        a.index.locals.iter().filter(|l| (l.decl.hi as usize) <= off && (l.scope.lo as usize) <= off && off <= (l.scope.hi as usize)).collect();
    v.sort_by_key(|l| std::cmp::Reverse(l.decl.lo));
    let mut seen = Vec::new();
    v.retain(|l| {
        if seen.contains(&l.name) {
            false
        } else {
            seen.push(l.name.clone());
            true
        }
    });
    v
}

/// The text with `dummy` at `off` (when nothing of a name is typed before
/// it, from `start`) and the brackets open since a call's `(` closed after
/// it, when a closure is being typed in that call's arguments and the
/// rest of the line is empty (milestone J): `each(3, |i| i.` becomes
/// `each(3, |i| i.kl__complete);`, which parses, and checks the closure
/// against `each`'s bound. None otherwise.
fn closure_probe(text: &str, start: usize, off: usize, dummy: &str) -> Option<String> {
    let rest = &text[off..text[off..].find('\n').map_or(text.len(), |i| off + i)];
    if !rest.trim().is_empty() {
        return None;
    }
    let toks = sig::tokens(&text[..off]);
    let mut stack: Vec<(usize, &'static str)> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        match t.tok {
            Tok::LParen => stack.push((i, ")")),
            Tok::LBracket => stack.push((i, "]")),
            Tok::LBrace => stack.push((i, "}")),
            Tok::RParen | Tok::RBracket | Tok::RBrace => {
                stack.pop();
            }
            _ => {}
        }
    }
    // The outermost open `(` or `[` with a closure's head after it.
    // (Or a closure's block body, `let g = || { ...`.)
    let k = stack
        .iter()
        .position(|(i, c)| *c != "}" && toks[*i..].iter().any(|t| matches!(t.tok, Tok::Pipe | Tok::OrOr)))
        .or_else(|| stack.iter().position(|(i, c)| *c == "}" && *i > 0 && matches!(toks[i - 1].tok, Tok::Pipe | Tok::OrOr)))?;
    let closers: String = stack[k..].iter().rev().map(|(_, c)| *c).collect();
    let name = if start == off { dummy } else { "" };
    Some(format!("{}{name}{closers};{}", &text[..off], &text[off..]))
}

/// The members of a value of type `t`, for code at `pos`: fields, and
/// the methods it may call (milestone R).
fn members(a: &Analysis, t: &Type, pos: u32) -> Vec<Json> {
    let mut out = Vec::new();
    // A trait object (milestone Y, plan §36.11): its trait's (and
    // supertraits') methods a trait object can call; a `box dyn
    // Iterator`'s every `Iterator` method.
    let dynt = match t {
        Type::DynPtr(dt, v) => Some((dt, *v == View::Own)),
        Type::Ptr(i, View::Mut | View::Const) => match &**i {
            Type::DynPtr(dt, View::Own) => Some((dt, false)),
            _ => None,
        },
        _ => None,
    };
    if let Some((dt, own)) = dynt {
        let ix = &a.index;
        let d = ix.defs();
        let it = ix.traits.lang.iterator;
        for inst in crate::dynobj::closed(dt, &d) {
            let Some(td) = ix.traits.defs.get(inst.trait_.0) else { continue };
            let all = own && Some(inst.trait_) == it;
            for (mi, m) in td.methods.iter().enumerate() {
                // Through a view, not the by-value ones (`count`, `last`:
                // only the box can give its value; the built review's tools
                // NIT 1).
                let callable = m.dispatch.slot() && (own || m.dispatch != crate::types::Dispatch::Value);
                if (callable || (all && m.recv)) && !out.iter().any(|j: &Json| j.get("label").str() == Some(m.name.as_str())) {
                    out.push(item(&m.name, kind::CI_METHOD, traits::method_detail(a, inst.trait_, mi), &ix.funcs.get(m.func).map_or(String::new(), |f| doc_comment(a, f.span))));
                }
            }
        }
        return out;
    }
    // `Option` and `Result` (or a pointer to one): their built-in methods.
    let inner = match t {
        Type::Ptr(i, _) => i,
        t => t,
    };
    if let Type::Tagged(id) = inner
        && let Some((b, _)) = &a.index.enums[*id].generic
    {
        let list = if *b == crate::types::Builtin::Option { OPTION_METHODS } else { RESULT_METHODS };
        let mut out: Vec<Json> = list.iter().map(|m| item(m, kind::CI_METHOD, "method".into(), &builtin_doc(m))).collect();
        // Milestone J-b's, which take a function (after the traits' in
        // the checker; here after main's).
        let (names, docs) = if *b == crate::types::Builtin::Option { (&crate::check::combinators::OPTION_J, &crate::check::combinators::OPTION_J_DOC) } else { (&crate::check::combinators::RESULT_J, &crate::check::combinators::RESULT_J_DOC) };
        for (m, d) in names.iter().zip(docs.iter()) {
            out.push(item(m, kind::CI_METHOD, crate::doc_builtins::lsp(d).map_or("method".into(), |(sig, _)| sig.to_string()), &builtin_doc(d)));
        }
        return out;
    }
    // A range's fields and methods (milestone Q2), or through a pointer.
    if let Some((k, it)) = crate::types::range_of(inner, &a.index.defs()) {
        let mut out = Vec::new();
        if k == crate::types::BuiltinStruct::Range {
            for f in ["start", "end"] {
                out.push(item(f, kind::CI_FIELD, it.name().into(), &builtin_doc("Range.start")));
            }
        }
        for m in k.methods() {
            let d = crate::types::BuiltinStruct::doc_name(m);
            out.push(item(m, kind::CI_METHOD, crate::doc_builtins::lsp(d).map_or("method".into(), |(sig, _)| sig.to_string()), &builtin_doc(d)));
        }
        // A range of integers is an `Iterator` (milestone I-b; the tools
        // review's MINOR 2): its methods, and any trait's of the program.
        let own: Vec<String> = out.iter().filter_map(|j| j.get("label").str().map(str::to_string)).collect();
        out.extend(trait_members(a, inner).into_iter().filter(|j| j.get("label").str().is_none_or(|l| !own.iter().any(|o| o == l))));
        return out;
    }
    // A `Formatter`'s (milestone W): what `fmt` writes with.
    if *inner == Type::Formatter {
        return ["write", "write_debug"].iter().map(|m| { let d = format!("Formatter.{m}"); item(m, kind::CI_METHOD, crate::doc_builtins::lsp(&d).map_or("method".into(), |(sig, _)| sig.to_string()), &builtin_doc(&d)) }).collect();
    }
    // f64's methods (milestone N), on an f64 or through a pointer to one.
    if *inner == Type::F64 {
        return crate::hir::FloatOp::ALL
            .iter()
            .filter(|o| **o != crate::hir::FloatOp::FromBits)
            .map(|o| item(o.name(), kind::CI_METHOD, crate::doc_builtins::lsp(o.doc_name()).map_or("method".into(), |(sig, _)| sig.to_string()), &builtin_doc(o.doc_name())))
            .collect();
    }
    // An instance's methods are its template's (milestone U), those whose
    // `impl`'s bounds its type arguments meet.
    if let Some(o) = crate::names::owner_of(t) {
        let ix = &a.index;
        let d = ix.defs();
        let (o, args) = match o {
            crate::names::Owner::Struct(id) => match &ix.structs[id].inst {
                Some((tm, args)) => (crate::names::Owner::Struct(*tm), Some(args.clone())),
                None => (o, None),
            },
            crate::names::Owner::Enum(id) => match &ix.enums[id].inst {
                Some((tm, args)) => (crate::names::Owner::Enum(*tm), Some(args.clone())),
                None => (o, None),
            },
        };
        let meets = |f: &crate::ide::Sig| match &args {
            Some(args) => f.generics.iter().take(f.impl_generics).zip(args).all(|(&p, t)| ix.params.get(p).is_none_or(|pd| pd.written.iter().all(|&b| crate::check::ops::satisfies(t, b, &d, true).is_ok()))),
            None => true,
        };
        out.extend(type_functions_where(a, o, true, pos, &meets).into_iter().map(|mut j| {
            if let Json::Obj(fs) = &mut j {
                for (k, v) in fs.iter_mut() {
                    if k == "kind" {
                        *v = n(kind::CI_METHOD);
                    }
                }
            }
            j
        }));
    }
    // `into_iter()` takes the owner itself (milestone I-b, IB23; the tools
    // review's MINOR 2), not through a view.
    let owner = matches!(t, Type::Dyn(_) | Type::Slice(_, View::Own));
    // (Read-only: a `[]const T`, or through a `*const`: no sort, the J-b
    // tools review's NIT 1.)
    let read_only = matches!(t, Type::Slice(_, View::Const) | Type::Ptr(_, View::Const));
    let t = match t {
        Type::Ptr(inner, v) if *v != View::Raw => inner,
        t => t,
    };
    match t {
        Type::Struct(id) => {
            let st = &a.index.structs[*id];
            for (k, (name, ft)) in st.fields.iter().enumerate() {
                // A bitfield (milestone Q2) with its width.
                let bits = st.bit_width(k).map_or(String::new(), |w| format!(" bits {w}"));
                out.push(item(name, kind::CI_FIELD, format!("{}{bits}", show(a, ft)), ""));
            }
        }
        Type::Array(..) | Type::Slice(..) | Type::Str => out.push(item("len", kind::CI_PROPERTY, "i64".into(), &builtin_doc("len"))),
        Type::Dyn(_) | Type::String => {
            out.push(item("len", kind::CI_PROPERTY, "i64".into(), &builtin_doc("len")));
            out.push(item("cap", kind::CI_PROPERTY, "i64".into(), &builtin_doc("cap")));
        }
        _ => {}
    }
    out.extend(trait_members(a, t));
    // Found after every trait's method (a program's own `into_iter` first).
    if owner && !out.iter().any(|j| j.get("label").str() == Some("into_iter")) {
        out.push(item("into_iter", kind::CI_METHOD, crate::doc_builtins::lsp("into_iter").map_or("v.into_iter()".into(), |(sig, _)| sig.to_string()), &builtin_doc("into_iter")));
    }
    // The sorts and `retain` (milestone J-b), likewise: on what lends a
    // slice, `retain` on a `[dyn]T`.
    if !read_only && matches!(t, Type::Array(..) | Type::Slice(..) | Type::Dyn(_)) {
        for m in crate::jlib::SLICE_METHODS {
            if (m != "retain" || matches!(t, Type::Dyn(_))) && !out.iter().any(|j| j.get("label").str() == Some(m)) {
                out.push(item(m, kind::CI_METHOD, crate::doc_builtins::lsp(m).map_or("method".into(), |(sig, _)| sig.to_string()), &builtin_doc(m)));
            }
        }
    }
    // `unzip` (milestone E), a built-in method of iterators: where the
    // traits' members show the prelude's `Iterator` with E's methods (the
    // tools review's m1).
    let has = |o: &Vec<Json>, l: &str| o.iter().any(|j| j.get("label").str() == Some(l));
    if has(&out, "next") && has(&out, "partition") && !has(&out, "unzip") {
        out.push(item("unzip", kind::CI_METHOD, crate::doc_builtins::lsp("unzip").map_or("method".into(), |(sig, _)| sig.to_string()), &builtin_doc("unzip")));
    }
    // LT2's built-in methods (plan §38.29.4), after a program's own:
    // `iter` on what lends a slice, `iter_mut` on a writable one, `bytes`
    // on a str or String, `copied`/`cloned` on an iterator.
    let lt2 = |o: &mut Vec<Json>, m: &str| {
        if !o.iter().any(|j| j.get("label").str() == Some(m)) {
            o.push(item(m, kind::CI_METHOD, crate::doc_builtins::lsp(m).map_or("method".into(), |(sig, _)| sig.to_string()), &builtin_doc(m)));
        }
    };
    if matches!(t, Type::Array(..) | Type::Slice(..) | Type::Dyn(_)) {
        lt2(&mut out, "iter");
        if !read_only && !matches!(t, Type::Slice(_, View::Const)) {
            lt2(&mut out, "iter_mut");
        }
    }
    if matches!(t, Type::Str | Type::String) {
        lt2(&mut out, "bytes");
    }
    if has(&out, "next") && has(&out, "partition") {
        lt2(&mut out, "copied");
        lt2(&mut out, "cloned");
    }
    // The growable vector's methods (milestone E, plan §35.9): on a
    // writable `[dyn]T`, after a program's own; `String` has none.
    if !read_only && matches!(t, Type::Dyn(_)) {
        // (Not those always refused: on a `[dyn]str`, the four that give or
        // take elements by value and `extend`; the tools review's n2.)
        let str_elems = matches!(t, Type::Dyn(e) if **e == Type::Str);
        for m in crate::jlib::DYN_METHODS {
            if str_elems && matches!(m, "pop" | "remove" | "swap_remove" | "extend" | "extend_from_slice") {
                continue;
            }
            if !out.iter().any(|j| j.get("label").str() == Some(m)) {
                out.push(item(m, kind::CI_METHOD, crate::doc_builtins::lsp(m).map_or("method".into(), |(sig, _)| sig.to_string()), &builtin_doc(m)));
            }
        }
    }
    out
}

/// The methods of the traits a value of type `t` has (milestone W, plan
/// §25.13), after its own: a type parameter's bounds', or for another type
/// every trait it has (the program's by an `impl`, the prelude's by an
/// `impl`, a derive or Kl's rules: `eq` on a struct, `max` on an i64).
/// Not `Drop`'s `drop` (`drop(x)` runs it), nor a `fmt` the type doesn't
/// write (it takes the `Formatter` that printing makes); none on a view
/// (`str`: its `self` would be a view of a view).
fn trait_members(a: &Analysis, t: &Type) -> Vec<Json> {
    let ix = &a.index;
    let d = ix.defs();
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    if matches!(t, Type::Str | Type::Slice(..) | Type::Ptr(..)) {
        return out;
    }
    let traits: Vec<crate::types::TraitId> = match t {
        Type::Param(p) => ix.params.get(*p).map(|pd| pd.bounds.iter().collect()).unwrap_or_default(),
        _ => (0..ix.traits.defs.len()).map(crate::types::TraitId).filter(|&tr| tr != crate::types::TraitId::Drop && crate::check::ops::satisfies(t, tr, &d, true).is_ok()).collect(),
    };
    for tr in traits {
        let Some(td) = ix.traits.defs.get(tr.0) else { continue };
        let written = |m: &crate::types::TraitMethod| matches!(t, Type::Param(_)) || ix.traits.impl_for(tr, t, &d).is_some_and(|im| !im.derived && td.methods.iter().position(|x| x.name == m.name).is_some_and(|mi| im.methods.get(mi).copied().flatten().is_some()));
        for m in td.methods.iter().filter(|m| m.recv && m.name != "drop" && (m.name != "fmt" || written(m))) {
            if seen.contains(&m.name) {
                continue;
            }
            seen.push(m.name.clone());
            let mi = td.methods.iter().position(|x| x.name == m.name).unwrap_or(0);
            out.push(item(&m.name, kind::CI_METHOD, traits::method_detail(a, tr, mi), &ix.funcs.get(m.func).map_or(String::new(), |f| doc_comment(a, f.span))));
        }
    }
    out
}

fn complete(a: &Analysis, uri: &str, off: usize, target: Target) -> Vec<Json> {
    let text = a.text();
    let b = text.as_bytes();
    let off = off.min(b.len());
    let mut start = off;
    while start > 0 && is_ident(b[start - 1]) {
        start -= 1;
    }
    // `use NAME` and `use NAME.{a, b`.
    let line = &text[text[..start].rfind('\n').map_or(0, |i| i + 1)..start];
    let words: Vec<&str> = line.split_whitespace().collect();
    if words == ["use"] || words == ["pub", "use"] {
        return module_names(a);
    }
    if let Some(rest) = line.trim_start().strip_prefix("use ")
        && let Some((m, list)) = rest.split_once(".{")
        && !list.contains('}')
    {
        return use_list(a, uri, m.trim(), off, target);
    }
    if start > 0 && b[start - 1] == b'.' {
        return complete_member(a, uri, start - 1, off, target);
    }
    // Inside `Trait<` (a bound, an `impl`'s header: milestone I-b, plan
    // §28.10): its associated types' bindings first, `Item = `.
    if let Some((tname, written)) = open_trait_args(&text[..start])
        && let Some((_, t)) = traits::traits_seen(a, start as u32, true).into_iter().find(|(n, _)| *n == tname)
        && let Some(td) = a.index.traits.defs.get(t.0)
        && !td.assoc.is_empty()
    {
        let mut out: Vec<Json> = td.assoc.iter().filter(|at| !written.contains(&at.name)).map(|at| {
            let mut it = item(&format!("{} = ", at.name), kind::CI_PROPERTY, format!("associated type of trait `{tname}`"), "");
            if let Json::Obj(o) = &mut it {
                o.push(("insertText".into(), Json::Str(format!("{} = ", at.name))));
            }
            it
        }).collect();
        if td.params.is_empty() {
            return out;
        }
        out.extend(complete_types(a, start));
        return out;
    }
    // After `T:` or `+` in a declaration's type parameters (milestone U):
    // the bounds.
    let toks = sig::tokens(&text[..start]);
    // Milestone I: after `<T as `, the traits (plan §28.10).
    let qualified_as = {
        let t = line.trim_end();
        t.ends_with(" as") && t.rfind('<').is_some_and(|i| !t[i..].contains('>') || t[i..].matches('<').count() > t[i..].matches('>').count())
    };
    if in_bounds(&toks) || qualified_as {
        // U's eight, then the traits the file sees (milestone W; I: the
        // prelude's conversions, `ops.Add` with `use ops;`).
        let mut out: Vec<Json> = crate::types::Bound::ALL.iter().map(|bd| item(bd.name(), kind::CI_INTERFACE, "bound".into(), &builtin_doc(bd.name()))).collect();
        for (n, t) in traits::traits_seen(a, start as u32, true) {
            if !t.prelude() {
                out.push(item(&n, kind::CI_INTERFACE, "trait".into(), &a.index.traits.defs.get(t.0).map_or(String::new(), |td| doc_comment(a, td.span))));
            }
        }
        return out;
    }
    // After `where` (milestone I, plan §28.10): the item's type parameters.
    if words.last() == Some(&"where") {
        return params_in_scope(&toks).into_iter().map(|n| item(&n, kind::CI_TYPE_PARAMETER, "type parameter".into(), "")).collect();
    }
    // Milestone W's review: a trait's name after `impl `, in `#[derive(`
    // and after `trait NAME:`; an `impl`'s missing methods inside it.
    if let Some(v) = traits::trait_name_completion(a, uri, &toks, start, target) {
        return v;
    }
    if let Some(v) = traits::missing_methods(a, uri, start, off, target)
        && !v.is_empty()
    {
        return v;
    }
    let mut out = Vec::new();
    // The type parameters of the items around (milestone U), as types:
    // from the tokens, so they are offered while a signature is typed.
    for name in params_in_scope(&toks) {
        out.push(item(&name, kind::CI_TYPE_PARAMETER, "type parameter".into(), ""));
    }
    // Inside a closure still being typed in a call's arguments (milestone
    // J, the tools review's MINOR 5): its parameters, from a probe with the
    // call closed, so the closure is checked against the callee's bound.
    let probe = closure_probe(text, start, off, "kl__complete").map(|t| analyze(uri, &t, target, &a.open, &probe_context(a), a.program.clone()));
    let locals: Vec<&crate::ide::Local> = match &probe {
        Some(p) => visible_locals(p, start),
        None => visible_locals(a, start),
    };
    for l in locals {
        out.push(item(&l.name, kind::CI_VARIABLE, show(a, &l.ty), ""));
    }
    let ix = &a.index;
    // The document's own items, and other modules' items brought in by
    // `use m.{a}` (under that name); modules' items otherwise go after
    // `m.`.
    let mods = &a.module.mods;
    let imports = mods.list.first().map(|m| &m.imports);
    let label = |key: &str| -> Option<String> {
        if !key.contains('.') {
            return Some(key.to_string());
        }
        imports?.iter().find(|(_, (k, _))| k == key).map(|(n, _)| n.clone())
    };
    // (Not an inherent constant, keyed `Type::NAME`: it comes after
    // `Type.`, milestone I.)
    for g in ix.globals.iter().filter(|g| !g.name.contains("::")) {
        let Some(l) = label(&g.name) else { continue };
        let k = if g.mutable { kind::CI_VARIABLE } else { kind::CI_CONSTANT };
        out.push(item(&l, k, g.ty.as_ref().map_or(String::new(), |t| show(a, t)), &doc_comment(a, g.span)));
    }
    for f in ix.funcs.iter().filter(|f| f.method.is_none() && f.trait_fn.is_none()) {
        // A function of klc's internal module (`$cmp.max`, shown
        // `cmp.max`) by its key, not under a module of the program's own
        // of that name (milestone W's review, R4).
        let fm = mods.list.get(mods.at(f.span.lo));
        let key = match fm {
            Some(m) if crate::modules::internal(&m.name) && !a.in_main(f.span.lo) => format!("{}.{}", m.name, f.name.rsplit('.').next().unwrap_or("")),
            _ => f.name.clone(),
        };
        let Some(l) = label(&key).filter(|l| !l.is_empty()) else { continue };
        out.push(item(&l, kind::CI_FUNCTION, signature(a, f), &doc_comment(a, f.span)));
    }
    // (Never an instance of a generic type: they are no items, milestone U.)
    for (i, st) in ix.structs.iter().enumerate().filter(|(_, st)| !st.tuple && st.generic.is_none() && st.inst.is_none()) {
        let Some(l) = label(&st.name) else { continue };
        let word = if st.union { "union" } else { "struct" };
        out.push(item(&l, kind::CI_STRUCT, word.into(), &ix.struct_spans.get(i).map_or(String::new(), |sp| doc_comment(a, *sp))));
    }
    for (i, e) in ix.enums.iter().enumerate().filter(|(_, e)| e.generic.is_none() && e.inst.is_none()) {
        let Some(l) = label(&e.name) else { continue };
        out.push(item(&l, kind::CI_ENUM, "enum".into(), &ix.enum_spans.get(i).map_or(String::new(), |sp| doc_comment(a, *sp))));
    }
    if let Some(root) = mods.list.first() {
        for (name, id, _) in &root.uses {
            let detail = match id.and_then(|i| mods.list.get(i)) {
                Some(m) if m.builtin => format!("klc's library ({})", m.path),
                Some(m) => format!("module ({})", m.path.rsplit('/').next().unwrap_or("")),
                None => "module".to_string(),
            };
            out.push(item(name, kind::CI_MODULE, detail, ""));
        }
    }
    for d in &ix.devices {
        out.push(item(&d.name, kind::CI_MODULE, "device".into(), ""));
    }
    // The program's traits the file sees by name (`Shape.area(&s)`), and
    // the prelude's `drop` (milestone W's review).
    for (n, t) in traits::traits_seen(a, start as u32, false).into_iter().filter(|(_, t)| !t.prelude()) {
        let doc = if t.prelude() { builtin_doc(t.name()) } else { ix.traits.defs.get(t.0).map_or(String::new(), |td| doc_comment(a, td.span)) };
        out.push(item(&n, kind::CI_INTERFACE, "trait".into(), &doc));
    }
    if !mods.hides_prelude(mods.at(start as u32), "drop") && !crate::names::BUILTIN_FUNCS.contains(&"drop") {
        out.push(item("drop", kind::CI_FUNCTION, "built-in".into(), &builtin_doc("drop")));
    }
    // Milestone A.
    if !mods.hides_prelude(mods.at(start as u32), "forget") {
        out.push(item("forget", kind::CI_FUNCTION, "built-in".into(), &builtin_doc("forget")));
    }
    for bname in crate::names::BUILTIN_FUNCS {
        out.push(item(bname, kind::CI_FUNCTION, "built-in".into(), &builtin_doc(bname)));
    }
    for t in TYPES {
        out.push(item(t, kind::CI_TYPE, "type".into(), &builtin_doc(t)));
    }
    for (v, _, _) in crate::types::BUILTIN_VARIANTS {
        out.push(item(v, kind::CI_ENUM_MEMBER, "built-in".into(), &builtin_doc(v)));
    }
    for k in KEYWORDS {
        out.push(item(k, kind::CI_KEYWORD, String::new(), ""));
    }
    out
}

/// Is the cursor (after `toks`, the tokens before it) in a declaration's
/// type parameter list, after a `:` or `+` (`fn max<T: `, `impl<T: Ord + `)?
/// The list's tokens are names, `:`, `+` and `,`, back to a `<` that follows
/// the declared name (`fn NAME<`, `struct NAME<`, `enum NAME<`) or `impl`.
/// (Milestone U.)
fn in_bounds(toks: &[Token]) -> bool {
    if !matches!(toks.last().map(|t| &t.tok), Some(Tok::Colon | Tok::Plus)) {
        return false;
    }
    let Some(lt) = toks.iter().rposition(|t| !matches!(t.tok, Tok::Ident(_) | Tok::Colon | Tok::Plus | Tok::Comma)) else { return false };
    declares_generics(toks, lt)
}

/// Is the `<` at `i` the start of a declaration's type parameter list?
fn declares_generics(toks: &[Token], i: usize) -> bool {
    if toks[i].tok != Tok::Lt {
        return false;
    }
    match i.checked_sub(1).map(|j| &toks[j].tok) {
        Some(Tok::Ident(w)) if w == "impl" => true,
        Some(Tok::Ident(_)) => i >= 2 && matches!(toks[i - 2].tok, Tok::Fn | Tok::Struct | Tok::Enum),
        _ => false,
    }
}

/// The type parameters in scope at the end of `toks`, by name (once each):
/// those of the `fn`, `struct`, `enum` and `impl` headers whose item hasn't
/// ended (its body's `}`, or a `;`), found in the tokens so that they are
/// there while the item doesn't parse (a signature being typed). Milestone
/// U's review (M6).
fn params_in_scope(toks: &[Token]) -> Vec<String> {
    // (names, brace depth where it starts, its body has been opened)
    let mut scopes: Vec<(Vec<String>, i64, bool)> = Vec::new();
    let mut depth = 0i64;
    for (i, t) in toks.iter().enumerate() {
        match &t.tok {
            Tok::Lt if declares_generics(toks, i) => {
                // The names: after `<` and each `,`, up to the closing `>`.
                let mut names = Vec::new();
                let mut closed = false;
                let mut want = true;
                for t in &toks[i + 1..] {
                    match &t.tok {
                        Tok::Ident(n) if want => {
                            names.push(n.clone());
                            want = false;
                        }
                        Tok::Comma => want = true,
                        Tok::Gt | Tok::Shr | Tok::Ge | Tok::ShrEq => {
                            closed = true;
                            break;
                        }
                        Tok::Colon | Tok::Plus | Tok::Ident(_) => {}
                        _ => break,
                    }
                }
                if closed {
                    scopes.push((names, depth, false));
                }
            }
            Tok::LBrace => {
                if let Some(s) = scopes.iter_mut().rev().find(|s| !s.2) {
                    s.2 = true;
                    s.1 = depth;
                }
                depth += 1;
            }
            Tok::RBrace => {
                depth -= 1;
                scopes.retain(|s| !(s.2 && s.1 >= depth));
            }
            Tok::Semi => {
                if scopes.last().is_some_and(|s| !s.2 && s.1 == depth) {
                    scopes.pop();
                }
            }
            _ => {}
        }
    }
    let mut out: Vec<String> = Vec::new();
    for (names, ..) in scopes.iter().rev() {
        for n in names {
            if !out.contains(n) {
                out.push(n.clone());
            }
        }
    }
    out
}

/// The modules a `use` can name: klc's built-in libraries and the .kl
/// files next to the document (and open documents there not yet saved).
fn module_names(a: &Analysis) -> Vec<Json> {
    let me = PathBuf::from(uri_to_path(&a.uri));
    let dir = me.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut local = |p: &Path| {
        if p.extension().is_some_and(|x| x == "kl")
            && p.parent() == Some(dir.as_path())
            && !same_file(p, &me)
            && let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().into_owned())
            && !names.iter().any(|(n, _)| *n == stem)
        {
            names.push((stem, p.file_name().map_or(String::new(), |f| f.to_string_lossy().into_owned())));
        }
    };
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            local(&e.path());
        }
    }
    for d in &a.open {
        local(&d.path);
    }
    names.sort();
    let mut out: Vec<Json> = names.iter().map(|(n, f)| item(n, kind::CI_MODULE, format!("module ({f})"), "")).collect();
    for n in driver::LIBRARY_NAMES {
        if !names.iter().any(|(x, _)| x == n) {
            out.push(item(n, kind::CI_MODULE, format!("klc's library (lib/{n}.kl)"), ""));
        }
    }
    out
}

/// The `pub` items of module `m`, with their signatures or types, and
/// their doc comments.
fn pub_items(a: &Analysis, m: usize) -> Vec<Json> {
    let ix = &a.index;
    let mut items: Vec<(&String, &crate::modules::ItemMeta)> = a.module.mods.items.iter().filter(|(_, it)| it.module == m && it.public).collect();
    items.sort_by_key(|(_, it)| it.span.lo);
    let mut out = Vec::new();
    for (key, it) in items {
        let doc = doc_comment(a, it.span);
        let (k, detail) = match it.kind {
            "function" => (kind::CI_FUNCTION, ix.funcs.iter().find(|f| f.name == *key).map_or(String::new(), |f| signature(a, f))),
            "struct" => (kind::CI_STRUCT, "struct".to_string()),
            "enum" => (kind::CI_ENUM, "enum".to_string()),
            "trait" => (kind::CI_INTERFACE, "trait".to_string()),
            k => {
                let ty = ix.globals.iter().find(|g| g.name == *key).and_then(|g| g.ty.as_ref()).map_or(String::new(), |t| show(a, t));
                (if k == "constant" { kind::CI_CONSTANT } else { kind::CI_VARIABLE }, ty)
            }
        };
        out.push(item(&it.name, k, detail, &doc));
    }
    // klc's `os` library: its built-in `eprint` (milestone S).
    let md = &a.module.mods.list[m];
    if md.builtin && md.name == "os" {
        for b in crate::modules::OS_BUILTINS {
            out.push(item(b, kind::CI_FUNCTION, format!("{b}(values...)"), &builtin_doc(b)));
        }
    }
    out
}

/// Completion in `use NAME.{...`: NAME's `pub` items. The line doesn't
/// parse yet, so the module is found with `use NAME;` in its place.
fn use_list(a: &Analysis, uri: &str, name: &str, off: usize, target: Target) -> Vec<Json> {
    let text = a.text();
    let ls = text[..off].rfind('\n').map_or(0, |i| i + 1);
    let le = text[off..].find('\n').map_or(text.len(), |i| off + i);
    let probe = format!("{}use {name};{}", &text[..ls], &text[le..]);
    let p = analyze(uri, &probe, target, &a.open, &probe_context(a), a.program.clone());
    let Some(m) = p.module.mods.list.iter().position(|x| x.name == name).filter(|&m| m > 0) else { return Vec::new() };
    pub_items(&p, m)
}

/// The type of the `impl` block around offset `at`, from the text (it
/// may not parse while being typed): the last `impl NAME {` (or, milestone
/// W, `impl<...> Trait for NAME<...> {`) before `at` whose braces haven't
/// closed.
fn enclosing_impl(text: &str, at: usize) -> Option<&str> {
    let before = &text[..at];
    let mut from = before.len();
    // A name (dots between its parts) at the start of `r`, and the rest.
    let name = |r: &str| -> usize { r.bytes().take_while(|&b| is_ident(b) || b == b'.').count() };
    // `<...>` at the start of `r` (balanced), skipped.
    let skip_args = |r: &str| -> Option<usize> {
        if !r.starts_with('<') {
            return Some(0);
        }
        let mut depth = 0;
        for (k, b) in r.bytes().enumerate() {
            match b {
                b'<' => depth += 1,
                b'>' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(k + 1);
                    }
                }
                b'{' | b'}' | b';' => return None,
                _ => {}
            }
        }
        None
    };
    while let Some(i) = before[..from].rfind("impl") {
        from = i;
        if i > 0 && is_ident(before.as_bytes()[i - 1]) {
            continue;
        }
        let mut rest = &before[i + 4..];
        if !rest.starts_with(['<', ' ', '\t']) {
            continue;
        }
        let Some(g) = skip_args(rest) else { continue };
        rest = rest[g..].trim_start();
        let mut name_len = name(rest);
        let mut ty = &rest[..name_len];
        let mut after = rest[name_len..].trim_start();
        if let Some(t) = after.strip_prefix("for")
            && t.starts_with([' ', '\t', '\n'])
        {
            let t = t.trim_start();
            name_len = name(t);
            ty = &t[..name_len];
            let Some(g) = skip_args(&t[name_len..]) else { continue };
            after = t[name_len + g..].trim_start();
        } else if let Some(g) = skip_args(after) {
            after = after[g..].trim_start();
        }
        if name_len == 0 || !after.starts_with('{') {
            continue;
        }
        let open = before.len() - after.len();
        let mut depth = 0i64;
        for b in before[open..].bytes() {
            match b {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return None; // the block closed before `at`
                    }
                }
                _ => {}
            }
        }
        return (depth > 0).then_some(ty);
    }
    None
}

/// After `Square.` (milestone W's review): the functions of the program's
/// traits the type implements (`Square.area(&s)`, `Square.zero()`).
/// Does a type go where `before` ends (milestone I: `T.` there is a
/// projection, `T.Item`)? After `->`, a `:` (not a struct literal's
/// field, roughly: not after `{` or `,` on its line), `<`, `as`, or a
/// type's `*`, `[]`, `box`.
fn in_type_position(before: &str) -> bool {
    let b = before.trim_end();
    if b.ends_with("->") || b.ends_with('<') || b.ends_with("[]") || b.ends_with(" as") || b.ends_with(" box") || b.ends_with("*const") || b.ends_with('*') && !b.ends_with("**") {
        return true;
    }
    if let Some(rest) = b.strip_suffix(':') {
        if rest.ends_with(':') {
            return false;
        }
        // `let x: T.`, `fn f(a: T.`: a name before the colon, and before
        // it `let`, `var`, `(` or `,` in a parameter list.
        let line = rest.rsplit('\n').next().unwrap_or(rest).trim_end();
        let name_start = line.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let before_name = name_start.trim_end();
        return before_name.ends_with("let") || before_name.ends_with("var") || before_name.ends_with('(') || (before_name.ends_with(',') && line.contains("fn ")) || before_name.ends_with("type");
    }
    false
}

/// After a number type's name (`u8.`, milestone I): the conversions'
/// `from` (every type has `From<T> for T`) and, for an integer type,
/// `try_from`; then what `type_trait_items` finds (the program's traits'
/// `impl`s for it).
fn number_trait_items(a: &Analysis, t: &Type, pos: u32) -> Vec<Json> {
    let l = &a.index.traits.lang;
    let mut out: Vec<Json> = Vec::new();
    let conv = [l.from, if t.is_int() { l.try_from } else { None }];
    for tr in conv.into_iter().flatten() {
        out.extend(traits::trait_items(a, tr));
    }
    for j in type_trait_items(a, t, pos) {
        if !out.iter().any(|o| o.get("label") == j.get("label")) {
            out.push(j);
        }
    }
    out
}

fn type_trait_items(a: &Analysis, t: &Type, pos: u32) -> Vec<Json> {
    let ix = &a.index;
    let d = ix.defs();
    let mut out: Vec<Json> = Vec::new();
    // Its inherent constants (milestone I; the tools review's T9).
    out.extend(traits::inherent_consts(a, t));
    // The traits the file sees (milestone I: generic ones, `From`, and
    // with `use ops;` the operators') with an `impl` for its head: their
    // functions and constants.
    let Some(h) = crate::types::head_of(t, &d) else { return out };
    for (_, tr) in traits::traits_seen(a, pos, true) {
        if tr.prelude() || crate::gtraits::impls_of(tr, h, &d).is_empty() {
            continue;
        }
        for j in traits::trait_items(a, tr).into_iter().chain(traits::assoc_items(a, tr, false)) {
            if !out.iter().any(|o| o.get("label") == j.get("label")) {
                out.push(j);
            }
        }
    }
    out
}

/// Completion after the `.` at `dot`.
fn complete_member(a: &Analysis, uri: &str, dot: usize, off: usize, target: Target) -> Vec<Json> {
    let text = a.text();
    let b = text.as_bytes();
    // The receiver as written, if it is a chain of names: `Board.switches`.
    // After written type arguments (`Stack.<i64>.`, milestone U's review,
    // M4) the chain is the type's: they are skipped.
    let mut cend = dot;
    if dot > 0 && b[dot - 1] == b'>' {
        let mut depth = 0;
        for i in (0..dot).rev() {
            match b[i] {
                b'>' => depth += 1,
                b'<' => {
                    depth -= 1;
                    if depth == 0 {
                        if i > 0 && b[i - 1] == b'.' {
                            cend = i - 1;
                        }
                        break;
                    }
                }
                b';' | b'{' | b'}' | b'(' | b')' | b'\n' => break,
                _ => {}
            }
        }
    }
    // `<u8 as Bounded>.` (milestone I; the verification's NIT 13): the
    // trait's functions and constants.
    if cend == dot
        && dot > 0
        && b[dot - 1] == b'>'
        && let Some(open) = text[..dot].rfind('<')
        && let Some((_, tr)) = text[open + 1..dot - 1].split_once(" as ")
    {
        let tr = tr.trim();
        let tname = tr.split('<').next().unwrap_or(tr).trim();
        if let Some((_, t)) = traits::traits_seen(a, dot as u32, true).into_iter().find(|(n, _)| n == tname) {
            let mut out = traits::trait_items(a, t);
            out.extend(traits::assoc_items(a, t, false));
            return out;
        }
    }
    let mut cstart = cend;
    while cstart > 0 && (is_ident(b[cstart - 1]) || b[cstart - 1] == b'.') {
        cstart -= 1;
    }
    let mut chain: Vec<&str> = text[cstart..cend].split('.').collect();
    // `Self.` in an `impl` block: its type's.
    let impl_ty = enclosing_impl(text, dot);
    if chain.first() == Some(&"Self")
        && let Some(t) = impl_ty
    {
        chain[0] = t;
    }
    // `Self.` in a trait's declaration (milestone W): the trait's functions.
    // (Milestone I: in a type, `Self.Item`, its associated types; in an
    // expression its constants too.)
    let type_pos = in_type_position(&text[..cstart]);
    if chain == ["Self"]
        && impl_ty.is_none()
        && let Some(tn) = traits::enclosing_trait(text, dot)
        && let Some((_, t)) = traits::traits_seen(a, dot as u32, false).into_iter().find(|(n, _)| n == tn)
    {
        if type_pos {
            return traits::assoc_items(a, t, true);
        }
        let mut out = traits::trait_items(a, t);
        out.extend(traits::assoc_items(a, t, false));
        return out;
    }
    let ix = &a.index;
    let local_named = |n: &str| visible_locals(a, dot).iter().any(|l| l.name == n);
    if let Some(root) = chain.first().filter(|r| !r.is_empty() && !local_named(r))
        && let Some((Some(m), _)) = a.module.mods.used(0, root)
    {
        // `module.`: its `pub` items; `module.Enum.`: the variants.
        if chain.len() == 1 {
            return pub_items(a, m);
        }
        let key = format!("{root}.{}", chain[1]);
        if chain.len() == 2
            && let Some(id) = ix.enums.iter().position(|e| e.name == key)
        {
            let mut out: Vec<Json> = ix.enums[id].variants.iter().map(|v| item(&v.name, kind::CI_ENUM_MEMBER, variant_text(a, v), "")).collect();
            out.extend(type_functions(a, crate::names::Owner::Enum(id), false, dot as u32));
            // A C-like enum's `from_int` (milestone Q).
            if !ix.enums[id].tagged {
                out.push(item("from_int", kind::CI_FUNCTION, format!("fn from_int(n) -> Option<{}>", ix.enums[id].name), &builtin_doc("from_int")));
            }
            return out;
        }
        if chain.len() == 2
            && let Some(id) = ix.structs.iter().position(|st| st.name == key)
        {
            let mut out = type_functions(a, crate::names::Owner::Struct(id), false, dot as u32);
            out.extend(type_trait_items(a, &Type::Struct(id), dot as u32));
            return out;
        }
        // `module.Trait.` (milestone W): its functions.
        if chain.len() == 2
            && let Some(t) = ix.traits.defs.iter().position(|td| td.name == key)
        {
            return traits::trait_items(a, crate::types::TraitId(t));
        }
    }
    if let Some(root) = chain.first().filter(|r| !r.is_empty() && !local_named(r)) {
        // `f64.` and `u8.` (milestone N): the associated items.
        if chain.len() == 1 && !ix.globals.iter().any(|g| g.name == *root) {
            // (Milestone I, the verification's NIT 13: and the conversions'
            // `from` and `try_from`, and the traits the file sees with an
            // `impl` for the type.)
            if *root == "f64" {
                let mut out: Vec<Json> = crate::check::F64_CONSTS.iter().map(|(d, _)| item(&d[4..], kind::CI_CONSTANT, "f64".into(), &builtin_doc(d))).collect();
                out.extend(crate::check::F64_INT_CONSTS.iter().map(|(d, t, _)| item(&d[4..], kind::CI_CONSTANT, t.name().into(), &builtin_doc(d))));
                out.push(item("from_bits", kind::CI_FUNCTION, "f64.from_bits(bits: u64) -> f64".into(), &builtin_doc("f64.from_bits")));
                out.extend(number_trait_items(a, &Type::F64, dot as u32));
                return out;
            }
            if let Some(it) = crate::types::IntTy::from_name(root) {
                let mut out: Vec<Json> = ["MIN", "MAX"].iter().map(|n| item(n, kind::CI_CONSTANT, root.to_string(), &builtin_doc(&format!("int.{n}")))).collect();
                out.extend(number_trait_items(a, &Type::Int(it), dot as u32));
                return out;
            }
        }
        if let Some(d) = ix.devices.iter().find(|d| d.name == *root) {
            if chain.len() == 1 {
                return d.regs.iter().map(|&r| item(&ix.regs[r].name, kind::CI_PROPERTY, reg_modes(&ix.regs[r]), "")).collect();
            }
            if chain.len() == 2
                && let Some(&r) = d.regs.iter().find(|&&r| ix.regs[r].name == chain[1])
            {
                let rd = &ix.regs[r];
                let mut out: Vec<Json> = rd.fields.iter().map(|f| item(&f.name, kind::CI_FIELD, format!("{} -> {}", field_bits(f), show(a, &f.ty)), "")).collect();
                if rd.trigger {
                    out.push(item("trigger", kind::CI_FUNCTION, "trigger()".into(), &builtin_doc("trigger")));
                }
                return out;
            }
            return Vec::new();
        }
        // `Shape.` and `T.` (milestone W): a trait's functions, a type
        // parameter's bounds'.
        if chain.len() == 1 {
            if let Some((_, t)) = traits::traits_seen(a, dot as u32, false).into_iter().find(|(n, _)| n == root) {
                return traits::trait_items(a, t);
            }
            if params_in_scope(&sig::tokens(&text[..cstart])).iter().any(|p| p == root)
                && let Some(bs) = traits::param_bounds(a, root, dot as u32)
            {
                let mut out: Vec<Json> = Vec::new();
                for t in bs {
                    // Milestone I: in a type, the bounds' associated types
                    // (`T.Item`); in an expression, their constants beside
                    // the functions (`T.ZERO`).
                    let items = if type_pos {
                        traits::assoc_items(a, t, true)
                    } else {
                        let mut v = traits::trait_items(a, t);
                        v.extend(traits::assoc_items(a, t, false));
                        v
                    };
                    for j in items {
                        if !out.iter().any(|o| o.get("label") == j.get("label")) {
                            out.push(j);
                        }
                    }
                }
                return out;
            }
        }
        // `Enum.` and `Struct.`: the variants, and the type's associated
        // functions (milestone R). A type brought in by `use m.{T}` is
        // `m.T`.
        let key = if chain.len() == 1 { a.module.mods.key(root, dot as u32).into_owned() } else { String::new() };
        if chain.len() == 1
            && let Some(id) = ix.enums.iter().position(|e| e.name == key)
        {
            let mut out: Vec<Json> = ix.enums[id].variants.iter().map(|v| item(&v.name, kind::CI_ENUM_MEMBER, variant_text(a, v), "")).collect();
            out.extend(type_functions(a, crate::names::Owner::Enum(id), false, dot as u32));
            // A C-like enum's `from_int` (milestone Q).
            if !ix.enums[id].tagged {
                out.push(item("from_int", kind::CI_FUNCTION, format!("fn from_int(n) -> Option<{}>", ix.enums[id].name), &builtin_doc("from_int")));
            }
            out.extend(type_trait_items(a, &ix.enums[id].ty(id), dot as u32));
            return out;
        }
        if chain.len() == 1
            && let Some(id) = ix.structs.iter().position(|st| st.name == key)
        {
            let mut out = type_functions(a, crate::names::Owner::Struct(id), false, dot as u32);
            out.extend(type_trait_items(a, &Type::Struct(id), dot as u32));
            return out;
        }
    }
    // The receiver's type: from the checker, on the text with a name
    // after the dot (so that it parses).
    let mut probe = text.to_string();
    // (Inside a closure still being typed, the call closed too: milestone
    // J, the tools review's MINOR 5.)
    if off == dot + 1
        && let Some(t) = closure_probe(text, off, off, "kl__complete")
    {
        probe = t;
    } else if off == dot + 1 {
        let rest = &text[off..text[off..].find('\n').map_or(text.len(), |i| off + i)];
        // (In a `for`'s header, a body: the tools review of I-b, MINOR 2.)
        let dummy = match (rest.trim().is_empty(), sig::in_header(&text[..dot])) {
            (true, true) => "kl__complete {}",
            (true, false) => "kl__complete;",
            (false, _) => "kl__complete",
        };
        probe.insert_str(off, dummy);
    }
    let p = analyze(uri, &probe, target, &a.open, &probe_context(a), a.program.clone());
    let ty = p.index.exprs.iter().filter(|(sp, t)| sp.hi as usize == dot && !t.is_flexible()).max_by_key(|(sp, _)| sp.hi - sp.lo).map(|(_, t)| t.clone());
    if let Some(t) = ty {
        let mut out = members(&p, &t, dot as u32);
        // `into_iter` only on what it can take (the verification of I-b's
        // tools fixes, MINOR 2).
        if !receiver_movable(a, &chain, cstart, dot) {
            out.retain(|j| !(j.get("label").str() == Some("into_iter") && j.get("detail").str().is_some_and(|d| d.starts_with("v.into_iter"))));
        }
        return out;
    }
    // A float literal (`2.0.`, milestone N's review): f64's methods, also
    // when an incomplete line before it keeps the probe from typing it.
    let recv = text[cstart..dot].replace('_', "");
    if recv.starts_with(|c: char| c.is_ascii_digit()) && !recv.starts_with("0x") && recv.contains(['.', 'e', 'E']) && recv.parse::<f64>().is_ok() {
        return members(a, &Type::F64, dot as u32);
    }
    // Else by names: a local (or top-level variable) and its fields.
    let mut ty = match chain.first() {
        Some(root) => match visible_locals(a, dot).iter().find(|l| l.name == *root) {
            Some(l) => Some(l.ty.clone()),
            None => ix.globals.iter().find(|g| g.name == *root).and_then(|g| g.ty.clone()),
        },
        None => None,
    };
    for name in chain.iter().skip(1) {
        ty = ty.and_then(|t| {
            let t = match t {
                Type::Ptr(inner, _) => *inner,
                t => t,
            };
            match t {
                Type::Struct(id) => ix.structs[id].fields.iter().find(|(n, _)| n == name).map(|(_, t)| t.clone()),
                _ => None,
            }
        });
    }
    let mut out = ty.map_or_else(Vec::new, |t| members(a, &t, dot as u32));
    if !receiver_movable(a, &chain, cstart, dot) {
        out.retain(|j| !(j.get("label").str() == Some("into_iter") && j.get("detail").str().is_some_and(|d| d.starts_with("v.into_iter"))));
    }
    out
}

/// Can a call on the receiver before `dot` (`chain`, its names from
/// `cstart`, when it is a chain of names) move it (`into_iter`, the
/// verification of I-b's tools fixes, MINOR 2): a local or a field of one
/// not reached through a view, or a value made there (a call's); not an
/// element (`v[0].`), `(*p).`, a top-level variable, or a field through a
/// view (`h.words.` with `h: *const H`).
fn receiver_movable(a: &Analysis, chain: &[&str], cstart: usize, dot: usize) -> bool {
    let text = a.text();
    let b = text.as_bytes();
    if chain.iter().all(|c| c.is_empty()) || cstart == dot {
        return match dot.checked_sub(1).map(|i| b[i]) {
            Some(b']') => false,
            Some(b')') => {
                // `(*p).`: parentheses that aren't a call's, round a deref.
                let mut depth = 0;
                let mut open = None;
                for i in (0..dot).rev() {
                    match b[i] {
                        b')' => depth += 1,
                        b'(' => {
                            depth -= 1;
                            if depth == 0 {
                                open = Some(i);
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                !open.is_some_and(|o| text[o + 1..].trim_start().starts_with('*') && (o == 0 || !(is_ident(b[o - 1]) || b[o - 1] == b'>')))
            }
            _ => true,
        };
    }
    if cstart > 0 && b[cstart - 1] == b'*' {
        return false;
    }
    let ix = &a.index;
    let mut ty = match visible_locals(a, dot).iter().find(|l| l.name == chain[0]) {
        Some(l) => l.ty.clone(),
        // A top-level variable, a module's item: not moved out.
        None => return false,
    };
    for name in &chain[1..] {
        let Type::Struct(id) = ty else { return false };
        let Some((_, t)) = ix.structs.get(id).and_then(|st| st.fields.iter().find(|(n, _)| n == name)) else { return false };
        ty = t.clone();
    }
    // (Every step a struct by value, so no view on the way; the receiver
    // itself an owner, not a view of one.)
    !matches!(ty, Type::Ptr(..))
}

/// The trait whose argument list `before` (the text up to the cursor)
/// is inside, as written (`Iterator`, `ops.Add`): the name before the last
/// `<` not closed, on the same line (milestone I-b), and the names of the
/// bindings already written in the list (`Item` of `Item = u64, `). None
/// where the cursor is after the `=` of a binding (the tools review's
/// MINOR 1): a type is written there.
fn open_trait_args(before: &str) -> Option<(String, Vec<String>)> {
    let line = &before[before.rfind('\n').map_or(0, |i| i + 1)..];
    let b = line.as_bytes();
    let mut depth = 0i32;
    let mut i = b.len();
    // Where the argument the cursor is in starts (after the last `,` of
    // the list's own level).
    let mut arg_start: Option<usize> = None;
    while i > 0 {
        i -= 1;
        match b[i] {
            b'>' if i > 0 && b[i - 1] == b'-' => {}
            b'>' => depth += 1,
            b',' if depth == 0 && arg_start.is_none() => arg_start = Some(i + 1),
            b'<' if depth == 0 => {
                let mut j = i;
                while j > 0 && (is_ident(b[j - 1]) || b[j - 1] == b'.') {
                    j -= 1;
                }
                let name = &line[j..i];
                if name.is_empty() || !(name.as_bytes()[0].is_ascii_uppercase() || name.contains('.')) {
                    return None;
                }
                let list = &line[i + 1..];
                if line[arg_start.unwrap_or(i + 1)..].contains('=') {
                    return None;
                }
                // The bindings written: `NAME =` at the list's own level.
                let mut written = Vec::new();
                let mut d = 0i32;
                let mut from = 0;
                for (k, c) in list.char_indices().chain(std::iter::once((list.len(), ','))) {
                    match c {
                        '<' => d += 1,
                        '>' if k > 0 && list.as_bytes()[k - 1] == b'-' => {}
                        '>' => d -= 1,
                        ',' if d == 0 => {
                            if let Some((n, _)) = list[from..k].split_once('=') {
                                written.push(n.trim().to_string());
                            }
                            from = k + 1;
                        }
                        _ => {}
                    }
                }
                return Some((name.to_string(), written));
            }
            b'<' => depth -= 1,
            b'(' | b')' | b'{' | b'}' | b';' => return None,
            _ => {}
        }
    }
    None
}

/// The types completion offers where a type is written: klc's and the
/// program's (a trait's positional arguments, milestone I-b).
fn complete_types(a: &Analysis, start: usize) -> Vec<Json> {
    let _ = start;
    let mut out: Vec<Json> = ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f64", "bool", "str", "String", "Option", "Result"].iter().map(|n| item(n, kind::CI_STRUCT, "type".into(), "")).collect();
    for st in a.index.structs.iter().filter(|st| !st.tuple && st.generic.is_none() && st.inst.is_none() && !st.name.contains('$')) {
        out.push(item(&st.name, kind::CI_STRUCT, "struct".into(), ""));
    }
    out
}
