//! The Rust klc's lsp_tests.rs (at the git tag seed-1) (h2, SELF_HOSTING_PLAN §81), ported to the suite: the
//! language server's requests tested through `$KLC lsp`, one process per `Harness` where the
//! original had a server in process. Rename, quick fixes, hover, completion, signature help,
//! semantic tokens, references and the outline; a property test of rename over programs of the
//! repository (every renamable name renamed to a fresh one: the program still builds, and its
//! IR, `klc build --emit-ll`, is the same with the fresh name read as the old), and fuzzing of
//! prepareRename, rename, signatureHelp and codeAction at every third position (KL_FUZZ_STEP) of every file in
//! tests/run (no internal error). Each original test is a job `lsp unit: <its name>`; where the
//! original reached into the server (`with_analysis`, the driver), the job asks the same through
//! the protocol or the command line, and says so in its comment. The scripted sessions over the
//! protocol are in tests/lsp/mod.rs. The jobs that take long run their programs and files on
//! FUZZ_SERVERS servers at once; KL_LSP_UNIT_TIMES=1 prints each job's time on stderr.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use super::json::{Json, n, obj, s};
use crate::KLC;

/// The targets the original's in-process servers were given.
#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(clippy::enum_variant_names)]
enum Target {
    X86_64Linux,
    KlausscpuNone,
    KlausscpuLinux,
}

impl Target {
    fn name(self) -> &'static str {
        match self {
            Target::X86_64Linux => "x86_64-linux",
            Target::KlausscpuNone => "klausscpu-none",
            Target::KlausscpuLinux => "klausscpu-linux",
        }
    }
}

/// The note hover adds to a type a program can't write (the Rust klc's lsp_iter.rs).
const UNWRITABLE: &str = "klc's type: a program can't write it (an adapter of klc's library given a view, plan §38.29)";

/// The suite's scratch directory (`jobs`' `out_dir`).
static OUT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn out_dir() -> &'static Path {
    OUT.get().expect("lsp unit: jobs() sets the scratch directory")
}

/// klc's keywords and built-in type names (the Rust klc's lsp.rs), which a fresh name mustn't be.
const KEYWORDS: &[&str] = &[
    "fn", "let", "var", "if", "else", "while", "loop", "for", "in", "break", "continue", "return", "struct", "as", "true", "false", "defer", "null", "const",
    "enum", "match", "box", "unsafe", "raw", "use", "pub", "device", "reg", "interrupt", "shared", "every", "critical", "wait", "until", "change", "from", "within",
    "test", "union",
];
const TYPES: &[&str] = &["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f64", "bool", "str", "String", "Option", "Result"];

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// A path's URI, as klc writes them (the Rust klc's lsp.rs `path_to_uri`).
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

/// A `file://` URI's path (the Rust klc's lsp.rs `uri_to_path`).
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

fn canonical(p: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(p).ok()
}

/// Line starts of a text, for UTF-16 positions (the Rust klc's lsp.rs `Lines`).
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

/// How long the harness waits for one message of the server.
const ANSWER_WAIT: Duration = Duration::from_secs(300);

/// A server: `$KLC lsp` in a process of its own (the original's `Harness` held a `Server` in
/// process). Its output is read by a thread; diagnostics are the last ones published for each
/// document.
struct Harness {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: mpsc::Receiver<Result<Json, String>>,
    next: u32,
    /// The diagnostics last published for each URI.
    published: HashMap<String, Vec<Json>>,
    /// A notification was sent since the published diagnostics were last brought up to date.
    unsynced: bool,
}

impl Harness {
    fn new(target: Target) -> Harness {
        let mut child = Command::new(KLC).arg("lsp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("can't run klc lsp");
        let stdin = child.stdin.take();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            loop {
                let m = read_message(&mut stdout);
                let end = m.is_err();
                if tx.send(m).is_err() || end {
                    break;
                }
            }
        });
        let mut h = Harness { child, stdin, rx, next: 0, published: HashMap::new(), unsynced: false };
        // (L2, SELF_HOSTING_PLAN §129: klc lsp lints the documents unless the client says
        // `kl.lint: false`. These tests judge klc's own diagnostics and fixes, so they run with
        // lints off, a flat `settings.lint` as any client may send it; the lint sessions are
        // lspgold's. §138.)
        h.notify("workspace/didChangeConfiguration", obj(vec![("settings", obj(vec![("lint", Json::Bool(false))]))]));
        // The original set `server.target`; klc lsp takes it from `initialize`.
        if target != Target::X86_64Linux {
            h.request("initialize", obj(vec![("capabilities", obj(vec![])), ("initializationOptions", obj(vec![("target", s(target.name()))]))])).unwrap();
        }
        h
    }

    fn send(&mut self, m: Json) {
        let body = m.to_string();
        let w = self.stdin.as_mut().expect("the server's input");
        write!(w, "Content-Length: {}\r\n\r\n{body}", body.len()).and_then(|_| w.flush()).unwrap_or_else(|e| panic!("klc lsp's input: {e}"));
    }

    /// The next message; publishDiagnostics notifications are recorded.
    fn recv(&mut self) -> Json {
        let m = match self.rx.recv_timeout(ANSWER_WAIT) {
            Ok(Ok(m)) => m,
            Ok(Err(e)) => panic!("klc lsp: {e}"),
            Err(_) => panic!("klc lsp sent nothing in {} s", ANSWER_WAIT.as_secs()),
        };
        if m.get("method").str() == Some("textDocument/publishDiagnostics") {
            let p = m.get("params");
            self.published.insert(p.get("uri").str().unwrap_or("").to_string(), p.get("diagnostics").arr().to_vec());
        }
        m
    }

    fn notify(&mut self, method: &str, params: Json) {
        self.send(obj(vec![("jsonrpc", s("2.0")), ("method", s(method)), ("params", params)]));
        self.unsynced = true;
    }

    /// The diagnostics of `uri` once the server has published what changed. (The server
    /// publishes at the end of each batch of messages it reads: two requests answered make sure
    /// that the batch holding the last notification has ended and its publish was read.)
    fn diagnostics(&mut self, uri: &str) -> Vec<Json> {
        if self.unsynced {
            for _ in 0..2 {
                let _ = self.request("kl/sync", obj(vec![]));
            }
            self.unsynced = false;
        }
        self.published.get(uri).cloned().unwrap_or_else(|| panic!("no diagnostics were published for {uri}"))
    }

    /// A request: Ok(result) or Err(the error's message).
    fn request(&mut self, method: &str, params: Json) -> Result<Json, String> {
        self.next += 1;
        let id = self.next;
        self.send(obj(vec![("jsonrpc", s("2.0")), ("id", n(id)), ("method", s(method)), ("params", params)]));
        loop {
            let m = self.recv();
            if m.get("id").num() == Some(id as f64) && m.get("method").is_null() {
                if !m.get("error").is_null() {
                    return Err(m.get("error").get("message").str().unwrap_or("").to_string());
                }
                return Ok(m.get("result").clone());
            }
        }
    }

    fn open(&mut self, uri: &str, text: &str) {
        let td = obj(vec![("uri", s(uri)), ("languageId", s("kl")), ("version", n(1)), ("text", s(text))]);
        self.notify("textDocument/didOpen", obj(vec![("textDocument", td)]));
    }

    fn change(&mut self, uri: &str, text: &str) {
        let td = obj(vec![("uri", s(uri)), ("version", n(2))]);
        self.notify("textDocument/didChange", obj(vec![("textDocument", td), ("contentChanges", Json::Arr(vec![obj(vec![("text", s(text))])]))]));
    }

    fn close(&mut self, uri: &str) {
        self.notify("textDocument/didClose", obj(vec![("textDocument", obj(vec![("uri", s(uri))]))]));
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        // The input's end ends the server (and its worker); killed if it doesn't.
        drop(self.stdin.take());
        for _ in 0..200 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One message of the server's output.
fn read_message(r: &mut impl BufRead) -> Result<Json, String> {
    let mut len = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err("it closed its output".into());
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            len = v.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; len.ok_or("a message without Content-Length")?];
    r.read_exact(&mut body).map_err(|e| e.to_string())?;
    let text = String::from_utf8(body).map_err(|_| "a message that isn't UTF-8".to_string())?;
    Json::parse(&text).map_err(|e| format!("{e}: {text}"))
}

fn at(uri: &str, (line, col): (usize, usize)) -> Json {
    obj(vec![("textDocument", obj(vec![("uri", s(uri))])), ("position", obj(vec![("line", n(line as f64)), ("character", n(col as f64))]))])
}

fn rename_params(uri: &str, p: (usize, usize), new: &str) -> Json {
    let mut j = at(uri, p);
    if let Json::Obj(v) = &mut j {
        v.push(("newName".into(), s(new)));
    }
    j
}

/// (line, UTF-16 column) of a byte offset.
fn lc(text: &str, off: usize) -> (usize, usize) {
    let l = Lines::new(text);
    l.pos(text, off)
}

/// The jobs, one per test of the Rust klc's lsp_tests.rs but the one dropped
/// (`declarations_are_unique`), named `lsp unit: <the test's name>`.
pub fn jobs(out: &Path) -> Vec<crate::Job> {
    let _ = OUT.set(out.to_path_buf());
    let tests: &[(&str, fn())] = &[
        ("rename_keeps_the_program", rename_keeps_the_program),
        ("rename_to_other_names", rename_to_other_names),
        ("rename_to_syntax_words", rename_to_syntax_words),
        ("fuzz_every_position", fuzz_every_position),
        ("fuzz_broken_text", fuzz_broken_text),
        ("quick_fix_let_to_var", quick_fix_let_to_var),
        ("quick_fix_escape", quick_fix_escape),
        ("completion_allow_all_zero_drop", completion_allow_all_zero_drop),
        ("quick_fix_escape_applied", quick_fix_escape_applied),
        ("hover_drops_and_forget", hover_drops_and_forget),
        ("quick_fix_drop_warning_copy", quick_fix_drop_warning_copy),
        ("quick_fix_drop_warning_applied", quick_fix_drop_warning_applied),
        ("quick_fix_self_trait_fn_bound", quick_fix_self_trait_fn_bound),
        ("quick_fix_f64_constant_called", quick_fix_f64_constant_called),
        ("quick_fix_variadic_dots", quick_fix_variadic_dots),
        ("quick_fix_range_pattern_bounds", quick_fix_range_pattern_bounds),
        ("quick_fix_unsafe_call", quick_fix_unsafe_call),
        ("quick_fix_unsafe_call_before_a_postfix", quick_fix_unsafe_call_before_a_postfix),
        ("quick_fix_no_shared_for_a_struct", quick_fix_no_shared_for_a_struct),
        ("quick_fix_unneeded_unsafe", quick_fix_unneeded_unsafe),
        ("quick_fix_option_variant_bare", quick_fix_option_variant_bare),
        ("quick_fix_shared", quick_fix_shared),
        ("quick_fix_did_you_mean", quick_fix_did_you_mean),
        ("quick_fix_add_use", quick_fix_add_use),
        ("quick_fix_add_use_carefully", quick_fix_add_use_carefully),
        ("quick_fix_no_pub_with_a_private_type", quick_fix_no_pub_with_a_private_type),
        ("quick_fix_module_items", quick_fix_module_items),
        ("quick_fix_c_words", quick_fix_c_words),
        ("quick_fix_none_for_library", quick_fix_none_for_library),
        ("did_you_mean_fits_the_place", did_you_mean_fits_the_place),
        ("did_you_mean_is_linear", did_you_mean_is_linear),
        ("rename_reaches_every_user_of_a_module", rename_reaches_every_user_of_a_module),
        ("rename_refuses_a_directory_too_big_to_scan", rename_refuses_a_directory_too_big_to_scan),
        ("rename_refuses_names_in_unchecked_code", rename_refuses_names_in_unchecked_code),
        ("rename_never_captures_an_unknown_name", rename_never_captures_an_unknown_name),
        ("rename_to_a_longer_name_on_busy_lines", rename_to_a_longer_name_on_busy_lines),
        ("rename_an_empty_impl", rename_an_empty_impl),
        ("rename_requests_odd_places", rename_requests_odd_places),
        ("open_documents_in_order_of_their_uris", open_documents_in_order_of_their_uris),
        ("view_struct_owning_views_of_itself", view_struct_owning_views_of_itself),
        ("same_def_maps_each_definition", same_def_maps_each_definition),
        ("gtraits_review_hover_and_definition", gtraits_review_hover_and_definition),
        ("gtraits_review_completion", gtraits_review_completion),
        ("gtraits_review_rename", gtraits_review_rename),
        ("kf10_references_are_rename_edits", kf10_references_are_rename_edits),
        ("gtraits_review_signature_help", gtraits_review_signature_help),
        ("gtraits_review_outline", gtraits_review_outline),
        ("gtraits_review_quick_fixes", gtraits_review_quick_fixes),
        ("gtraits_verify_self_projection", gtraits_verify_self_projection),
        ("gtraits_verify_fixes_compile", gtraits_verify_fixes_compile),
        ("gtraits_verify_hover_and_completion", gtraits_verify_hover_and_completion),
        ("iter_review_tools_completion", iter_review_tools_completion),
        ("iter_review_tools_bounds_shown", iter_review_tools_bounds_shown),
        ("quick_fix_missing_method_projection_bound", quick_fix_missing_method_projection_bound),
        ("quick_fix_for_into_iter", quick_fix_for_into_iter),
        ("iter_hover_definition_completion", iter_hover_definition_completion),
        ("iter_review_stricter_where_fix", iter_review_stricter_where_fix),
        ("dyn_hover_definition_completion", dyn_hover_definition_completion),
        ("dyn_signature_broken_completion", dyn_signature_broken_completion),
        ("dyn_quick_fixes", dyn_quick_fixes),
        ("hover_lifetimes", hover_lifetimes),
        ("hover_lifetimes_methods", hover_lifetimes_methods),
        ("lifetime_hover_definition_references", lifetime_hover_definition_references),
        ("rename_lifetimes", rename_lifetimes),
        ("rename_impl_lifetime", rename_impl_lifetime),
        ("semantic_tokens_lifetimes_and_labels", semantic_tokens_lifetimes_and_labels),
        ("quick_fix_name_the_lifetime", quick_fix_name_the_lifetime),
        ("hover_lifetimes_review", hover_lifetimes_review),
        ("lt2_builtins_completion_hover", lt2_builtins_completion_hover),
        ("hover_lifetimes_with_lt1x_lt2", hover_lifetimes_with_lt1x_lt2),
        ("hover_two_lifetimes", hover_two_lifetimes),
        ("two_lifetimes_tools", two_lifetimes_tools),
        ("lt3b_builtin_instance", lt3b_builtin_instance),
        ("lt3b_types_and_adapters", lt3b_types_and_adapters),
        ("lt3b_r9_hover_and_definition", lt3b_r9_hover_and_definition),
        ("lt3b_collect_strings", lt3b_collect_strings),
        ("lt3b_deref_twice", lt3b_deref_twice),
        ("lt3b_review_nits", lt3b_review_nits),
        ("hover_store_effect_lt1p", hover_store_effect_lt1p),
        ("lt2u_own_call_hover", lt2u_own_call_hover),
        ("lt2u_recursive_views_no_overflow", lt2u_recursive_views_no_overflow),
        ("quick_fix_setter_lifetime_lt1p", quick_fix_setter_lifetime_lt1p),
        ("hover_f8_view_lt1p", hover_f8_view_lt1p),
        ("lt2x_hover", lt2x_hover),
        ("lt2x_quick_fixes", lt2x_quick_fixes),
        ("kf16_quick_fixes", kf16_quick_fixes),
        ("kf16b_quick_fixes", kf16b_quick_fixes),
    ];
    tests.iter().map(|&(name, f)| (format!("lsp unit: {name}"), Box::new(move || run(name, f)) as Box<dyn Fn() -> Result<(), String> + Send + Sync>)).collect()
}

/// A test's run: its panic, an assertion's, is its failure.
fn run(name: &str, f: fn()) -> Result<(), String> {
    let t0 = std::time::Instant::now();
    let r = std::panic::catch_unwind(f);
    if std::env::var_os("KL_LSP_UNIT_TIMES").is_some() {
        eprintln!("lsp unit: {name}: {:.1} s", t0.elapsed().as_secs_f64());
    }
    r.map_err(|e| e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "it panicked".into()))
}

/// Apply a WorkspaceEdit's `changes` to texts by path (each file's
/// text read from `texts`, else the disk).
fn apply(edit: &Json, texts: &mut HashMap<PathBuf, String>) {
    let Json::Obj(changes) = edit.get("changes") else { panic!("no changes in {edit}") };
    for (uri, list) in changes {
        let path = canonical(Path::new(&uri_to_path(uri))).unwrap();
        let text = texts.entry(path.clone()).or_insert_with(|| std::fs::read_to_string(&path).unwrap());
        let lines = Lines::new(text);
        let mut es: Vec<(usize, usize, String)> = list
            .arr()
            .iter()
            .map(|e| {
                let r = e.get("range");
                let off = |q: &Json| lines.offset(text, q.get("line").num().unwrap() as usize, q.get("character").num().unwrap() as usize);
                (off(r.get("start")), off(r.get("end")), e.get("newText").str().unwrap().to_string())
            })
            .collect();
        es.sort_by_key(|e| std::cmp::Reverse(e.0));
        for (lo, hi, t) in es {
            text.replace_range(lo..hi, &t);
        }
    }
}

/// The IR of the program `path` with module texts from `texts` (else the
/// disk), for `target`: `klc build --emit-ll` (the original compiled in
/// process) in a scratch copy of the program's files, with the texts
/// written there, so that the IR names no scratch directory.
fn ir(path: &Path, texts: &HashMap<PathBuf, String>, target: Target) -> Result<String, String> {
    let main = canonical(path).unwrap();
    let dir = main.parent().unwrap();
    let work = scratch_dir("ir");
    // A program in a directory of its own (main.kl): every file there; else the file.
    let mut names: Vec<PathBuf> = if main.file_name().is_some_and(|n| n == "main.kl") { kl_files(dir) } else { vec![main.clone()] };
    names.extend(texts.keys().filter(|p| p.starts_with(dir)).cloned());
    for p in names {
        let rel = p.strip_prefix(dir).unwrap();
        let t = match texts.get(&p) {
            Some(t) => t.clone(),
            None => std::fs::read_to_string(&p).unwrap_or_default(),
        };
        let to = work.join(rel);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, t).unwrap();
    }
    let name = main.file_name().unwrap().to_string_lossy().into_owned();
    let o = Command::new(KLC).args(["build", "--emit-ll", "-o", "-", "--target", target.name(), &name]).current_dir(&work).output().expect("can't run klc build");
    let _ = std::fs::remove_dir_all(&work);
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).into_owned())
    }
}

