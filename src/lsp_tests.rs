//! Tests of the language server's milestone L requests in process: a
//! property test of rename over programs of the repository (every
//! renamable name renamed to a fresh one: the program still compiles, and
//! its IR is the same with the fresh name read as the old), and fuzzing of
//! prepareRename, rename, signatureHelp and codeAction at every position
//! of every file in tests/run (no panic, no internal error). The scripted
//! sessions over the protocol are in tests/lsp.

use super::*;

/// The server's output, shared with the test.
#[derive(Clone, Default)]
struct Out(Rc<RefCell<Vec<u8>>>);

impl std::io::Write for Out {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A server in process.
struct Harness {
    server: Server,
    out: Out,
    next: u32,
}

impl Harness {
    fn new(target: Target) -> Harness {
        let out = Out::default();
        let mut server = Server::new(Box::new(out.clone()));
        server.target = target;
        Harness { server, out, next: 0 }
    }

    /// The messages written since last asked.
    fn messages(&mut self) -> Vec<Json> {
        let bytes = std::mem::take(&mut *self.out.0.borrow_mut());
        let text = String::from_utf8(bytes).unwrap();
        let mut out = Vec::new();
        let mut rest = text.as_str();
        while let Some(i) = rest.find("\r\n\r\n") {
            let len: usize = rest[..i].trim().strip_prefix("Content-Length: ").unwrap().parse().unwrap();
            let body = &rest[i + 4..i + 4 + len];
            out.push(Json::parse(body).unwrap());
            rest = &rest[i + 4 + len..];
        }
        out
    }

    fn notify(&mut self, method: &str, params: Json) {
        self.server.handle(&obj(vec![("jsonrpc", s("2.0")), ("method", s(method)), ("params", params)]));
        self.messages();
    }

    /// The diagnostics of `uri` once the server has published what changed.
    fn diagnostics(&mut self, uri: &str) -> Vec<Json> {
        self.messages();
        self.server.publish_dirty();
        let mut last = None;
        for m in self.messages() {
            if m.get("method").str() == Some("textDocument/publishDiagnostics") && m.get("params").get("uri").str() == Some(uri) {
                last = Some(m.get("params").get("diagnostics").arr().to_vec());
            }
        }
        match last {
            Some(d) => d,
            None => {
                // Nothing changed since: ask again with everything dirty.
                for d in self.server.docs.values_mut() {
                    d.dirty = true;
                }
                self.diagnostics(uri)
            }
        }
    }

