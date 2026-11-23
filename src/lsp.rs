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
//!   fields, `len`/`cap`, an enum's variants, a device's registers and a
//!   register's fields;
//! - document symbols: the outline of the file's items.
//!
//! Positions are UTF-16 (LSP's default). The target, which decides the
//! checks a program must pass (only Linux's whitelisted registers under
//! klausscpu-linux, `interrupt` only bare metal), comes from the
//! initialization options (`{"target": "x86_64-linux"}`) or a
//! `workspace/didChangeConfiguration` with `{"settings": {"kl": {"target":
//! ...}}}`; the default is x86_64-linux. A library's items (`use board;`)
//! are shown from a copy of its text in klc's cache directory.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc;

use crate::ast::{self, Item};
use crate::diag::{Source, Span};
use crate::driver;
use crate::ide::{Def, Index};
use crate::json::{n, obj, s, Json};
use crate::target::Target;
use crate::types::{Type, TypeDisplay, View};

pub fn main() -> ExitCode {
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

fn analyze(uri: &str, text: &str, target: Target) -> Analysis {
    let path = uri_to_path(uri);
    crate::ide::start();
    let front = std::panic::catch_unwind(|| driver::front_end(path.clone(), text.to_string(), target, target.default_mmio(), &crate::modules::Files { library: &driver::library, read: &driver::read_file }, true));
    let index = crate::ide::take();
    let (src, module, diags) = match front {
        Ok(f) => (f.src, f.module, f.diags.list),
        Err(_) => {
            let d = crate::diag::Diag::error(Span::new(0, 0), "klc's checker failed on this file (an internal error); please report it");
            (Source::new(path, text.to_string()), ast::Module::default(), vec![d])
        }
    };
    let lines = Lines::new(text);
    let mut a = Analysis { uri: uri.to_string(), src, lines, module, index, diags, decls: Vec::new() };
    a.decls = declarations(&a);
    a
}

/// The declarations of the items, matched to the checker's ids.
fn declarations(a: &Analysis) -> Vec<(Span, Def)> {
    let ix = &a.index;
    let mut out = Vec::new();
    for item in &a.module.items {
        match item {
            Item::Fn(f) => {
                if let Some(id) = ix.funcs.iter().position(|g| g.span == f.name.span) {
                    out.push((f.name.span, Def::Func(id)));
                }
            }
            Item::Struct(sd) => {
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
    text: String,
    version: Option<f64>,
    analysis: Option<Analysis>,
    /// Changed since its diagnostics were published.
    dirty: bool,
}

pub struct Server {
    out: Box<dyn Write>,
    docs: HashMap<String, Doc>,
    target: Target,
    shutdown: bool,
}

/// LSP's SymbolKind and CompletionItemKind numbers used here.
mod kind {
    pub const SYM_MODULE: f64 = 2.0;
    pub const SYM_PROPERTY: f64 = 7.0;
    pub const SYM_FIELD: f64 = 8.0;
    pub const SYM_ENUM: f64 = 10.0;
    pub const SYM_FUNCTION: f64 = 12.0;
    pub const SYM_VARIABLE: f64 = 13.0;
    pub const SYM_CONSTANT: f64 = 14.0;
    pub const SYM_ENUM_MEMBER: f64 = 22.0;
    pub const SYM_STRUCT: f64 = 23.0;
    pub const SYM_EVENT: f64 = 24.0;
    pub const CI_FUNCTION: f64 = 3.0;
    pub const CI_FIELD: f64 = 5.0;
    pub const CI_VARIABLE: f64 = 6.0;
    pub const CI_MODULE: f64 = 9.0;
    pub const CI_PROPERTY: f64 = 10.0;
    pub const CI_KEYWORD: f64 = 14.0;
    pub const CI_ENUM_MEMBER: f64 = 20.0;
    pub const CI_CONSTANT: f64 = 21.0;
    pub const CI_STRUCT: f64 = 22.0;
    pub const CI_ENUM: f64 = 13.0;
    pub const CI_TYPE: f64 = 25.0;
}

const KEYWORDS: &[&str] = &[
    "fn", "let", "var", "if", "else", "while", "loop", "for", "in", "break", "continue", "return", "struct", "as", "true", "false", "defer", "null", "const",
    "enum", "match", "box", "unsafe", "raw", "use", "device", "reg", "interrupt", "shared", "every", "critical", "wait", "until", "change", "from", "within",
];
const TYPES: &[&str] = &["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "bool", "str", "String"];

/// What each built-in is, for hovers and completion.
fn builtin_doc(name: &str) -> &'static str {
    match name {
        "print" => "print(values...): prints integers, bools, strings and C-like enums, without a newline",
        "alloc" => "alloc(T) -> box T, alloc([]T, n) -> box []T: zeroed heap memory",
        "free" => "free(x): frees a box T, box []T, [dyn]T or String",
        "append" => "append(&xs, values...): appends to a [dyn]T, or formats onto a String as print does",
        "panic" => "panic(message): stops the program with a message",
        "take" => "take(p) -> T: the value p points to, leaving the type's zero value there",
        "swap" => "swap(a, b): exchanges the values two pointers point to",
        "clone" => "clone(x): a deep copy of an owner",
        "len" => "len: i64, the number of elements (bytes for str and String)",
        "cap" => "cap: i64, how many elements fit before the array grows",
        "trigger" => "trigger(): writes the trigger register (any write acts)",
        _ => "",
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

/// Where a library's text is copied, so an editor can show it.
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
        Server { out, docs: HashMap::new(), target: Target::X86_64Linux, shutdown: false }
    }

    fn send(&mut self, msg: Json) {
        let body = msg.to_string();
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
        let method = m.get("method").str().unwrap_or("");
        let id = m.get("id");
        let p = m.get("params");
        if id.is_null() {
            self.notification(method, p);
            if method == "exit" {
                return Some(if self.shutdown { ExitCode::SUCCESS } else { ExitCode::from(1) });
            }
            return None;
        }
        if method.is_empty() {
            return None; // a response to a request of ours (none are sent)
        }
        let result = match method {
            "initialize" => {
                self.set_target(p.get("initializationOptions").get("target"));
                Some(self.capabilities())
            }
            "shutdown" => {
                self.shutdown = true;
                Some(Json::Null)
            }
            "textDocument/hover" => Some(self.at(p, Self::hover)),
            "textDocument/definition" => Some(self.at(p, Self::definition)),
            "textDocument/references" => Some(self.at(p, Self::references)),
            "textDocument/completion" => Some(self.at(p, Self::completion)),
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
            ("referencesProvider", Json::Bool(true)),
            ("completionProvider", obj(vec![("triggerCharacters", Json::Arr(vec![s(".")]))])),
            ("documentSymbolProvider", Json::Bool(true)),
        ]);
        obj(vec![("capabilities", caps), ("serverInfo", obj(vec![("name", s("klc")), ("version", s(env!("CARGO_PKG_VERSION")))]))])
    }

    fn notification(&mut self, method: &str, p: &Json) {
        let td = p.get("textDocument");
        let uri = td.get("uri").str().unwrap_or("").to_string();
        match method {
            "textDocument/didOpen" => {
                let text = td.get("text").str().unwrap_or("").to_string();
                self.docs.insert(uri, Doc { text, version: td.get("version").num(), analysis: None, dirty: true });
            }
            "textDocument/didChange" => {
                let Some(doc) = self.docs.get_mut(&uri) else { return };
                for c in p.get("contentChanges").arr() {
                    let new = c.get("text").str().unwrap_or("");
                    let r = c.get("range");
                    if r.is_null() {
                        doc.text = new.to_string();
                    } else {
                        let lines = Lines::new(&doc.text);
                        let at = |q: &Json| lines.offset(&doc.text, q.get("line").num().unwrap_or(0.0) as usize, q.get("character").num().unwrap_or(0.0) as usize);
                        let (lo, hi) = (at(r.get("start")), at(r.get("end")));
                        doc.text.replace_range(lo..hi.max(lo), new);
                    }
                }
                doc.version = td.get("version").num();
                doc.analysis = None;
                doc.dirty = true;
            }
            "textDocument/didSave" => {
                if let Some(doc) = self.docs.get_mut(&uri) {
                    doc.dirty = true;
                }
            }
            "textDocument/didClose" => {
                if self.docs.remove(&uri).is_some() {
                    self.notify("textDocument/publishDiagnostics", obj(vec![("uri", s(uri)), ("diagnostics", Json::Arr(Vec::new()))]));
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

    /// Analyse a document if its text changed; run `f` on the analysis.
    fn with_analysis<R>(&mut self, uri: &str, f: impl FnOnce(&Analysis, &str) -> R) -> Option<R> {
        let target = self.target;
        let doc = self.docs.get_mut(uri)?;
        if doc.analysis.is_none() {
            doc.analysis = Some(analyze(uri, &doc.text, target));
        }
        Some(f(doc.analysis.as_ref().unwrap(), uri))
    }

    /// Publish the diagnostics of every document that changed.
    pub fn publish_dirty(&mut self) {
        let dirty: Vec<String> = self.docs.iter().filter(|(_, d)| d.dirty).map(|(u, _)| u.clone()).collect();
        for uri in dirty {
            let version = self.docs[&uri].version;
            let Some(diags) = self.with_analysis(&uri, |a, _| diagnostics(a)) else { continue };
            self.docs.get_mut(&uri).unwrap().dirty = false;
            let mut params = vec![("uri", s(uri)), ("diagnostics", diags)];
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
        let (span, text) = if let Some((span, def)) = def_at(a, off) {
            let t = describe(a, &def);
            if t.is_empty() {
                return Json::Null;
            }
            (span, t)
        } else if let Some((span, ty)) = smallest_expr(a, off) {
            (span, md_code(&show(a, &ty)))
        } else {
            return Json::Null;
        };
        obj(vec![("contents", obj(vec![("kind", s("markdown")), ("value", s(text))])), ("range", range(a, span))])
    }

    fn definition(a: &Analysis, _uri: &str, off: usize, _: &Target) -> Json {
        let Some((_, def)) = def_at(a, off) else { return Json::Null };
        match def_span(a, &def) {
            Some(sp) => location(a, sp),
            None => Json::Null,
        }
    }

    fn references(a: &Analysis, _uri: &str, off: usize, _: &Target) -> Json {
        let Some((_, def)) = def_at(a, off) else { return Json::Null };
        let mut spans: Vec<Span> = a.index.uses.iter().chain(&a.decls).filter(|(_, d)| *d == def).map(|(sp, _)| *sp).collect();
        if let Some(sp) = def_span(a, &def) {
            spans.push(sp);
        }
        spans.sort_by_key(|s| (s.lo, s.hi));
        spans.dedup();
        Json::Arr(spans.into_iter().map(|sp| location(a, sp)).collect())
    }

    fn completion(a: &Analysis, uri: &str, off: usize, target: &Target) -> Json {
        Json::Arr(complete(a, uri, off, *target))
    }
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

/// A Location of a span: the document, or a library's copy on disk.
fn location(a: &Analysis, sp: Span) -> Json {
    let uri = if a.in_main(sp.lo) {
        a.uri.clone()
    } else {
        let f = a.src.file(sp.lo);
        let name = f.path.rsplit('/').next().unwrap_or("lib.kl").to_string();
        let dir = library_dir();
        let path = dir.join(&name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(f.text.as_str()) {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(&path, &f.text);
        }
        path_to_uri(&path.to_string_lossy())
    };
    obj(vec![("uri", s(uri)), ("range", range(a, sp))])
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
    TypeDisplay { ty: t, defs: a.index.defs() }.to_string()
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
        Def::Local(decl) => {
            let Some(l) = ix.local(*decl) else { return String::new() };
            let ty = show(a, &l.ty);
            let (code, what) = match l.kind {
                "param" => (format!("{}: {ty}", l.name), "parameter"),
                "for" => (format!("{}: {ty}", l.name), "loop variable"),
                "match" => (format!("{}: {ty}", l.name), "bound by a `match` arm"),
                k => (format!("{k} {}: {ty}", l.name), "local variable"),
            };
            format!("{}\n\n{what}", md_code(&code))
        }
        Def::Global(id) => {
            let Some(g) = ix.globals.get(*id) else { return String::new() };
            let ty = g.ty.as_ref().map_or("?".to_string(), |t| show(a, t));
            let kw = match (g.shared, g.mutable) {
                (true, _) => "shared var",
                (false, true) => "var",
                (false, false) => "let",
            };
            format!("{}\n\ntop-level variable", md_code(&format!("{kw} {}: {ty}", g.name)))
        }
        Def::Func(id) => {
            let Some(f) = ix.funcs.get(*id) else { return String::new() };
            md_code(&signature(a, f))
        }
        Def::Struct(id) => {
            let st = &ix.structs[*id];
            let fields: Vec<String> = st.fields.iter().map(|(n, t)| format!("    {n}: {},", show(a, t))).collect();
            md_code(&format!("struct {} {{\n{}\n}}", st.name, fields.join("\n")))
        }
        Def::Field(id, i) => {
            let st = &ix.structs[*id];
            let (n, t) = &st.fields[*i];
            format!("{}\n\nfield of struct `{}`", md_code(&format!("{n}: {}", show(a, t))), st.name)
        }
        Def::Enum(id) => {
            let e = &ix.enums[*id];
            let vs: Vec<String> = e.variants.iter().map(|v| format!("    {},", variant_text(a, v))).collect();
            md_code(&format!("enum {}: {} {{\n{}\n}}", e.name, e.tag.name(), vs.join("\n")))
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
        Def::Builtin(b) => md_code(builtin_doc(b)),
    }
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
    let ps: Vec<String> = f.params.iter().map(|(n, t)| format!("{n}: {}", show(a, t))).collect();
    let ret = if matches!(f.ret, Type::Unit) { String::new() } else { format!(" -> {}", show(a, &f.ret)) };
    format!("fn {}({}){ret}", f.name, ps.join(", "))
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
    }
}

// ---- diagnostics ---------------------------------------------------------

fn diagnostics(a: &Analysis) -> Json {
    let mut out = Vec::new();
    let mut sorted: Vec<&crate::diag::Diag> = a.diags.iter().collect();
    sorted.sort_by_key(|d| d.span.lo);
    for d in sorted {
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
        // A problem in a library is shown at the top of the document.
        let span = if a.in_main(d.span.lo) {
            d.span
        } else {
            related.insert(0, obj(vec![("location", location(a, d.span)), ("message", s("the problem is here"))]));
            Span::new(0, 0)
        };
        let mut fields = vec![("range", range(a, span)), ("severity", n(if d.warning { 2 } else { 1 })), ("source", s("klc")), ("message", s(msg))];
        if !related.is_empty() {
            fields.push(("relatedInformation", Json::Arr(related)));
        }
        out.push(obj(fields));
    }
    Json::Arr(out)
}

// ---- document symbols ------------------------------------------------------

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

fn symbols(a: &Analysis) -> Json {
    let mut out = Vec::new();
    for item in &a.module.items {
        match item {
            Item::Fn(f) if a.in_main(f.name.span.lo) => {
                let ps: Vec<String> = f.params.iter().map(|p| format!("{}: {}", p.name.name, type_text(a, &p.ty))).collect();
                let ret = f.ret.as_ref().map_or(String::new(), |t| format!(" -> {}", type_text(a, t)));
                out.push(symbol(a, &f.name.name, format!("fn({}){ret}", ps.join(", ")), kind::SYM_FUNCTION, f.body.span, f.name.span, Vec::new()));
            }
            Item::Struct(sd) if a.in_main(sd.name.span.lo) => {
                let ch: Vec<Json> =
                    sd.fields.iter().map(|f| symbol(a, &f.name.name, type_text(a, &f.ty), kind::SYM_FIELD, f.ty.span, f.name.span, Vec::new())).collect();
                let end = sd.fields.last().map_or(sd.name.span, |f| f.ty.span);
                out.push(symbol(a, &sd.name.name, "struct".into(), kind::SYM_STRUCT, end, sd.name.span, ch));
            }
            Item::Enum(ed) if a.in_main(ed.name.span.lo) => {
                let ch: Vec<Json> = ed.variants.iter().map(|v| symbol(a, &v.name.name, String::new(), kind::SYM_ENUM_MEMBER, v.name.span, v.name.span, Vec::new())).collect();
                let end = ed.variants.last().map_or(ed.name.span, |v| v.name.span);
                out.push(symbol(a, &ed.name.name, "enum".into(), kind::SYM_ENUM, end, ed.name.span, ch));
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
                out.push(symbol(a, &g.name.name, detail, k, g.init.span, g.name.span, Vec::new()));
            }
            Item::Interrupt(d) if a.in_main(d.span.lo) => {
                out.push(symbol(a, &format!("interrupt {}.{}", d.device.name, d.source.name), String::new(), kind::SYM_EVENT, d.body.span, d.span, Vec::new()));
            }
            Item::Every(e) if a.in_main(e.span.lo) => {
                out.push(symbol(a, &format!("every {} {}", e.period.0, e.unit.name), String::new(), kind::SYM_EVENT, e.body.span, e.span, Vec::new()));
            }
            _ => {}
        }
    }
    Json::Arr(out)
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

/// The members of a value of type `t`.
fn members(a: &Analysis, t: &Type) -> Vec<Json> {
    let t = match t {
        Type::Ptr(inner, v) if *v != View::Raw => inner,
        t => t,
    };
    let mut out = Vec::new();
    match t {
        Type::Struct(id) => {
            for (name, ft) in &a.index.structs[*id].fields {
                out.push(item(name, kind::CI_FIELD, show(a, ft), ""));
            }
        }
        Type::Array(..) | Type::Slice(..) | Type::Str => out.push(item("len", kind::CI_PROPERTY, "i64".into(), builtin_doc("len"))),
        Type::Dyn(_) | Type::String => {
            out.push(item("len", kind::CI_PROPERTY, "i64".into(), builtin_doc("len")));
            out.push(item("cap", kind::CI_PROPERTY, "i64".into(), builtin_doc("cap")));
        }
        _ => {}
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
    if start > 0 && b[start - 1] == b'.' {
        return complete_member(a, uri, start - 1, off, target);
    }
    let mut out = Vec::new();
    for l in visible_locals(a, start) {
        out.push(item(&l.name, kind::CI_VARIABLE, show(a, &l.ty), ""));
    }
    let ix = &a.index;
    for g in &ix.globals {
        let k = if g.mutable { kind::CI_VARIABLE } else { kind::CI_CONSTANT };
        out.push(item(&g.name, k, g.ty.as_ref().map_or(String::new(), |t| show(a, t)), ""));
    }
    for f in &ix.funcs {
        if !f.name.is_empty() {
            out.push(item(&f.name, kind::CI_FUNCTION, signature(a, f), ""));
        }
    }
    for st in &ix.structs {
        out.push(item(&st.name, kind::CI_STRUCT, "struct".into(), ""));
    }
    for e in &ix.enums {
        out.push(item(&e.name, kind::CI_ENUM, "enum".into(), ""));
    }
    for d in &ix.devices {
        out.push(item(&d.name, kind::CI_MODULE, "device".into(), ""));
    }
    for bname in crate::names::BUILTIN_FUNCS {
        out.push(item(bname, kind::CI_FUNCTION, "built-in".into(), builtin_doc(bname)));
    }
    for t in TYPES {
        out.push(item(t, kind::CI_TYPE, "type".into(), ""));
    }
    for k in KEYWORDS {
        out.push(item(k, kind::CI_KEYWORD, String::new(), ""));
    }
    out
}

/// Completion after the `.` at `dot`.
fn complete_member(a: &Analysis, uri: &str, dot: usize, off: usize, target: Target) -> Vec<Json> {
    let text = a.text();
    let b = text.as_bytes();
    // The receiver as written, if it is a chain of names: `Board.switches`.
    let mut cstart = dot;
    while cstart > 0 && (is_ident(b[cstart - 1]) || b[cstart - 1] == b'.') {
        cstart -= 1;
    }
    let chain: Vec<&str> = text[cstart..dot].split('.').collect();
    let ix = &a.index;
    let local_named = |n: &str| visible_locals(a, dot).iter().any(|l| l.name == n);
    if let Some(root) = chain.first().filter(|r| !r.is_empty() && !local_named(r)) {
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
                    out.push(item("trigger", kind::CI_FUNCTION, "trigger()".into(), builtin_doc("trigger")));
                }
                return out;
            }
            return Vec::new();
        }
        if chain.len() == 1
            && let Some(e) = ix.enums.iter().find(|e| e.name == *root)
        {
            return e.variants.iter().map(|v| item(&v.name, kind::CI_ENUM_MEMBER, variant_text(a, v), "")).collect();
        }
    }
    // The receiver's type: from the checker, on the text with a name
    // after the dot (so that it parses).
    let mut probe = text.to_string();
    if off == dot + 1 {
        let rest = &text[off..text[off..].find('\n').map_or(text.len(), |i| off + i)];
        let dummy = if rest.trim().is_empty() { "kl__complete;" } else { "kl__complete" };
        probe.insert_str(off, dummy);
    }
    let p = analyze(uri, &probe, target);
    let ty = p.index.exprs.iter().filter(|(sp, t)| sp.hi as usize == dot && !t.is_flexible()).max_by_key(|(sp, _)| sp.hi - sp.lo).map(|(_, t)| t.clone());
    if let Some(t) = ty {
        return members(&p, &t);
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
    ty.map_or_else(Vec::new, |t| members(a, &t))
}