/// A new empty directory under the suite's scratch directory.
fn scratch_dir(what: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let k = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = out_dir().join(format!("lsp-unit-{}-{what}-{k}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    canonical(&dir).unwrap()
}

/// Replace whole words `from` by `to`.
pub(super) fn replace_word(text: &str, from: &str, to: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(j) = text[i..].find(from).map(|j| i + j) {
        let k = j + from.len();
        let left = j == 0 || !is_ident(b[j - 1]);
        let right = k >= b.len() || !is_ident(b[k]);
        out.push_str(&text[i..j]);
        out.push_str(if left && right { to } else { from });
        i = k;
    }
    out.push_str(&text[i..]);
    out
}

fn has_word(text: &str, w: &str) -> bool {
    replace_word(text, w, "") != text
}

/// A fresh name as long as `old` (so no column moves), found nowhere in
/// `texts` as a word.
fn fresh_name(old: &str, texts: &[&str]) -> Option<String> {
    let len = old.chars().count();
    let mut cands: Vec<String> = Vec::new();
    match len {
        1 => cands.extend("QZJXKWVYHG".chars().map(|c| c.to_string())),
        2 => cands.extend(["Qz", "Zq", "Jx", "Xj", "Kw", "Wk", "Vy", "Yv"].map(String::from)),
        _ => cands.extend((0..40).map(|i| format!("Zq{:0w$}", i, w = len - 2)).filter(|c| c.len() == len)),
    }
    cands.into_iter().find(|c| c != old && !reserved_word(c) && texts.iter().all(|t| !has_word(t, c)))
}

fn reserved_word(w: &str) -> bool {
    KEYWORDS.contains(&w) || TYPES.contains(&w)
}

/// The renamable names of the open document `uri` (whose text is `text`):
/// one position of each. (The original walked the analysis's index and its
/// declarations, and labels and lifetimes after a `'`, with rename's
/// `target_at`, keeping one position per definition. Here every start of a
/// word, `'a`'s and labels' included, is asked `prepareRename`; a name is
/// kept once per rename it makes, its edits to a fixed new name, which are
/// the definition's uses.)
fn targets(h: &mut Harness, uri: &str, text: &str) -> Vec<(usize, String)> {
    let b = text.as_bytes();
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for off in 0..b.len() {
        if !(b[off].is_ascii_alphabetic() || b[off] == b'_') || (off > 0 && is_ident(b[off - 1])) {
            continue;
        }
        let p = lc(text, off);
        let Ok(r) = h.request("textDocument/prepareRename", at(uri, p)) else { continue };
        if r.is_null() {
            continue;
        }
        let st = if r.get("range").is_null() { r.get("start") } else { r.get("range").get("start") };
        let lo = Lines::new(text).offset(text, st.get("line").num().unwrap_or(-1.0) as usize, st.get("character").num().unwrap_or(-1.0) as usize);
        let name = r.get("placeholder").str().map(str::to_string).unwrap_or_else(|| text[lo..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect());
        let key = match h.request("textDocument/rename", rename_params(uri, p, "Kl_targets_key")) {
            Ok(e) => e.to_string(),
            Err(_) => format!("{name} at {lo}"),
        };
        if !seen.contains(&key) {
            seen.push(key);
            out.push((lo, name));
        }
    }
    out
}

/// What a rename of the property test renames to.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    /// A fresh name as long as the old (no column moves): the IR must be
    /// the old with the name read back.
    Same,
    /// A fresh name three characters longer: it must compile to the same
    /// IR but for the name and the numbers (columns, string lengths), and
    /// renaming it back must give the original text.
    Longer,
    /// The name of another definition of the program: refused, or it
    /// compiles to the same IR (both names read as one) and renaming it back gives the original text.
    Existing,
    /// A word that Kl reads as syntax in some places but that is a name elsewhere (`run`): refused,
    /// or it compiles to the same IR.
    Word(&'static str),
}

/// The words of `Mode::Word` (those that rename always refuses, as `wait`, aren't here).
const SYNTAX_WORDS: [&str; 9] = ["run", "task", "when", "ms", "type", "keeps", "consuming", "at", "ack"];

/// A fresh name of `len` characters found nowhere in `texts` as a word.
fn fresh_of_len(len: usize, texts: &[&str]) -> Option<String> {
    (0..400).map(|i| format!("Zq{:0w$}", i, w = len.saturating_sub(2))).find(|c| c.len() == len && texts.iter().all(|t| !has_word(t, c)))
}

/// Every run of digits as `0`: the numbers that a name's length moves
/// (columns of panic locations, string lengths) don't count.
pub(super) fn without_numbers(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut digit = false;
    for c in t.chars() {
        if c.is_ascii_digit() {
            if !digit {
                out.push('0');
            }
            digit = true;
        } else {
            out.push(c);
            digit = false;
        }
    }
    out
}

/// Where `off` of the file `uri` is after `edit` (made for `text`).
fn moved(edit: &Json, uri: &str, text: &str, off: usize) -> usize {
    let lines = Lines::new(text);
    let mut out = off as isize;
    let list = match edit.get("changes") {
        Json::Obj(c) => c.iter().find(|(u, _)| u == uri).map(|(_, l)| l.arr().to_vec()).unwrap_or_default(),
        _ => Vec::new(),
    };
    for e in list {
        let r = e.get("range");
        let at = |q: &Json| lines.offset(text, q.get("line").num().unwrap() as usize, q.get("character").num().unwrap() as usize);
        let (lo, hi) = (at(r.get("start")), at(r.get("end")));
        if lo < off {
            out += e.get("newText").str().unwrap().len() as isize - (hi - lo) as isize;
        }
    }
    out as usize
}

/// Rename every renamable name of program `path` (its modules opened
/// too) as `mode` says, and check each result. Returns how many were
/// renamed and how many refused (only `Existing` may refuse); failures go
/// to `fails`.
fn rename_all(path: &Path, mode: Mode, fails: &mut Vec<String>) -> (usize, usize) {
    let text = std::fs::read_to_string(path).unwrap();
    let empty = HashMap::new();
    let mut target = Target::X86_64Linux;
    let mut base = ir(path, &empty, target);
    for t in [Target::KlausscpuNone, Target::KlausscpuLinux] {
        if base.is_ok() {
            break;
        }
        target = t;
        base = ir(path, &empty, t);
    }
    let Ok(base) = base else { return (0, 0) };
    let mut h = Harness::new(target);
    let uri = path_to_uri(&canonical(path).unwrap().to_string_lossy());
    h.open(&uri, &text);
    // Every source text of the program, for fresh names. (The original took
    // the analysis's files: the program's, its modules' and the library's;
    // here the program's directory's .kl files and lib/'s.)
    let module_files = program_modules(path);
    let mut all_texts: Vec<String> = vec![text.clone()];
    all_texts.extend(module_files.iter().map(|m| std::fs::read_to_string(m).unwrap()));
    all_texts.extend(kl_files(&crate::repo().join("lib")).iter().filter_map(|p| std::fs::read_to_string(p).ok()));
    let mut docs: Vec<(String, String)> = vec![(uri.clone(), text.clone())];
    for m in &module_files {
        let t = std::fs::read_to_string(m).unwrap();
        let u = path_to_uri(&canonical(m).unwrap().to_string_lossy());
        docs.push((u, t));
    }
    let originals: HashMap<PathBuf, String> = docs.iter().map(|(u, t)| (canonical(Path::new(&uri_to_path(u))).unwrap(), t.clone())).collect();
    let (mut count, mut refused) = (0, 0);
    let mut done: Vec<String> = Vec::new();
    for (doc_uri, doc_text) in docs.clone() {
        if doc_uri != uri {
            h.open(&doc_uri, &doc_text);
        }
        let list = targets(&mut h, &doc_uri, &doc_text);
        let names: Vec<String> = list.iter().map(|(_, n)| n.clone()).collect();
        for (off, old) in list {
            let mut words: Vec<&str> = all_texts.iter().map(String::as_str).collect();
            words.push(&base);
            let new = match mode {
                Mode::Same => fresh_name(&old, &words),
                Mode::Longer => fresh_of_len(old.len() + 3, &words),
                Mode::Existing => names.iter().find(|n| **n != old && n.len() > 1).cloned(),
                Mode::Word(w) => (w != old).then(|| w.to_string()),
            };
            let Some(new) = new else { continue };
            let p = lc(&doc_text, off);
            let what = format!("{:?} {}:{}:{} `{old}` -> `{new}`", mode, doc_uri.rsplit('/').next().unwrap(), p.0 + 1, p.1 + 1);
            let edit = match h.request("textDocument/rename", rename_params(&doc_uri, p, &new)) {
                Ok(e) => e,
                Err(e) if matches!(mode, Mode::Existing | Mode::Word(_)) => {
                    refused += 1;
                    let _ = e;
                    continue;
                }
                Err(e) => {
                    fails.push(format!("{what}: refused: {e}"));
                    continue;
                }
            };
            // The same definition from another file renames the same.
            let key = format!("{new} {edit}");
            if done.contains(&key) {
                continue;
            }
            done.push(key);
            let mut texts = originals.clone();
            apply(&edit, &mut texts);
            let ll = match ir(path, &texts, target) {
                Err(e) => {
                    fails.push(format!("{what}: doesn't compile:\n{e}"));
                    continue;
                }
                Ok(ll) => ll,
            };
            // (A task's name is a string in the IR, one with an equal string of the program: the
            // renamed one's stands apart, so only that it compiles is checked.)
            if !(has_word(&doc_text, &format!("task {old}")) && doc_text.contains(&format!("\"{old}\""))) {
                let back = replace_word(&ll, &new, &old);
                let (x, y) = match mode {
                    Mode::Same => (back, base.clone()),
                    Mode::Longer => (without_numbers(&back), without_numbers(&base)),
                    // (The IR has other uses of the new name.)
                    Mode::Existing | Mode::Word(_) => (without_numbers(&back), without_numbers(&replace_word(&base, &new, &old))),
                };
                if x != y {
                    let line = x.lines().zip(y.lines()).find(|(x, y)| x != y).map_or(String::new(), |(x, y)| format!("\n  renamed: {x}\n  was:     {y}"));
                    fails.push(format!("{what}: the IR differs{line}"));
                    continue;
                }
            }
            if matches!(mode, Mode::Longer | Mode::Existing) {
                // Back again: the original text.
                for (path, t) in &texts {
                    h.open(&path_to_uri(&path.to_string_lossy()), t);
                }
                let doc_path = canonical(Path::new(&uri_to_path(&doc_uri))).unwrap();
                let new_doc = &texts[&doc_path];
                let back_at = lc(new_doc, moved(&edit, &doc_uri, &doc_text, off));
                let doc_now = path_to_uri(&doc_path.to_string_lossy());
                match h.request("textDocument/rename", rename_params(&doc_now, back_at, &old)) {
                    // The old name may clash by the strict rule where the
                    // program already shadows (`t` a parameter and a local
                    // inside), or be a word the rename keeps (`raw`).
                    Err(e) if e.starts_with("can't rename") || e.contains("is a keyword or a built-in name") => {}
                    Err(e) => fails.push(format!("{what}: renaming it back was refused: {e}")),
                    Ok(e2) => {
                        let mut again = texts.clone();
                        apply(&e2, &mut again);
                        let was = |p: &PathBuf| originals.get(p).cloned().unwrap_or_else(|| std::fs::read_to_string(p).unwrap_or_default());
                        if let Some((p, _)) = again.iter().find(|(p, t)| was(p) != **t) {
                            fails.push(format!("{what}: renaming it back doesn't give {} again", p.display()));
                        }
                    }
                }
                for p in texts.keys() {
                    h.close(&path_to_uri(&p.to_string_lossy()));
                }
                h.open(&uri, &text);
                if doc_uri != uri {
                    h.open(&doc_uri, &doc_text);
                }
            }
            count += 1;
        }
        if doc_uri != uri {
            h.close(&doc_uri);
        }
    }
    (count, refused)
}

/// The modules of the program `path` on disk (the original took the
/// analysis's): for a `main.kl`, the files beside it that it uses, and
/// those they use.
fn program_modules(path: &Path) -> Vec<PathBuf> {
    let main = canonical(path).unwrap();
    let dir = main.parent().unwrap().to_path_buf();
    if main.file_name().is_none_or(|n| n != "main.kl") {
        return Vec::new();
    }
    let mut out: Vec<PathBuf> = Vec::new();
    let mut todo = vec![main.clone()];
    while let Some(p) = todo.pop() {
        let t = std::fs::read_to_string(&p).unwrap_or_default();
        for l in t.lines() {
            let Some(rest) = l.trim_start().strip_prefix("use ").or_else(|| l.trim_start().strip_prefix("pub use ")) else { continue };
            let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            let m = dir.join(format!("{name}.kl"));
            if m.is_file() && m != main && !out.contains(&m) {
                out.push(m.clone());
                todo.push(m);
            }
        }
    }
    out.sort();
    out
}

/// The programs of the property test: by default a sample with every
/// kind of name (KL_RENAME_ALL=1: every program in tests/run, tests/hw
/// and examples).
fn rename_sample() -> Vec<PathBuf> {
    let root = crate::repo();
    let mut out = Vec::new();
    let all = std::env::var_os("KL_RENAME_ALL").is_some();
    let sample = [
        "tests/lsp/sample.kl",
        "tests/lsp/methods/main.kl",
        "tests/lsp/mods/main.kl",
        "tests/lsp/rename/main.kl",
        "examples/reaction.kl",
        "examples/display_demo.kl",
        "examples/irq_blink.kl",
        "tests/run/methods.kl",
        "tests/run/methods_receiver_forms.kl",
        "tests/run/methods_modules/main.kl",
        "tests/run/option.kl",
        "tests/run/option_modules/main.kl",
        "tests/run/labels.kl",
        "tests/run/enums.kl",
        "tests/run/structs.kl",
        "tests/run/fn_values.kl",
        "tests/run/modules/main.kl",
        "tests/run/const_lengths.kl",
        "tests/run/const_views.kl",
        "tests/run/handler_struct.kl",
        // Lifetimes (milestone LT3a): a function's, an `impl`'s, a struct's
        // named in an `impl` that declares none, labels beside them.
        "tests/run/lifetimes_impl.kl",
        "tests/run/lifetimes_label_namespace.kl",
        "tests/run/lifetimes_outlives.kl",
        "tests/run/lifetimes_receiver_e5.kl",
    ];
    if all {
        for dir in ["tests/run", "tests/hw", "examples"] {
            let mut v: Vec<PathBuf> = std::fs::read_dir(root.join(dir)).unwrap().flatten().map(|e| e.path()).collect();
            v.sort();
            for p in v {
                if p.extension().is_some_and(|x| x == "kl") {
                    out.push(p);
                } else if p.join("main.kl").is_file() {
                    out.push(p.join("main.kl"));
                }
            }
        }
    } else {
        for s in sample {
            let p = root.join(s);
            if p.is_file() {
                out.push(p);
            }
        }
        out.extend(rename_hardware());
    }
    out
}

/// The property test's programs with device types, `when` rules, waits for registers and tasks.
/// (KL_RENAME_DIR=DIR: the .kl files of DIR instead, each a program.)
fn rename_hardware() -> Vec<PathBuf> {
    if let Some(dir) = std::env::var_os("KL_RENAME_DIR") {
        return kl_files(Path::new(&dir));
    }
    let names = [
        "tests/hw/device_type.kl",
        "tests/hw/device_type_ready.kl",
        "tests/hw/ready_check_forms.kl",
        "tests/hw/ready_wait.kl",
        "tests/hw/tasks_devices.kl",
        "tests/hw/tasks_interrupt.kl",
        "tests/hw/tasks_registers.kl",
        "tests/hw/wait_change.kl",
        "tests/run/task_names.kl",
        "tests/run/tasks.kl",
        "tests/run/tasks_modules/main.kl",
    ];
    names.iter().map(|s| crate::repo().join(s)).inspect(|p| assert!(p.is_file(), "{}", p.display())).collect()
}

fn rename_keeps_the_program() {
    // (The original ran this on klc's own stack, as the language server
    // runs; the server is a process of its own here.)
    rename_keeps_the_program_body();
}

fn rename_keeps_the_program_body() {
    // (The programs on FUZZ_SERVERS threads, each in a server of its own as
    // in the original.)
    let progs = rename_sample();
    let done = std::sync::Mutex::new(Vec::new());
    on_threads(progs.len(), |i| {
        let mut f = Vec::new();
        let (k, _) = rename_all(&progs[i], Mode::Same, &mut f);
        done.lock().unwrap().push((i, k, f));
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|d| d.0);
    let mut fails = Vec::new();
    let mut total = 0;
    for (i, k, f) in done {
        eprintln!("{}: {k}", progs[i].display());
        total += k;
        fails.extend(f);
    }
    assert!(fails.is_empty(), "{} renames failed:\n{}", fails.len(), fails.join("\n"));
    assert!(total > 50, "only {total} renames were checked");
    eprintln!("rename: {total} names in {} programs renamed; each compiled to the same IR", progs.len());
}

/// The property test with names of another length, and with names the
/// program already has (the review's 10): each rename either is refused
/// (only to an existing name) or compiles to the same IR (but for the
/// numbers its length moves), and renaming it back gives the original.
fn rename_to_other_names() {
    // (The original ran this on klc's own stack, as the language server
    // runs; the server is a process of its own here.)
    rename_to_other_names_body();
}

fn rename_to_other_names_body() {
    let progs = rename_sample();
    let all = std::env::var_os("KL_RENAME_ALL").is_some();
    let progs: Vec<PathBuf> = if all { progs } else { progs[..8].iter().cloned().chain(rename_hardware()).collect() };
    let take = progs.len();
    // (Each program in each mode on FUZZ_SERVERS threads, a server of its
    // own each, as in the original.)
    let done = std::sync::Mutex::new(Vec::new());
    on_threads(2 * take, |i| {
        let mode = if i % 2 == 0 { Mode::Longer } else { Mode::Existing };
        let mut f = Vec::new();
        let (k, r) = rename_all(&progs[i / 2], mode, &mut f);
        done.lock().unwrap().push((i, mode, k, r, f));
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|d| d.0);
    let mut fails = Vec::new();
    let (mut longer, mut existing, mut refused) = (0, 0, 0);
    for (_, mode, k, r, f) in done {
        if mode == Mode::Longer {
            longer += k;
        } else {
            existing += k;
            refused += r;
        }
        fails.extend(f);
    }
    assert!(fails.is_empty(), "{} renames failed:\n{}", fails.len(), fails.join("\n"));
    assert!(longer > 50 && existing + refused > 50, "{longer} {existing} {refused}");
    eprintln!("rename: {longer} to longer names; to existing names {existing} renamed and {refused} refused");
}

/// The property test with the words that are syntax in some places, on the programs with devices and
/// tasks.
fn rename_to_syntax_words() {
    let progs = rename_hardware();
    let done = std::sync::Mutex::new(Vec::new());
    on_threads(progs.len() * SYNTAX_WORDS.len(), |i| {
        let mut f = Vec::new();
        let (k, r) = rename_all(&progs[i / SYNTAX_WORDS.len()], Mode::Word(SYNTAX_WORDS[i % SYNTAX_WORDS.len()]), &mut f);
        done.lock().unwrap().push((i, k, r, f));
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|d| d.0);
    let (made, refused) = done.iter().fold((0, 0), |a, d| (a.0 + d.1, a.1 + d.2));
    let fails: Vec<String> = done.into_iter().flat_map(|d| d.3).collect();
    assert!(fails.is_empty(), "{} renames failed:\n{}", fails.len(), fails.join("\n"));
    assert!(made > 50, "{made} {refused}");
    eprintln!("rename: to words that are syntax elsewhere {made} renamed and {refused} refused");
}

/// Every .kl file under `dir`, sorted.
fn kl_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.sort();
    for p in v {
        if p.is_dir() {
            out.extend(kl_files(&p));
        } else if p.extension().is_some_and(|x| x == "kl") {
            out.push(p);
        }
    }
    out
}

/// A tiny deterministic generator for the fuzzers.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Ask every new request at the positions of `text` (every `step`th
/// character, and a rename at every `rename_step`th identifier): no
/// panic, no internal error. How many requests were made.
fn fuzz_text(h: &mut Harness, uri: &str, text: &str, step: usize, rename_step: usize, fails: &mut Vec<String>) -> usize {
    let mut count = 0;
    let mut idents = 0;
    let bad = |r: &Result<Json, String>| matches!(r, Err(e) if e.contains("internal error"));
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
    for (k, &off) in ends.iter().enumerate() {
        if k % step != 0 {
            continue;
        }
        let p = lc(text, off);
        let name = uri.rsplit('/').next().unwrap_or(uri);
        let range = obj(vec![("start", obj(vec![("line", n(p.0 as f64)), ("character", n(p.1 as f64))])), ("end", obj(vec![("line", n(p.0 as f64)), ("character", n(p.1 as f64 + 3.0))]))]);
        let ca = obj(vec![("textDocument", obj(vec![("uri", s(uri))])), ("range", range), ("context", obj(vec![("diagnostics", Json::Arr(Vec::new()))]))]);
        for (method, params) in [("textDocument/prepareRename", at(uri, p)), ("textDocument/signatureHelp", at(uri, p)), ("textDocument/codeAction", ca)] {
            let r = h.request(method, params);
            count += 1;
            if bad(&r) {
                fails.push(format!("{name}:{}:{}: {method}: {}", p.0 + 1, p.1 + 1, r.unwrap_err()));
            }
        }
        let starts_ident = text.as_bytes().get(off).is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_') && (off == 0 || !is_ident(text.as_bytes()[off - 1]));
        if starts_ident {
            idents += 1;
            if idents % rename_step == 0 {
                let r = h.request("textDocument/rename", rename_params(uri, p, "kl_fuzz_name"));
                count += 1;
                if bad(&r) {
                    fails.push(format!("{name}:{}:{}: rename: {}", p.0 + 1, p.1 + 1, r.unwrap_err()));
                }
            }
        }
    }
    count
}

/// KL_FUZZ_STEP (default 3; the original's was 1 in a release build, 5 in a
/// debug one, but over a process each request costs more): every how many
/// characters the requests are made; renames at every 4th identifier.
fn fuzz_steps() -> (usize, usize) {
    let step = std::env::var("KL_FUZZ_STEP").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    (step.max(1), 4)
}

/// How many servers the fuzzers run at once (the original's ran one after
/// another, in process).
const FUZZ_SERVERS: usize = 12;

/// `f(i)` for each `i` below `n`, on FUZZ_SERVERS threads.
fn on_threads(n: usize, f: impl Fn(usize) + Sync) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..FUZZ_SERVERS {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    f(i);
                }
            });
        }
    });
}

fn fuzz_every_position() {
    // (The original ran this on klc's own stack, as the language server
    // runs; the server is a process of its own here, one per file as there,
    // FUZZ_SERVERS at once.)
    let root = crate::repo().join("tests/run");
    let (step, rename_step) = fuzz_steps();
    let fails = std::sync::Mutex::new(Vec::new());
    let count = std::sync::atomic::AtomicUsize::new(0);
    let files = kl_files(&root);
    on_threads(files.len(), |i| {
        let p = &files[i];
        let text = std::fs::read_to_string(p).unwrap();
        let mut h = Harness::new(Target::X86_64Linux);
        let uri = path_to_uri(&canonical(p).unwrap().to_string_lossy());
        h.open(&uri, &text);
        let mut f = Vec::new();
        count.fetch_add(fuzz_text(&mut h, &uri, &text, step, rename_step, &mut f), std::sync::atomic::Ordering::Relaxed);
        fails.lock().unwrap().extend(f);
    });
    let fails = fails.into_inner().unwrap();
    assert!(fails.is_empty(), "{} failures:\n{}", fails.len(), fails.join("\n"));
    eprintln!("fuzz: {} requests on {} files", count.into_inner(), files.len());
}

/// Broken text: files of tests/run cut, with characters deleted or
/// inserted (an open bracket, a comma, a dot, a quote), asked at the
/// positions around the change.
fn fuzz_broken_text() {
    // (The original ran this on klc's own stack, in one server. Here the
    // rounds, made by the same generator in the same order, are shared by
    // FUZZ_SERVERS servers; a round leaves its server as it found it, its
    // document closed.)
    let root = crate::repo().join("tests/run");
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let rounds = std::env::var("KL_FUZZ_BROKEN").ok().and_then(|v| v.parse().ok()).unwrap_or(600);
    let files = kl_files(&root);
    let mut made: Vec<(usize, String, usize)> = Vec::new();
    for _ in 0..rounds {
        let k = rng.below(files.len());
        let mut text = std::fs::read_to_string(&files[k]).unwrap();
        let at = |rng: &mut Rng, t: &str| {
            let mut i = rng.below(t.len() + 1);
            while !t.is_char_boundary(i) {
                i -= 1;
            }
            i
        };
        let off = at(&mut rng, &text);
        match rng.below(4) {
            0 => text.truncate(off),
            1 => {
                let len = rng.below(40);
                let mut end = (off + len).min(text.len());
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.replace_range(off..end, "");
            }
            _ => {
                let ins = ["(", ",", ".", "\"", "[", "{", ")", "'", "f(", "x.y(", "Some(", "print("][rng.below(12)];
                text.insert_str(off, ins);
            }
        }
        made.push((k, text, off));
    }
    let fails = std::sync::Mutex::new(Vec::new());
    let count = std::sync::atomic::AtomicUsize::new(0);
    let per = made.len().div_ceil(FUZZ_SERVERS).max(1);
    on_threads(made.len().div_ceil(per), |part| {
        let mut h = Harness::new(Target::X86_64Linux);
        for round in part * per..((part + 1) * per).min(made.len()) {
            let (k, text, off) = (&made[round].0, &made[round].1, made[round].2);
            let p = &files[*k];
            let uri = format!("file:///kl-fuzz/broken{}.kl", round % 7);
            h.open(&uri, text);
            // The positions around the change.
            let lo = off.saturating_sub(80);
            let hi = (off + 80).min(text.len());
            let mut sub = Vec::new();
            for (i, _) in text.char_indices().filter(|(i, _)| *i >= lo && *i <= hi) {
                sub.push(i);
            }
            for &o in &sub {
                let pp = lc(text, o);
                for method in ["textDocument/signatureHelp", "textDocument/prepareRename"] {
                    let r = h.request(method, at_pos(&uri, pp));
                    count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if let Err(e) = r
                        && e.contains("internal error")
                    {
                        fails.lock().unwrap().push(format!("{} round {round} at {}:{}: {method}: {e}", p.display(), pp.0 + 1, pp.1 + 1));
                    }
                }
            }
            let r = h.request("textDocument/rename", rename_params(&uri, lc(text, off), "kl_fuzz_name"));
            if let Err(e) = r
                && e.contains("internal error")
            {
                fails.lock().unwrap().push(format!("{} round {round}: rename: {e}", p.display()));
            }
            h.close(&uri);
        }
    });
    let fails = fails.into_inner().unwrap();
    assert!(fails.is_empty(), "{} failures:\n{}", fails.len(), fails.join("\n"));
    eprintln!("fuzz (broken text): {} requests in {rounds} rounds", count.into_inner());
}

fn at_pos(uri: &str, p: (usize, usize)) -> Json {
    at(uri, p)
}

// ---- quick fixes ------------------------------------------------------------------

/// Apply a WorkspaceEdit to texts by URI.
fn apply_uris(edit: &Json, texts: &mut [(String, String)]) {
    let Json::Obj(changes) = edit.get("changes") else { panic!("no changes in {edit}") };
    for (uri, list) in changes {
        let Some((_, text)) = texts.iter_mut().find(|(u, _)| u == uri) else { panic!("an edit of {uri}, which isn't open") };
        let lines = Lines::new(text);
        let mut es: Vec<(usize, usize, String)> = list
            .arr()
            .iter()
            .map(|e| {
                let r = e.get("range");
                let off = |q: &Json| lines.offset(text, q.get("line").num().unwrap() as usize, q.get("character").num().unwrap() as usize);
                (off(r.get("start")), off(r.get("end")), e.get("newText").str().unwrap().to_string())
            })
            .collect();
        es.sort_by_key(|e| std::cmp::Reverse(e.0));
        for (lo, hi, t) in es {
            text.replace_range(lo..hi, &t);
        }
    }
}

/// One quick fix: open `files` (URI and text; the first is the program),
/// find the diagnostic containing `problem` on `on`, take the code action
/// titled `title` there, apply it, check the files again: the diagnostic
/// is gone and there are none (each case's problems are what the fix
/// mends: nothing new appears). Returns the texts after the fix.
fn quick_fix(files: &[(&str, &str)], on: &str, problem: &str, title: &str, target: Target) -> Vec<(String, String)> {
    let mut h = Harness::new(target);
    let mut texts: Vec<(String, String)> = files.iter().map(|(u, t)| (u.to_string(), t.to_string())).collect();
    for (u, t) in &texts {
        h.open(u, t);
    }
    let all: Vec<Json> = texts.clone().iter().flat_map(|(u, _)| h.diagnostics(u)).collect();
    let d = h.diagnostics(on).into_iter().find(|d| d.get("message").str().is_some_and(|m| m.contains(problem))).unwrap_or_else(|| panic!("no diagnostic `{problem}` on {on}: {all:?}"));
    let params = obj(vec![("textDocument", obj(vec![("uri", s(on))])), ("range", d.get("range").clone()), ("context", obj(vec![("diagnostics", Json::Arr(vec![d.clone()])), ("only", Json::Arr(vec![s("quickfix")]))]))]);
    let actions = h.request("textDocument/codeAction", params).unwrap();
    let action = actions.arr().iter().find(|a| a.get("title").str().is_some_and(|t| t.contains(title))).unwrap_or_else(|| panic!("no action `{title}` for `{problem}`: {actions}"));
    assert_eq!(action.get("kind").str(), Some("quickfix"));
    assert!(action.get("diagnostics").arr().iter().any(|x| x.get("message") == d.get("message")), "the action names its diagnostic");
    apply_uris(action.get("edit"), &mut texts);
    for (u, t) in &texts {
        h.change(u, t);
    }
    for (u, t) in &texts {
        let after = h.diagnostics(u);
        assert!(after.is_empty(), "after `{title}`, {u} has diagnostics: {after:?}\n{t}");
    }
    texts
}

const FIX_MAIN: &str = "file:///kl-fix/main.kl";

fn fix1(text: &str, problem: &str, title: &str) -> String {
    quick_fix(&[(FIX_MAIN, text)], FIX_MAIN, problem, title, Target::X86_64Linux).remove(0).1
}

fn quick_fix_let_to_var() {
    let t = fix1("fn main() {\n    let x = 1;\n    x = 2;\n    print(x);\n}\n", "cannot assign to `x`", "declare `x` with `var`");
    assert!(t.contains("    var x = 1;"), "{t}");
    let t = fix1("fn main() {\n    let xs: [dyn]i64 = [];\n    append(&xs, 1);\n    print(xs);\n    free(xs);\n}\n", "cannot append to `xs`", "with `var`");
    assert!(t.contains("var xs: [dyn]i64"), "{t}");
}

/// Milestone A (plan §27.6, AD10): the escape warning's two fixes, applied,
/// leave a program without the warning; none where the local may not hold
/// its value there, or the block gives a value.
fn quick_fix_escape() {
    let prog = "fn main() {\n    let buf = format(\"x\");\n    let p = buf[..] as []raw u8;\n}\n";
    let t = fix1(prog, "freeing the memory a raw pointer was made from", "insert `forget(buf);`");
    assert!(t.contains("    let p = buf[..] as []raw u8;\n    forget(buf);\n}"), "{t}");
    let t = fix1(prog, "freeing the memory a raw pointer was made from", "insert `drop(buf);`");
    assert!(t.contains("    drop(buf);\n}"), "{t}");
    let ret = "fn f(c: bool) -> i64 {\n    let buf = format(\"x\");\n    let p = buf[..] as []raw u8;\n    if c {\n        return 1;\n    }\n    forget(buf);\n    2\n}\n\nfn main() {\n    print(f(true));\n}\n";
    let t = fix1(ret, "freeing the memory a raw pointer was made from", "insert `forget(buf);`");
    assert!(t.contains("        forget(buf);\n        return 1;"), "{t}");
    // None: moved on some paths before the block's end.
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, "fn eat(s: String) {}\n\nfn main() {\n    let buf = format(\"x\");\n    let p = buf[..] as []raw u8;\n    if p.len > 5 {\n        eat(buf);\n    }\n}\n");
    let d = h.diagnostics(FIX_MAIN).into_iter().find(|d| d.get("message").str().is_some_and(|m| m.contains("raw pointer was made from"))).expect("the warning");
    let params = obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))])), ("range", d.get("range").clone()), ("context", obj(vec![("diagnostics", Json::Arr(vec![d.clone()])), ("only", Json::Arr(vec![s("quickfix")]))]))]);
    let actions = h.request("textDocument/codeAction", params).unwrap();
    assert!(!actions.arr().iter().any(|a| a.get("title").str().is_some_and(|t| t.contains("forget("))), "{actions}");
}

/// Completion of `#[allow(all_zero_drop)]` (milestone A, plan §27.10; the
/// tools review's MINOR 9): after `#[`, and its lint inside `#[allow(`.
fn completion_allow_all_zero_drop() {
    for (text, pos, want) in [
        ("#[\nstruct T { n: i64 }\n", (0, 2), "\"label\":\"allow(all_zero_drop)\""),
        ("#[al\nstruct T { n: i64 }\n", (0, 4), "\"label\":\"allow(all_zero_drop)\""),
        ("#[allow(\nstruct T { n: i64 }\n", (0, 8), "\"label\":\"all_zero_drop\""),
        ("#[allow(all\nstruct T { n: i64 }\n", (0, 11), "\"label\":\"all_zero_drop\""),
    ] {
        let mut h = Harness::new(Target::X86_64Linux);
        h.open(FIX_MAIN, text);
        let c = h.request("textDocument/completion", at(FIX_MAIN, pos)).unwrap().to_string();
        assert!(c.contains(want), "{text}: {c}");
        assert!(!c.contains("\"label\":\"print\""), "{text}: {c}");
    }
}

/// Every escape fix (`forget(x);`, `drop(x);`), each applied alone, over
/// the escape warning's tests (the tools review's MINOR 1): the program
/// then has that warning fewer and no diagnostic it didn't have, so it
/// still compiles. The number offered in each is pinned:
/// tests/lsp/escape_fixes.kl says where they are, and where not.
fn quick_fix_escape_applied() {
    let root = crate::repo();
    let cases = [("tests/lsp/escape_fixes.kl", 12), ("tests/fail/autodrop_escape.kl", 26)];
    let messages = |h: &mut Harness, uri: &str| -> Vec<String> {
        let mut m: Vec<String> = h.diagnostics(uri).iter().map(|d| d.get("message").str().unwrap().to_string()).collect();
        m.sort();
        m
    };
    for (file, want) in cases {
        let path = root.join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        let uri = format!("file://{}", path.display());
        let mut h = Harness::new(Target::X86_64Linux);
        h.open(&uri, &text);
        let before = messages(&mut h, &uri);
        let mut fixes: Vec<(String, Json)> = Vec::new();
        for d in h.diagnostics(&uri) {
            let params = obj(vec![("textDocument", obj(vec![("uri", s(&uri))])), ("range", d.get("range").clone()), ("context", obj(vec![("diagnostics", Json::Arr(vec![d.clone()])), ("only", Json::Arr(vec![s("quickfix")]))]))]);
            for a in h.request("textDocument/codeAction", params).unwrap().arr() {
                let title = a.get("title").str().unwrap_or("").to_string();
                if (title.contains("forget(") || title.contains("drop(")) && !fixes.iter().any(|(_, e)| e.to_string() == a.get("edit").to_string()) {
                    fixes.push((title, a.get("edit").clone()));
                }
            }
        }
        assert_eq!(fixes.len(), want, "{file}: {:?}", fixes.iter().map(|(t, e)| format!("{t}: {e}")).collect::<Vec<_>>());
        for (title, edit) in fixes {
            let mut texts = vec![(uri.clone(), text.clone())];
            apply_uris(&edit, &mut texts);
            let mut h2 = Harness::new(Target::X86_64Linux);
            h2.open(&uri, &texts[0].1);
            let after = messages(&mut h2, &uri);
            let mut left = before.clone();
            for m in &after {
                let k = left.iter().position(|x| x == m).unwrap_or_else(|| panic!("{file}: `{title}` gives a new diagnostic: {m}\n{}", texts[0].1));
                left.remove(k);
            }
            assert_eq!(left.len(), 1, "{file}: `{title}` should remove one warning: {left:?}\n{}", texts[0].1);
            assert!(left[0].contains("a raw pointer was made from"), "{file}: `{title}` removes {left:?}");
        }
    }
}