    /// A request: Ok(result) or Err(the error's message).
    fn request(&mut self, method: &str, params: Json) -> Result<Json, String> {
        self.next += 1;
        let id = self.next;
        self.server.handle(&obj(vec![("jsonrpc", s("2.0")), ("id", n(id)), ("method", s(method)), ("params", params)]));
        for m in self.messages() {
            if m.get("id").num() == Some(id as f64) {
                if !m.get("error").is_null() {
                    return Err(m.get("error").get("message").str().unwrap_or("").to_string());
                }
                return Ok(m.get("result").clone());
            }
        }
        panic!("no response to {method}");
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
/// disk), for `target`.
fn ir(path: &Path, texts: &HashMap<PathBuf, String>, target: Target) -> Result<String, String> {
    let main = canonical(path).unwrap();
    let text = texts.get(&main).cloned().unwrap_or_else(|| std::fs::read_to_string(&main).unwrap());
    let read = |p: &Path| match canonical(p).and_then(|c| texts.get(&c).cloned()) {
        Some(t) => Some(Ok(t)),
        None => driver::read_file(p),
    };
    let files = crate::modules::Files { library: &driver::library, read: &read, context: &[] };
    driver::compile_text(path.display().to_string(), text, target, target.default_mmio(), false, None, false, &files).map(|c| c.ll)
}

/// Replace whole words `from` by `to`.
fn replace_word(text: &str, from: &str, to: &str) -> String {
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

/// The renamable names of the open document `uri`: one position of each.
fn targets(h: &mut Harness, uri: &str) -> Vec<(usize, String)> {
    h.server
        .with_analysis(uri, |a, _| {
            let mut seen: Vec<String> = Vec::new();
            let mut out = Vec::new();
            let mut spans: Vec<Span> = a.index.uses.iter().chain(&a.decls).filter(|(sp, _)| a.in_main(sp.lo)).map(|(sp, _)| *sp).collect();
            spans.sort_by_key(|s| (s.lo, s.hi));
            for sp in spans {
                let Ok(Some(t)) = rename::target_at(a, sp.hi as usize) else { continue };
                let key = format!("{:?}", t.what);
                if !seen.contains(&key) {
                    seen.push(key);
                    out.push((t.span.lo as usize, t.name));
                }
            }
            // Labels.
            let text = a.text();
            for (i, _) in text.match_indices('\'') {
                if let Ok(Some(t)) = rename::target_at(a, i + 1)
                    && let rename::What::Label { decl, .. } = t.what
                {
                    let key = format!("label {decl:?}");
                    if !seen.contains(&key) {
                        seen.push(key);
                        out.push((t.span.lo as usize, t.name));
                    }
                }
            }
            out
        })
        .unwrap_or_default()
}

/// Rename every renamable name of program `path` (its modules opened
/// too, from `mods`) and check each result. Returns how many were
/// renamed; failures go to `fails`.
fn rename_all(path: &Path, fails: &mut Vec<String>) -> usize {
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
    let Ok(base) = base else { return 0 };
    let mut h = Harness::new(target);
    let uri = path_to_uri(&canonical(path).unwrap().to_string_lossy());
    h.open(&uri, &text);
    // Every source text of the program, for fresh names.
    let all_texts: Vec<String> = h.server.with_analysis(&uri, |a, _| a.src.files.iter().map(|f| f.text.clone()).collect()).unwrap_or_default();
    let module_files: Vec<PathBuf> = h.server.with_analysis(&uri, |a, _| a.module.mods.list.iter().skip(1).filter_map(|m| m.disk.clone()).collect()).unwrap_or_default();
    let mut docs: Vec<(String, String)> = vec![(uri.clone(), text.clone())];
    for m in &module_files {
        let t = std::fs::read_to_string(m).unwrap();
        let u = path_to_uri(&canonical(m).unwrap().to_string_lossy());
        docs.push((u, t));
    }
    let mut count = 0;
    let mut done: Vec<String> = Vec::new();
    for (doc_uri, doc_text) in docs.clone() {
        if doc_uri != uri {
            h.open(&doc_uri, &doc_text);
        }
        for (off, old) in targets(&mut h, &doc_uri) {
            let mut words: Vec<&str> = all_texts.iter().map(String::as_str).collect();
            words.push(&base);
            let Some(new) = fresh_name(&old, &words) else { continue };
            let p = lc(&doc_text, off);
            let what = format!("{}:{}:{} `{old}` -> `{new}`", doc_uri.rsplit('/').next().unwrap(), p.0 + 1, p.1 + 1);
            let edit = match h.request("textDocument/rename", rename_params(&doc_uri, p, &new)) {
                Ok(e) => e,
                Err(e) => {
                    fails.push(format!("{what}: refused: {e}"));
                    continue;
                }
            };
            // The same definition from another file renames the same.
            let key = edit.to_string();
            if done.contains(&key) {
                continue;
            }
            done.push(key);
            let mut texts: HashMap<PathBuf, String> = HashMap::new();
            for (u, t) in &docs {
                texts.insert(canonical(Path::new(&uri_to_path(u))).unwrap(), t.clone());
            }
            apply(&edit, &mut texts);
            match ir(path, &texts, target) {
                Err(e) => fails.push(format!("{what}: doesn't compile:\n{e}")),
                Ok(ll) => {
                    let back = replace_word(&ll, &new, &old);
                    if back != base {
                        let line = back.lines().zip(base.lines()).find(|(x, y)| x != y).map_or(String::new(), |(x, y)| format!("\n  renamed: {x}\n  was:     {y}"));
                        fails.push(format!("{what}: the IR differs{line}"));
                    } else {
                        count += 1;
                    }
                }
            }
        }
        if doc_uri != uri {
            h.close(&doc_uri);
        }
    }
    count
}

/// The programs of the property test: by default a sample with every
/// kind of name (KL_RENAME_ALL=1: every program in tests/run, tests/hw
/// and examples).
fn rename_sample() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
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
    }
    out
}

#[test]
fn rename_keeps_the_program() {
    let mut fails = Vec::new();
    let mut total = 0;
    let progs = rename_sample();
    for p in &progs {
        let k = rename_all(p, &mut fails);
        eprintln!("{}: {k}", p.display());
        total += k;
    }
    assert!(fails.is_empty(), "{} renames failed:\n{}", fails.len(), fails.join("\n"));
    assert!(total > 50, "only {total} renames were checked");
    eprintln!("rename: {total} names in {} programs renamed; each compiled to the same IR", progs.len());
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

/// KL_FUZZ_STEP (default 1 in a release build, 5 in a debug one): every
/// how many characters the requests are made; renames at every 4th
/// identifier (every 16th in a debug build).
fn fuzz_steps() -> (usize, usize) {
    let step = std::env::var("KL_FUZZ_STEP").ok().and_then(|v| v.parse().ok()).unwrap_or(if cfg!(debug_assertions) { 5 } else { 1 });
    (step.max(1), if cfg!(debug_assertions) { 16 } else { 4 })
}

#[test]
fn fuzz_every_position() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/run");
    let (step, rename_step) = fuzz_steps();
    let mut fails = Vec::new();
    let mut count = 0;
    let files = kl_files(&root);
    for p in &files {
        let text = std::fs::read_to_string(p).unwrap();
        let mut h = Harness::new(Target::X86_64Linux);
        let uri = path_to_uri(&canonical(p).unwrap().to_string_lossy());
        h.open(&uri, &text);
        count += fuzz_text(&mut h, &uri, &text, step, rename_step, &mut fails);
    }
    assert!(fails.is_empty(), "{} failures:\n{}", fails.len(), fails.join("\n"));
    eprintln!("fuzz: {count} requests on {} files", files.len());
}

/// Broken text: files of tests/run cut, with characters deleted or
/// inserted (an open bracket, a comma, a dot, a quote), asked at the
/// positions around the change.
#[test]
fn fuzz_broken_text() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/run");
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let rounds = std::env::var("KL_FUZZ_BROKEN").ok().and_then(|v| v.parse().ok()).unwrap_or(if cfg!(debug_assertions) { 150 } else { 600 });
    let files = kl_files(&root);
    let mut fails = Vec::new();
    let mut count = 0;
    let mut h = Harness::new(Target::X86_64Linux);
    for round in 0..rounds {
        let p = &files[rng.below(files.len())];
        let mut text = std::fs::read_to_string(p).unwrap();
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
        let uri = format!("file:///kl-fuzz/broken{}.kl", round % 7);
        h.open(&uri, &text);
        // The positions around the change.
        let lo = off.saturating_sub(80);
        let hi = (off + 80).min(text.len());
        let window: String = text.chars().collect();
        let _ = window;
        let mut sub = Vec::new();
        for (i, _) in text.char_indices().filter(|(i, _)| *i >= lo && *i <= hi) {
            sub.push(i);
        }
        for &o in &sub {
            let pp = lc(&text, o);
            for method in ["textDocument/signatureHelp", "textDocument/prepareRename"] {
                let r = h.request(method, at_pos(&uri, pp));
                count += 1;
                if let Err(e) = r
                    && e.contains("internal error")
                {
                    fails.push(format!("{} round {round} at {}:{}: {method}: {e}", p.display(), pp.0 + 1, pp.1 + 1));
                }
            }
        }
        let r = h.request("textDocument/rename", rename_params(&uri, lc(&text, off), "kl_fuzz_name"));
        if let Err(e) = r
            && e.contains("internal error")
        {
            fails.push(format!("{} round {round}: rename: {e}", p.display()));
        }
        h.close(&uri);
    }
    assert!(fails.is_empty(), "{} failures:\n{}", fails.len(), fails.join("\n"));
    eprintln!("fuzz (broken text): {count} requests in {rounds} rounds");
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

#[test]
fn quick_fix_let_to_var() {
    let t = fix1("fn main() {\n    let x = 1;\n    x = 2;\n    print(x);\n}\n", "cannot assign to `x`", "declare `x` with `var`");
    assert!(t.contains("    var x = 1;"), "{t}");
    let t = fix1("fn main() {\n    let xs: [dyn]i64 = [];\n    append(&xs, 1);\n    print(xs);\n    free(xs);\n}\n", "cannot append to `xs`", "with `var`");
    assert!(t.contains("var xs: [dyn]i64"), "{t}");
}

#[test]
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

#[test]
fn quick_fix_unsafe_call_before_a_postfix() {
    // At a statement's start and in an expression (the review's r04).
    let prog = "struct P { x: i64 }\n\nimpl P {\n    fn show(self) {\n        print(self.x, \"\\n\");\n    }\n}\n\nextern fn mk() -> P;\n\nfn main() {\n    mk().show();\n}\n";
    let t = fix1(prog, "needs an `unsafe` block", "wrap the call");
    assert!(t.contains("    (unsafe { mk() }).show();"), "{t}");
    let t = fix1(&prog.replace("    mk().show();", "    let q = mk().x;\n    print(q);"), "needs an `unsafe` block", "wrap the call");
    assert!(t.contains("    let q = (unsafe { mk() }).x;"), "{t}");
}

#[test]
fn quick_fix_no_shared_for_a_struct() {
    // The review's r05: a struct can't be `shared`, so no fix is offered.
    let mut h = Harness::new(Target::KlausscpuNone);
    let prog = "struct P { a: i64, b: i64 }\n\nvar pt: P = P { a: 0, b: 0 };\n\nevery 10 ms {\n    pt.a += 1;\n}\n\nfn main() {\n    print(pt.a, \"\\n\");\n}\n";
    h.open(FIX_MAIN, prog);
    let d = h.diagnostics(FIX_MAIN);
    assert!(d.iter().any(|d| d.get("message").str().is_some_and(|m| m.contains("must be `shared`"))), "{d:?}");
    let actions = h.request("textDocument/codeAction", all_of(FIX_MAIN)).unwrap();
    assert!(!actions.to_string().contains("shared var"), "{actions}");
}

/// A codeAction request over the first 100 lines.
fn all_of(uri: &str) -> Json {
    obj(vec![
        ("textDocument", obj(vec![("uri", s(uri))])),
        ("range", obj(vec![("start", obj(vec![("line", n(0)), ("character", n(0))])), ("end", obj(vec![("line", n(100)), ("character", n(0))]))])),
        ("context", obj(vec![("diagnostics", Json::Arr(Vec::new()))])),
    ])
}

#[test]
fn quick_fix_unneeded_unsafe() {
    let t = fix1("fn main() {\n    unsafe { print(1); }\n}\n", "does nothing that needs it", "remove `unsafe`");
    assert!(t.contains("    { print(1); }"), "{t}");
}

#[test]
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

#[test]
fn quick_fix_shared() {
    let t = fix1("var count: i64 = 0;\n\nevery 10 ms {\n    count += 1;\n}\n\nfn main() {\n    print(count);\n}\n", "must be `shared`", "declare `count` `shared var`");
    assert!(t.starts_with("shared var count: i64 = 0;"), "{t}");
    let t = fix1("shared let K: i64 = 1;\n\nfn main() {\n    print(K);\n}\n", "needs no `shared`", "remove `shared`");
    assert!(t.starts_with("let K: i64 = 1;"), "{t}");
}

#[test]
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

#[test]
fn quick_fix_add_use() {
    let t = fix1("/// The program.\nfn main() {\n    let r = text.parse_int(\"3\");\n    print(r);\n}\n", "unknown name `text`", "add `use text;`");
    assert!(t.starts_with("use text;\n\n/// The program.\nfn main"), "{t}");
    let t = fix1("use os;\n\nfn main() {\n    let e: text.ParseError = text.ParseError.Empty;\n    print(e);\n}\n", "doesn't use a module `text`", "add `use text;`");
    assert!(t.starts_with("use os;\nuse text;\n"), "{t}");
}

#[test]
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

#[test]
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

#[test]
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

#[test]
fn quick_fix_c_words() {
    let t = fix1("unsafe extern fn abs(x: i32) -> i32;\n\nfn main() {\n    print(unsafe { abs(-1) });\n}\n", "can't go with `extern`", "remove `unsafe`");
    assert!(t.starts_with("extern fn abs"), "{t}");
    let t = fix1("export fn main() {\n    print(1);\n}\n", "`main` can't be an `export fn`", "remove `export`");
    assert!(t.starts_with("fn main() {"), "{t}");
}

#[test]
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
/// first is the program) for x86_64.
fn messages_of(files: &[(&str, &str)]) -> String {
    let texts: Vec<(String, String)> = files.iter().map(|(n, t)| (format!("/kl-dym/{n}"), t.to_string())).collect();
    let read = |p: &Path| texts.iter().find(|(n, _)| Path::new(n) == p).map(|(_, t)| Ok(t.clone()));
    let f = crate::modules::Files { library: &driver::library, read: &read, context: &[] };
    let front = driver::front_end(texts[0].0.clone(), texts[0].1.clone(), Target::X86_64Linux, Target::X86_64Linux.default_mmio(), &f, false);
    front.diags.render_all(&front.src)
}

#[test]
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

#[test]
fn did_you_mean_is_linear() {
    let n = 3000;
    let text: String = (0..n).map(|i| format!("fn function_number_{i}(a: i64) -> i64 {{ a + unknown_value_{i} }}\n")).collect::<String>() + "fn main() {}\n";
    let t0 = std::time::Instant::now();
    let m = messages_of(&[("main.kl", &text)]);
    let took = t0.elapsed();
    assert!(m.matches("unknown name").count() == n, "{}", &m[..m.len().min(500)]);
    // 7 s in a release build before the fix; about 0.3 s after.
    assert!(took.as_secs_f64() < 20.0, "{n} unknown names took {took:?}");
}