/// Milestone A (plan §27.10, AD17): hover on a local that owns says where
/// it is dropped, or that it is moved on every path; `forget` has hover,
/// signature help and completion as `drop` has.
fn hover_drops_and_forget() {
    let text = "fn f(c: bool) -> String {\n    let a = format(\"a\");\n    let b = format(\"b\");\n    if c {\n        return b;\n    }\n    forget(a);\n    b\n}\n\nfn main() {\n    print(f(true));\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    let hover = |h: &mut Harness, line: usize, col: usize| h.request("textDocument/hover", at(FIX_MAIN, (line, col))).unwrap().to_string();
    let a = hover(&mut h, 1, 8);
    assert!(a.contains("dropped at the `return` on line 5"), "{a}");
    let b = hover(&mut h, 2, 8);
    assert!(b.contains("moved on every path: never dropped automatically"), "{b}");
    let fg = hover(&mut h, 6, 6);
    assert!(fg.contains("forget(x: T)") && fg.contains("never dropped"), "{fg}");
    let sig = h.request("textDocument/signatureHelp", at(FIX_MAIN, (6, 11))).unwrap().to_string();
    assert!(sig.contains("forget(x: T)"), "{sig}");
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, "fn main() {\n    forg\n}\n");
    let c = h.request("textDocument/completion", at(FIX_MAIN, (1, 8))).unwrap().to_string();
    assert!(c.contains("\"label\":\"forget\""), "{c}");
    // The names a `let` pattern and a `let ... else` bind are dropped at
    // their block's end (the tools review's MINOR 3); `if let` and `while
    // let` bindings at the end of what they guard.
    let text = "fn get(c: bool) -> Option<String> {\n    if c { Some(format(\"x\")) } else { None }\n}\n\nstruct P { a: String, b: String }\n\nfn main() {\n    let (a, _) = (format(\"1\"), format(\"2\"));\n    let (b, c) = (format(\"3\"), format(\"4\"));\n    let Some(t) = get(true) else {\n        return;\n    };\n    let P { a: pa, b: pb } = P { a: format(\"a\"), b: format(\"b\") };\n    if let Some(s) = get(true) {\n        print(s);\n    }\n    var n = 0;\n    while let Some(w) = get(n < 2) {\n        n += 1;\n        print(w);\n    }\n    print(a, b, c, t, pa, pb);\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    for (line, col) in [(7, 9), (8, 9), (8, 12), (9, 13), (12, 15), (12, 22), (21, 10)] {
        let t = hover(&mut h, line, col);
        assert!(t.contains("dropped at the end of its block (line 23)"), "{line}:{col}: {t}");
    }
    let t = hover(&mut h, 13, 16);
    assert!(t.contains("dropped at the end of its `if let` block"), "{t}");
    let t = hover(&mut h, 17, 19);
    assert!(t.contains("dropped at the end of its `while let` body"), "{t}");
}

/// U's warning for `free` of a box of a `T` has the use-after-move error's
/// fix, `T: Copy` (the review's N1), and `drop` for `free` (milestone X).
/// (D23's other warnings and their `drop(x);` fixes went with milestone A,
/// AD19.)
fn quick_fix_drop_warning_copy() {
    let t = fix1("fn gone<T: Clone>(b: box T) {\n    free(b);\n}\n\nfn main() {\n    gone(alloc(i64));\n}\n", "frees the box", "add the bound `T: Copy`");
    assert!(t.contains("fn gone<T: Clone + Copy>(b: box T)"), "{t}");
    let t = fix1("fn gone<T>(b: box T) {\n    free(b);\n}\n\nfn main() {\n    gone(alloc(i64));\n}\n", "frees the box", "use `drop`");
    assert!(t.contains("    drop(b);\n"), "{t}");
}

/// Every fix with `drop` in its title (milestone X's review), each applied
/// alone, over the drop warning's tests: the program then has one warning
/// fewer and no diagnostic it didn't have (so a program that compiled
/// still does). The number offered in each is pinned. (Since milestone A
/// only U's `free` warning offers one, AD19.)
fn quick_fix_drop_warning_applied() {
    let root = crate::repo();
    let cases = [
        ("tests/run/generics_drop.kl", 0),
        ("tests/fail/generics_drop_take.kl", 1),
        ("tests/fail/review5_g4.kl", 0),
        ("tests/fail/review5_g5.kl", 0),
        ("tests/fail/traits_review_b_own_drop.kl", 0),
    ];
    let messages = |h: &mut Harness, uri: &str| -> Vec<String> {
        let mut m: Vec<String> = h.diagnostics(uri).iter().map(|d| d.get("message").str().unwrap().to_string()).collect();
        m.sort();
        m
    };
    for (file, want) in cases {
        let path = root.join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        let uri = format!("file://{}", path.display());
        let mut h = Harness::new(Target::X86_64Linux);
        h.open(&uri, &text);
        let before = messages(&mut h, &uri);
        // The fixes, each once (a code action answers for every
        // diagnostic at its range).
        let mut fixes: Vec<(String, Json)> = Vec::new();
        for d in h.diagnostics(&uri) {
            let params = obj(vec![("textDocument", obj(vec![("uri", s(&uri))])), ("range", d.get("range").clone()), ("context", obj(vec![("diagnostics", Json::Arr(vec![d.clone()])), ("only", Json::Arr(vec![s("quickfix")]))]))]);
            for a in h.request("textDocument/codeAction", params).unwrap().arr() {
                let title = a.get("title").str().unwrap_or("").to_string();
                if title.contains("drop") && !fixes.iter().any(|(_, e)| e.to_string() == a.get("edit").to_string()) {
                    fixes.push((title, a.get("edit").clone()));
                }
            }
        }
        assert_eq!(fixes.len(), want, "{file}: {:?}", fixes.iter().map(|(t, e)| format!("{t}: {e}")).collect::<Vec<_>>());
        for (title, edit) in fixes {
            let mut texts = vec![(uri.clone(), text.clone())];
            apply_uris(&edit, &mut texts);
            let mut h2 = Harness::new(Target::X86_64Linux);
            h2.open(&uri, &texts[0].1);
            let after = messages(&mut h2, &uri);
            let mut left = before.clone();
            for m in &after {
                let k = left.iter().position(|x| x == m).unwrap_or_else(|| panic!("{file}: `{title}` gives a new diagnostic: {m}\n{}", texts[0].1));
                left.remove(k);
            }
            assert!(!left.is_empty(), "{file}: `{title}` leaves every warning\n{}", texts[0].1);
        }
    }
}

/// `Self.clone` in an `impl<T>` whose `T` lacks `Clone` (the review's
/// verification, N3): U's fix adds the bound.
fn quick_fix_self_trait_fn_bound() {
    let t = fix1(
        "struct S<T> { v: T }\n\nimpl<T> S<T> {\n    fn dup(self) -> S<T> {\n        let c: fn(*const Self) -> Self = Self.clone;\n        c(self)\n    }\n}\n\nfn main() {\n    let s = S { v: 1 };\n    print(s.dup().v);\n}\n",
        "isn't `Clone`, which `S<T>.clone` needs",
        "add the bound",
    );
    assert!(t.contains("impl<T: Clone> S<T> {"), "{t}");
}

/// An f64 constant called as a function (milestone Q2): the `()` removed.
fn quick_fix_f64_constant_called() {
    let t = fix1("fn main() {\n    let t = f64.TAU();\n    print(t);\n}\n", "`f64.TAU` is a constant", "remove the `()`");
    assert!(t.contains("let t = f64.TAU;"), "{t}");
}

/// A variadic C function declared without `...` (milestone Q2): `, ...`
/// added after the named parameters.
fn quick_fix_variadic_dots() {
    let t = fix1("extern fn printf(fmt: *const u8) -> i32;\n\nfn main() {}\n", "`printf` is a variadic C function", "add `, ...`");
    assert!(t.contains("extern fn printf(fmt: *const u8, ...) -> i32;"), "{t}");
}

/// A range pattern's bound in parentheses, and Rust's old `a...b` (the
/// review of Q2, N3): the parentheses removed, `...` made `..=`.
fn quick_fix_range_pattern_bounds() {
    let t = fix1("fn main() {\n    let n = 5;\n    match n {\n        0..=(9) => {}\n        _ => {}\n    }\n}\n", "can't be in parentheses", "remove the parentheses");
    assert!(t.contains("        0..=9 => {}"), "{t}");
    let t = fix1("fn main() {\n    let n = 5;\n    match n {\n        0...9 => {}\n        _ => {}\n    }\n}\n", "range patterns are written `..=`", "write `..=`");
    assert!(t.contains("        0..=9 => {}"), "{t}");
}

fn quick_fix_unsafe_call() {
    let t = fix1("extern fn abs(x: i32) -> i32;\n\nfn main() {\n    let n = abs(-3);\n    print(n);\n}\n", "needs an `unsafe` block", "wrap the call in `unsafe { }`");
    assert!(t.contains("let n = unsafe { abs(-3) };"), "{t}");
    let t = fix1(
        "struct P { x: i64 }\n\nimpl P {\n    /// Needs care.\n    unsafe fn risky(self) -> i64 {\n        self.x\n    }\n}\n\nfn main() {\n    let p = P { x: 1 };\n    print(p.risky());\n}\n",
        "calling the unsafe fn `P.risky`",
        "wrap the call",
    );
    assert!(t.contains("print(unsafe { p.risky() });"), "{t}");
}

fn quick_fix_unsafe_call_before_a_postfix() {
    // At a statement's start and in an expression (the review's r04).
    let prog = "struct P { x: i64 }\n\nimpl P {\n    fn show(self) {\n        print(self.x, \"\\n\");\n    }\n}\n\nextern fn mk() -> P;\n\nfn main() {\n    mk().show();\n}\n";
    let t = fix1(prog, "needs an `unsafe` block", "wrap the call");
    assert!(t.contains("    (unsafe { mk() }).show();"), "{t}");
    let t = fix1(&prog.replace("    mk().show();", "    let q = mk().x;\n    print(q);"), "needs an `unsafe` block", "wrap the call");
    assert!(t.contains("    let q = (unsafe { mk() }).x;"), "{t}");
}

fn quick_fix_no_shared_for_a_struct() {
    // R2: a struct may be `shared` (its uses in `main` then need `critical`), so the fix is
    // offered; a struct with an owner in it may not, so it isn't (the review's r05).
    for (field, value, offered) in [("i64", "0", true), ("String", "[]", false)] {
        let mut h = Harness::new(Target::KlausscpuNone);
        let prog = format!("struct P {{ a: i64, b: {field} }}\n\nvar pt: P = P {{ a: 0, b: {value} }};\n\nevery 10 ms {{\n    pt.a += 1;\n}}\n\nfn main() {{\n    print(pt.a, \"\\n\");\n}}\n");
        h.open(FIX_MAIN, &prog);
        let d = h.diagnostics(FIX_MAIN);
        assert!(d.iter().any(|d| d.get("message").str().is_some_and(|m| m.contains("must be `shared`"))), "{d:?}");
        let actions = h.request("textDocument/codeAction", all_of(FIX_MAIN)).unwrap();
        assert_eq!(actions.to_string().contains("declare `pt` `shared var`"), offered, "{actions}");
    }
}

/// A codeAction request over the first 100 lines.
fn all_of(uri: &str) -> Json {
    obj(vec![
        ("textDocument", obj(vec![("uri", s(uri))])),
        ("range", obj(vec![("start", obj(vec![("line", n(0)), ("character", n(0))])), ("end", obj(vec![("line", n(100)), ("character", n(0))]))])),
        ("context", obj(vec![("diagnostics", Json::Arr(Vec::new()))])),
    ])
}

fn quick_fix_unneeded_unsafe() {
    let t = fix1("fn main() {\n    unsafe { print(1); }\n}\n", "does nothing that needs it", "remove `unsafe`");
    assert!(t.contains("    { print(1); }"), "{t}");
}

fn quick_fix_option_variant_bare() {
    let t = fix1("fn main() {\n    let o: Option<i64> = Option.Some(3);\n    print(o);\n}\n", "`Option` is a type, not a value", "write `Some` without `Option.`");
    assert!(t.contains("= Some(3);"), "{t}");
    let t = fix1(
        "fn main() {\n    let o: Option<i64> = None;\n    match o {\n        Option.None => print(0),\n        Some(v) => print(v),\n    }\n}\n",
        "its variants are written bare",
        "write `None` without `Option.`",
    );
    assert!(t.contains("        None => print(0),"), "{t}");
}

fn quick_fix_shared() {
    let t = fix1("var count: i64 = 0;\n\nevery 10 ms {\n    count += 1;\n}\n\nfn main() {\n    print(count);\n}\n", "must be `shared`", "declare `count` `shared var`");
    assert!(t.starts_with("shared var count: i64 = 0;"), "{t}");
    let t = fix1("shared let K: i64 = 1;\n\nfn main() {\n    print(K);\n}\n", "needs no `shared`", "remove `shared`");
    assert!(t.starts_with("let K: i64 = 1;"), "{t}");
}

fn quick_fix_did_you_mean() {
    let t = fix1("fn main() {\n    let count = 1;\n    print(cuont);\n}\n", "unknown name `cuont`", "change `cuont` to `count`");
    assert!(t.contains("print(count);"), "{t}");
    let t = fix1("struct P { width: i64 }\n\nfn main() {\n    let p = P { width: 1 };\n    print(p.widht);\n}\n", "has no field `widht`", "change `widht` to `width`");
    assert!(t.contains("p.width"), "{t}");
    let t = fix1("struct P { width: i64 }\n\nfn main() {\n    let p = P { wdith: 1 };\n    print(p.width);\n}\n", "has no field `wdith`", "to `width`");
    assert!(t.contains("P { width: 1 }"), "{t}");
    let t = fix1("enum Mode { Slow, Fast }\n\nfn main() {\n    let m = Mode.Fsat;\n    print(m);\n}\n", "has no variant `Fsat`", "to `Fast`");
    assert!(t.contains("Mode.Fast;"), "{t}");
    let t = fix1(
        "struct P { x: i64 }\n\nimpl P {\n    fn double(self) -> i64 {\n        2 * self.x\n    }\n}\n\nfn main() {\n    let p = P { x: 1 };\n    print(p.doubel());\n}\n",
        "has no method `doubel`",
        "to `double`",
    );
    assert!(t.contains("p.double()"), "{t}");
    let t = fix1("struct Point { x: i64 }\n\nfn main() {\n    let p: Pointt = Point { x: 1 };\n    print(p);\n}\n", "unknown type `Pointt`", "to `Point`");
    assert!(t.contains("let p: Point ="), "{t}");
    let t = fix1("use text;\n\nfn main() {\n    let r = text.prase_int(\"3\");\n    print(r);\n}\n", "has no item `prase_int`", "to `parse_int`");
    assert!(t.contains("text.parse_int("), "{t}");
}

fn quick_fix_add_use() {
    let t = fix1("/// The program.\nfn main() {\n    let r = text.parse_int(\"3\");\n    print(r);\n}\n", "unknown name `text`", "add `use text;`");
    assert!(t.starts_with("use text;\n\n/// The program.\nfn main"), "{t}");
    let t = fix1("use os;\n\nfn main() {\n    let e: text.ParseError = text.ParseError.Empty;\n    print(e);\n}\n", "doesn't use a module `text`", "add `use text;`");
    assert!(t.starts_with("use os;\nuse text;\n"), "{t}");
}

fn quick_fix_add_use_carefully() {
    // Not where `fmt` already names a local (the review's r07).
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, "fn a() -> i64 {\n    let fmt = 1;\n    fmt\n}\n\nfn main() {\n    print(a(), fmt.hex(5), \"\\n\");\n}\n");
    let actions = h.request("textDocument/codeAction", all_of(FIX_MAIN)).unwrap();
    assert!(!actions.to_string().contains("use fmt;"), "{actions}");
    // Not inside a block comment that ends on the first item's line.
    let t = fix1("/* a block\n   comment */ fn main() {\n    print(text.parse_int(\"3\"));\n}\n", "unknown name `text`", "add `use text;`");
    assert!(t.starts_with("/* a block\n   comment */ use text;\n\nfn main()"), "{t}");
    // After the last `use`, even with a comment after it.
    let t = fix1("use os; /* a comment\n   on two lines */\n\nfn main() {\n    print(text.parse_int(\"3\"));\n}\n", "unknown name `text`", "add `use text;`");
    assert!(t.starts_with("use os;\nuse text; /* a comment"), "{t}");
}

fn quick_fix_no_pub_with_a_private_type() {
    // The review's r06: `pub fn mk() -> S` with S private would be an error.
    let m = "file:///kl-fix/util.kl";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, "use util;\n\nfn main() {\n    let s = util.mk();\n}\n");
    h.open(m, "struct S { a: i64 }\n\nfn mk() -> S {\n    S { a: 1 }\n}\n");
    let actions = h.request("textDocument/codeAction", all_of(FIX_MAIN)).unwrap();
    assert!(!actions.to_string().contains("make `mk` `pub`"), "{actions}");
    // With S pub, `pub` on mk is offered.
    h.change(m, "pub struct S { a: i64 }\n\nfn mk() -> S {\n    S { a: 1 }\n}\n");
    let actions = h.request("textDocument/codeAction", all_of(FIX_MAIN)).unwrap();
    assert!(actions.to_string().contains("make `mk` `pub`"), "{actions}");
}

fn quick_fix_module_items() {
    let m = "file:///kl-fix/shapes.kl";
    let shapes = "/// Twice.\npub fn twice(n: i64) -> i64 {\n    2 * n\n}\n\nfn half(n: i64) -> i64 {\n    n / 2\n}\n";
    // A module's item not brought in: written qualified.
    let prog = "use shapes;\n\nfn main() {\n    print(twice(2));\n}\n";
    let out = quick_fix(&[(FIX_MAIN, prog), (m, shapes)], FIX_MAIN, "unknown function `twice`", "write `shapes.twice`", Target::X86_64Linux);
    assert!(out[0].1.contains("print(shapes.twice(2));"), "{}", out[0].1);
    // A private item of another module: `pub` added in the module's file.
    let prog = "use shapes;\n\nfn main() {\n    print(shapes.half(4));\n}\n";
    let out = quick_fix(&[(FIX_MAIN, prog), (m, shapes)], FIX_MAIN, "is private to module `shapes`", "make `half` `pub`", Target::X86_64Linux);
    assert!(out[1].1.contains("\npub fn half(n: i64)"), "{}", out[1].1);
    // `pub` before an `extern fn`.
    let cmod = "/// C's absolute value.\nextern fn labs(x: i64) -> i64;\n";
    let prog = "use shapes;\n\nfn main() {\n    print(unsafe { shapes.labs(-2) });\n}\n";
    let out = quick_fix(&[(FIX_MAIN, prog), (m, cmod)], FIX_MAIN, "is private to module `shapes`", "make `labs` `pub`", Target::X86_64Linux);
    assert!(out[1].1.contains("\npub extern fn labs("), "{}", out[1].1);
    // A fix offered on a module's document, in the program's context.
    let broken = "pub fn twice(n: i64) -> i64 {\n    let k = 2;\n    k = 3;\n    k * n\n}\n";
    let prog = "use shapes;\n\nfn main() {\n    print(shapes.twice(2));\n}\n";
    let out = quick_fix(&[(FIX_MAIN, prog), (m, broken)], m, "cannot assign to `k`", "declare `k` with `var`", Target::X86_64Linux);
    assert!(out[1].1.contains("    var k = 2;"), "{}", out[1].1);
}

fn quick_fix_c_words() {
    let t = fix1("unsafe extern fn abs(x: i32) -> i32;\n\nfn main() {\n    print(unsafe { abs(-1) });\n}\n", "can't go with `extern`", "remove `unsafe`");
    assert!(t.starts_with("extern fn abs"), "{t}");
    let t = fix1("export fn main() {\n    print(1);\n}\n", "`main` can't be an `export fn`", "remove `export`");
    assert!(t.starts_with("fn main() {"), "{t}");
}

fn quick_fix_none_for_library() {
    // A fix that would change klc's library is never offered.
    let mut h = Harness::new(Target::X86_64Linux);
    let prog = "use text;\n\nfn main() {\n    print(text.no_such_thing);\n}\n";
    h.open(FIX_MAIN, prog);
    let params = obj(vec![
        ("textDocument", obj(vec![("uri", s(FIX_MAIN))])),
        ("range", obj(vec![("start", obj(vec![("line", n(0)), ("character", n(0))])), ("end", obj(vec![("line", n(9)), ("character", n(0))]))])),
        ("context", obj(vec![("diagnostics", Json::Arr(Vec::new()))])),
    ]);
    let actions = h.request("textDocument/codeAction", params).unwrap();
    assert!(actions.arr().iter().all(|a| !a.get("edit").to_string().contains("klc/lib")), "{actions}");
}

// ---- "did you mean" (the review's r08 and r09) -------------------------------------

/// The rendered diagnostics of a program of `files` (name and text; the
/// first is the program) for x86_64: `klc check`'s (the original rendered
/// the front end's in process), in a scratch directory.
fn messages_of(files: &[(&str, &str)]) -> String {
    let dir = scratch_dir("dym");
    for (n, t) in files {
        std::fs::write(dir.join(n), t).unwrap();
    }
    let o = Command::new(KLC).args(["check", "--target", "x86_64-linux", files[0].0]).current_dir(&dir).output().expect("can't run klc check");
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn did_you_mean_fits_the_place() {
    let util = "pub struct S { a: i64 }\nimpl S {\n    pub fn new() -> S { S { a: 1 } }\n    fn get(self) -> i64 { self.a }\n    pub fn got(self) -> i64 { self.a }\n}\npub fn h() -> i64 { 3 }\n";
    // A private method of another module isn't suggested; a public one is.
    let m = messages_of(&[("main.kl", "use util;\nfn main() {\n    let s = util.S.new();\n    print(s.gett(), s.gott(), \"\\n\");\n}\n"), ("util.kl", util)]);
    assert!(m.contains("did you mean `got`?") && !m.contains("`get`?"), "{m}");
    // A module only before a `.`; never a built-in function or a module as a value.
    let m = messages_of(&[("main.kl", "use util;\nfn main() {\n    let x = utill;\n    let f = prin;\n}\n"), ("util.kl", util)]);
    assert!(!m.contains("did you mean"), "{m}");
    let m = messages_of(&[("main.kl", "use util;\nfn main() {\n    print(utill.h());\n}\n"), ("util.kl", util)]);
    assert!(m.contains("did you mean `util`?"), "{m}");
    // A constant's value: only constants.
    let m = messages_of(&[("main.kl", "var counter = 1;\nlet MAXIMUM = 3;\nlet LIMIT = countr + MAXIMUN;\nfn main() {}\n")]);
    assert!(!m.contains("`counter`?") && m.contains("did you mean `MAXIMUM`?"), "{m}");
    // An extern or unsafe fn isn't a value; a call may name one.
    let m = messages_of(&[("main.kl", "extern fn labs(x: i64) -> i64;\nfn main() {\n    let f = lab;\n    let n = unsafe { lbas(1) };\n}\n")]);
    assert!(m.matches("did you mean `labs`?").count() == 1, "{m}");
    // A swap comes first; two letters get only a difference of case.
    let m = messages_of(&[("main.kl", "fn main() {\n    let x: i46 = 3;\n    let xy = 1;\n    print(xz, XY);\n}\n")]);
    assert!(m.contains("did you mean `i64`?") && m.contains("did you mean `xy`?") && m.matches("did you mean").count() == 2, "{m}");
}

fn did_you_mean_is_linear() {
    let n = 3000;
    let text: String = (0..n).map(|i| format!("fn function_number_{i}(a: i64) -> i64 {{ a + unknown_value_{i} }}\n")).collect::<String>() + "fn main() {}\n";
    let t0 = std::time::Instant::now();
    let m = messages_of(&[("main.kl", &text)]);
    let took = t0.elapsed();
    // (The first 100 are shown; every one is worked out.)
    let all = m.contains(&format!("... and {} more errors, not shown\n", n - 100)) && m.contains(&format!("{n} errors found"));
    assert!(m.matches("unknown name").count() == 100 && all, "{}", &m[..m.len().min(500)]);
    // 7 s in a release build before the fix; about 0.3 s after.
    assert!(took.as_secs_f64() < 20.0, "{n} unknown names took {took:?}");
}

// ---- the review's rename cases --------------------------------------------------------

/// A directory under the suite's scratch directory holding `files` (made
/// afresh; the original's was under target/).
fn scratch(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = scratch_dir(name);
    for (n, t) in files {
        std::fs::write(dir.join(n), t).unwrap();
    }
    dir
}

fn uri_in(dir: &Path, name: &str) -> String {
    path_to_uri(&dir.join(name).to_string_lossy())
}

/// Rename the `nth` `needle` (at its start plus `delta`) of `text`, open as `uri`.
fn rename_in(h: &mut Harness, uri: &str, text: &str, needle: &str, delta: usize, new: &str) -> Result<Json, String> {
    let off = text.find(needle).unwrap_or_else(|| panic!("no {needle}")) + delta;
    h.request("textDocument/rename", rename_params(uri, lc(text, off), new))
}

/// The names of the files a WorkspaceEdit's `changes` edit, sorted.
fn edited(edit: &Json) -> Vec<String> {
    let Json::Obj(c) = edit.get("changes") else { return Vec::new() };
    let mut v: Vec<String> = c.iter().map(|(u, _)| u.rsplit('/').next().unwrap().to_string()).collect();
    v.sort();
    v
}

fn rename_reaches_every_user_of_a_module() {
    // The review's r01: main uses other, which uses util; lone uses util
    // and no program uses lone; note doesn't use it.
    let dir = scratch(
        "users",
        &[
            ("main.kl", "use other;\n\nfn main() {\n    print(other.g(), \"\\n\");\n}\n"),
            ("other.kl", "use util;\n\npub fn g() -> i64 {\n    util.helper() + 1\n}\n"),
            ("util.kl", "pub fn helper() -> i64 {\n    41\n}\n"),
            ("lone.kl", "use util;\n\npub fn twice() -> i64 {\n    2 * util.helper()\n}\n"),
            ("note.kl", "// helper and util, in a comment only\npub fn x() -> i64 {\n    1\n}\n"),
        ],
    );
    let util = std::fs::read_to_string(dir.join("util.kl")).unwrap();
    let mut h = Harness::new(Target::X86_64Linux);
    let uu = uri_in(&dir, "util.kl");
    h.open(&uu, &util);
    let e = rename_in(&mut h, &uu, &util, "helper", 0, "assist").unwrap();
    assert_eq!(edited(&e), ["lone.kl", "other.kl", "util.kl"], "{e}");
    let mut texts = HashMap::new();
    apply(&e, &mut texts);
    assert!(ir(&dir.join("main.kl"), &texts, Target::X86_64Linux).is_ok());
    // The review's r03: an open document is read from its editor, also
    // when it has no `fn main` there; the edit fits its text.
    let buffer = "// two new\n// lines\nuse util;\n\npub fn g() -> i64 {\n    util.helper() + 1\n}\n";
    let ou = uri_in(&dir, "other.kl");
    h.open(&ou, buffer);
    let e = rename_in(&mut h, &uu, &util, "helper", 0, "assist").unwrap();
    let mut texts = vec![(ou.clone(), buffer.to_string()), (uu.clone(), util.clone()), (uri_in(&dir, "lone.kl"), std::fs::read_to_string(dir.join("lone.kl")).unwrap())];
    apply_uris(&e, &mut texts);
    assert!(texts[0].1.contains("    util.assist() + 1\n") && texts[0].1.starts_with("// two new"), "{}", texts[0].1);
    // A module that mentions util but doesn't parse: refused, named.
    std::fs::write(dir.join("broken.kl"), "// will use util\nfn f( {\n").unwrap();
    let r = rename_in(&mut h, &uu, &util, "helper", 0, "assist");
    assert!(r.as_ref().is_err_and(|m| m.contains("broken.kl mentions `util` and has a syntax error")), "{r:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn rename_refuses_a_directory_too_big_to_scan() {
    let mut files: Vec<(String, String)> = (0..401).map(|i| (format!("f{i}.kl"), format!("pub fn f{i}() {{}}\n"))).collect();
    files.push(("util.kl".into(), "pub fn helper() -> i64 {\n    1\n}\n".into()));
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let dir = scratch("big", &refs);
    let util = std::fs::read_to_string(dir.join("util.kl")).unwrap();
    let mut h = Harness::new(Target::X86_64Linux);
    let uu = uri_in(&dir, "util.kl");
    h.open(&uu, &util);
    let r = rename_in(&mut h, &uu, &util, "helper", 0, "assist");
    assert!(r.as_ref().is_err_and(|m| m.contains("has more than 400 .kl files")), "{r:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn rename_refuses_names_in_unchecked_code() {
    // The review's r02: uses the checker skips after an error.
    for (text, at) in [
        ("var gx = 1;\nstruct Point { a: i64 }\nimpl Pointt {\n    fn f(self) -> i64 { gx }\n}\nfn main() {\n    print(gx);\n}\n", "main.kl:4:25 isn't checked because of an error at main.kl:3:6 (unknown type `Pointt`)"),
        ("var gx = 1;\nlet K: i64 = gx * 2;\nfn main() {\n    print(gx, K);\n}\n", "main.kl:2:14 isn't checked because of an error"),
        ("var gx = 1;\nfn f() -> i64 { gx }\nfn f() -> i64 { gx + 1 }\nfn main() {\n    print(gx, f());\n}\n", "main.kl:3:17 isn't checked because of an error at main.kl:3:4 (function `f` is defined twice)"),
    ] {
        let mut h = Harness::new(Target::X86_64Linux);
        h.open(FIX_MAIN, text);
        let r = rename_in(&mut h, FIX_MAIN, text, "gx", 0, "gy");
        assert!(r.as_ref().is_err_and(|m| m.contains(at) && m.contains("fix that first")), "{r:?}");
    }
}

fn rename_never_captures_an_unknown_name() {
    // `gy` is unknown: renaming `gx` to it would make it mean `gx` (the
    // last check, `verify`, refuses).
    let text = "var gx = 1;\n\nfn main() {\n    print(gx);\n    print(gy);\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    let r = rename_in(&mut h, FIX_MAIN, text, "gx", 0, "gy");
    assert!(r.as_ref().is_err_and(|m| m.contains("would change what `gy` at main.kl:5:11 refers to: it is nothing (an unknown name)")), "{r:?}");
}

fn rename_to_a_longer_name_on_busy_lines() {
    let text = "fn main() {\n    let a = 1;\n    let b = a + a * a;\n    print(a, b, a);\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    let e = rename_in(&mut h, FIX_MAIN, text, "a = 1", 0, "alpha").unwrap();
    let mut texts = vec![(FIX_MAIN.to_string(), text.to_string())];
    apply_uris(&e, &mut texts);
    assert_eq!(texts[0].1, "fn main() {\n    let alpha = 1;\n    let b = alpha + alpha * alpha;\n    print(alpha, b, alpha);\n}\n");
    // And shorter.
    let e = rename_in(&mut h, FIX_MAIN, text, "b = a", 0, "").unwrap_err();
    assert!(e.contains("isn't a name"), "{e}");
}

fn rename_an_empty_impl() {
    // The review's 16: `impl P {}` is renamed with P.
    let text = "struct P { x: i64 }\n\nimpl P {}\n\nfn main() {\n    let p = P { x: 1 };\n    print(p.x);\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    let e = rename_in(&mut h, FIX_MAIN, text, "P {", 0, "Q").unwrap();
    let mut texts = vec![(FIX_MAIN.to_string(), text.to_string())];
    apply_uris(&e, &mut texts);
    assert!(texts[0].1.contains("impl Q {}") && texts[0].1.contains("struct Q {"), "{}", texts[0].1);
}

fn rename_requests_odd_places() {
    let mut h = Harness::new(Target::X86_64Linux);
    // The review's 13: a document that isn't open.
    let r = h.request("textDocument/rename", rename_params("file:///kl-nowhere/x.kl", (0, 0), "y"));
    assert_eq!(r, Err("the document isn't open".to_string()));
    // The review's 11: a `use m.{x}` entry; and documentChanges (12).
    h.request("initialize", obj(vec![("capabilities", obj(vec![("workspace", obj(vec![("workspaceEdit", obj(vec![("documentChanges", Json::Bool(true))]))]))]))])).unwrap();
    let (mu, uu) = ("file:///kl-imports/main.kl", "file:///kl-imports/util.kl");
    let main = "use util.{helper};\n\nfn main() {\n    print(helper(1), \"\\n\");\n}\n";
    h.open(mu, main);
    h.open(uu, "pub fn helper(x: i64) -> i64 {\n    x\n}\n");
    let p = h.request("textDocument/prepareRename", at(mu, lc(main, 11))).unwrap();
    assert_eq!(p.get("placeholder").str(), Some("helper"), "{p}");
    let e = h.request("textDocument/rename", rename_params(mu, lc(main, 11), "assist")).unwrap();
    let dc = e.get("documentChanges").arr();
    assert_eq!(dc.len(), 2, "{e}");
    for d in dc {
        assert_eq!(d.get("textDocument").get("version").num(), Some(1.0), "{e}");
    }
    assert!(e.to_string().contains(r#""newText":"assist""#));
}

fn open_documents_in_order_of_their_uris() {
    // KF11 (the SH6g review's MINOR 1): the open documents are taken in
    // order of their URIs, not in `docs`' HashMap order. Opened out of
    // order, six documents outside util's directory mention it and don't
    // parse: the first by URI is named.
    let mut h = Harness::new(Target::X86_64Linux);
    let (uu, util) = ("file:///kl-kf11/util.kl", "pub fn helper() -> i64 {\n    41\n}\n");
    h.open(uu, util);
    for i in [3, 1, 5, 0, 4, 2] {
        h.open(&format!("file:///kl-kf11-{i}/x{i}.kl"), "// uses util\nfn f( {\n");
    }
    let r = rename_in(&mut h, uu, util, "helper", 0, "assist");
    assert!(r.as_ref().is_err_and(|m| m.starts_with("/kl-kf11-0/x0.kl mentions `util` and has a syntax error")), "{r:?}");
    // One file open under two URIs (`.` in a path is no component): a
    // program's module is read from the first by URI, `./util.kl`.
    let (mu, main) = ("file:///kl-kf11/main.kl", "use util;\n\nfn main() {\n    let x: i64 = util.helper();\n    print(x);\n}\n");
    h.open(mu, main);
    h.open("file:///kl-kf11/./util.kl", "pub fn helper() -> bool {\n    true\n}\n");
    let d = Json::Arr(h.diagnostics(mu)).to_string();
    assert!(d.contains("bool"), "{d}");
    h.close("file:///kl-kf11/./util.kl");
    let d = h.diagnostics(mu);
    assert!(d.is_empty(), "{d:?}");
}

fn view_struct_owning_views_of_itself() {
    // KF15: a view struct holding an owner of views of its own type. Its
    // analysis asked of `*const R` whether it may be an owner's element,
    // which walks `R`'s fields and meets the owner, again for ever: both
    // servers overflowed their stacks (the generated session of probe
    // a8a0e2cbf5b0fce6, whose broken text, below, declares such an `R`).
    let mut h = Harness::new(Target::X86_64Linux);
    let uri = "file:///kl-kf15/main.kl";
    let text = "struct R<'a> { name: str, kids: [dyn]*const R }\n\nfn main() {\n    let a = R { name: \"a\", kids: [] };\n    var c = R { name: \"c\", kids: [] };\n    c.kids.push(&a);\n    print(c.kids.len, c.kids[0].name, \"\\n\");\n}\n";
    h.open(uri, text);
    let d = h.diagnostics(uri);
    assert!(d.is_empty(), "{d:?}");
    let hv = h.request("textDocument/hover", at(uri, (4, 8))).unwrap().to_string();
    assert!(hv.contains("R"), "{hv}");
    let c = h.request("textDocument/completion", at(uri, (5, 6))).unwrap().to_string();
    assert!(c.contains("\"label\":\"kids\""), "{c}");
    // The session's text: two declarations run together by an edit.
    let broken = "struct R<'a> { s: [dyn]*const R, wr: *[dyn]i64 }\nfn main str, w: *[dyn]i64 }\nstruct H<'a> { ro:() {\n    var v: [dyn]i64 = []; v.push(1);\n}\n";
    h.change(uri, broken);
    let d = Json::Arr(h.diagnostics(uri)).to_string();
    assert!(d.contains("expected `(`"), "{d}");
    let r = h.request("textDocument/codeAction", obj(vec![("textDocument", obj(vec![("uri", s(uri))])), ("range", obj(vec![("start", obj(vec![("line", n(0)), ("character", n(0))])), ("end", obj(vec![("line", n(5)), ("character", n(0))]))])), ("context", obj(vec![("diagnostics", Json::Arr(Vec::new()))]))]));
    assert!(r.is_ok(), "{r:?}");
    let hv = h.request("textDocument/hover", at(uri, (0, 8))).unwrap().to_string();
    assert!(hv.contains("R"), "{hv}");
}

/// The original: each definition of a program found again by its
/// declaration (rename's `same_def`, which finds a definition of one
/// analysis in another), and by no other kind of definition declared there.
/// Through the protocol: at every word of each sample program whose
/// definition is in the same document, a rename there and a rename at that
/// definition both are refused or make the same edits.
fn same_def_maps_each_definition() {
    let progs = rename_sample();
    let fails = std::sync::Mutex::new(Vec::new());
    let checked = std::sync::atomic::AtomicUsize::new(0);
    on_threads(progs.len(), |i| {
        let p = &progs[i];
        let text = std::fs::read_to_string(&p).unwrap();
        let mut h = Harness::new(Target::X86_64Linux);
        let uri = path_to_uri(&canonical(&p).unwrap().to_string_lossy());
        h.open(&uri, &text);
        let lines = Lines::new(&text);
        let b = text.as_bytes();
        let mut at_def: HashMap<(usize, usize), Result<Json, String>> = HashMap::new();
        for off in 0..b.len() {
            if !(b[off].is_ascii_alphabetic() || b[off] == b'_') || (off > 0 && is_ident(b[off - 1])) {
                continue;
            }
            let pos = lc(&text, off);
            let Ok(d) = h.request("textDocument/definition", at(&uri, pos)) else { continue };
            let d = if let Json::Arr(v) = &d { v.first().cloned().unwrap_or(Json::Null) } else { d };
            if d.get("uri").str() != Some(uri.as_str()) {
                continue;
            }
            let st = d.get("range").get("start");
            let dp = (st.get("line").num().unwrap() as usize, st.get("character").num().unwrap() as usize);
            let doff = lines.offset(&text, dp.0, dp.1);
            // (A called closure's definition is the closure, at its `|`: no name.)
            if b[doff] == b'|' {
                continue;
            }
            // (At `Self` rename refuses by design: "rename the type where it
            // is declared".)
            if doff == off || text[off..].starts_with("Self") && !text[off + 4..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
                continue;
            }
            let from_def = at_def.entry(dp).or_insert_with(|| h.request("textDocument/rename", rename_params(&uri, dp, "Kl_same_def"))).clone();
            let from_use = h.request("textDocument/rename", rename_params(&uri, pos, "Kl_same_def"));
            checked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let same = match (&from_use, &from_def) {
                (Ok(x), Ok(y)) => x == y,
                (Err(_), Err(_)) => true,
                _ => false,
            };
            if !same {
                fails.lock().unwrap().push(format!("{}:{}:{}, defined at {}:{}: rename there {from_use:?}, at the definition {from_def:?}", p.display(), pos.0 + 1, pos.1 + 1, dp.0 + 1, dp.1 + 1));
            }
        }
    });
    let (fails, checked) = (fails.into_inner().unwrap(), checked.into_inner());
    assert!(fails.is_empty(), "{} uses rename otherwise than their definitions:\n{}", fails.len(), fails.join("\n"));
    assert!(checked > 200, "only {checked} uses were checked");
}

// (declarations_are_unique, the original's check that no two definitions of
// the analysis's index share a declaration span, has no counterpart outside
// the server: dropped, see the h2 report.)

// ---- milestone I: the tools review's fixes (T4–T11, T21; plan §28.10) ----

/// The text of `text` at `needle` (its `nth` occurrence) plus `delta`, as a
/// position.
fn pos_of(text: &str, needle: &str, nth: usize, delta: usize) -> (usize, usize) {
    let mut from = 0;
    let mut at = 0;
    for _ in 0..=nth {
        at = from + text[from..].find(needle).unwrap_or_else(|| panic!("no {needle}"));
        from = at + 1;
    }
    lc(text, at + delta)
}

const GT_PROG: &str = "use ops;
use fixed;

/// My bounded trait.
trait Bounded {
    /// The least.
    let MIN: Self;
    /// An item type.
    type Item;
    fn get(self) -> Self.Item;
}

impl Bounded for u8 {
    let MIN: u8 = 0;
    type Item = i64;
    fn get(self) -> i64 { *self as i64 }
}

struct V { x: i64 }

impl V {
    /// Nothing.
    pub let ZERO: V = V { x: 0 };
}

impl ops.Add for V {
    type Output = V;
    fn add(self: Self, o: V) -> V { V { x: self.x + o.x } }
}

impl ops.AddAssign for V {
    fn add_assign(var self, o: V) { self.x = self.x + o.x; }
}

impl From<i16> for V {
    fn from(x: i16) -> V { V { x: x as i64 } }
}

struct Grid { cells: [4]i64 }

impl ops.Index<i64> for Grid {
    type Output = i64;
    fn index(self, i: i64) -> *const i64 { &self.cells[i] }
}

impl ops.IndexMut<i64> for Grid {
    fn index_mut(var self, i: i64) -> *i64 { &self.cells[i] }
}

trait Combine<Rhs = Self> {
    fn combine(self: Self, r: Rhs) -> i64;
}

enum E { A }
enum F { B(E) }
impl From<E> for F {
    fn from(e: E) -> F { F.B(e) }
}
fn fe() -> Result<i64, E> { Err(E.A) }
fn ff() -> Result<i64, F> {
    let v = fe()?;
    Ok(v)
}

fn sum<T: ops.Add<Output = T>>(a: T, b: T) -> T { a + b }
fn first<T: Bounded>(x: T) -> T.Item { x.get() }
fn least<T>(x: T) -> T where T: Bounded { T.MIN }

fn main() {
    let a = V { x: 1 };
    var b = a + a;
    b += V { x: 2 };
    let k: i16 = 3;
    let d: V = k.into();
    let m = <u8 as Bounded>.MIN;
    let z: u8 = 5;
    var g = Grid { cells: [1, 2, 3, 4] };
    g[1] = 7;
    let r = g[2];
    let f = fixed.Fixed.ONE + fixed.Fixed.ONE;
    print(b.x, d.x, m, first(z), sum(1, 2), f, r, V.ZERO.x, least(z), \"\\n\");
    let _ = ff();
}
";

fn gt_harness() -> Harness {
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, GT_PROG);
    let d = h.diagnostics(FIX_MAIN);
    assert!(d.is_empty(), "{d:?}");
    h
}

fn gt_hover(h: &mut Harness, needle: &str, nth: usize, delta: usize) -> String {
    h.request("textDocument/hover", at(FIX_MAIN, pos_of(GT_PROG, needle, nth, delta))).unwrap().get("contents").get("value").str().unwrap_or("").to_string()
}

fn gt_definition(h: &mut Harness, needle: &str, nth: usize, delta: usize) -> (usize, usize) {
    let r = h.request("textDocument/definition", at(FIX_MAIN, pos_of(GT_PROG, needle, nth, delta))).unwrap();
    let r = if let Json::Arr(v) = &r { v[0].clone() } else { r };
    let st = r.get("range").get("start");
    (st.get("line").num().unwrap() as usize, st.get("character").num().unwrap() as usize)
}

/// Hover and go to definition on milestone I's forms (the tools review's
/// T4, T5, T7, T8, T21; plan §28.10): `+=`, a written index (`index_mut`),
/// a converting `?`, `x.into()`, projections, associated types and
/// constants (their declarations, what they are here, the `impl` giving
/// them), an inherent constant, bounds with their arguments and bindings, a
/// trait's parameter's default, `impl` words with the trait's arguments.
fn gtraits_review_hover_and_definition() {
    let mut h = gt_harness();
    let cases: &[(&str, usize, usize, &[&str])] = &[
        ("b += ", 0, 2, &["fn V.add_assign(var self, o: V)", "method of trait `ops.AddAssign`"]),
        ("g[1] = 7", 0, 3, &["fn Grid.index_mut(var self, i: i64) -> *i64", "`impl ops.IndexMut<i64> for Grid`"]),
        ("g[2];", 0, 3, &["fn Grid.index(self, i: i64) -> *const i64"]),
        ("fe()?", 0, 4, &["fn F.from(e: E) -> F", "`impl From<E> for F`"]),
        ("k.into()", 0, 3, &["fn Into.into", "converts with `from` of `impl From<i16> for V`"]),
        ("Bounded>.MIN", 0, 10, &["let MIN: Self;", "associated constant of trait `Bounded`", "The least.", "MIN: u8", "given here by `impl Bounded for u8`"]),
        ("T.Item {", 0, 3, &["type Item;", "associated type of trait `Bounded`", "An item type."]),
        ("type Item = i64", 0, 6, &["given in `impl Bounded for u8`"]),
        ("T.MIN }", 0, 3, &["let MIN: Self;"]),
        ("Output = T>>", 0, 2, &["type Output;", "associated type of trait `ops.Add`", "Output = T"]),
        ("Fixed.ONE +", 0, 7, &["let ONE: fixed.Fixed", "inherent constant of `fixed.Fixed`"]),
        ("V.ZERO.x", 0, 3, &["let ZERO: V", "inherent constant of `V`", "Nothing."]),
        ("sum(1, 2)", 0, 1, &["fn sum<T: ops.Add<Output = T>>(a: T, b: T) -> T"]),
        ("Rhs = Self", 0, 1, &["Rhs = Self", "a type parameter of trait `Combine`"]),
    ];
    for (needle, nth, delta, wants) in cases {
        let t = gt_hover(&mut h, needle, *nth, *delta);
        for w in *wants {
            assert!(t.contains(w), "hover at `{needle}`: no `{w}` in {t}");
        }
    }
    assert!(!gt_hover(&mut h, "Fixed.ONE +", 0, 7).contains("::"), "an internal key");
    // Go to definition: what runs, or the `impl`'s item.
    let def = |h: &mut Harness, n: &str, d: usize| gt_definition(h, n, 0, d);
    assert_eq!(def(&mut h, "b += ", 2), pos_of(GT_PROG, "add_assign(var", 0, 0));
    assert_eq!(def(&mut h, "g[1] = 7", 3), pos_of(GT_PROG, "index_mut(var", 0, 0));
    assert_eq!(def(&mut h, "fe()?", 4), pos_of(GT_PROG, "from(e: E)", 0, 0));
    assert_eq!(def(&mut h, "k.into()", 3), pos_of(GT_PROG, "from(x: i16)", 0, 0));
    assert_eq!(def(&mut h, "Bounded>.MIN", 10), pos_of(GT_PROG, "MIN: u8", 0, 0));
    assert_eq!(def(&mut h, "T.Item {", 3), pos_of(GT_PROG, "Item;", 0, 0));
}

/// Completion of milestone I's items (the tools review's T9; plan
/// §28.10): inherent constants and associated constants after `Type.`, a
/// generic trait's functions (`from`), the operators' only with `use ops;`;
/// associated types after `T.` in a type, constants beside functions in an
/// expression; an `impl`'s missing items with the trait's arguments
/// substituted (T6).
fn gtraits_review_completion() {
    let mut h = gt_harness();
    let labels = |h: &mut Harness, text: &str, needle: &str, delta: usize| -> Vec<String> {
        let r = h.request("textDocument/completion", at(FIX_MAIN, pos_of(text, needle, 0, delta))).unwrap();
        r.arr().iter().filter_map(|x| x.get("label").str().map(str::to_string)).collect()
    };
    let l = labels(&mut h, GT_PROG, "V.ZERO.x", 2);
    for w in ["ZERO", "from", "add"] {
        assert!(l.contains(&w.to_string()), "after `V.`: no {w} in {l:?}");
    }
    let l = labels(&mut h, GT_PROG, "fixed.Fixed.ONE +", 12);
    for w in ["ZERO", "ONE", "MIN", "MAX", "DELTA", "from_bits", "from", "try_from", "add", "neg"] {
        assert!(l.contains(&w.to_string()), "after `fixed.Fixed.`: no {w} in {l:?}");
    }
    let l = labels(&mut h, GT_PROG, "T.Item {", 2);
    assert_eq!(l, vec!["Item".to_string()], "in a type, `T.`'s associated types");
    let l = labels(&mut h, GT_PROG, "T.MIN }", 2);
    assert!(l.contains(&"MIN".to_string()) && l.contains(&"get".to_string()) && !l.contains(&"Item".to_string()), "{l:?}");
    // After `<T as ` and `where`: the traits, the item's parameters.
    let text = GT_PROG.replace("fn least<T>(x: T) -> T where T: Bounded { T.MIN }", "fn least<T>(x: T) -> <T as  where ");
    let mut h4 = Harness::new(Target::X86_64Linux);
    h4.open(FIX_MAIN, &text);
    let l = labels(&mut h4, &text, "<T as  where", 6);
    for w in ["Bounded", "From", "ops.Add", "Combine"] {
        assert!(l.contains(&w.to_string()), "after `<T as `: no {w} in {l:?}");
    }
    let l = labels(&mut h4, &text, "where ", 6);
    assert_eq!(l, vec!["T".to_string()], "after `where`");
    // Without `use ops;`: no operator methods after `Type.`.
    let text = GT_PROG.replace("use ops;\n", "").replace("impl ops.", "impl Xops.").replace("T: ops.Add", "T: Copy");
    let mut h2 = Harness::new(Target::X86_64Linux);
    h2.open(FIX_MAIN, &text);
    let l = labels(&mut h2, &text, "fixed.Fixed.ONE +", 12);
    assert!(l.contains(&"from".to_string()) && !l.contains(&"add".to_string()), "{l:?}");
    // An `impl`'s missing items.
    let text = GT_PROG.replace("impl ops.AddAssign for V {\n    fn add_assign(var self, o: V) { self.x = self.x + o.x; }\n}", "impl ops.Mul<i64> for V {\n    \n}\n\nimpl Bounded for V {\n    \n}");
    let mut h3 = Harness::new(Target::X86_64Linux);
    h3.open(FIX_MAIN, &text);
    let items = |h: &mut Harness, needle: &str| -> Vec<(String, String)> {
        let r = h.request("textDocument/completion", at(FIX_MAIN, pos_of(&text, needle, 0, needle.len() - 1))).unwrap();
        r.arr().iter().map(|x| (x.get("label").str().unwrap_or("").to_string(), x.get("insertText").str().unwrap_or("").to_string())).collect()
    };
    let m = items(&mut h3, "impl ops.Mul<i64> for V {\n    \n");
    assert!(m.iter().any(|(l, t)| l == "mul" && t.starts_with("fn mul(self: Self, rhs: i64) -> Self.Output {")), "{m:?}");
    assert!(m.iter().any(|(l, t)| l == "Output" && t == "type Output = "), "{m:?}");
    let b = items(&mut h3, "impl Bounded for V {\n    \n");
    assert!(b.iter().any(|(l, t)| l == "MIN" && t == "let MIN: V = "), "{b:?}");
    assert!(b.iter().any(|(l, t)| l == "Item" && t == "type Item = "), "{b:?}");
    assert!(b.iter().any(|(l, t)| l == "get" && t.starts_with("fn get(self) -> Self.Item")), "{b:?}");
}

/// Rename and references around milestone I's forms (the tools review's
/// T10; plan §28.10): a struct used through an inherent constant, a trait
/// named in a qualified type and a `where` predicate, an associated type
/// and constant across the trait, its `impl`s, projections, bindings and
/// uses; refused for a library trait's and on a clash.
fn gtraits_review_rename() {
    let mut h = gt_harness();
    let rename = |h: &mut Harness, needle: &str, delta: usize, new: &str| -> Result<Vec<String>, String> {
        let r = h.request("textDocument/rename", rename_params(FIX_MAIN, pos_of(GT_PROG, needle, 0, delta), new))?;
        let mut texts = HashMap::new();
        texts.insert(PathBuf::from("/kl-fix/main.kl"), GT_PROG.to_string());
        let Json::Obj(changes) = r.get("changes") else { panic!("{r}") };
        Ok(changes.iter().flat_map(|(_, l)| l.arr().iter().map(|e| e.get("newText").str().unwrap_or("").to_string()).collect::<Vec<_>>()).collect())
    };
    // `V` in `V.ZERO` is a use of `V`.
    let n = rename(&mut h, "struct V", 7, "W").unwrap().len();
    let v_uses = GT_PROG.matches("V {").count() + GT_PROG.matches("V.").count();
    assert!(n >= v_uses, "{n} edits");
    // `Bounded` in `<u8 as Bounded>` and `where T: Bounded`.
    let edits = rename(&mut h, "trait Bounded", 7, "Lim").unwrap();
    assert_eq!(edits.len(), GT_PROG.matches("Bounded").count(), "{edits:?}");
    // An associated type: the trait's, the `impl`'s, every projection.
    let edits = rename(&mut h, "type Item;", 6, "Elem").unwrap();
    assert_eq!(edits.len(), GT_PROG.matches("Item").count(), "{edits:?}");
    let edits = rename(&mut h, "let MIN: Self", 5, "LOW").unwrap();
    assert_eq!(edits.len(), GT_PROG.matches("MIN").count(), "{edits:?}");
    // Refused: a clash in the trait, a library trait's.
    let e = rename(&mut h, "type Item;", 6, "MIN").unwrap_err();
    assert!(e.contains("already has an associated constant `MIN`"), "{e}");
    let e = rename(&mut h, "type Item;", 6, "get").unwrap_err();
    assert!(e.contains("has a method `get`"), "{e}");
    let e = rename(&mut h, "Output = T>>", 2, "Out").unwrap_err();
    assert!(e.contains("klc's library"), "{e}");
    // References of the associated constant: the declaration, the `impl`'s
    // and the uses.
    let r = h.request("textDocument/references", {
        let mut j = at(FIX_MAIN, pos_of(GT_PROG, "let MIN: Self", 0, 5));
        if let Json::Obj(v) = &mut j {
            v.push(("context".into(), obj(vec![("includeDeclaration", Json::Bool(true))])));
        }
        j
    }).unwrap();
    assert_eq!(r.arr().len(), GT_PROG.matches("MIN").count(), "{r}");
}

/// KF10 (SELF_HOSTING_PLAN §69): references gives the name's own token
/// where a use is written with more (a struct named in a view type with
/// lifetime arguments, `*Two<'a, 'b>`; a use through a module of the
/// program's own, `atomic.fence`, `m.drop`) and an `impl` header with
/// lifetime arguments, so its ranges are exactly rename's edits (sh6.py's
/// RENAME_REFS_KNOWN, now empty).
fn kf10_references_are_rename_edits() {
    let range_key = |u: &str, r: &Json| {
        let p = |q: &Json| (q.get("line").num().unwrap_or(-1.0) as i64, q.get("character").num().unwrap_or(-1.0) as i64);
        (u.to_string(), p(r.get("start")), p(r.get("end")))
    };
    for (file, name) in [
        ("tests/run/lt1p_w06_u11_across_lifetimes.kl", "Two"),
        ("tests/run/lifetimes_two_w11_nested_by_value.kl", "In"),
        ("tests/run/vbh_temp_call_ro_ok.kl", "W"),
        // (`impl<'a> L<'a>`: the header, which the index doesn't record.)
        ("tests/run/lt3b_fresh_lifetime_one.kl", "L"),
        ("tests/run/lt1p_w13_push_through_view.kl", "L"),
        ("tests/run/atomic_own_module/main.kl", "Ordering"),
        ("tests/run/atomic_own_module/main.kl", "fence"),
        ("tests/run/modules_checked/main.kl", "drop"),
    ] {
        let path = crate::repo().join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        let uri = path_to_uri(&canonical(&path).unwrap().to_string_lossy());
        let mut h = Harness::new(Target::X86_64Linux);
        h.open(&uri, &text);
        // The name's first whole-word appearance outside a comment.
        let b = text.as_bytes();
        let w = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        let comment = |i: usize| text[text[..i].rfind('\n').map_or(0, |l| l + 1)..i].contains("//");
        let off = text.match_indices(name).map(|(i, _)| i).find(|&i| (i == 0 || !w(b[i - 1])) && b.get(i + name.len()).is_none_or(|&c| !w(c)) && !comment(i)).unwrap();
        let mut refs_params = at(&uri, lc(&text, off));
        if let Json::Obj(v) = &mut refs_params {
            v.push(("context".into(), obj(vec![("includeDeclaration", Json::Bool(true))])));
        }
        let refs = h.request("textDocument/references", refs_params).unwrap();
        let mut rs: Vec<_> = refs.arr().iter().map(|x| range_key(x.get("uri").str().unwrap_or(""), x.get("range"))).collect();
        let ren = h.request("textDocument/rename", rename_params(&uri, lc(&text, off), &format!("{name}q"))).unwrap();
        let Json::Obj(changes) = ren.get("changes") else { panic!("{file} {name}: {ren}") };
        let mut es: Vec<_> = changes.iter().flat_map(|(u, l)| l.arr().iter().map(|e| range_key(u, e.get("range"))).collect::<Vec<_>>()).collect();
        rs.sort();
        es.sort();
        assert!(es.len() > 1, "{file} {name}: {ren}");
        assert_eq!(rs, es, "{file} {name}");
    }
}

/// Signature help with `Self` and the trait's arguments substituted (plan
/// §28.10), and bounds with their bindings (T7).
fn gtraits_review_signature_help() {
    let text = "use ops;\nstruct V2<T> { x: T, y: T }\nimpl<T: ops.Add<Output = T>> ops.Add for V2<T> {\n    type Output = V2<T>;\n    fn add(self: Self, o: V2<T>) -> V2<T> { V2 { x: self.x + o.x, y: self.y + o.y } }\n}\ntrait Conv<T> { fn conv(x: T) -> Self; }\nstruct W { n: i64 }\nimpl Conv<bool> for W { fn conv(x: bool) -> W { W { n: 1 } } }\nfn dot<T: ops.Add<Output = T> + Copy>(a: T, b: T) -> T { a + b }\nfn main() {\n    let a = V2 { x: 1, y: 2 };\n    let b = a.add(V2 { x: 3, y: 4 });\n    let c: W = Conv.conv(true);\n    print(b.x, c.n, dot(1, 2), \"\\n\");\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    assert!(h.diagnostics(FIX_MAIN).is_empty());
    let sig = |h: &mut Harness, needle: &str, delta: usize| h.request("textDocument/signatureHelp", at(FIX_MAIN, pos_of(text, needle, 0, delta))).unwrap().get("signatures").arr()[0].get("label").str().unwrap_or("").to_string();
    assert_eq!(sig(&mut h, "a.add(V2", 6), "fn V2<T>.add(self: Self, o: V2<i64>) -> V2<i64>");
    assert_eq!(sig(&mut h, "Conv.conv(true", 10), "fn W.conv(x: bool) -> W");
    assert_eq!(sig(&mut h, "dot(1, 2)", 4), "fn dot<T: ops.Add<Output = T> + Copy>(a: T, b: T) -> T");
}

/// The outline (T7; plan §28.10): bounds as written (`ops.Add`, not its
/// key), a trait's and an `impl`'s associated types and constants under it,
/// an inherent constant as `V.ZERO`.
fn gtraits_review_outline() {
    let mut h = gt_harness();
    let o = h.request("textDocument/documentSymbol", obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))]))])).unwrap().to_string();
    for w in [r#""detail":"fn<T: ops.Add<Output = T>>(a: T, b: T) -> T""#, r#""name":"Item","kind":26"#, r#""detail":"type""#, r#""detail":"Self""#, r#""detail":"type = i64""#, r#""name":"V.ZERO""#, r#""name":"impl ops.Index<i64> for Grid""#] {
        assert!(o.contains(w), "no {w} in {o}");
    }
    assert!(!o.contains('$'), "{o}");
}

/// The quick fixes of milestone I (the tools review's T6, T11; plan
/// §28.10), applied: the missing method with the trait's arguments
/// substituted, a missing constant, `AddAssign` from `Add`, the qualified
/// form of an ambiguous associated function; `impl Into` turned round.
fn gtraits_review_quick_fixes() {
    let t = fix1("use ops;\nstruct V { x: i64 }\nimpl ops.Mul<i64> for V {\n    type Output = V;\n}\nfn main() {}\n", "missing the method `mul`", "implement the missing method");
    assert!(t.contains("fn mul(self: Self, rhs: i64) -> V {"), "{t}");
    let t = fix1("trait Tr<A> {\n    fn go(self: Self, a: A) -> i64;\n}\nstruct V { x: i64 }\nimpl Tr<bool> for V {\n}\nfn main() {}\n", "missing the method `go`", "implement the missing method");
    assert!(t.contains("fn go(self: Self, a: bool) -> i64 {"), "{t}");
    let t = fix1("use ops;\nstruct V { x: i64 }\nimpl ops.Add for V {\n    type Output = V;\n    fn add(self: Self, o: V) -> V { V { x: self.x + o.x } }\n}\nfn main() {\n    var m = V { x: 1 };\n    m += V { x: 2 };\n    print(m.x);\n}\n", "needs `V: ops.AddAssign`", "implement `ops.AddAssign` for `V`");
    assert!(t.contains("impl ops.AddAssign for V {"), "{t}");
    let t = fix1("trait Zero {\n    fn zero() -> Self;\n}\ntrait Empty {\n    fn zero() -> Self;\n}\nstruct Sq { n: i64 }\nimpl Zero for Sq {\n    fn zero() -> Sq { Sq { n: 0 } }\n}\nimpl Empty for Sq {\n    fn zero() -> Sq { Sq { n: 1 } }\n}\nfn main() {\n    let a = Sq.zero();\n    print(a.n);\n}\n", "is a method of both", "write `<Sq as Empty>.zero()`");
    assert!(t.contains("let a = <Sq as Empty>.zero();"), "{t}");
    // The missing constant's fix leaves it without its value (ID33): klc
    // then asks for it.
    let mut h = Harness::new(Target::X86_64Linux);
    let text = "trait B {\n    let MIN: Self;\n}\nimpl B for u8 {\n}\nfn main() {}\n";
    h.open(FIX_MAIN, text);
    let d = h.diagnostics(FIX_MAIN).into_iter().find(|d| d.get("message").str().is_some_and(|m| m.contains("missing the constant"))).unwrap();
    let params = obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))])), ("range", d.get("range").clone()), ("context", obj(vec![("diagnostics", Json::Arr(vec![d.clone()]))]))]);
    let a = h.request("textDocument/codeAction", params).unwrap().to_string();
    assert!(a.contains(r#""newText":"    let MIN: u8;\n""#), "{a}");
    // `impl Into` turned round (the body's method stays for the author).
    let text = "struct W { x: i64 }\nimpl Into<W> for i16 {\n    fn into(self: Self) -> W { W { x: self as i64 } }\n}\nfn main() {}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    let d = h.diagnostics(FIX_MAIN).into_iter().find(|d| d.get("message").str().is_some_and(|m| m.contains("`Into` isn't implemented"))).unwrap();
    let params = obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))])), ("range", d.get("range").clone()), ("context", obj(vec![("diagnostics", Json::Arr(vec![d.clone()]))]))]);
    let a = h.request("textDocument/codeAction", params).unwrap().to_string();
    assert!(a.contains(r#""title":"write `impl From<i16> for W`""#) && a.contains(r#""newText":"From<i16> for W""#), "{a}");
}

// ---- milestone I: the verification of the tools fixes (plan §28.20) ----

/// `Self.Item` in a non-generic `impl` (whose `Self` the parser writes as
/// the type's name): rename of the associated type and of the type, hover
/// and references at the written spans (the verification's MAJOR 1).
fn gtraits_verify_self_projection() {
    let text = "trait Tr {\n    type Item;\n    fn get(self) -> Self.Item;\n}\nstruct Circle { r: i64 }\nimpl Tr for Circle {\n    type Item = i64;\n    fn get(self) -> Self.Item { self.r }\n}\nfn main() {\n    let c = Circle { r: 3 };\n    print(c.get(), \"\\n\");\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    assert!(h.diagnostics(FIX_MAIN).is_empty());
    let edits = |r: &Json| -> Vec<(usize, usize)> {
        let Json::Obj(ch) = r.get("changes") else { panic!("{r}") };
        ch.iter().flat_map(|(_, l)| l.arr().iter().map(|e| (e.get("range").get("start").get("line").num().unwrap() as usize, e.get("range").get("start").get("character").num().unwrap() as usize)).collect::<Vec<_>>()).collect()
    };
    let r = h.request("textDocument/rename", rename_params(FIX_MAIN, pos_of(text, "type Item;", 0, 6), "Elem")).unwrap();
    let mut e = edits(&r);
    e.sort();
    assert_eq!(e, vec![(1, 9), (2, 25), (6, 9), (7, 25)], "{r}");
    let r = h.request("textDocument/rename", rename_params(FIX_MAIN, pos_of(text, "struct Circle", 0, 7), "Round")).unwrap();
    assert_eq!(edits(&r).len(), 3, "{r}");
    let hv = h.request("textDocument/hover", at(FIX_MAIN, pos_of(text, "Item { self", 0, 1))).unwrap().to_string();
    assert!(hv.contains("associated type of trait `Tr`"), "{hv}");
}

/// The verification's applied fixes (MINOR 6, 7, 8, NIT 18): each offered
/// fix, applied, leaves a program klc accepts; none where none is right.
fn gtraits_verify_fixes_compile() {
    let t = fix1("struct W { x: i64 }\nimpl Into<W> for i16 {\n    fn into(self: Self) -> W { W { x: self as i64 } }\n}\nfn main() {\n    let k: i16 = 3;\n    let w: W = k.into();\n    print(w.x);\n}\n", "`Into` isn't implemented", "write `impl From<i16> for W`");
    assert!(t.contains("impl From<i16> for W {\n    fn from(value: i16) -> W { W { x: value as i64 } }"), "{t}");
    let t = fix1("struct W { x: i64 }\nimpl TryInto<W> for i16 {\n    type Error = i64;\n    fn try_into(self: Self) -> Result<W, i64> { Ok(W { x: self as i64 }) }\n}\nfn main() {}\n", "`TryInto` isn't implemented", "write `impl TryFrom<i16> for W`");
    assert!(t.contains("fn try_from(value: i16) -> Result<W, i64>"), "{t}");
    let t = fix1("struct W<T> { x: T }\nimpl<T> Into<W<T>> for Option<T> {\n    fn into(self: Self) -> W<T> { W { x: self.unwrap() } }\n}\nfn main() {}\n", "`Into` isn't implemented", "write `impl From<Option<T>> for W<T>`");
    assert!(t.contains("impl<T> From<Option<T>> for W<T>"), "{t}");
    let t = fix1("use ops;\nstruct V { x: i64 }\nimpl ops.Add<i64> for V {\n    type Output = V;\n    fn add(self: Self, o: i64) -> V { V { x: self.x + o } }\n}\nfn main() {\n    var m = V { x: 1 };\n    m += 5;\n    print(m.x);\n}\n", "needs `V: ops.AddAssign<i64>`", "implement `ops.AddAssign<i64>` for `V`");
    assert!(t.contains("impl ops.AddAssign<i64> for V {\n    fn add_assign(var self, rhs: i64)"), "{t}");
    let t = fix1("fn twice<T>(a: T, b: T) -> T { a + b }\nfn main() {\n    print(twice(1, 2));\n}\n", "can't be applied to T", "add the bound `ops.Add<Output = T>`");
    assert!(t.starts_with("use ops;\n") && t.contains("fn twice<T: ops.Add<Output = T>>"), "{t}");
    // A generic type's `+=` without `AddAssign`: no fix (a per-instance
    // `impl` isn't Kl), a help naming the template.
    let text = "use ops;\nstruct V2<T> { x: T }\nimpl<T> ops.Add for V2<T> where T: ops.Add<Output = T> + Copy {\n    type Output = V2<T>;\n    fn add(self: Self, o: V2<T>) -> V2<T> { V2 { x: self.x + o.x } }\n}\nfn main() {\n    var m = V2 { x: 1 };\n    m += V2 { x: 2 };\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    let d = h.diagnostics(FIX_MAIN).into_iter().find(|d| d.get("message").str().is_some_and(|m| m.contains("needs `V2<i64>: ops.AddAssign`"))).unwrap();
    assert!(d.get("message").str().unwrap().contains("implement `ops.AddAssign` for `V2` (`impl<...> ops.AddAssign for V2<...>`"), "{d}");
    let params = obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))])), ("range", d.get("range").clone()), ("context", obj(vec![("diagnostics", Json::Arr(vec![d.clone()]))]))]);
    let a = h.request("textDocument/codeAction", params).unwrap();
    assert!(a.arr().is_empty(), "{a}");
}

/// Hover and completion details (the verification's MINOR 4, 5, NIT 13,
/// 14): an associated item's declaration from its own `type`/`let`, a
/// generic trait's declaration with its parameters and associated items,
/// completion after `u8.` and `<u8 as Bounded>.`, an inherent constant in a
/// rename's refusal.
fn gtraits_verify_hover_and_completion() {
    let text = "trait Bounded { type Item; let MIN: Self; fn get(self) -> Self.Item; }\nimpl Bounded for u8 { type Item = i64; let MIN: u8 = 0; fn get(self) -> i64 { 1 } }\ntrait Conv<T, U = Self> {\n    fn conv(self: Self, t: T, u: U) -> T;\n}\nstruct P { x: i64 }\nimpl P {\n    pub let ORIGIN: P = P { x: 0 };\n}\nfn main() {\n    let a = u8.MAX;\n    let b = <u8 as Bounded>.MIN;\n    let o = P.ORIGIN;\n    print(a, b, o.x);\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    assert!(h.diagnostics(FIX_MAIN).is_empty());
    let hover = |h: &mut Harness, n: &str, d: usize| h.request("textDocument/hover", at(FIX_MAIN, pos_of(text, n, 0, d))).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
    let t = hover(&mut h, "let MIN: u8", 5);
    assert!(t.starts_with("```kl\nlet MIN: Self;\n```"), "{t}");
    let t = hover(&mut h, "trait Bounded", 7);
    assert!(t.contains("trait Bounded {\n    type Item;\n    let MIN: Self;\n    fn get(self) -> Self.Item;\n}"), "{t}");
    let t = hover(&mut h, "trait Conv", 7);
    assert!(t.contains("trait Conv<T, U = Self> {"), "{t}");
    let labels = |h: &mut Harness, n: &str, d: usize| -> Vec<String> {
        h.request("textDocument/completion", at(FIX_MAIN, pos_of(text, n, 0, d))).unwrap().arr().iter().filter_map(|x| x.get("label").str().map(str::to_string)).collect()
    };
    let l = labels(&mut h, "u8.MAX", 3);
    for w in ["MIN", "MAX", "from", "try_from", "get", "MIN"] {
        assert!(l.contains(&w.to_string()), "after `u8.`: no {w} in {l:?}");
    }
    let l = labels(&mut h, "Bounded>.MIN", 9);
    assert!(l.contains(&"MIN".to_string()) && l.contains(&"get".to_string()), "{l:?}");
    let e = h.request("textDocument/rename", rename_params(FIX_MAIN, pos_of(text, "ORIGIN: P", 0, 1), "x")).map(|_| String::new()).unwrap_or_else(|e| e);
    assert!(!e.contains("::"), "{e}");
}

/// The tools review of I-b: completion after `Item = ` inside `Trait<`
/// is a type's (MINOR 1, as I-a's), a binding written isn't offered again;
/// a range completes `Iterator`'s methods, a `[dyn]T` or `box []T` its
/// `into_iter`, and a `for`'s header completes and helps with a call's
/// signature (MINOR 2).
fn iter_review_tools_completion() {
    let labels = |h: &mut Harness, text: &str, needle: &str, delta: usize| -> Vec<String> {
        h.change(FIX_MAIN, text);
        h.request("textDocument/completion", at(FIX_MAIN, pos_of(text, needle, 0, delta))).unwrap().arr().iter().filter_map(|x| x.get("label").str().map(str::to_string)).collect()
    };
    let mut h = Harness::new(Target::X86_64Linux);
    let base = "struct Money { c: i64 }\ntrait Container {\n    type Item;\n    fn get(self) -> Self.Item;\n}\nHERE\nfn main() {}\n";
    h.open(FIX_MAIN, base);
    let text = base.replace("HERE", "fn a<C: Container<Item = Mo>>(c: C) {}");
    let l = labels(&mut h, &text, "Item = Mo", 9);
    assert!(l.contains(&"Money".to_string()) && !l.iter().any(|x| x.starts_with("Item")), "after `Item = Mo`: {l:?}");
    let text = base.replace("HERE", "fn a<C: Container<Item = >>(c: C) {}");
    let l = labels(&mut h, &text, "Item = >", 7);
    assert!(l.contains(&"Money".to_string()) && !l.iter().any(|x| x.starts_with("Item")), "after `Item = `: {l:?}");
    let text = base.replace("HERE", "fn a<I: Iterator<Item = Option<u64>, >>(i: I) {}");
    let l = labels(&mut h, &text, "u64>, >", 6);
    assert!(!l.iter().any(|x| x.starts_with("Item")), "`Item` is bound already: {l:?}");
    let text = base.replace("HERE", "fn a<I: Iterator<>>(i: I) {}");
    let l = labels(&mut h, &text, "Iterator<>", 9);
    assert!(l.iter().any(|x| x.starts_with("Item")), "inside `Iterator<`: {l:?}");
    // A range's `Iterator` methods, after its own; `into_iter` on owners.
    let base = "struct Fib { a: u64, b: u64 }\nimpl Iterator for Fib {\n    type Item = u64;\n    fn next(var self) -> Option<u64> {\n        let v = self.a;\n        self.a = self.b;\n        self.b += v;\n        Some(v)\n    }\n}\nfn f<I: Iterator<Item = u64>>(it: I, v: [dyn]u64, b: box []u64, p: *const [dyn]u64) -> i64 {\n    let r = 0..3;\n    HERE\n    0\n}\nfn main() {}\n";
    for (here, needle, delta, want, not) in [
        ("let y = r.", "r.", 2, &["start", "contains", "len", "next", "sum", "zip", "take", "count"][..], &[][..]),
        ("for x in r.", "r.", 2, &["len", "next", "enumerate"], &[]),
        ("let i = v.into_", "v.into_", 7, &["into_iter", "len"], &[]),
        ("let i = b.into_", "b.into_", 7, &["into_iter"], &[]),
        ("let i = p.into_", "p.into_", 7, &["len"], &["into_iter"]),
        ("for x in it.take(3).", "take(3).", 8, &["next", "skip"], &[]),
        ("for x in (Fib { a: 0, b: 1 }).", "}).", 3, &["next", "peekable"], &[]),
    ] {
        let text = base.replace("HERE", here);
        let l = labels(&mut h, &text, needle, delta);
        for w in want {
            assert!(l.contains(&w.to_string()), "`{here}`: no {w} in {l:?}");
        }
        for w in not {
            assert!(!l.contains(&w.to_string()), "`{here}`: {w} in {l:?}");
        }
        assert!(l.iter().filter(|x| *x == "len").count() <= 1, "`{here}`: `len` twice in {l:?}");
    }
    // Signature help in a `for`'s header.
    let text = base.replace("HERE", "for x in it.take(");
    h.change(FIX_MAIN, &text);
    let s = h.request("textDocument/signatureHelp", at(FIX_MAIN, pos_of(&text, "take(", 0, 5))).unwrap().get("signatures").arr()[0].get("label").str().unwrap_or("").to_string();
    assert!(s.contains("fn Iterator.take(self: Self, n: i64)"), "{s}");
}

/// The tools review of I-b, NIT 3: a bound's arguments and a method's
/// `where` in the trait's hover and in completion.
fn iter_review_tools_bounds_shown() {
    let text = "trait Conv {\n    fn conv<T: From<u8>>(self) -> T;\n}\nstruct P { x: u8 }\nimpl Conv for P {\n    fn conv<T: From<u8>>(self) -> T {\n        T.from(self.x)\n    }\n}\nfn h<I: Iterator<Item = i64>>(it: I) -> u64 {\n    0\n}\nfn main() {\n    let p = P { x: 3 };\n    let q: u64 = p.conv();\n    print(q, h(0..3));\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    let d = h.diagnostics(FIX_MAIN);
    assert!(d.is_empty(), "{d:?}");
    let t = h.request("textDocument/hover", at(FIX_MAIN, pos_of(text, "Iterator<", 0, 2))).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
    for w in ["fn sum<S: iter.Sum<Self.Item>>(self: Self) -> S", "fn product<P: iter.Product<Self.Item>>", "fn max(self: Self) -> Option<Self.Item> where Self.Item: Ord", "fn chain<U: Iterator<Item = Self.Item>>"] {
        assert!(t.contains(w), "no `{w}` in {t}");
    }
    let r = h.request("textDocument/completion", at(FIX_MAIN, pos_of(text, "p.conv()", 0, 2))).unwrap();
    let conv = r.arr().iter().find(|x| x.get("label").str() == Some("conv")).map(|x| x.get("detail").str().unwrap_or("").to_string());
    assert_eq!(conv.as_deref(), Some("fn conv<T: From<u8>>(self) -> T (trait Conv)"));
}

/// A program of one file, `t.kl`, built to IR for x86_64 with the mock
/// registers (the original's `compile_text`): Err(klc's messages) if it
/// doesn't build.
fn build_ll(text: &str) -> Result<(), String> {
    let dir = scratch_dir("build");
    std::fs::write(dir.join("t.kl"), text).unwrap();
    let o = Command::new(KLC).args(["build", "--emit-ll", "-o", "-", "--target", "x86_64-linux", "--mmio", "mock", "t.kl"]).current_dir(&dir).output().expect("can't run klc build");
    let _ = std::fs::remove_dir_all(&dir);
    if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).into_owned()) }
}

/// The verification of I-b's tools fixes, MINOR 1: the missing-methods fix
/// writes a bound naming `Self.Out` (from the trait's header or its
/// `where`), which the checker accepts in an `impl`'s method (its bounds
/// are worked out after the `impl`'s associated types): the fixed program
/// checks and builds.
fn quick_fix_missing_method_projection_bound() {
    let build = |text: &str| {
        // (The original compiled in process: `klc build --emit-ll` here.)
        build_ll(text)
    };
    let src = "trait Src {\n    type Item;\n    fn get(self) -> Self.Item;\n}\nstruct S { v: i64 }\nimpl Src for S {\n    type Item = i64;\n    fn get(self) -> i64 { self.v }\n}\ntrait Conv {\n    type Out;\n    fn pick<U: Src<Item = Self.Out>>(self, u: U) -> Self.Out;\n}\nstruct P { x: u8 }\nimpl Conv for P {\n    type Out = i64;\n}\nfn main() {\n    let p = P { x: 3 };\n    print(p.pick(S { v: 5 }), \"\\n\");\n}\n";
    let t = fix1(src, "missing the method `pick`", "implement the missing method");
    assert!(t.contains("fn pick<U: Src<Item = Self.Out>>(self, u: U) -> i64 {"), "{t}");
    build(&t).unwrap();
    let src = "trait Conv {\n    type Out;\n    fn conv<T: From<u8>>(self) -> T;\n    fn pick<U>(self, u: U) -> U where U: Iterator<Item = Self.Out>;\n    fn big(self) -> i64 where Self.Out: Ord;\n}\nstruct P { x: u8 }\nimpl Conv for P {\n    type Out = u64;\n}\nfn main() {\n    let p = P { x: 3 };\n    let q: u64 = p.conv();\n    print(q, \"\\n\");\n}\n";
    let t = fix1(src, "missing the methods", "implement the missing methods");
    assert!(t.contains("fn pick<U: Iterator<Item = Self.Out>>(self, u: U) -> U {") && t.contains("fn conv<T: From<u8>>(self) -> T {"), "{t}");
    build(&t).unwrap();
}

/// The tools review of I-b, NIT 6: a `for` over an owning `[dyn]T` by
/// value is fixed by consuming it, `.into_iter()`, and then compiles.
fn quick_fix_for_into_iter() {
    let t = fix1("fn main() {\n    var words: [dyn]String = [];\n    append(&words, format(\"one\"));\n    for w in words {\n        print(w, \"\\n\");\n    }\n}\n", "the elements by value", "add `.into_iter()`");
    assert!(t.contains("for w in words.into_iter() {"), "{t}");
    // The verification of I-b's tools fixes, MINOR 2: the owners it can take
    // (a field of a local, a call, a `box []T`, in parentheses, an `if`),
    // each fixed program checked and built; none through a view, `*p` or
    // an element, where the fix wouldn't compile.
    let base = "struct H { words: [dyn]String }\nfn mk() -> [dyn]String { var w: [dyn]String = []; append(&w, format(\"p\")); w }\nfn bx() -> box []String { var s = alloc([]String, 1); s[0] = format(\"r\"); s }\nfn f(hv: *const H, wv: *const [dyn]String) {\n    IN_F\n}\nfn main() {\n    var words: [dyn]String = [];\n    append(&words, format(\"a\"));\n    let h = H { words: mk() };\n    let b = bx();\n    var v: [dyn][dyn]String = [];\n    append(&v, mk());\n    f(&h, &words);\n    let p = &words;\n    IN_MAIN\n}\n";
    let build = |text: &str| {
        // (The original compiled in process: `klc build --emit-ll` here.)
        build_ll(text)
    };
    for (seq, fixed) in [("words", "words.into_iter()"), ("h.words", "h.words.into_iter()"), ("mk()", "mk().into_iter()"), ("b", "b.into_iter()"), ("bx()", "bx().into_iter()"), ("(words)", "(words).into_iter()"), ("if true { mk() } else { mk() }", "(if true { mk() } else { mk() }).into_iter()")] {
        let text = base.replace("IN_F", "").replace("IN_MAIN", &format!("for s in {seq} {{ print(s, \"\\n\"); }}"));
        let t = fix1(&text, "the elements by value", "add `.into_iter()`");
        assert!(t.contains(&format!("for s in {fixed} {{")), "{seq}: {t}");
        build(&t).unwrap_or_else(|e| panic!("{seq}: {e}\n{t}"));
    }
    for (here, there) in [("for s in hv.words { print(s, \"\\n\"); }", ""), ("for s in *wv { print(s, \"\\n\"); }", ""), ("", "for s in v[0] { print(s, \"\\n\"); }"), ("", "for s in *p { print(s, \"\\n\"); }")] {
        let text = base.replace("IN_F", here).replace("IN_MAIN", there);
        let mut h = Harness::new(Target::X86_64Linux);
        h.open(FIX_MAIN, &text);
        let d = h.diagnostics(FIX_MAIN).into_iter().find(|d| d.get("message").str().is_some_and(|m| m.contains("the elements by value"))).unwrap_or_else(|| panic!("no diagnostic: {here}{there}"));
        assert!(!d.get("message").str().unwrap_or("").contains("into_iter"), "{here}{there}: {d}");
        let params = obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))])), ("range", d.get("range").clone()), ("context", obj(vec![("diagnostics", Json::Arr(vec![d.clone()])), ("only", Json::Arr(vec![s("quickfix")]))]))]);
        let actions = h.request("textDocument/codeAction", params).unwrap();
        assert!(!actions.arr().iter().any(|a| a.get("title").str().is_some_and(|t| t.contains("into_iter"))), "{here}{there}: {actions}");
    }
    // Completion offers `into_iter` only where it can take the owner.
    let mut h = Harness::new(Target::X86_64Linux);
    let text = base.replace("IN_F", "let a = hv.words.into_\n    let b = (*wv).into_\n    let c = mk().into_\n    let d = h2.words.into_\n    0").replace("fn f(hv: *const H, wv: *const [dyn]String) {", "fn f(hv: *const H, wv: *const [dyn]String, h2: H) -> i64 {").replace("IN_MAIN", "");
    h.open(FIX_MAIN, &text);
    for (needle, want) in [("hv.words.into_", false), ("(*wv).into_", false), ("mk().into_", true), ("h2.words.into_", true)] {
        let r = h.request("textDocument/completion", at(FIX_MAIN, pos_of(&text, needle, 0, needle.len()))).unwrap();
        let has = r.arr().iter().any(|x| x.get("label").str() == Some("into_iter"));
        assert_eq!(has, want, "{needle}");
    }
}

const IT_PROG: &str = "/// The Fibonacci numbers below a limit.
struct Fib { a: u64, b: u64, limit: u64 }

impl Iterator for Fib {
    type Item = u64;
    fn next(var self) -> Option<u64> {
        if self.a >= self.limit {
            return None;
        }
        let v = self.a;
        self.a = self.b;
        self.b += v;
        Some(v)
    }
}

fn total<I: Iterator<Item = u64>>(it: I) -> u64 {
    var s: u64 = 0;
    for x in it {
        s += x;
    }
    s
}

fn main() {
    var s: u64 = 0;
    for x in (Fib { a: 0, b: 1, limit: 50 }) {
        s += x;
    }
    let t: u64 = (Fib { a: 0, b: 1, limit: 9 }).sum();
    var v: [dyn]i64 = [];
    append(&v, 1, 2);
    for (i, y) in v.into_iter().enumerate() {
        print(i, y);
    }
    for k in 0..3 {
        print(k);
    }
    print(s, t, total(Fib { a: 0, b: 1, limit: 9 }));
}
";

/// Milestone I-b (plan §28.10): hover and go to definition on a `for`'s
/// `in` over an iterator (the `next` it calls: the `impl`'s, or the
/// trait's for a type parameter; nothing new over a range), on `sum` and
/// `into_iter()`; completion of `Item = ` inside `Iterator<`.
fn iter_hover_definition_completion() {
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, IT_PROG);
    let d = h.diagnostics(FIX_MAIN);
    assert!(d.is_empty(), "{d:?}");
    let hover = |h: &mut Harness, needle: &str, nth: usize, delta: usize| h.request("textDocument/hover", at(FIX_MAIN, pos_of(IT_PROG, needle, nth, delta))).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
    let t = hover(&mut h, "in (Fib", 0, 0);
    assert!(t.contains("fn Fib.next(var self) -> Option<u64>") && t.contains("`Iterator`"), "hover on `in`: {t}");
    let t = hover(&mut h, "in it {", 0, 1);
    assert!(t.contains("fn Iterator.next(var self) -> Option<Self.Item>"), "hover on a parameter's `in`: {t}");
    let t = hover(&mut h, "in 0..3", 0, 0);
    assert!(!t.contains("next"), "a range's `for` is main's loop: {t}");
    let t = hover(&mut h, "sum();", 0, 1);
    assert!(t.contains("fn Iterator.sum"), "hover on `sum`: {t}");
    let t = hover(&mut h, "into_iter()", 0, 2);
    assert!(t.contains("into_iter"), "hover on `into_iter`: {t}");
    let def = |h: &mut Harness, needle: &str, delta: usize| {
        let r = h.request("textDocument/definition", at(FIX_MAIN, pos_of(IT_PROG, needle, 0, delta))).unwrap();
        let r = if let Json::Arr(v) = &r { v[0].clone() } else { r };
        let st = r.get("range").get("start");
        (st.get("line").num().unwrap() as usize, st.get("character").num().unwrap() as usize)
    };
    assert_eq!(def(&mut h, "in (Fib", 0), pos_of(IT_PROG, "next(var self)", 0, 0));
    // `Item = ` inside `Iterator<` in a bound.
    let text = IT_PROG.replace("fn total<I: Iterator<Item = u64>>", "fn total<I: Iterator<>>");
    h.change(FIX_MAIN, &text);
    let r = h.request("textDocument/completion", at(FIX_MAIN, pos_of(&text, "Iterator<>", 0, 9))).unwrap();
    let labels: Vec<String> = r.arr().iter().filter_map(|x| x.get("label").str().map(str::to_string)).collect();
    assert!(labels.iter().any(|l| l.starts_with("Item")), "inside `Iterator<`: {labels:?}");
}

/// An `impl`'s method requiring more than its trait's (the core review's
/// MAJOR 2, Rust's E0276): the fix removes the `where`, or the predicate
/// and its comma, and the program then compiles.
fn iter_review_stricter_where_fix() {
    let base = "trait Weigh { fn weight(self) -> i64; }\nstruct Wr<I> { i: I }\nimpl<I: Iterator> Iterator for Wr<I> {\n    type Item = I.Item;\n    fn next(var self) -> Option<I.Item> { self.i.next() }\n    fn count(self: Self) -> i64 WHERE {\n        var it = self.i;\n        var n = 0;\n        while let Some(x) = it.next() { n += 1; }\n        n\n    }\n}\nfn main() { print(Wr { i: 0..3 }.count(), \"\\n\"); }\n";
    let t = fix1(&base.replace("WHERE", "where I.Item: Weigh"), "requires `I.Item: Weigh`", "remove the `where`");
    assert!(t.contains("fn count(self: Self) -> i64 {\n"), "{t}");
    let t = fix1(&base.replace("WHERE", "where I.Item: Weigh, I: Iterator"), "requires `I.Item: Weigh`", "remove the predicate");
    assert!(t.contains("-> i64 where I: Iterator {"), "{t}");
    for t in [fix1(&base.replace("WHERE", "where I.Item: Weigh"), "requires `I.Item: Weigh`", "remove the `where`")] {
        let mut h = Harness::new(Target::X86_64Linux);
        h.open(FIX_MAIN, &t);
        assert!(h.diagnostics(FIX_MAIN).is_empty(), "{t}");
    }
}

/// Milestone Y (plan §36.11): hover and go to definition on a call through
/// a trait object (the trait's method), completion after `.` on one (its
/// dispatchable methods; a `box dyn Iterator`'s every method) and after
/// `dyn ` (the traits that can be `dyn`), and the quick fixes: `box ` for
/// a value where a `box dyn` is expected, `drop(b)` for `free(b)`.
const DYN_PROG: &str = "trait Shape {\n    /// The area.\n    fn area(self) -> i64;\n    fn make() -> Self;\n}\ntrait Limits {\n    let MAX: i64;\n}\nstruct Sq {\n    s: i64,\n}\nimpl Shape for Sq {\n    fn area(self) -> i64 {\n        self.s\n    }\n    fn make() -> Self {\n        Sq { s: 0 }\n    }\n}\nfn evens() -> box dyn Iterator<Item = i64> {\n    box (0..4).filter(|x| *x % 2 == 0)\n}\nfn main() {\n    let b: box dyn Shape = box Sq { s: 2 };\n    print(b.area(), \"\\n\");\n    let it = evens();\n    print(it.count(), \"\\n\");\n}\n";

fn dyn_hover_definition_completion() {
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, DYN_PROG);
    let d = h.diagnostics(FIX_MAIN);
    assert!(d.is_empty(), "{d:?}");
    let hover = |h: &mut Harness, needle: &str, nth: usize, delta: usize| h.request("textDocument/hover", at(FIX_MAIN, pos_of(DYN_PROG, needle, nth, delta))).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
    let t = hover(&mut h, "area(), ", 0, 1);
    assert!(t.contains("fn Shape.area(self) -> i64") && t.contains("The area."), "hover on a call through a trait object: {t}");
    let r = h.request("textDocument/definition", at(FIX_MAIN, pos_of(DYN_PROG, "area(), ", 0, 1))).unwrap();
    let r = if let Json::Arr(v) = &r { v[0].clone() } else { r };
    let st = r.get("range").get("start");
    assert_eq!((st.get("line").num().unwrap() as usize, st.get("character").num().unwrap() as usize), pos_of(DYN_PROG, "area(self) -> i64;", 0, 0));
    let t = hover(&mut h, "Shape = box", 0, 1);
    assert!(t.contains("Shape"), "hover on `dyn Shape`: {t}");
    // Completion after `.`.
    let text = DYN_PROG.replace("print(b.area(), \"\\n\");", "print(b.ar, \"\\n\");");
    h.change(FIX_MAIN, &text);
    let r = h.request("textDocument/completion", at(FIX_MAIN, pos_of(&text, "b.ar", 0, 4))).unwrap();
    let labels: Vec<String> = r.arr().iter().filter_map(|x| x.get("label").str().map(str::to_string)).collect();
    assert!(labels.contains(&"area".to_string()) && !labels.contains(&"make".to_string()), "after `.` on a `box dyn Shape`: {labels:?}");
    let text = DYN_PROG.replace("print(it.count(), \"\\n\");", "print(it.co, \"\\n\");");
    h.change(FIX_MAIN, &text);
    let r = h.request("textDocument/completion", at(FIX_MAIN, pos_of(&text, "it.co", 0, 5))).unwrap();
    let labels: Vec<String> = r.arr().iter().filter_map(|x| x.get("label").str().map(str::to_string)).collect();
    assert!(["count", "map", "next", "sum"].iter().all(|m| labels.contains(&m.to_string())), "after `.` on a `box dyn Iterator`: {labels:?}");
    // After `dyn `: `Shape` (and `Display`), not `Limits` or `Ord`.
    let text = DYN_PROG.replace("let b: box dyn Shape = box Sq { s: 2 };", "let b: box dyn ");
    h.change(FIX_MAIN, &text);
    let r = h.request("textDocument/completion", at(FIX_MAIN, pos_of(&text, "box dyn \n", 0, 8))).unwrap();
    let labels: Vec<String> = r.arr().iter().filter_map(|x| x.get("label").str().map(str::to_string)).collect();
    assert!(labels.contains(&"Shape".to_string()) && labels.contains(&"Display".to_string()) && !labels.contains(&"Limits".to_string()) && !labels.contains(&"Ord".to_string()), "after `dyn `: {labels:?}");
}

/// The built review's tools MINOR 1, MINOR 3 and NIT 1: signature help on
/// a call of a `box dyn Fn` value; completion after `box dyn ` in a file
/// never analysed cleanly; a `*dyn Iterator` offers no by-value method.
fn dyn_signature_broken_completion() {
    let mut h = Harness::new(Target::X86_64Linux);
    let text = "fn main() {\n    let f: box dyn Fn(i64, bool) -> i64 = box |x: i64, y: bool| x;\n    print(f(1, true), \"\\n\");\n}\n";
    h.open(FIX_MAIN, text);
    let d = h.diagnostics(FIX_MAIN);
    assert!(d.is_empty(), "{d:?}");
    let r = h.request("textDocument/signatureHelp", at(FIX_MAIN, pos_of(text, "f(1, true)", 0, 5))).unwrap();
    let label = r.get("signatures").arr()[0].get("label").str().unwrap_or("").to_string();
    assert_eq!(label, "f: Fn(i64, bool) -> i64", "signature help on a `box dyn Fn` call");
    assert_eq!(r.get("activeParameter").num(), Some(1.0), "{r:?}");
    // A file that never analysed cleanly.
    let mut h = Harness::new(Target::X86_64Linux);
    let text = "trait Grow {\n    fn grow(var self);\n}\nfn main() {\n    let x: box dyn \n    print(1);\n}\n";
    h.open(FIX_MAIN, text);
    let r = h.request("textDocument/completion", at(FIX_MAIN, pos_of(text, "box dyn ", 0, 8))).unwrap();
    let labels: Vec<String> = r.arr().iter().filter_map(|x| x.get("label").str().map(str::to_string)).collect();
    assert!(["Grow", "Display", "Debug", "Iterator", "Fn"].iter().all(|m| labels.contains(&m.to_string())) && !labels.contains(&"Ord".to_string()), "after `box dyn ` in a broken file: {labels:?}");
    // Through a view of an iterator: `next` and `nth`, not `count`.
    let mut h = Harness::new(Target::X86_64Linux);
    let text = "fn main() {\n    var r = 0..3;\n    let it: *dyn Iterator<Item = i64> = &r;\n    print(it.n, \"\\n\");\n}\n";
    h.open(FIX_MAIN, text);
    let r = h.request("textDocument/completion", at(FIX_MAIN, pos_of(text, "it.n", 0, 4))).unwrap();
    let labels: Vec<String> = r.arr().iter().filter_map(|x| x.get("label").str().map(str::to_string)).collect();
    assert!(labels.contains(&"next".to_string()) && labels.contains(&"nth".to_string()) && !labels.contains(&"count".to_string()) && !labels.contains(&"last".to_string()), "after `.` on a `*dyn Iterator`: {labels:?}");
}

fn dyn_quick_fixes() {
    let base = "trait Shape {\n    fn area(self) -> i64;\n}\nstruct Sq {\n    s: i64,\n}\nimpl Shape for Sq {\n    fn area(self) -> i64 {\n        self.s\n    }\n}\nfn main() {\n    let b: box dyn Shape = Sq { s: 2 };\n    print(b.area(), \"\\n\");\n}\n";
    let t = fix1(base, "mismatched types", "box it");
    assert!(t.contains("let b: box dyn Shape = box Sq { s: 2 };"), "{t}");
    let base = "trait Shape {\n    fn area(self) -> i64;\n}\nstruct Sq {\n    s: i64,\n}\nimpl Shape for Sq {\n    fn area(self) -> i64 {\n        self.s\n    }\n}\nfn main() {\n    let b: box dyn Shape = box Sq { s: 2 };\n    free(b);\n}\n";
    let t = fix1(base, "could leak", "write `drop(b)`");
    assert!(t.contains("    drop(b);\n"), "{t}");
    for t in [t] {
        let mut h = Harness::new(Target::X86_64Linux);
        h.open(FIX_MAIN, &t);
        assert!(h.diagnostics(FIX_MAIN).is_empty(), "{t}");
    }
}

/// Milestone LT1 (plan §38.7.4), LT3a (§38.32): hover on a function shows
/// its signature with every lifetime, the elided ones named as Kl would
/// write them, and the line on its lifetimes.
fn hover_lifetimes() {
    let text = "struct L<'a> { s: str }\n\nfn longest<'a>(x: str<'a>, y: str<'a>) -> str<'a> {\n    x\n}\n\nfn src(p: *const L) -> str {\n    p.s\n}\n\nfn main() {\n    let l = L { s: \"x\" };\n    print(longest(src(&l), \"y\"));\n    print(first(\"a,b\", \",\"), two(&l, 1));\n}\n\nfn first<'a>(x: str<'a>, sep: str) -> str<'a> {\n    x\n}\n\nfn two<T>(l: *const L, t: T) -> Option<str> {\n    Some(l.s)\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    let hover = |h: &mut Harness, line: usize, col: usize| h.request("textDocument/hover", at(FIX_MAIN, (line, col))).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
    let a = hover(&mut h, 12, 10);
    assert!(a.contains("fn longest<'a>(x: str<'a>, y: str<'a>) -> str<'a>"), "{a}");
    assert!(a.contains("lifetimes: `x`: 'a; `y`: 'a; the result: 'a"), "{a}");
    assert!(!a.contains("elided"), "{a}");
    // Held elision: the parameter's two elided lifetimes named, the result `'_`.
    let b = hover(&mut h, 12, 19);
    assert!(b.contains("fn src<'a, 'b>(p: *'a const L<'b>) -> str<'_>"), "{b}");
    assert!(b.contains("`p`: 'a, what it holds 'b; the result: what `p` holds, or `p` itself"), "{b}");
    assert!(b.contains("elided lifetimes, named here: `'a`, `'b`"), "{b}");
    // An elided lifetime beside a named one gets a name the function doesn't use.
    let c = hover(&mut h, 13, 11);
    assert!(c.contains("fn first<'a, 'b>(x: str<'a>, sep: str<'b>) -> str<'a>"), "{c}");
    // A generic function: lifetimes before its type parameters; the
    // result's elided lifetime is the one candidate's.
    let d = hover(&mut h, 13, 30);
    assert!(d.contains("fn two<'a, 'b, T>(l: *'a const L<'b>, t: T) -> Option<str<'_>>"), "{d}");
}

/// LT3a: an `impl`'s lifetime and a method's own in the hover; `Self`.
fn hover_lifetimes_methods() {
    let text = "struct Lexer<'a> { src: str, pos: i64 }\n\nimpl<'a> Lexer<'a> {\n    fn new(src: str<'a>) -> Self {\n        Lexer { src: src, pos: 0 }\n    }\n\n    fn pick(self, other: str) -> str<'a> {\n        self.src\n    }\n}\n\nfn main() {\n    let t = format(\"x y\");\n    let lx = Lexer.new(t[..]);\n    print(lx.pick(\"z\"), \"\\n\");\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let hover = |h: &mut Harness, line: usize, col: usize| h.request("textDocument/hover", at(FIX_MAIN, (line, col))).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
    let a = hover(&mut h, 14, 20);
    assert!(a.contains("fn Lexer.new(src: str<'a>) -> Lexer<'a>"), "{a}");
    let b = hover(&mut h, 15, 14);
    // The receiver's own elided lifetime is `'b` (in the line), so `other` gets `'c`.
    assert!(b.contains("fn Lexer.pick<'c>(self, other: str<'c>) -> str<'a>"), "{b}");
    assert!(b.contains("`self`: 'b, what it holds 'a; `other`: 'c; the result: 'a"), "{b}");
}

/// LT3a (plan §38.32): hover, definition and references on a lifetime,
/// within its binder; a label of the same name apart.
fn lifetime_hover_definition_references() {
    let text = "struct L<'a> { s: str<'a> }\n\nimpl L {\n    fn get(self) -> str<'a> {\n        self.s\n    }\n}\n\nfn either<'a, 'b: 'a>(x: str<'a>, y: str<'b>) -> str<'a> {\n    'a: loop {\n        break 'a;\n    }\n    if x.len > y.len { x } else { y }\n}\n\nfn keep(s: str<'static>) -> i64 {\n    s.len\n}\n\nfn main() {\n    let l = L { s: \"x\" };\n    print(either(l.get(), \"y\"), keep(\"z\"), \"\\n\");\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let pos = |needle: &str, k: usize, delta: usize| {
        let off = text.match_indices(needle).nth(k).unwrap_or_else(|| panic!("{needle}")).0 + delta;
        lc(text, off)
    };
    let hover = |h: &mut Harness, p: (usize, usize)| h.request("textDocument/hover", at(FIX_MAIN, p)).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
    // The struct's lifetime, in its declaration and in `impl L` (which writes none).
    let a = hover(&mut h, pos("str<'a> }", 0, 5));
    assert!(a.contains("`L`'s lifetime, declared by `struct L<'a>`"), "{a}");
    let b = hover(&mut h, pos("str<'a> {", 0, 5));
    assert!(b.contains("This `impl` of `L` writes no lifetime"), "{b}");
    // A function's, with its bound.
    let c = hover(&mut h, pos("'b: 'a>", 0, 1));
    assert!(c.contains("'b: 'a") && c.contains("a lifetime of `fn either<'a, 'b: 'a>`: it outlives `'a`"), "{c}");
    let st = hover(&mut h, pos("'static", 0, 2));
    assert!(st.contains("lives as long as the program"), "{st}");
    // Definition: the use in `impl L` goes to the struct's declaration.
    let d = h.request("textDocument/definition", at(FIX_MAIN, pos("str<'a> {", 0, 5))).unwrap();
    assert_eq!(d.get("range").get("start").get("character").num(), Some(9.0), "{d}");
    assert_eq!(d.get("range").get("start").get("line").num(), Some(0.0), "{d}");
    // A label's definition is its loop's label.
    let e = h.request("textDocument/definition", at(FIX_MAIN, pos("break 'a", 0, 7))).unwrap();
    assert_eq!(e.get("range").get("start").get("line").num(), Some(9.0), "{e}");
    // References: `either`'s `'a` (its declaration, the bound, `x`'s, the
    // result's), not the label's, not the struct's.
    let r = h.request("textDocument/references", obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))])), ("position", { let p = pos("either<'a", 0, 8); obj(vec![("line", n(p.0 as f64)), ("character", n(p.1 as f64))]) }), ("context", obj(vec![("includeDeclaration", Json::Bool(true))]))])).unwrap();
    let lines: Vec<f64> = r.arr().iter().map(|l| l.get("range").get("start").get("line").num().unwrap()).collect();
    assert_eq!(lines, vec![8.0; 4], "{r}");
    let r = h.request("textDocument/references", obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))])), ("position", { let p = pos("L<'a>", 0, 3); obj(vec![("line", n(p.0 as f64)), ("character", n(p.1 as f64))]) }), ("context", obj(vec![("includeDeclaration", Json::Bool(true))]))])).unwrap();
    let lines: Vec<f64> = r.arr().iter().map(|l| l.get("range").get("start").get("line").num().unwrap()).collect();
    assert_eq!(lines, vec![0.0, 0.0, 3.0], "{r}");
}

/// LT3a (plan §38.32): rename of a lifetime, within its binder; refused
/// for `'static`, `'_`, a clash, and an undeclared one.
fn rename_lifetimes() {
    let text = "struct L<'a> { s: str<'a> }\n\nimpl L {\n    fn get(self) -> str<'a> {\n        self.s\n    }\n}\n\nfn either<'a, 'b: 'a>(x: str<'a>, y: str<'b>) -> str<'a> {\n    'a: loop {\n        break 'a;\n    }\n    if x.len > y.len { x } else { y }\n}\n\nfn keep(s: str<'static>) -> i64 {\n    s.len\n}\n\nfn main() {\n    let l = L { s: \"x\" };\n    let t: str<'_> = l.get();\n    print(either(t, \"y\"), keep(\"z\"), \"\\n\");\n}\n";
    let path = std::env::temp_dir().join(format!("kl-lt3a-rename-{}.kl", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let uri = path_to_uri(&path.to_string_lossy());
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(&uri, text);
    let pos = |needle: &str, k: usize, delta: usize| lc(text, text.match_indices(needle).nth(k).unwrap_or_else(|| panic!("{needle}")).0 + delta);
    let rename = |h: &mut Harness, p: (usize, usize), new: &str| -> Result<String, String> {
        let e = h.request("textDocument/rename", rename_params(&uri, p, new))?;
        let mut texts = HashMap::new();
        apply(&e, &mut texts);
        Ok(texts.into_values().next().unwrap_or_default())
    };
    // `either`'s `'a`: five places, not the label, not the struct's.
    let t = rename(&mut h, pos("either<'a", 0, 8), "'x").unwrap();
    assert!(t.contains("fn either<'x, 'b: 'x>(x: str<'x>, y: str<'b>) -> str<'x> {\n    'a: loop {\n        break 'a;"), "{t}");
    assert!(t.contains("struct L<'a> { s: str<'a> }") && t.contains("fn get(self) -> str<'a>"), "{t}");
    // The new name may be given without its quote.
    let t = rename(&mut h, pos("'b: 'a", 0, 1), "long").unwrap();
    assert!(t.contains("fn either<'a, 'long: 'a>(x: str<'a>, y: str<'long>)"), "{t}");
    // The struct's: its declaration, its field and `impl L` (which names it).
    let t = rename(&mut h, pos("L<'a>", 0, 3), "src").unwrap();
    assert!(t.contains("struct L<'src> { s: str<'src> }") && t.contains("fn get(self) -> str<'src>"), "{t}");
    assert!(t.contains("fn either<'a, 'b: 'a>"), "{t}");
    // Refused: a clash, `'static`, `'_`, a name that isn't one.
    let e = rename(&mut h, pos("either<'a", 0, 8), "b").unwrap_err();
    assert!(e.contains("can't rename `'a` to `'b`"), "{e}");
    let e = rename(&mut h, pos("either<'a", 0, 8), "static").unwrap_err();
    assert!(e.contains("`'static` is Kl's own lifetime"), "{e}");
    let e = rename(&mut h, pos("either<'a", 0, 8), "9x").unwrap_err();
    assert!(e.contains("isn't a lifetime"), "{e}");
    let e = h.request("textDocument/prepareRename", at(&uri, pos("'static", 0, 2))).unwrap_err();
    assert!(e.contains("`'static` is Kl's own lifetime"), "{e}");
    let e = h.request("textDocument/prepareRename", at(&uri, pos("'_>", 0, 1))).unwrap_err();
    assert!(e.contains("`'_` is an elided lifetime"), "{e}");
    // prepareRename gives the name without its quote.
    let p = h.request("textDocument/prepareRename", at(&uri, pos("either<'a", 0, 8))).unwrap();
    assert_eq!(p.get("placeholder").str(), Some("a"), "{p}");
    // The label is renamed as a label: the lifetime of the same name stays.
    let t = rename(&mut h, pos("break 'a", 0, 7), "out").unwrap();
    assert!(t.contains("'out: loop {\n        break 'out;") && t.contains("fn either<'a, 'b: 'a>"), "{t}");
    let _ = std::fs::remove_file(&path);
}

/// LT3a: the `impl`'s lifetime renamed in its header and its methods; a
/// method's own lifetime can't take the `impl`'s name.
fn rename_impl_lifetime() {
    let text = "struct Lexer<'a> { src: str, pos: i64 }\n\nimpl<'a> Lexer<'a> {\n    fn new(src: str<'a>) -> Lexer<'a> {\n        Lexer { src: src, pos: 0 }\n    }\n\n    fn rest(self) -> str<'a> {\n        self.src[self.pos..]\n    }\n}\n\nfn pair<'p>(x: str<'p>, l: *const Lexer) -> str<'p> {\n    x\n}\n\nfn main() {\n    let t = format(\"one\");\n    let lx = Lexer.new(t[..]);\n    print(pair(lx.rest(), &lx), \"\\n\");\n}\n";
    let path = std::env::temp_dir().join(format!("kl-lt3a-rename-impl-{}.kl", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let uri = path_to_uri(&path.to_string_lossy());
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(&uri, text);
    assert!(h.diagnostics(&uri).is_empty(), "{:?}", h.diagnostics(&uri));
    let pos = |needle: &str, k: usize, delta: usize| lc(text, text.match_indices(needle).nth(k).unwrap_or_else(|| panic!("{needle}")).0 + delta);
    let rename = |h: &mut Harness, p: (usize, usize), new: &str| -> Result<String, String> {
        let e = h.request("textDocument/rename", rename_params(&uri, p, new))?;
        let mut texts = HashMap::new();
        apply(&e, &mut texts);
        Ok(texts.into_values().next().unwrap_or_default())
    };
    let t = rename(&mut h, pos("impl<'a>", 0, 6), "t").unwrap();
    assert!(t.contains("impl<'t> Lexer<'t> {\n    fn new(src: str<'t>) -> Lexer<'t>") && t.contains("fn rest(self) -> str<'t>"), "{t}");
    assert!(t.contains("struct Lexer<'a>"), "{t}");
    // `'p` to `'a` is fine (no `'a` around `pair`); the struct's `'a` to
    // `'p` too (`pair` isn't in its scope).
    assert!(rename(&mut h, pos("pair<'p>", 0, 6), "a").is_ok());
    assert!(rename(&mut h, pos("Lexer<'a> {", 0, 7), "p").is_ok());
    let _ = std::fs::remove_file(&path);
}

/// LT3a (plan §38.32): semantic tokens tell lifetimes from labels; the
/// legend is in the capabilities.
fn semantic_tokens_lifetimes_and_labels() {
    let mut h = Harness::new(Target::X86_64Linux);
    let init = h.request("initialize", obj(vec![("capabilities", obj(Vec::new()))])).unwrap();
    let legend = init.get("capabilities").get("semanticTokensProvider").get("legend");
    assert_eq!(legend.get("tokenTypes").to_string(), "[\"lifetime\",\"label\"]");
    assert_eq!(legend.get("tokenModifiers").to_string(), "[\"declaration\",\"defaultLibrary\"]");
    let text = "fn f<'a>(x: str<'a>, c: u8) -> str<'a> {\n    'a: loop {\n        break 'a;\n    }\n    let d = 'a';\n    x\n}\n\nfn g(s: str<'static>) {}\n\nfn main() {\n    print(f(\"x\", 1));\n}\n";
    h.open(FIX_MAIN, text);
    let r = h.request("textDocument/semanticTokens/full", obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))]))])).unwrap();
    let data: Vec<u32> = r.get("data").arr().iter().map(|x| x.num().unwrap() as u32).collect();
    // `'a` declared (0,5), `'a` (0,16), `'a` (0,35), the label declared
    // (1,4), the label (2,14), `'static` (8,12); `'a'` is a character.
    assert_eq!(data, vec![0, 5, 2, 0, 1, 0, 11, 2, 0, 0, 0, 19, 2, 0, 0, 1, 4, 2, 1, 1, 1, 14, 2, 1, 0, 6, 12, 7, 0, 2], "{r}");
}

/// LT3a (plan §38.32): the quick fix "name the lifetime" (E2's help)
/// writes `'a` on the parameters the result may view and on the result.
fn quick_fix_name_the_lifetime() {
    let t = fix1("fn bigger(a: *const i64, b: *const i64) -> *const i64 {\n    if *a > *b { a } else { b }\n}\n\nfn main() {\n    let x = 1;\n    let y = 2;\n    print(*bigger(&x, &y));\n}\n", "callers couldn't tell", "name the lifetime");
    assert!(t.starts_with("fn bigger<'a>(a: *'a const i64, b: *'a const i64) -> *'a const i64 {"), "{t}");
    // A view struct, a `str`, a generic function, a parameter the result
    // can't view (left alone).
    let t = fix1("struct L<'a> { s: str }\n\nfn pick<T>(l: *const L, s: str, n: *i64, t: T) -> Option<str> {\n    if *n > 0 { Some(l.s) } else { Some(s) }\n}\n\nfn main() {\n    var n = 1;\n    let l = L { s: \"a\" };\n    print(pick(&l, \"b\", &n, 1).unwrap());\n}\n", "callers couldn't tell", "name the lifetime");
    assert!(t.contains("fn pick<'a, T>(l: *const L<'a>, s: str<'a>, n: *i64, t: T) -> Option<str<'a>> {"), "{t}");
    // LT3a2 (m5): the held form first (the struct may change while the
    // result lives, as the guide's `src_of`); LD139's form second.
    let prog = "struct Lexer<'a> { src: str, pos: i64 }\n\nfn pick(lx: *const Lexer, y: str) -> str {\n    lx.src\n}\n\nfn main() {\n    var l = Lexer { src: \"ab\", pos: 0 };\n    let r = pick(&l, \"c\");\n    l.pos = 1;\n    print(r, l.pos);\n}\n";
    let t = fix1(prog, "callers couldn't tell", "on what the view structs hold");
    assert!(t.contains("fn pick<'a>(lx: *const Lexer<'a>, y: str<'a>) -> str<'a> {"), "{t}");
    let both = quick_fix(&[(FIX_MAIN, &prog.replace("    l.pos = 1;\n", ""))], FIX_MAIN, "callers couldn't tell", "on the views of the structs too", Target::X86_64Linux).remove(0).1;
    assert!(both.contains("fn pick<'a>(lx: *'a const Lexer<'a>, y: str<'a>) -> str<'a> {"), "{both}");
}

/// LT3a2 (M1, m1, m2, m3, m4, n1): the hover keeps a `where` clause and
/// inline bounds; a trait's methods and a function whose result views
/// nothing are shown as written (their written lifetimes kept); the line
/// says `'_` only where it is written; a trait `impl`'s lifetime can't be
/// named by its methods; `impl Lexer<'a>` without `impl<'a>` binds nothing.
fn hover_lifetimes_review() {
    let text = "struct Lexer<'a> { src: str, pos: i64 }\n\ntrait Named {\n    fn name(self) -> str;\n    fn first(x: str) -> str;\n}\n\nimpl<'a> Named for Lexer<'a> {\n    fn name(self) -> str { self.src }\n    fn first(x: str) -> str { x }\n}\n\nimpl Lexer {\n    fn word(var self) -> str { self.src }\n}\n\nfn big<T>(xs: []const T) -> *const T where T: Ord /* ordered */ {\n    &xs[0]\n}\n\nfn big2<T: Ord>(xs: []const T) -> *const T {\n    &xs[0]\n}\n\nvar KEPT: [dyn]str = [];\n\nfn keep(name: str<'static>) {\n    KEPT.push(name);\n}\n\nfn both<'a>(x: str<'a>, y: *'a const i64) -> i64 {\n    *y\n}\n\nfn main() {\n    var l = Lexer { src: \"a\", pos: 0 };\n    let xs = [1, 2];\n    print(*big(xs[..]), *big2(xs[..]));\n    print(l.name(), l.word());\n    print(both(\"c\", &xs[0]));\n    keep(\"d\");\n    KEPT = [];\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let pos = |needle: &str, delta: usize| lc(text, text.find(needle).unwrap_or_else(|| panic!("{needle}")) + delta);
    let hover = |h: &mut Harness, p: (usize, usize)| h.request("textDocument/hover", at(FIX_MAIN, p)).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
    let w = hover(&mut h, pos("*big(", 2));
    assert!(w.contains("fn big<'a, T>(xs: []'a const T) -> *'a const T where T: Ord\n"), "{w}");
    let b = hover(&mut h, pos("*big2(", 2));
    assert!(b.contains("fn big2<'a, T: Ord>(xs: []'a const T) -> *'a const T"), "{b}");
    // A trait's methods: as written, nothing added.
    let n = hover(&mut h, pos("l.name()", 3));
    assert!(n.contains("name(self) -> str") && !n.contains("name<'"), "{n}");
    let f = hover(&mut h, pos("first(x: str) -> str { x }", 1));
    assert!(f.contains("first(x: str) -> str") && !f.contains("first<'"), "{f}");
    // Held elision on the receiver: nothing written, none said.
    let wd = hover(&mut h, pos("l.word()", 3));
    assert!(wd.contains("fn Lexer.word(var self) -> str\n") && wd.contains("as its body decides (held elision)") && !wd.contains("written `'_`") && !wd.contains("elided lifetimes"), "{wd}");
    // No view result: as written, lifetimes kept.
    let k = hover(&mut h, pos("keep(\"d\")", 1));
    assert!(k.contains("fn keep(name: str<'static>)") && k.contains("lifetimes: `name`: 'static"), "{k}");
    let bo = hover(&mut h, pos("both(\"c\"", 1));
    assert!(bo.contains("fn both<'a>(x: str<'a>, y: *'a const i64) -> i64"), "{bo}");
    // A trait `impl`'s lifetime.
    let ti = hover(&mut h, pos("impl<'a> Named", 5));
    assert!(ti.contains("its methods can't name it yet"), "{ti}");
    // `impl Lexer<'a>` (refused: `'a` isn't declared) binds nothing.
    let bad = "struct Lexer<'a> { src: str }\n\nimpl Lexer<'a> {\n    fn get(self) -> str<'a> { self.src }\n}\n\nfn main() {}\n";
    h.change(FIX_MAIN, bad);
    let u = hover(&mut h, lc(bad, bad.find("Lexer<'a> {\n    fn").unwrap() + 7));
    assert!(u.contains("isn't declared here"), "{u}");
}

/// Milestone LT2's built-in methods (plan §38.29.4): completed after a
/// type's own (`iter` on what lends a slice, `iter_mut` on a writable one,
/// `bytes` on a str or String, `copied` and `cloned` on an iterator), and
/// a hover on each that shows its entry.
fn lt2_builtins_completion_hover() {
    let labels = |h: &mut Harness, text: &str, needle: &str, delta: usize| -> Vec<String> {
        h.change(FIX_MAIN, text);
        h.request("textDocument/completion", at(FIX_MAIN, pos_of(text, needle, 0, delta))).unwrap().arr().iter().filter_map(|x| x.get("label").str().map(str::to_string)).collect()
    };
    let mut h = Harness::new(Target::X86_64Linux);
    let base = "fn f(w: [dyn]i64, p: *const [dyn]i64, s: str, t: String) -> i64 {\n    HERE\n    0\n}\nfn main() {}\n";
    h.open(FIX_MAIN, base);
    for (here, needle, delta, want, not) in [
        ("let i = w.ite", "w.ite", 5, &["iter", "iter_mut", "into_iter"][..], &[][..]),
        ("let i = p.ite", "p.ite", 5, &["iter"], &["iter_mut"]),
        ("let i = s.by", "s.by", 4, &["bytes"], &["iter"]),
        ("let i = t.by", "t.by", 4, &["bytes"], &[]),
        ("let i = w.iter().co", "iter().co", 9, &["copied", "cloned", "count"], &[]),
    ] {
        let text = base.replace("HERE", here);
        let l = labels(&mut h, &text, needle, delta);
        for w in want {
            assert!(l.contains(&w.to_string()), "`{here}`: no {w} in {l:?}");
        }
        for w in not {
            assert!(!l.contains(&w.to_string()), "`{here}`: {w} in {l:?}");
        }
    }
    let prog = "fn main() {\n    var v: [dyn]i64 = [];\n    v.push(3);\n    let n = v.iter().copied().count();\n    let s = format(\"a b\");\n    let k = s.bytes().count();\n    print(n + k, \"\\n\");\n}\n";
    h.change(FIX_MAIN, prog);
    let d = h.diagnostics(FIX_MAIN);
    assert!(d.is_empty(), "{d:?}");
    for (needle, delta, want) in [("iter()", 1, "xs.iter()"), ("copied()", 1, "it.copied()"), ("bytes()", 1, "s.bytes()")] {
        let t = h.request("textDocument/hover", at(FIX_MAIN, pos_of(prog, needle, 0, delta))).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
        assert!(t.contains(want), "hover on `{needle}`: {t}");
    }
}

/// LT3a3 (after LT1x and LT2): the hover on a function that stores across
/// its parameter's parts keeps LT1x's line beside its lifetimes, and a
/// function iterating with LT2's `iter()` shows its lifetimes.
fn hover_lifetimes_with_lt1x_lt2() {
    let text = "struct Lexer<'a> { src: str, pos: i64, peeked: Option<str> }\n\nimpl Lexer {\n    fn next_word(var self) -> Option<str> {\n        if self.pos >= self.src.len { return None; }\n        let s = self.pos;\n        self.pos += 1;\n        Some(self.src[s..s + 1])\n    }\n\n    fn peek(var self) -> Option<str> {\n        if self.peeked.is_none() { self.peeked = self.next_word(); }\n        self.peeked\n    }\n}\n\nfn first_big<'a>(xs: []'a const i64, d: *'a const i64) -> *'a const i64 {\n    for x in xs.iter() {\n        if *x > 1 { return x; }\n    }\n    d\n}\n\nfn count(s: str) -> i64 {\n    var n = 0;\n    for b in s.bytes() {\n        if b == 'a' { n += 1; }\n    }\n    n\n}\n\nfn main() {\n    let t = format(\"abc\");\n    var lx = Lexer { src: t[..], pos: 0, peeked: None };\n    print(lx.peek().unwrap(), \"\\n\");\n    let ws = [1, 2, 3];\n    let n = 0;\n    print(*first_big(ws[..], &n), count(\"banana\"), \"\\n\");\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let pos = |needle: &str, delta: usize| lc(text, text.find(needle).unwrap_or_else(|| panic!("{needle}")) + delta);
    let hover = |h: &mut Harness, p: (usize, usize)| h.request("textDocument/hover", at(FIX_MAIN, p)).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
    let p = hover(&mut h, pos("lx.peek()", 4));
    assert!(p.contains("fn Lexer.peek(var self) -> Option<str>") && p.contains("it stores into one of its parameter's parts from another") && p.contains("lifetimes: `self`: 'b, what it holds 'a"), "{p}");
    let f = hover(&mut h, pos("*first_big(", 2));
    assert!(f.contains("fn first_big<'a>(xs: []'a const i64, d: *'a const i64) -> *'a const i64"), "{f}");
    let i = hover(&mut h, pos("xs.iter()", 4));
    assert!(i.contains("xs.iter() -> iter.Iter<T>"), "{i}");
}

/// Milestone LT1b-2c (plan §38.30.17): the hover with two lifetimes per
/// declaration: a split parameter's lifetimes by index, an elided pair
/// named, a result of the one candidate's, the line's note, and the
/// lifetime hover in a two-lifetime declaration.
fn hover_two_lifetimes() {
    let text = "struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\n\nfn gx<'a, 'b>(t: *const Two<'a, 'b>) -> str<'a> {\n    t.x\n}\n\nfn mk(x: str) -> Two {\n    Two { x: x, y: \"lit\" }\n}\n\nfn pick<'a>(t: *const Two, s: str<'a>) -> str<'a> {\n    s\n}\n\nimpl Two {\n    fn gy(self) -> str<'b> {\n        self.y\n    }\n}\n\nfn main() {\n    let t = mk(\"a\");\n    print(gx(&t), pick(&t, \"b\"), t.gy(), \"\\n\");\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let pos = |needle: &str, delta: usize| lc(text, text.find(needle).unwrap_or_else(|| panic!("{needle}")) + delta);
    let hover = |h: &mut Harness, p: (usize, usize)| h.request("textDocument/hover", at(FIX_MAIN, p)).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
    let g = hover(&mut h, pos("gx(&t)", 1));
    assert!(g.contains("fn gx<'a, 'b, 'c>(t: *'c const Two<'a, 'b>) -> str<'a>"), "{g}");
    assert!(g.contains("`t`: 'c, what it holds 'a + 'b (each part read at its own lifetime); the result: 'a"), "{g}");
    let m = hover(&mut h, pos("mk(\"a\")", 1));
    assert!(m.contains("fn mk<'a>(x: str<'a>) -> Two<'a, 'a>"), "{m}");
    let p = hover(&mut h, pos("pick(&t", 1));
    assert!(p.contains("fn pick<'a, 'b, 'c, 'd>(t: *'b const Two<'c, 'd>, s: str<'a>) -> str<'a>"), "{p}");
    let y = hover(&mut h, pos("t.gy()", 3));
    assert!(y.contains("-> str<'b>"), "{y}");
    // A lifetime of the declaration: its binder; `impl Two` names both.
    let b = hover(&mut h, pos("str<'b> }", 5));
    assert!(b.contains("one of `Two`'s two lifetimes, declared by `struct Two<'a, 'b>`: the views its fields write with `'b` live for it"), "{b}");
    let c = hover(&mut h, pos("str<'b> {\n        self.y", 5));
    assert!(c.contains("struct Two<'a, 'b>") && c.contains("This `impl` of `Two` writes no lifetime"), "{c}");
}

/// Milestone LT1b-2c, verify2 (MINOR 1, NIT 1, NIT 2, NIT 4): the hover on
/// a two-lifetime declaration's name, references and rename of `'b` in
/// `impl Two` (LD287), written `'_` slots, an unspaced declaration, an
/// unsplit pair.
fn two_lifetimes_tools() {
    let text = "struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\n\nenum Tok<'p,'q> { A(str<'p>), B(str<'q>) }\n\nimpl Two {\n    fn gy(self) -> str<'b> {\n        self.y\n    }\n}\n\nfn p2<'b>(t: *const Two<'_, 'b>) -> str<'b> {\n    t.y\n}\n\nfn k8<'r>(o: Option<Two>, s: str<'r>) -> str<'r> {\n    s\n}\n\nfn main() {\n    let t = Two { x: \"a\", y: \"b\" };\n    let k = Tok.A(\"p\");\n    print(t.gy(), p2(&t), k8(None, \"s\"), \"\\n\");\n}\n";
    let path = std::env::temp_dir().join(format!("kl-lt1b2-tools-{}.kl", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let uri = path_to_uri(&path.to_string_lossy());
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(&uri, text);
    assert!(h.diagnostics(&uri).is_empty(), "{:?}", h.diagnostics(&uri));
    let pos = |needle: &str, k: usize, delta: usize| lc(text, text.match_indices(needle).nth(k).unwrap_or_else(|| panic!("{needle}")).0 + delta);
    let hover = |h: &mut Harness, p: (usize, usize)| h.request("textDocument/hover", at(&uri, p)).unwrap().get("contents").get("value").str().unwrap_or("").to_string();
    // The declaration's name: both lifetimes, its fields as written.
    let d = hover(&mut h, pos("Two { x: \"a\"", 0, 1));
    assert!(d.contains("struct Two<'a, 'b> {\n    x: str<'a>,\n    y: str<'b>,\n}") && d.contains("(`<'a, 'b>`)"), "{d}");
    let e = hover(&mut h, pos("Tok.A", 0, 1));
    assert!(e.contains("enum Tok<'p, 'q>: i64 {\n    A(str<'p>) = 0,\n    B(str<'q>) = 1,\n}"), "{e}");
    // Unspaced: still one of two.
    let q = hover(&mut h, pos("str<'q>", 0, 5));
    assert!(q.contains("one of `Tok`'s two lifetimes"), "{q}");
    // A written `'_` slot, named by the split's index.
    let p = hover(&mut h, pos("p2(&t)", 0, 1));
    assert!(p.contains("fn p2<'b, 'a, 'c>(t: *'a const Two<'c, 'b>) -> str<'b>"), "{p}");
    // An unsplit pair: its two elided lifetimes, as the line has them.
    let k = hover(&mut h, pos("k8(None", 0, 1));
    assert!(k.contains("fn k8<'r, 'a, 'b>(o: Option<Two<'a, 'b>>, s: str<'r>) -> str<'r>") && k.contains("`o`: 'a + 'b"), "{k}");
    // References of `'b` in `impl Two`: the declaration's (three places).
    let r = h.request("textDocument/references", obj(vec![("textDocument", obj(vec![("uri", s(&uri))])), ("position", { let p = pos("str<'b> {\n        self.y", 0, 5); obj(vec![("line", n(p.0 as f64)), ("character", n(p.1 as f64))]) }), ("context", obj(vec![("includeDeclaration", Json::Bool(true))]))])).unwrap();
    let lines: Vec<f64> = r.arr().iter().map(|l| l.get("range").get("start").get("line").num().unwrap()).collect();
    assert_eq!(lines, vec![0.0, 0.0, 5.0], "{r}");
    // And its rename, `p2`'s own `'b` untouched.
    let e = h.request("textDocument/rename", rename_params(&uri, pos("str<'b> {\n        self.y", 0, 5), "'long")).unwrap();
    let mut texts = HashMap::new();
    apply(&e, &mut texts);
    let t = texts.into_values().next().unwrap_or_default();
    assert!(t.contains("struct Two<'a, 'long> { x: str<'a>, y: str<'long> }") && t.contains("fn gy(self) -> str<'long>") && t.contains("fn p2<'b>(t: *const Two<'_, 'b>) -> str<'b>"), "{t}");
    let _ = std::fs::remove_file(&path);
}

// ---- milestone LT3b: LT2's tools (plan §38.34) -------------------------------------------

/// The hover's text at the `delta`-th byte of the first `needle`.
fn hover_at(h: &mut Harness, text: &str, needle: &str, delta: usize) -> String {
    h.request("textDocument/hover", at(FIX_MAIN, pos_of(text, needle, 0, delta))).unwrap().get("contents").get("value").str().unwrap_or("").to_string()
}

const LT3B_PROG: &str = "use iter;

struct Pair<T> { a: T, b: T }

fn longest(ws: *const [dyn]str) -> i64 {
    let m = ws.iter().map(|w| w.len);
    m.max().unwrap_or(0)
}

fn main() {
    var v: [dyn]i64 = [];
    v.push(3);
    v.push(4);
    let k = 1;
    let r = &k;
    let t: i64 = v.iter().map(|x| *x + *r).sum();
    let c = v.iter().copied();
    let s = \"a b\";
    let nb = s.bytes().count();
    let it2: iter.Iter<i64> = v.iter();
    var ws: [dyn]str = [];
    ws.push(\"ab\");
    let n = ws.iter().filter(|w| (*w).len > 1).count();
    let z = v.iter().zip(ws.iter());
    let p: Pair<i64> = Pair { a: 1, b: 2 };
    print(t, c.count(), nb, it2.count(), n, z.count(), p.a, longest(&ws), \"\\n\");
}
";

/// H1 (LD451): the built-in methods' hover and signature help show the
/// call's instance, then the generic form; a type a program can't write
/// yet is said so (LD453).
fn lt3b_builtin_instance() {
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, LT3B_PROG);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let t = hover_at(&mut h, LT3B_PROG, "iter().map(|x|", 1);
    assert!(t.contains("xs.iter() -> iter.Iter<i64>") && t.contains("`T = i64`, the element") && t.contains("generic form") && t.contains("xs.iter() -> iter.Iter<T>"), "{t}");
    assert!(!t.contains("can't write it yet"), "{t}");
    let t = hover_at(&mut h, LT3B_PROG, "copied()", 1);
    assert!(t.contains("it.copied() -> iter.Copied<iter.Iter<i64>, i64>") && t.contains(UNWRITABLE), "{t}");
    let t = hover_at(&mut h, LT3B_PROG, "bytes()", 1);
    assert!(t.contains("s.bytes() -> iter.Bytes") && !t.contains("the element"), "{t}");
    let sig = h.request("textDocument/signatureHelp", at(FIX_MAIN, pos_of(LT3B_PROG, "iter();", 0, 5))).unwrap();
    assert!(sig.to_string().contains("iter() -> iter.Iter<i64>"), "{sig}");
}

/// H2–H5 (LD452–LD455): a type's arguments at a use (no lifetime among
/// them), a library declaration as its file writes it, an adapter's held
/// iterator, the view closure's line.
fn lt3b_types_and_adapters() {
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, LT3B_PROG);
    let t = hover_at(&mut h, LT3B_PROG, "Iter<i64> =", 1);
    assert!(t.contains("struct Iter<'a, T> {") && !t.contains("$iter") && t.contains("in klc's library `iter` (lib/iter.kl): named `iter.Iter`"), "{t}");
    assert!(t.contains("T = i64") && !t.contains("'a = "), "{t}");
    let t = hover_at(&mut h, LT3B_PROG, "Pair<i64> =", 1);
    assert!(t.contains("T = i64"), "{t}");
    let t = hover_at(&mut h, LT3B_PROG, "m = ws", 0);
    assert!(t.contains("a view: it holds `iter.Iter<str>` (klc's borrowing iterator") && t.contains("the sequence it iterates can't be changed or freed") && t.contains(UNWRITABLE), "{t}");
    let t = hover_at(&mut h, LT3B_PROG, "z = v", 0);
    assert!(t.contains("`iter.Iter<i64>`") && t.contains("`iter.Iter<str>`"), "{t}");
    let t = hover_at(&mut h, LT3B_PROG, "it2:", 0);
    assert!(!t.contains("can't write it yet"), "an `iter.Iter<i64>` can be written: {t}");
    let t = hover_at(&mut h, LT3B_PROG, "|x| *x + *r", 0);
    assert!(t.contains("klc's adapters (or generic code that only moves it on) may keep it") && !t.contains("only to a function that only calls it"), "{t}");
}

/// H6 (LD456): R9's parameter has its line, at its declaration and its
/// uses; H7 (LD457): go to definition of the five built-ins opens
/// lib/iter.kl's code.
fn lt3b_r9_hover_and_definition() {
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, LT3B_PROG);
    for (needle, delta) in [("|w| (*w)", 1), ("(*w).len", 2)] {
        let t = hover_at(&mut h, LT3B_PROG, needle, delta);
        assert!(t.contains("(plan §38.29, R9): read it in place here"), "{needle}: {t}");
    }
    let t = hover_at(&mut h, LT3B_PROG, "|w| w.len", 1);
    assert!(!t.contains("R9"), "`map`'s `*const str` parameter isn't R9's: {t}");
    let prog = "fn main() {\n    var v: [dyn]i64 = [];\n    v.push(1);\n    for x in v.iter_mut() { *x += 1; }\n    let a = v.iter().count();\n    let b = v.iter().copied().count();\n    let c = v.iter().cloned().count();\n    let d = \"ab\".bytes().count();\n    print(a + b + c + d, \"\\n\");\n}\n";
    h.change(FIX_MAIN, prog);
    for (needle, want) in [("iter_mut()", "fn iter_mut_of"), ("iter().count", "fn iter_of"), ("copied()", "pub struct Copied"), ("cloned()", "pub struct Cloned"), ("bytes()", "fn of(s: str)")] {
        let loc = h.request("textDocument/definition", at(FIX_MAIN, pos_of(prog, needle, 0, 1))).unwrap();
        let uri = loc.get("uri").str().unwrap_or_else(|| panic!("{needle}: {loc}"));
        assert!(uri.ends_with("/iter.kl"), "{needle}: {loc}");
        let text = std::fs::read_to_string(uri_to_path(uri)).unwrap();
        let line = loc.get("range").get("start").get("line").num().unwrap() as usize;
        assert!(text.lines().nth(line).is_some_and(|l| l.contains(want)), "{needle}: line {line} of iter.kl isn't `{want}`");
    }
}

/// QF1 (LD458): "collect `String`s", applied: the error gone and none new
/// (`fix1` checks it); not offered where the edited program would have a
/// new error (the review's a1, a3, a7) or the items aren't known to be
/// `str` (`chain`, an unwritten target).
fn lt3b_collect_strings() {
    let words = "struct Words<'a> { src: str, pos: i64 }\nimpl Iterator for Words {\n    type Item = str;\n    fn next(var self) -> Option<str> {\n        while self.pos < self.src.len && self.src[self.pos] == ' ' { self.pos += 1; }\n        if self.pos >= self.src.len { return None; }\n        let start = self.pos;\n        while self.pos < self.src.len && self.src[self.pos] != ' ' { self.pos += 1; }\n        Some(self.src[start..self.pos])\n    }\n}\n";
    let title = "collect `String`s";
    // (Milestone LT2x, X10: a `collect` into a `[dyn]str` is a holder now,
    // with no error to fix: c03, c16 and the turbofish compile.)
    let c03 = format!("{words}fn main() {{\n    let t = format(\"let x = 1\");\n    let ws: [dyn]str = Words {{ src: t[..], pos: 0 }}.collect();\n    print(ws.len, \"\\n\");\n}}\n");
    let c16 = "fn main() {\n    var ws: [dyn]str = [];\n    ws.push(\"a\");\n    ws.push(\"bb\");\n    let long: [dyn]str = ws.iter().copied().filter(|w| w.len > 1).collect();\n    print(long[0], \"\\n\");\n}\n";
    let tf = "fn main() {\n    var ws: [dyn]str = [];\n    ws.push(\"a\");\n    let n = ws.iter().copied().collect.<[dyn]str>().len;\n    print(n, \"\\n\");\n}\n";
    for prog in [c03.as_str(), c16, tf] {
        let mut h = Harness::new(Target::X86_64Linux);
        h.open(FIX_MAIN, prog);
        assert!(h.diagnostics(FIX_MAIN).is_empty(), "{prog}");
    }
    let s28 = format!("{words}fn main() {{\n    let t = format(\"let x = 1\");\n    let (a, b) = Words {{ src: t[..], pos: 0 }}.partition(|w| w.len > 1);\n    print(a[0], b[0], \"\\n\");\n}}\n");
    let t = fix1(&s28, "would put views in `[dyn]str`", title);
    assert!(t.contains("Words { src: t[..], pos: 0 }.map(|s| format(s)).partition(|w| w.len > 1)"), "{t}");
    // Not offered.
    let a1 = "fn main() {\n    var v: [dyn]str = [];\n    v.push(\"a\");\n    var ws: [dyn]str = v.iter().copied().collect();\n    ws.push(\"cc\");\n    print(ws.len, \"\\n\");\n}\n";
    let a3 = "fn total(xs: *const [dyn]str) -> i64 { xs.len }\nfn main() {\n    var v: [dyn]str = [];\n    v.push(\"a\");\n    let ws: [dyn]str = v.iter().copied().collect();\n    print(total(&ws), \"\\n\");\n}\n";
    let a7 = "fn f(v: *const [dyn]str) -> [dyn]str {\n    let r: [dyn]str = v.iter().copied().collect();\n    r\n}\nfn main() {\n    var v: [dyn]str = [];\n    v.push(\"a\");\n    print(f(&v).len, \"\\n\");\n}\n";
    // `chain` of an `IntoIter<str>` (c17): the view is the chain's own.
    let chain = "fn main() {\n    var a: [dyn]str = [];\n    a.push(\"x\");\n    var b: [dyn]str = [];\n    b.push(\"yy\");\n    var n = 0;\n    for w in a.iter().copied().chain(b.into_iter()) { n += w.len; }\n    print(n, \"\\n\");\n}\n";
    for prog in [a1, a3, a7, chain] {
        let mut h = Harness::new(Target::X86_64Linux);
        h.open(FIX_MAIN, prog);
        // (Milestone LT2x: a1 compiles; a3 and a7 are X7's errors now.)
        let Some(d) = h.diagnostics(FIX_MAIN).into_iter().next() else { continue };
        let params = obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))])), ("range", d.get("range").clone()), ("context", obj(vec![("diagnostics", Json::Arr(vec![d.clone()]))]))]);
        let actions = h.request("textDocument/codeAction", params).unwrap();
        assert!(!actions.to_string().contains(title), "offered in\n{prog}\n{actions}");
    }
}

/// QF2 (LD459): `(*w).len` through a view of a view, a struct's field and a
/// tuple's element too; checked as QF1.
fn lt3b_deref_twice() {
    let title = "read through both views";
    let t = fix1("fn main() {\n    var ws: [dyn]str = [];\n    ws.push(\"ab\");\n    let n = ws.iter().filter(|w| w.len > 1).count();\n    print(n, \"\\n\");\n}\n", "has no field `len`", title);
    assert!(t.contains("filter(|w| (*w).len > 1)"), "{t}");
    let t = fix1("struct Tok<'a> { text: str, n: i64 }\nfn main() {\n    let s = format(\"x\");\n    var ts: [dyn]Tok = [];\n    ts.push(Tok { text: s[..], n: 1 });\n    let n = ts.iter().filter(|t| t.n > 0).count();\n    print(n, \"\\n\");\n}\n", "has no field `n`", title);
    assert!(t.contains("filter(|t| (*t).n > 0)"), "{t}");
    let t = fix1("fn main() {\n    var ps: [dyn](i64, i64) = [];\n    ps.push((1, 2));\n    let n = ps.iter().filter(|p| p.0 > 0).count();\n    print(n, \"\\n\");\n}\n", "has no field `0`", title);
    assert!(t.contains("filter(|p| (*p).0 > 0)"), "{t}");
}

/// The built review's NITs (LT3b-6): QF2 on a `String`'s `len`; QF1's
/// `partition` retypes only its own `let`; H2 skips `A = A`; `bytes()`
/// isn't shown twice; a `zip`'s two sequences in the plural.
fn lt3b_review_nits() {
    let t = fix1("fn main() {\n    var ws: [dyn]String = [];\n    ws.push(format(\"ab\"));\n    let n = ws.iter().filter(|w| w.len > 1).count();\n    print(n, \"\\n\");\n}\n", "has no field `len`", "read through both views");
    assert!(t.contains("filter(|w| (*w).len > 1)"), "{t}");
    let t = fix1("fn main() {\n    var v: [dyn]str = [];\n    v.push(\"a\");\n    v.push(\"bb\");\n    let p: [dyn]str = []; let (a, b) = v.iter().copied().partition(|w| w.len > 1);\n    print(a.len, b.len, p.len, \"\\n\");\n}\n", "would put views in `[dyn]str`", "collect `String`s");
    assert!(t.contains("let p: [dyn]str = []; let (a, b) = v.iter().copied().map(|s| format(s)).partition("), "{t}");
    let prog = "struct Pair<A, B> { a: A, b: B }\nimpl<A, B> Pair<A, B> {\n    fn mk(a: A, b: B) -> Pair<A, B> { Pair { a: a, b: b } }\n}\nfn main() {\n    var v: [dyn]i64 = [];\n    v.push(1);\n    var w: [dyn]i64 = [];\n    w.push(2);\n    let z = v.iter().zip(w.iter());\n    let p: Pair<i64, bool> = Pair.mk(1, true);\n    print(p.a, z.count(), \"ab\".bytes().count(), \"\\n\");\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, prog);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let t = hover_at(&mut h, prog, "Pair<A, B> {", 0);
    assert!(!t.contains("A = A"), "{t}");
    let t = hover_at(&mut h, prog, "bytes()", 1);
    assert!(t.contains("s.bytes() -> iter.Bytes") && !t.contains("generic form"), "{t}");
    let t = hover_at(&mut h, prog, "z = v", 0);
    assert!(t.contains("the sequences they iterate can't be changed or freed"), "{t}");
}

/// Milestone LT1+ (plan §38.35, T1, LD525): the hover of a function with a
/// store effect (a setter), which has no syntax; none on one without.
fn hover_store_effect_lt1p() {
    let text = "struct S<'a> { f: str, n: i64 }\n\nimpl S {\n    fn set(var self, t: str<'a>) { self.f = t; }\n    fn len(var self) -> i64 { self.f.len }\n}\n\nfn main() {\n    let a = format(\"one\");\n    let b = format(\"two\");\n    var s = S { f: a[..], n: 0 };\n    s.set(b[..]);\n    print(s.len(), \"\\n\");\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let s = hover_at(&mut h, text, "s.set(", 3);
    assert!(s.contains("fn S.set(var self, t: str<'a>)") && s.contains("a store effect"), "{s}");
    let l = hover_at(&mut h, text, "s.len()", 3);
    assert!(!l.contains("a store effect"), "{l}");
}

/// T1 (milestone LT2u, LD625): a call of a program's template given a
/// plain view says so on hover; a call given an `i64` doesn't.
fn lt2u_own_call_hover() {
    const PROG: &str = "fn id<T>(x: T) -> T { x }\nfn main() {\n    let s = format(\"hello\");\n    let t = id(s[0..2]);\n    print(t, id(5), \"\\n\");\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, PROG);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let t = hover_at(&mut h, PROG, "id(s[0..2])", 0);
    assert!(t.contains("`id<str>` is given a plain view (`str`)") && t.contains("its result views what `x` view") && t.contains("plan §38.37"), "{t}");
    let t = hover_at(&mut h, PROG, "id(5)", 0);
    assert!(!t.contains("plain view"), "{t}");
    // (Only the parameters of the result's classes: `pick`'s result routes
    // from `b` only, NIT 1 of the final verification.)
    const PICK: &str = "fn pick<A: Copy, B: Copy>(a: A, b: B) -> B { b }\nfn main() {\n    let s = format(\"hello\");\n    let t = pick(s[0..1], s[1..2]);\n    print(t, \"\\n\");\n}\n";
    h.open(FIX_MAIN, PICK);
    let t = hover_at(&mut h, PICK, "pick(s[0..1]", 0);
    assert!(t.contains("its result views what `b` view") && !t.contains("`a`"), "{t}");
    h.open(FIX_MAIN, PROG);
    // (A method call: over its name too, NIT 1 of the built review.)
    const PROG2: &str = "struct B<T> { v: T }\nimpl<T: Copy> B<T> { fn pick(self, y: T) -> T { y } }\nfn main() {\n    let s = format(\"hello\");\n    let b = B { v: s[0..1] };\n    let t = b.pick(s[1..2]);\n    print(t, \"\\n\");\n}\n";
    h.open(FIX_MAIN, PROG2);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let t = hover_at(&mut h, PROG2, "pick(s[1", 0);
    assert!(t.contains("is given a plain view (`str`)"), "{t}");
}

/// MAJOR 2 of LT2u's fix round 1 check: the language server's check of a
/// recursive generic type holding views (the check's t02, t09, t11, t12,
/// t13, and a generic view struct holding itself) ends with the refusal,
/// and so does every text on the way to it (each line typed), with no
/// stack overflow.
fn lt2u_recursive_views_no_overflow() {
    let progs = [
        "struct D<'a> { s: str }\nstruct List<T> { v: T, next: Option<box List<T>> }\nfn two<T>(x: T, y: T) -> List<T> { List { v: x, next: Some(box List { v: y, next: None }) } }\nfn main() {\n    let s = format(\"hello\");\n    let l = two(D { s: s[0..2] }, D { s: s[1..3] });\n    let t = l.next;\n}\n",
        "struct List<T> { v: T, next: Option<box List<T>> }\nfn main() {\n    var r: str = \"\";\n    let s = format(\"hello\");\n    let l = List { v: s[0..2], next: Some(box List { v: s[1..3], next: None }) };\n    match l.next { Some(b) => { let t = *b; r = t.v; } None => {} }\n    print(r, \"\\n\");\n}\n",
        "struct Tree<T> { v: T, kids: [dyn]Tree<T> }\nfn main() {\n    let s = format(\"hello\");\n    var t = Tree { v: s[0..2], kids: [] };\n    t.kids.push(Tree { v: s[1..3], kids: [] });\n    print(t.kids[0].v, \"\\n\");\n}\n",
        "enum L<T> { Nil, Cons(T, box L<T>) }\nfn main() {\n    let s = format(\"hello\");\n    let l = L.Cons(s[0..2], box L.Nil);\n    match l { L.Cons(x, _) => print(x, \"\\n\"), L.Nil => {} }\n}\n",
        "struct List<T> { v: T, next: Option<box List<T>> }\nfn len1<T>(x: T) -> i64 { let l = List { v: x, next: None }; 1 }\nfn main() {\n    let s = format(\"hello\");\n    print(len1(s[0..2]), \"\\n\");\n}\n",
        "struct L<'a, T> { s: str, v: T, kids: [dyn]L<T> }\nfn main() {\n    let s = format(\"hello\");\n    var t = L { s: s[0..2], v: 1, kids: [] };\n    t.kids.push(L { s: s[1..3], v: 2, kids: [] });\n    print(t.kids[0].s, \"\\n\");\n}\n",
    ];
    let mut h = Harness::new(Target::X86_64Linux);
    for p in progs {
        for (k, _) in p.match_indices('\n') {
            h.open(FIX_MAIN, &p[..k + 1]);
            let _ = h.diagnostics(FIX_MAIN);
        }
        h.open(FIX_MAIN, p);
        let ds = h.diagnostics(FIX_MAIN);
        assert!(ds.iter().any(|d| d.get("message").str().is_some_and(|m| m.contains("holds itself (in `"))), "{p}\n{ds:?}");
        let _ = hover_at(&mut h, p, "main", 0);
    }
}

/// Milestone LT1+, T3: main's "can't store `t`" on a setter whose value's
/// lifetime isn't written: "name `t`'s lifetime `'a`", offered only when
/// the program then checks.
fn quick_fix_setter_lifetime_lt1p() {
    let prog = "struct S<'a> {\n    f: str,\n}\n\nimpl S {\n    fn set(var self, t: str) {\n        self.f = t;\n    }\n}\n\nfn main() {\n    let a = format(\"a\");\n    let b = format(\"b\");\n    var s = S { f: a[..] };\n    s.set(b[..]);\n    print(s.f);\n}\n";
    let t = fix1(prog, "can't store `t` in `self.f`", "name `t`'s lifetime `'a`");
    assert!(t.contains("fn set(var self, t: str<'a>)"), "{t}");
    let free = "struct S<'a> {\n    f: str,\n}\n\nfn put<'a>(p: *S<'a>, t: str) {\n    p.f = t;\n}\n\nfn main() {\n    let a = format(\"a\");\n    var s = S { f: a[..] };\n    put(&s, a[1..]);\n    print(s.f);\n}\n";
    let t = fix1(free, "can't store `t` in `p.f`", "name `t`'s lifetime `'a`");
    assert!(t.contains("t: str<'a>"), "{t}");
    // Not offered where the program wouldn't check: the caller's value
    // dies before the struct.
    let short = "struct S<'a> {\n    f: str,\n}\n\nimpl S {\n    fn set(var self, t: str) {\n        self.f = t;\n    }\n}\n\nfn main() {\n    let a = format(\"a\");\n    var s = S { f: a[..] };\n    {\n        let b = format(\"b\");\n        s.set(b[..]);\n    }\n    print(s.f);\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, short);
    let d = h.diagnostics(FIX_MAIN).into_iter().find(|d| d.get("message").str().is_some_and(|m| m.contains("can't store `t`"))).expect("the diagnostic");
    let params = obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))])), ("range", d.get("range").clone()), ("context", obj(vec![("diagnostics", Json::Arr(vec![d.clone()])), ("only", Json::Arr(vec![s("quickfix")]))]))]);
    let actions = h.request("textDocument/codeAction", params).unwrap();
    assert!(!actions.arr().iter().any(|a| a.get("title").str().is_some_and(|t| t.contains("lifetime `'"))), "{actions}");
}

/// Milestone LT1+, T2: the hover on an F8 view says so, at its uses too;
/// not on a view of a value holding none.
fn hover_f8_view_lt1p() {
    let text = "fn main() {\n    var s: str = \"lit\";\n    let t = format(\"x\");\n    let q = &s;\n    *q = t[..];\n    var n = 1;\n    let m = &n;\n    print(s, *m, \"\\n\");\n}\n";
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, text);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let q = hover_at(&mut h, text, "q = &s", 0);
    assert!(q.contains("a view of a value that holds views"), "{q}");
    let q2 = hover_at(&mut h, text, "q = t", 0);
    assert!(q2.contains("a view of a value that holds views"), "{q2}");
    let m = hover_at(&mut h, text, "m = &n", 0);
    assert!(!m.contains("holds views"), "{m}");
}

/// Milestone LT2x (plan §38.36, LD569): the hover of a holder local, and
/// the quick fixes QF1 (`+ 'a` on a program's parameter), QF2 (`-> box dyn
/// Tr + 'a`) and QF3 (`'_` named), each offered only when the edited
/// program checks with no new error.
const LT2X_REST: &str = "struct Rest<'a> { s: str, n: i64 }\ntrait Show { fn show(self) -> i64; }\nimpl Show for Rest { fn show(self) -> i64 { self.s.len + self.n } }\n";

fn lt2x_hover() {
    let prog = format!("{LT2X_REST}fn run<'a>(b: box dyn Show + 'a) -> i64 {{ b.show() }}\nfn main() {{\n    let t = format(\"ab\");\n    let bx: box dyn Show = box Rest {{ s: t[..], n: 1 }};\n    var ws: [dyn]str = [];\n    ws.push(t[..]);\n    print(run(bx), ws.len, \"\\n\");\n}}\n");
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, &prog);
    assert!(h.diagnostics(FIX_MAIN).is_empty(), "{:?}", h.diagnostics(FIX_MAIN));
    let t = hover_at(&mut h, &prog, "bx: box", 1);
    assert!(t.contains("may hold views (its bound is inferred in this body"), "{t}");
    let t = hover_at(&mut h, &prog, "ws: [dyn]", 1);
    assert!(t.contains("holds strs that aren't static"), "{t}");
    let t = hover_at(&mut h, &prog, "b: box dyn Show + 'a", 0);
    assert!(t.contains("may hold views that live for `'a`"), "{t}");
}

fn lt2x_quick_fixes() {
    let qf1 = format!("{LT2X_REST}fn run(b: box dyn Show) -> i64 {{ b.show() }}\nfn main() {{\n    let t = format(\"ab\");\n    let b: box dyn Show = box Rest {{ s: t[..], n: 1 }};\n    print(run(b), \"\\n\");\n}}\n");
    let t = fix1(&qf1, "may hold views", "write `+ 'a` on `run`'s parameter `b`");
    assert!(t.contains("fn run<'a>(b: box dyn Show + 'a) -> i64"), "{t}");
    let qf3 = qf1.replace("fn run(b: box dyn Show)", "fn run(b: box dyn Show + '_)");
    let t = fix1(&qf3, "may hold views", "write `+ 'a` on `run`'s parameter `b`");
    assert!(t.contains("fn run<'a>(b: box dyn Show + 'a) -> i64"), "{t}");
    let qf2 = format!("{LT2X_REST}fn shower(r: Rest) -> box dyn Show {{ box r }}\nfn main() {{\n    let t = format(\"ab\");\n    print(shower(Rest {{ s: t[..], n: 1 }}).show(), \"\\n\");\n}}\n");
    let t = fix1(&qf2, "can't hold a `Rest`", "return `box dyn .. + 'a`");
    assert!(t.contains("fn shower<'a>(r: Rest<'a>) -> box dyn Show + 'a"), "{t}");
    // Not offered: the callee keeps the box in a global, so the edited
    // program would still fail.
    let no = format!("{LT2X_REST}var G: [dyn]box dyn Show = [];\nfn keep(b: box dyn Show) {{ G.push(b); }}\nfn main() {{\n    let t = format(\"ab\");\n    let b: box dyn Show = box Rest {{ s: t[..], n: 1 }};\n    keep(b);\n}}\n");
    let mut h = Harness::new(Target::X86_64Linux);
    h.open(FIX_MAIN, &no);
    let d = h.diagnostics(FIX_MAIN).into_iter().find(|d| d.get("message").str().is_some_and(|m| m.contains("may hold views"))).expect("X7's error");
    let params = obj(vec![("textDocument", obj(vec![("uri", s(FIX_MAIN))])), ("range", d.get("range").clone()), ("context", obj(vec![("diagnostics", Json::Arr(vec![d.clone()]))]))]);
    let actions = h.request("textDocument/codeAction", params).unwrap();
    assert!(!actions.to_string().contains("write `+ 'a`"), "{actions}");
}

/// KF16 (the Fable review's 3.3): quick fixes that left a syntax error,
/// edited the wrong place or changed nothing. Each, applied, leaves a
/// program without diagnostics (`quick_fix`'s check), and the text is as
/// written here.
fn kf16_quick_fixes() {
    // "delete the lifetime" in a body: `+ 'a` with its `+`, a lone `<'a>`
    // with its `<>`, one of two with its comma.
    let t = fix1(&format!("{LT2X_REST}fn total<'a>(r: Rest<'a>) -> i64 {{\n    let b: box dyn Show + 'a = box r;\n    b.show()\n}}\nfn main() {{\n    let t = format(\"abc\");\n    print(total(Rest {{ s: t[..], n: 1 }}), \"\\n\");\n}}\n"), "lifetimes are inferred in a body", "delete the lifetime");
    assert!(t.contains("    let b: box dyn Show = box r;\n"), "{t}");
    let lone = "struct L<'a> { s: str }\nfn first<'a>(l: L<'a>) -> str<'a> {\n    let m: L<'a> = l;\n    m.s\n}\nfn main() {\n    print(first(L { s: \"x\" }), \"\\n\");\n}\n";
    let t = fix1(lone, "lifetimes are inferred in a body", "delete the lifetime");
    assert!(t.contains("    let m: L = l;\n"), "{t}");
    // "delete the lifetime" of one not declared, in a signature.
    let t = fix1("fn f(x: str<'b>) -> i64 {\n    x.len\n}\nfn main() {\n    print(f(\"ab\"), \"\\n\");\n}\n", "`'b` isn't declared", "delete the lifetime");
    assert!(t.contains("fn f(x: str) -> i64 {"), "{t}");
    // "write `'static` for `'a`": the parameter gone and `'static` in its
    // places; with another parameter, its comma gone.
    let t = fix1("fn f<'a: 'static>(x: str<'a>) -> str<'static> {\n    x\n}\nfn main() {\n    print(f(\"x\"), \"\\n\");\n}\n", "as a lifetime's bound", "write `'static` for `'a`");
    assert!(t.contains("fn f(x: str<'static>) -> str<'static> {"), "{t}");
    let t = fix1("fn f<'a: 'static, T>(x: str<'a>, t: T) -> str<'static> {\n    x\n}\nfn main() {\n    print(f(\"x\", 1), \"\\n\");\n}\n", "as a lifetime's bound", "write `'static` for `'a`");
    assert!(t.contains("fn f<T>(x: str<'static>, t: T) -> str<'static> {"), "{t}");
    // "delete it" of a lone `<'static>`: its `<>` too.
    let t = fix1("fn a<'static>(x: i64) -> i64 {\n    x\n}\nfn main() {\n    print(a(1), \"\\n\");\n}\n", "is no lifetime parameter", "delete it");
    assert!(t.contains("fn a(x: i64) -> i64 {"), "{t}");
    // "add the bound: `where Self.A: PartialOrd`": the `where` on the
    // method, or after its predicate on the projection.
    let proj = "trait Tr {\n    type A;\n    fn get(self: Self) -> Self.A;\n    fn lt(self: Self, o: Self.A) -> bool WHERE{\n        self.get() < o\n    }\n}\nstruct W {}\nimpl Tr for W {\n    type A = i64;\n    fn get(self: Self) -> i64 {\n        1\n    }\n}\nfn main() {\n    print(W {}.lt(2), \"\\n\");\n}\n";
    let t = fix1(&proj.replace("WHERE", ""), "needs `Self.A: PartialOrd`", "add the bound: `where Self.A: PartialOrd`");
    assert!(t.contains("fn lt(self: Self, o: Self.A) -> bool where Self.A: PartialOrd {"), "{t}");
    let t = fix1(&proj.replace("WHERE", "where Self.A: Copy "), "needs `Self.A: PartialOrd`", "add the bound: `where Self.A: PartialOrd`");
    assert!(t.contains("where Self.A: Copy + PartialOrd {"), "{t}");
    // A trait's `Self`: after its supertraits.
    let t = fix1("trait Tr: Eq {\n    fn lt(self: Self, o: Self) -> bool {\n        self < o\n    }\n}\nfn main() {}\n", "needs `Self: PartialOrd`", "add the bound: `trait Tr`");
    assert!(t.contains("trait Tr: Eq + PartialOrd {"), "{t}");
    // A parameter bounded in a `where`: the bound in its `<...>`.
    let t = fix1("fn f<T>(a: T, b: T) -> bool where T: Eq {\n    a < b\n}\nfn main() {\n    print(f(1, 2), \"\\n\");\n}\n", "needs `T: PartialOrd`", "add the bound");
    assert!(t.contains("fn f<T: PartialOrd>(a: T, b: T) -> bool where T: Eq {"), "{t}");
    let t = fix1("fn g<T>(x: T, y: T) -> T where T: Copy {\n    x + y\n}\nfn main() {\n    print(g(1, 2), \"\\n\");\n}\n", "can't be applied to T", "add the bound `ops.Add<Output = T>`");
    assert!(t.contains("fn g<T: ops.Add<Output = T>>(x: T, y: T) -> T where T: Copy {"), "{t}");
    let t = fix1("fn f<T>(x: T) -> bool where T: Eq {\n    let a = x;\n    let b = x;\n    a == b\n}\nfn main() {\n    print(f(1), \"\\n\");\n}\n", "moved here after it was moved", "add the bound `T: Copy`");
    assert!(t.contains("fn f<T: Copy>(x: T) -> bool where T: Eq {"), "{t}");
    // "copy into a `let` first": before the statement that makes the
    // closure, not the call's.
    let t = fix1("fn keep<F: Fn(i64) -> i64>(f: F) -> F {\n    var v: [dyn]F = [];\n    v.push(f);\n    v.pop().unwrap()\n}\nfn main() {\n    var n = 1;\n    n += 1;\n    let r = |x: i64| x + n;\n    let h = keep(r);\n    print(h(2), \"\\n\");\n}\n", "keeps its `F`", "copy into a `let` first");
    assert!(t.contains("    let n = n;\n    let r = |x: i64| x + n;\n    let h = keep(r);\n"), "{t}");
}

/// KF16b: the review's minor items. A trailing comma leaves no `<>`; a
/// trait's `Self` bound goes after the header the parser saw (a comment
/// before the `{` is no part of it); a closure that is a block's tail gets
/// its `let` inside the block.
fn kf16b_quick_fixes() {
    let t = fix1("struct L<'a> { s: str }\nfn u(x: L<'b,>) -> i64 {\n    x.s.len\n}\nfn main() {\n    print(u(L { s: \"ab\" }), \"\\n\");\n}\n", "`'b` isn't declared", "delete the lifetime");
    assert!(t.contains("fn u(x: L) -> i64 {"), "{t}");
    let t = fix1("struct L<'a> { s: str }\nfn first<'a>(l: L<'a>) -> i64 {\n    let c: L<'a,> = l;\n    c.s.len\n}\nfn main() {\n    print(first(L { s: \"x\" }), \"\\n\");\n}\n", "lifetimes are inferred in a body", "delete the lifetime");
    assert!(t.contains("    let c: L = l;\n"), "{t}");
    let t = fix1("fn s<'a: 'static,>(x: str<'a>) -> str<'static> {\n    x\n}\nfn main() {\n    print(s(\"x\"), \"\\n\");\n}\n", "as a lifetime's bound", "write `'static` for `'a`");
    assert!(t.contains("fn s(x: str<'static>) -> str<'static> {"), "{t}");
    let t = fix1("fn e<'static,>(x: i64) -> i64 {\n    x\n}\nfn main() {\n    print(e(1), \"\\n\");\n}\n", "is no lifetime parameter", "delete it");
    assert!(t.contains("fn e(x: i64) -> i64 {"), "{t}");
    // A trait's `Self`: after its header, a comment before the `{` after it.
    let t = fix1("trait C8 // a note\n{\n    fn less(self: Self, o: Self) -> bool { self < o }\n}\nfn main() {}\n", "needs `Self: PartialOrd`", "add the bound: `trait C8`");
    assert!(t.contains("trait C8: PartialOrd // a note\n{"), "{t}");
    let t = fix1("trait C9: Eq // why: x\n{\n    fn less(self: Self, o: Self) -> bool { self < o }\n}\nfn main() {}\n", "needs `Self: PartialOrd`", "add the bound: `trait C9`");
    assert!(t.contains("trait C9: Eq + PartialOrd // why: x\n{"), "{t}");
    let t = fix1("trait C7 /* { */ {\n    fn less(self: Self, o: Self) -> bool { self < o }\n}\nfn main() {}\n", "needs `Self: PartialOrd`", "add the bound: `trait C7`");
    assert!(t.contains("trait C7: PartialOrd /* { */ {"), "{t}");
    // "copy into a `let` first": a closure that is a block's tail.
    let t = fix1("fn keep<F: Fn(i64) -> i64>(f: F) -> F {\n    var v: [dyn]F = [];\n    v.push(f);\n    v.pop().unwrap()\n}\nfn main() {\n    let q = {\n        var m = 1;\n        m += 1;\n        keep(|x: i64| x + m)\n    };\n    print(q(1), \"\\n\");\n}\n", "keeps its `F`", "copy into a `let` first");
    assert!(t.contains("        m += 1;\n        let m = m;\n        keep(|x: i64| x + m)\n"), "{t}");
}
