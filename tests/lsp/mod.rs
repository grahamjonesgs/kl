//! `klc lsp`: a scripted session over its stdin and stdout, as an editor
//! would drive it: initialize, open documents, change them, and ask for
//! diagnostics, hovers, definitions, references, completion, symbols,
//! formatting, rename, signature help and quick fixes.
//! The program asked about is tests/lsp/sample.kl.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use super::KLC;

/// Milestone W's review (agent c): the language server on trait code.
mod traits_review_c;

/// Renaming modules, devices and registers (SELF_HOSTING_PLAN §170).
pub mod rename_mod;

/// The Rust klc's lsp_tests.rs (at the git tag seed-1), ported (h2): `lsp unit: <test>`.
pub mod unit;

/// klc's JSON value, to read the answers of milestone L's requests.
#[allow(dead_code, unused_imports)]
mod json;
use json::Json;

struct Session {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    /// Notifications received while waiting for responses.
    notes: Vec<String>,
}

/// A JSON string literal.
fn q(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Session {
    fn start() -> Session {
        Session::start_env(&[])
    }

    /// The server with these environment variables set.
    fn start_env(env: &[(&str, &str)]) -> Session {
        let mut c = Command::new(KLC);
        for (k, v) in env {
            c.env(k, v);
        }
        let mut child = c.arg("lsp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("can't run klc lsp");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Session { child, stdin, stdout, notes: Vec::new() }
    }

    fn send(&mut self, body: &str) {
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.stdin.flush().unwrap();
    }

    fn recv(&mut self) -> Result<String, String> {
        let mut len = None;
        loop {
            let mut line = String::new();
            if self.stdout.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err("klc lsp closed its output".into());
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
        self.stdout.read_exact(&mut body).map_err(|e| e.to_string())?;
        String::from_utf8(body).map_err(|_| "a message that isn't UTF-8".to_string())
    }

    fn notify(&mut self, method: &str, params: &str) {
        self.send(&format!(r#"{{"jsonrpc":"2.0","method":"{method}","params":{params}}}"#));
    }

    /// A request; its response's body.
    fn request(&mut self, id: u32, method: &str, params: &str) -> Result<String, String> {
        self.send(&format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#));
        let want = format!(r#"{{"jsonrpc":"2.0","id":{id},"#);
        loop {
            let m = self.recv()?;
            if m.starts_with(&want) {
                return Ok(m);
            }
            self.notes.push(m);
        }
    }

    /// The next diagnostics published for `uri`.
    fn diagnostics(&mut self, uri: &str) -> Result<String, String> {
        let want = format!(r#""uri":{}"#, q(uri));
        if let Some(i) = self.notes.iter().position(|n| n.contains("publishDiagnostics") && n.contains(&want)) {
            return Ok(self.notes.remove(i));
        }
        loop {
            let m = self.recv()?;
            if m.contains("publishDiagnostics") && m.contains(&want) {
                return Ok(m);
            }
            self.notes.push(m);
        }
    }
}

impl Session {
    /// The diagnostics last published for `uri` once the server has dealt
    /// with everything sent so far (a change republishes every document's,
    /// so older ones may be waiting). Two requests make sure of it: the
    /// server publishes after each batch of messages it reads.
    fn latest_diagnostics(&mut self, uri: &str) -> Result<String, String> {
        for id in [900, 901] {
            self.request(id, "textDocument/documentSymbol", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(uri)))?;
        }
        let want = format!(r#""uri":{}"#, q(uri));
        let mine: Vec<usize> = (0..self.notes.len()).filter(|&i| self.notes[i].contains("publishDiagnostics") && self.notes[i].contains(&want)).collect();
        let last = mine.last().map(|&i| self.notes[i].clone()).ok_or_else(|| format!("no diagnostics were published for {uri}"))?;
        for &i in mine.iter().rev() {
            self.notes.remove(i);
        }
        Ok(last)
    }
}

/// The (line, UTF-16 character) of the `nth` (0-based) occurrence of
/// `pat` in `text`, plus `delta` bytes.
fn pos(text: &str, pat: &str, nth: usize, delta: usize) -> (usize, usize) {
    let off = text.match_indices(pat).nth(nth).unwrap_or_else(|| panic!("no `{pat}` #{nth}")).0 + delta;
    let line = text[..off].matches('\n').count();
    let start = text[..off].rfind('\n').map_or(0, |i| i + 1);
    (line, text[start..off].encode_utf16().count())
}

fn at(uri: &str, p: (usize, usize)) -> String {
    format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{},"character":{}}},"context":{{"includeDeclaration":true}}}}"#, q(uri), p.0, p.1)
}

fn open(s: &mut Session, uri: &str, text: &str) {
    s.notify("textDocument/didOpen", &format!(r#"{{"textDocument":{{"uri":{},"languageId":"kl","version":1,"text":{}}}}}"#, q(uri), q(text)));
}

fn change(s: &mut Session, uri: &str, version: u32, text: &str) {
    s.notify("textDocument/didChange", &format!(r#"{{"textDocument":{{"uri":{},"version":{version}}},"contentChanges":[{{"text":{}}}]}}"#, q(uri), q(text)));
}

fn has(what: &str, got: &str, wants: &[&str]) -> Result<(), String> {
    for w in wants {
        if !got.contains(w) {
            return Err(format!("{what}: `{w}` missing from\n{got}"));
        }
    }
    Ok(())
}

fn lacks(what: &str, got: &str, nots: &[&str]) -> Result<(), String> {
    for w in nots {
        if got.contains(w) {
            return Err(format!("{what}: unexpected `{w}` in\n{got}"));
        }
    }
    Ok(())
}

/// klk's bridge guards in the editor (SH6s-3's review, MAJOR 2 and MINOR 3; SELF_HOSTING_PLAN
/// §79.6): with `KLK_BRIDGE_FAULT` (klk's hidden hook; the suite runs this only for klk) every
/// analysis that reaches the bridge fails as klc's does when its checker panics: one diagnostic
/// at 0:0, "klc's checker failed on this file (an internal error); please report it", and no
/// index (no hover, no symbols). The server goes on: it answers, takes a change, shuts down and
/// exits with 0.
pub fn bridge_fault() -> Result<(), String> {
    let mut s = Session::start_env(&[("KLK_BRIDGE_FAULT", "error-type")]);
    let r = bridge_fault_script(&mut s);
    if r.is_err() {
        let _ = s.child.kill();
    }
    let st = s.child.wait().map_err(|e| e.to_string())?;
    r?;
    if st.code() != Some(0) {
        return Err(format!("the server ended with {:?}", st.code()));
    }
    Ok(())
}

fn bridge_fault_script(s: &mut Session) -> Result<(), String> {
    let uri = "file:///tmp/kl-guard/p.kl";
    let text = "fn main() {\n    let x = 1;\n    print(x, \"\\n\");\n}\n";
    s.request(1, "initialize", r#"{"processId":null,"rootUri":null,"capabilities":{}}"#)?;
    s.notify("initialized", "{}");
    open(s, uri, text);
    let failed = r#"{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":0}},"severity":1,"source":"klc","message":"klc's checker failed on this file (an internal error); please report it"}"#;
    let d = s.diagnostics(uri)?;
    has("the failed analysis", &d, &[failed])?;
    lacks("the failed analysis", &d, &["bridge", "error-type"])?;
    let h = s.request(2, "textDocument/hover", &at(uri, pos(text, "x", 0, 0)))?;
    has("hover on a failed analysis", &h, &[r#""result":null"#])?;
    let sy = s.request(3, "textDocument/documentSymbol", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(uri)))?;
    has("symbols of a failed analysis", &sy, &[r#""result":[]"#])?;
    change(s, uri, 2, &text.replace("1", "2"));
    let d = s.latest_diagnostics(uri)?;
    has("the failed analysis again", &d, &[failed])?;
    let r = s.request(4, "shutdown", "null")?;
    has("shutdown", &r, &[r#""result":null"#])?;
    s.notify("exit", "null");
    Ok(())
}

pub fn session() -> Result<(), String> {
    let mut s = Session::start();
    let r = script(&mut s);
    let _ = s.child.kill();
    let _ = s.child.wait();
    r
}

fn script(s: &mut Session) -> Result<(), String> {
    let path = crate::repo().join("tests/lsp/sample.kl");
    let text = std::fs::read_to_string(&path).unwrap();
    let uri = format!("file://{}", path.display());

    // (Lints off, `kl.lint: false`: this session judges klc's own diagnostics; L2's lints in the
    // editor are lspgold's sessions. SELF_HOSTING_PLAN §138.)
    let init = s.request(1, "initialize", r#"{"processId":null,"capabilities":{},"initializationOptions":{"target":"x86_64-linux","lint":false}}"#)?;
    has("initialize", &init, &[r#""renameProvider":{"prepareProvider":true}"#, r#""signatureHelpProvider":{"triggerCharacters":["(",","]"#, r#""codeActionProvider":{"codeActionKinds":["quickfix"]}"#, r#""hoverProvider":true"#, r#""definitionProvider":true"#, r#""implementationProvider":true"#, r#""referencesProvider":true"#, r#""triggerCharacters":["."]"#, r#""documentSymbolProvider":true"#, r#""change":1"#, r#""documentFormattingProvider":true"#, r#""documentRangeFormattingProvider":true"#])?;
    s.notify("initialized", "{}");
    open(s, &uri, &text);
    let d = s.diagnostics(&uri)?;
    has("diagnostics of a good program", &d, &[r#""diagnostics":[]"#, r#""version":1"#])?;

    // Hovers: a register (its access mode, width and address), a local, a
    // function, a field, a type, a variant, a register's field.
    let h = s.request(2, "textDocument/hover", &at(&uri, pos(&text, "Board.leds", 0, 7)))?;
    has("hover on Board.leds", &h, &["reg Board.leds : RW u16", "0xF0040000", "read: u16; write: u16", "`linux`", r#""kind":"markdown""#])?;
    let h = s.request(3, "textDocument/hover", &at(&uri, pos(&text, "scale(&origin", 0, 8)))?;
    has("hover on a local", &h, &["let origin: Point", "local variable"])?;
    let h = s.request(4, "textDocument/hover", &at(&uri, pos(&text, "scale(&origin", 0, 1)))?;
    has("hover on a call", &h, &["fn scale(p: *const Point, k: i32) -> i32"])?;
    let h = s.request(5, "textDocument/hover", &at(&uri, pos(&text, "p.y", 0, 2)))?;
    has("hover on a field", &h, &["y: i32", "field of struct `Point`"])?;
    let h = s.request(6, "textDocument/hover", &at(&uri, pos(&text, "Mode.Fast", 0, 6)))?;
    has("hover on a variant", &h, &["Mode.Fast = 5", "variant of enum `Mode`"])?;
    let h = s.request(7, "textDocument/hover", &at(&uri, pos(&text, "sw3", 0, 1)))?;
    has("hover on a register field", &h, &["Board.switches.sw3: bit 3 -> bool", "read-only"])?;
    let h = s.request(8, "textDocument/hover", &at(&uri, pos(&text, "p: *const Point", 0, 11)))?;
    has("hover on a type", &h, &["struct Point {", "x: i32,"])?;
    let h = s.request(9, "textDocument/hover", &at(&uri, pos(&text, "i as i32", 0, 0)))?;
    has("hover on a loop variable", &h, &["i: i64", "loop variable"])?;
    let h = s.request(10, "textDocument/hover", &at(&uri, pos(&text, "Board.leds", 0, 2)))?;
    has("hover on a device", &h, &["device Board at 0xF0040000", "| `switches` | `R u16` | 0xF0040008 |"])?;

    // Definitions: a function, a struct, a local, a register (in the
    // library's copy), a top-level constant.
    let (fl, _) = pos(&text, "fn scale", 0, 0);
    let d = s.request(11, "textDocument/definition", &at(&uri, pos(&text, "scale(&origin", 0, 2)))?;
    has("definition of a function", &d, &[&uri, &format!(r#""start":{{"line":{fl},"character":3}}"#)])?;
    let (sl, sc) = pos(&text, "Point {", 0, 0);
    let d = s.request(12, "textDocument/definition", &at(&uri, pos(&text, "Point { x: 1", 0, 1)))?;
    has("definition of a struct", &d, &[&format!(r#""start":{{"line":{sl},"character":{sc}}}"#)])?;
    let (ol, oc) = pos(&text, "origin = ", 0, 0);
    let d = s.request(13, "textDocument/definition", &at(&uri, pos(&text, "&origin", 0, 2)))?;
    has("definition of a local", &d, &[&format!(r#""start":{{"line":{ol},"character":{oc}}}"#)])?;
    let d = s.request(14, "textDocument/definition", &at(&uri, pos(&text, "Board.leds", 0, 7)))?;
    has("definition of a register", &d, &["klc/lib/", "/board.kl"])?;
    let (ll, lc) = pos(&text, "LIMIT:", 0, 0);
    let d = s.request(15, "textDocument/definition", &at(&uri, pos(&text, "0..LIMIT", 0, 4)))?;
    has("definition of a constant", &d, &[&format!(r#""start":{{"line":{ll},"character":{lc}}}"#)])?;

    // References: the declaration and the use.
    let r = s.request(16, "textDocument/references", &at(&uri, pos(&text, "origin = ", 0, 1)))?;
    let n = r.matches(r#""uri""#).count();
    if n != 2 {
        return Err(format!("references of `origin`: {n} locations, expected 2:\n{r}"));
    }

    // Completion: names in scope and keywords.
    let c = s.request(17, "textDocument/completion", &at(&uri, pos(&text, "print(doubled", 0, 0)))?;
    has("completion of names", &c, &[r#""label":"origin""#, r#""label":"doubled""#, r#""label":"i""#, r#""label":"scale""#, r#""label":"LIMIT""#, r#""label":"Point""#, r#""label":"Board""#, r#""label":"while""#, r#""label":"append""#])?;
    lacks("completion of names", &c, &[r#""label":"p""#, r#""label":"k""#])?;

    // Completion after `.`, in text being typed (it doesn't parse).
    let typing = text.replace("    let sw = Board.switches.sw3;\n", "    let sw = Board.switches.sw3;\n    origin.\n    Board.\n    let m = Mode.\n    Board.switches.\n");
    change(s, &uri, 2, &typing);
    let d = s.diagnostics(&uri)?;
    has("diagnostics while typing", &d, &[r#""severity":1"#, r#""source":"klc""#, r#""version":2"#])?;
    let c = s.request(18, "textDocument/completion", &at(&uri, pos(&typing, "origin.\n", 0, 7)))?;
    has("completion of fields", &c, &[r#""label":"x""#, r#""label":"y""#, r#""detail":"i32""#])?;
    let c = s.request(19, "textDocument/completion", &at(&uri, pos(&typing, "Board.\n", 0, 6)))?;
    has("completion of registers", &c, &[r#""label":"leds""#, r#""detail":"RW u16""#, r#""label":"switches""#])?;
    let c = s.request(20, "textDocument/completion", &at(&uri, pos(&typing, "Mode.\n", 0, 5)))?;
    has("completion of variants", &c, &[r#""label":"Off""#, r#""label":"Slow""#, r#""label":"Fast""#])?;
    let c = s.request(21, "textDocument/completion", &at(&uri, pos(&typing, "Board.switches.\n", 0, 15)))?;
    has("completion of register fields", &c, &[r#""label":"sw0""#, r#""label":"sw15""#, r#""detail":"bit 3 -> bool""#])?;

    // Symbols.
    change(s, &uri, 3, &text);
    let sym = s.request(22, "textDocument/documentSymbol", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)))?;
    has("document symbols", &sym, &[r#""name":"Point""#, r#""name":"x""#, r#""name":"Mode""#, r#""name":"Fast""#, r#""name":"LIMIT""#, r#""name":"scale""#, r#""name":"main""#])?;
    lacks("document symbols", &sym, &[r#""name":"Board""#])?;

    // Ownership errors: a note with a place becomes relatedInformation,
    // one without goes into the message.
    let bad = "fn main() {\n    var xs: [dyn]i64 = [];\n    let ys = xs;\n    append(&xs, 1);\n    free(ys);\n}\n";
    let buri = "file:///tmp/kl-lsp-test/moved.kl";
    open(s, buri, bad);
    let d = s.diagnostics(buri)?;
    has(
        "diagnostics of a use after move",
        &d,
        &["`xs` is borrowed here after it was moved", r#""relatedInformation":[{"location":{"uri":"file:///tmp/kl-lsp-test/moved.kl","range":{"start":{"line":2,"character":13}"#, "`xs` is moved here", "\\n= note: `xs` is a [dyn]i64"],
    )?;
    has("its range", &d, &[r#""range":{"start":{"line":3,"character":11},"end":{"line":3,"character":14}}"#])?;

    // The two-phase loan hole (plan §29): a reserved argument made
    // through the view a call returns, read by a later argument.
    let hole = "fn get(v: *[dyn]i64) -> *i64 {\n    &v[0]\n}\nfn add(p: *i64, o: i64) {\n    *p += o;\n}\nfn main() {\n    var xs: [dyn]i64 = [];\n    append(&xs, 1);\n    add(&*get(&xs), xs.len);\n}\n";
    let huri = "file:///tmp/kl-lsp-test/loanhole.kl";
    open(s, huri, hole);
    let d = s.diagnostics(huri)?;
    has(
        "diagnostics of the two-phase loan hole",
        &d,
        &[
            "cannot use `xs` while a writable view of `xs` is in use",
            r#""range":{"start":{"line":9,"character":20}"#,
            r#"{"location":{"uri":"file:///tmp/kl-lsp-test/loanhole.kl","range":{"start":{"line":9,"character":10},"end":{"line":9,"character":18}}},"message":"from the view `get` returns, which is in use from its call"}"#,
            "\\n= help: work out the later argument first",
        ],
    )?;

    // The tuple-of-views hole (plan §31): a tuple made of two views of one
    // place, one writable; the notes point at both elements.
    let tuple = "fn bad(t: (str, *String)) {\n    *t.1 = format(\"x\");\n    print(t.0);\n}\nfn go(n: *String) {\n    let s: str = *n;\n    bad((s, n));\n}\nfn main() {\n    var name = format(\"y\");\n    go(&name);\n    free(name);\n}\n";
    let turi = "file:///tmp/kl-lsp-test/tuplehole.kl";
    open(s, turi, tuple);
    let d = s.diagnostics(turi)?;
    has(
        "diagnostics of the tuple-of-views hole",
        &d,
        &[
            "this tuple holds two views of `*n`, and one of them is writable",
            r#""range":{"start":{"line":6,"character":8},"end":{"line":6,"character":14}}"#,
            r#"{"location":{"uri":"file:///tmp/kl-lsp-test/tuplehole.kl","range":{"start":{"line":6,"character":9},"end":{"line":6,"character":10}}},"message":"one is `s`"}"#,
            r#"{"location":{"uri":"file:///tmp/kl-lsp-test/tuplehole.kl","range":{"start":{"line":6,"character":12},"end":{"line":6,"character":13}}},"message":"and the other is `n`"}"#,
            r#"{"location":{"uri":"file:///tmp/kl-lsp-test/tuplehole.kl","range":{"start":{"line":5,"character":17},"end":{"line":5,"character":19}}},"message":"`s` holds a view of `n[..]`, taken here"}"#,
            "\\n= help: keep one view of `*n` in the tuple",
        ],
    )?;

    // An element given a view of what the tuple's other element views
    // (plan §31.1, the review's MINOR 6): the message, its range, and
    // where the view given was taken.
    let elem = "fn bad(t: (str, *String)) {\n    *t.1 = format(\"x\");\n    print(t.0);\n}\nfn go(n: *String) {\n    var t = (\"none\", n);\n    let s: str = *n;\n    t.0 = s;\n    bad(t);\n}\nfn main() {\n    var name = format(\"y\");\n    go(&name);\n    free(name);\n}\n";
    let euri = "file:///tmp/kl-lsp-test/tuplehole_elem.kl";
    open(s, euri, elem);
    let d = s.diagnostics(euri)?;
    has(
        "diagnostics of an element given an aliasing view",
        &d,
        &[
            "this gives the tuple `t` two views of `*n`, and one of them is writable",
            r#""range":{"start":{"line":7,"character":10},"end":{"line":7,"character":11}}"#,
            r#"{"location":{"uri":"file:///tmp/kl-lsp-test/tuplehole_elem.kl","range":{"start":{"line":6,"character":17},"end":{"line":6,"character":19}}},"message":"the view given is taken here, of `n[..]`"}"#,
            "\\n= note: `t` holds a view of `*n`",
            "\\n= help: give the element a view apart from what `t` holds",
        ],
    )?;

    // The target: a register Linux doesn't allow.
    let hw = "use board;\nfn main() {\n    wait Uart.tx_data = 65;\n}\n";
    let huri = "file:///tmp/kl-lsp-test/uart.kl";
    open(s, huri, hw);
    let d = s.diagnostics(huri)?;
    has("x86_64 allows every register", &d, &[r#""diagnostics":[]"#])?;
    s.notify("workspace/didChangeConfiguration", r#"{"settings":{"kl":{"target":"klausscpu-linux"}}}"#);
    let d = s.diagnostics(huri)?;
    has("klausscpu-linux allows only the whitelisted registers", &d, &["can't be used in a klausscpu-linux program"])?;

    // UTF-16 positions: a name after characters outside the BMP.
    let wide = "fn main() {\n    let s = \"😀é\"; let n = s.len;\n    print(n);\n}\n";
    let wuri = "file:///tmp/kl-lsp-test/wide.kl";
    open(s, wuri, wide);
    let (wl, wc) = pos(wide, "n = s", 0, 0);
    let h = s.request(23, "textDocument/hover", &at(wuri, (wl, wc)))?;
    has("hover after wide characters", &h, &["let n: i64", &format!(r#""start":{{"line":{wl},"character":{wc}}},"end":{{"line":{wl},"character":{}}}"#, wc + 1)])?;

    // Two libraries: hover, definition and completion see both, and a
    // name the program defines again is reported at the program's line.
    let two = "use board;\nuse display;\nfn main() {\n    let p = display.text(\"HI\");\n    Seg7.all = display.SEG_DP as u32;\n    print(p);\n}\n";
    let turi = "file:///tmp/kl-lsp-test/two.kl";
    open(s, turi, two);
    let d = s.diagnostics(turi)?;
    has("diagnostics with two libraries", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(30, "textDocument/hover", &at(turi, pos(two, "display.text", 0, 10)))?;
    has("hover on a library's function", &h, &["fn display.text(s: str) -> u64"])?;
    let h = s.request(31, "textDocument/hover", &at(turi, pos(two, "SEG_DP", 0, 2)))?;
    has("hover on a library's constant", &h, &["display.SEG_DP: u8"])?;
    let d = s.request(32, "textDocument/definition", &at(turi, pos(two, "display.text", 0, 9)))?;
    has("definition in the second library", &d, &["klc/lib/", "/display.kl"])?;
    let d = s.request(33, "textDocument/definition", &at(turi, pos(two, "Seg7", 0, 1)))?;
    has("definition in the first library", &d, &["klc/lib/", "/board.kl"])?;
    let clash = two.replace("fn main", "struct Seg7 {}\nfn main");
    change(s, turi, 2, &clash);
    let d = s.diagnostics(turi)?;
    let (cl, cc) = pos(&clash, "Seg7 {}", 0, 0);
    has(
        "a clash with a library",
        &d,
        &["`Seg7` is already defined by `use board;`", &format!(r#""range":{{"start":{{"line":{cl},"character":{cc}}}"#), "klc/lib/", "/board.kl"],
    )?;

    modules(s)?;
    c_interop(s)?;
    methods(s)?;
    option(s)?;
    os_module(s)?;
    testing(s)?;
    formatting(s)?;
    rename(s)?;
    signature_help(s)?;
    quick_fixes(s)?;
    quick(s)?;
    hardware(s)?;
    queue(s)?;
    floats(s)?;
    patterns_q2(s)?;
    range_values(s)?;
    hardware_q2(s)?;
    atomics_q2(s)?;
    c_interop_q2(s)?;
    unions_q2(s)?;
    generics(s)?;
    generics_review(s)?;
    traits(s)?;
    closures(s)?;
    closures_lib(s)?;
    collect(s)?;
    viewadapters(s)?;
    viewstructs(s)?;
    xpart(s)?;
    traits_review_c::traits_review_c(s)?;
    gtraits(s)?;
    fixes_x(s)?;
    generics_instance(s)?;

    // An unknown request, then a clean exit.
    let e = s.request(24, "kl/noSuchRequest", r#"{"textDocument":{"uri":"x"}}"#)?;
    has("an unknown request", &e, &[r#""code":-32601"#])?;
    let r = s.request(25, "shutdown", "null")?;
    has("shutdown", &r, &[r#""result":null"#])?;
    s.notify("exit", "null");
    match s.child.wait() {
        Ok(st) if st.success() => Ok(()),
        other => Err(format!("klc lsp didn't exit cleanly: {other:?}")),
    }
}

/// Generic code (milestone U, tests/lsp/generics): hover on a generic
/// function, on a call (with `T = i64`), on a type parameter and on an
/// instance's value; completion of the bounds, of type parameters as types,
/// of an instance's fields and methods (those of an `impl` whose bounds its
/// arguments don't meet left out), and no instance among the types;
/// definition and references of a type parameter; its rename, and a
/// refused one; signature help; the quick fix that adds a missing bound.
fn generics(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/generics");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a generic program", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(900, "textDocument/hover", &at(&uri, pos(&text, "fn max", 0, 4)))?;
    has("hover on a generic function", &h, &["fn max<T: PartialOrd + Copy>(a: T, b: T) -> T", "The larger of two values."])?;
    let h = s.request(901, "textDocument/hover", &at(&uri, pos(&text, "max(3, 4)", 0, 1)))?;
    has("hover on a generic call", &h, &["fn max<T: PartialOrd + Copy>(a: T, b: T) -> T", "T = i64"])?;
    let h = s.request(902, "textDocument/hover", &at(&uri, pos(&text, "(a: T", 0, 4)))?;
    has("hover on a type parameter", &h, &["T: PartialOrd + Copy", "a type parameter of `max`"])?;
    let h = s.request(903, "textDocument/hover", &at(&uri, pos(&text, "impl<T> Stack", 0, 5)))?;
    has("hover on an impl's type parameter", &h, &["a type parameter of `impl<T> Stack<T>`"])?;
    let h = s.request(904, "textDocument/hover", &at(&uri, pos(&text, "s.push", 0, 0)))?;
    has("hover on an instance's value", &h, &["Stack<i64>"])?;
    let h = s.request(905, "textDocument/hover", &at(&uri, pos(&text, "struct Stack", 0, 8)))?;
    has("hover on a generic struct", &h, &["struct Stack<T> {", "items: [dyn]T"])?;
    // References and definition of a type parameter.
    let r = s.request(906, "textDocument/references", &at(&uri, pos(&text, "max<T", 0, 4)))?;
    let (bl, bc) = pos(&text, "b: T)", 0, 3);
    has("references of a type parameter", &r, &[&format!(r#""start":{{"line":{bl},"character":{bc}}}"#)])?;
    let (tl, tc) = pos(&text, "max<T", 0, 4);
    let d = s.request(907, "textDocument/definition", &at(&uri, pos(&text, "b: T)", 0, 3)))?;
    has("definition of a type parameter", &d, &[&format!(r#""start":{{"line":{tl},"character":{tc}}}"#)])?;
    // Completion.
    let typing = text.replace("fn max<T: PartialOrd + Copy>", "fn max<T: ");
    change(s, &uri, 2, &typing);
    let c = s.request(908, "textDocument/completion", &at(&uri, pos(&typing, "fn max<T: ", 0, 10)))?;
    has("completion of bounds", &c, &[r#""label":"Copy""#, r#""label":"PartialOrd""#, r#""label":"Display""#])?;
    let typing = text.replace("    print(s.largest()", "    s.\n    w.\n    print(s.largest()");
    change(s, &uri, 5, &typing);
    let c = s.request(909, "textDocument/completion", &at(&uri, pos(&typing, "    s.\n", 0, 6)))?;
    has("completion on an instance", &c, &[r#""label":"items""#, r#""label":"push""#, r#""label":"largest""#])?;
    let c = s.request(910, "textDocument/completion", &at(&uri, pos(&typing, "    w.\n", 0, 6)))?;
    has("completion on an instance without the impl's bounds", &c, &[r#""label":"items""#, r#""label":"push""#])?;
    lacks("completion on an instance without the impl's bounds", &c, &[r#""label":"largest""#])?;
    change(s, &uri, 3, &text);
    let c = s.request(911, "textDocument/completion", &at(&uri, pos(&text, "(a: T", 0, 4)))?;
    has("completion of a type parameter as a type", &c, &[r#""label":"T""#])?;
    lacks("no instance among the types", &c, &[r#""label":"Stack<i64>""#, r#""label":"Stack<String>""#])?;
    // Rename of a type parameter, and a refused one.
    let r = result(s.request(912, "textDocument/rename", &rename_at(&uri, pos(&text, "max<T", 0, 4), "U")))?;
    let renamed = apply_edits(&r, &uri, &text);
    has("rename of a type parameter", &renamed, &["fn max<U: PartialOrd + Copy>(a: U, b: U) -> U {"])?;
    refused(s, 913, "rename of a type parameter to a bound", &uri, pos(&text, "max<T", 0, 4), "Ord", &["is the name of a bound"])?;
    refused(s, 914, "rename of a type parameter to a type", &uri, pos(&text, "max<T", 0, 4), "Stack", &["already names the struct `Stack`"])?;
    // Signature help.
    let r = result(s.request(915, "textDocument/signatureHelp", &at(&uri, pos(&text, "max(3, 4)", 0, 4))))?;
    has("signature help of a generic function", &sig_label(&r), &["fn max<T: PartialOrd + Copy>(a: T, b: T) -> T [a: T]"])?;
    // The quick fix adding a missing bound.
    let missing = text.replace("fn max<T: PartialOrd + Copy>", "fn max<T: Copy>");
    change(s, &uri, 4, &missing);
    let d = s.latest_diagnostics(&uri)?;
    has("a missing bound", &d, &["`>` on two values of type `T` needs `T: PartialOrd`"])?;
    let (ml, mc) = pos(&missing, "b > a", 0, 0);
    let ca = format!(r#"{{"textDocument":{{"uri":{}}},"range":{{"start":{{"line":{ml},"character":{mc}}},"end":{{"line":{ml},"character":{}}}}},"context":{{"diagnostics":[]}}}}"#, q(&uri), mc + 5);
    let a = result(s.request(916, "textDocument/codeAction", &ca))?;
    has("the fix adding a bound", &a.to_string(), &[r#""title":"add the bound: `fn max<T: Copy + PartialOrd>`""#, r#""newText":" + PartialOrd""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Trait code (milestone W, plan §25.13): hover on a trait and on a call
/// of an `impl`'s method, go to definition (to the `impl`'s method) and to
/// implementation (from the trait and from its method), completion of a
/// trait's methods (on a value, on a bounded `T`) and of traits as bounds,
/// the outline.
fn traits(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/traits");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a trait program", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(1200, "textDocument/hover", &at(&uri, pos(&text, "trait Shape", 0, 7)))?;
    has("hover on a trait", &h, &["trait Shape", "Something with an area."])?;
    let h = s.request(1201, "textDocument/hover", &at(&uri, pos(&text, "s.area()", 0, 3)))?;
    has("hover on an impl's method", &h, &["Square.area"])?;
    let d = s.request(1202, "textDocument/definition", &at(&uri, pos(&text, "s.area()", 0, 3)))?;
    let (il, ic) = pos(&text, "fn area(self) -> i64 {", 0, 3);
    has("definition of a call: the impl's method", &d, &[&format!(r#""start":{{"line":{il},"character":{ic}}}"#)])?;
    let i = s.request(1203, "textDocument/implementation", &at(&uri, pos(&text, "trait Shape", 0, 7)))?;
    let (sl, sc) = pos(&text, "impl Shape for Square", 0, 5);
    let (rl, rc) = pos(&text, "impl Shape for Rect", 0, 5);
    has("implementations of a trait", &i, &[&format!(r#""start":{{"line":{sl},"character":{sc}}}"#), &format!(r#""start":{{"line":{rl},"character":{rc}}}"#)])?;
    let i = s.request(1204, "textDocument/implementation", &at(&uri, pos(&text, "fn area(self) -> i64;", 0, 3)))?;
    let (r2, c2) = pos(&text, "fn area(self) -> i64 {", 1, 3);
    has("implementations of a trait's method", &i, &[&format!(r#""start":{{"line":{il},"character":{ic}}}"#), &format!(r#""start":{{"line":{r2},"character":{c2}}}"#)])?;
    let r = s.request(1210, "textDocument/references", &at(&uri, pos(&text, "fn area(self) -> i64;", 0, 3)))?;
    let (cl, cc) = pos(&text, "s.area()", 0, 2);
    let (tl, tc) = pos(&text, "self.area()", 0, 5);
    has("references of a trait's method", &r, &[&format!(r#""start":{{"line":{il},"character":{ic}}}"#), &format!(r#""start":{{"line":{r2},"character":{c2}}}"#), &format!(r#""start":{{"line":{cl},"character":{cc}}}"#), &format!(r#""start":{{"line":{tl},"character":{tc}}}"#)])?;
    let typing = text.replace("    print(s.area()", "    s.
    print(s.area()");
    change(s, &uri, 2, &typing);
    let c = s.request(1205, "textDocument/completion", &at(&uri, pos(&typing, "    s.\n", 0, 6)))?;
    has("completion of a trait's methods", &c, &[r#""label":"side""#, r#""label":"area""#, r#""label":"twice""#])?;
    let typing = text.replace("    x.twice()", "    x.\n    x.twice()");
    change(s, &uri, 3, &typing);
    let c = s.request(1206, "textDocument/completion", &at(&uri, pos(&typing, "    x.\n", 0, 6)))?;
    has("completion on a bounded type parameter", &c, &[r#""label":"area""#, r#""label":"twice""#])?;
    let typing = text.replace("fn total<T: Shape>", "fn total<T: ");
    change(s, &uri, 4, &typing);
    let c = s.request(1207, "textDocument/completion", &at(&uri, pos(&typing, "fn total<T: ", 0, 12)))?;
    has("completion of traits as bounds", &c, &[r#""label":"Shape""#, r#""label":"Ord""#])?;
    change(s, &uri, 5, &text);
    let o = s.request(1208, "textDocument/documentSymbol", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)))?;
    has("the outline", &o, &[r#""name":"Shape""#, r#""name":"impl Shape for Square""#, r#""name":"area""#])?;
    let init_caps = s.request(1209, "textDocument/hover", &at(&uri, pos(&text, "T: Shape", 0, 4)))?;
    has("hover on a trait as a bound", &init_caps, &["trait Shape"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Milestone X (tests/lsp/fixes_x): a trait's method as a function value
/// on a generic type named bare (`S.m`) and on a generic enum
/// (`Tree.m`): hover names the `impl`'s method, go to definition reaches
/// it; and the prelude's (the review's MINOR 4): `Tree.<i64>.clone`,
/// `D.eq(...)`.
fn fixes_x(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/fixes_x");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of milestone X's program", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(1300, "textDocument/hover", &at(&uri, pos(&text, "= S.m;", 0, 4)))?;
    has("hover on `S.m` as a value", &h, &["fn S<T>.m(self) -> i64", "method of trait `Tr`, answered here by `impl Tr for S<T>`"])?;
    let (il, ic) = pos(&text, "fn m(self) -> i64 {", 0, 3);
    let def = s.request(1301, "textDocument/definition", &at(&uri, pos(&text, "= S.m;", 0, 4)))?;
    has("definition of `S.m` as a value: the impl's method", &def, &[&format!(r#""start":{{"line":{il},"character":{ic}}}"#)])?;
    let (tl, tc) = pos(&text, "fn m(self) -> i64 {", 1, 3);
    let def = s.request(1302, "textDocument/definition", &at(&uri, pos(&text, "= Tree.m;", 0, 7)))?;
    has("definition of `Tree.m` as a value: the impl's method", &def, &[&format!(r#""start":{{"line":{tl},"character":{tc}}}"#)])?;
    // The prelude's (the review's MINOR 4).
    let h = s.request(1303, "textDocument/hover", &at(&uri, pos(&text, "Tree.<i64>.clone", 1, 12)))?;
    has("hover on `Tree.<i64>.clone` as a value", &h, &["fn Clone.clone(self) -> Self", "method of trait `Clone`"])?;
    let h = s.request(1304, "textDocument/hover", &at(&uri, pos(&text, "D.eq(", 1, 2)))?;
    has("hover on `D.eq(...)` (derived `PartialEq`, `Self` inferred)", &h, &["fn PartialEq.eq(self, other: *const Self) -> bool", "built into Kl for `D<i64>`"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// The review's fixes of milestone U's tooling (tests/lsp/generics_review):
/// a generic type's self-reference in hovers and signature help, signature
/// help after `f.<T>(`, completion after `Type.<args>.`, no bounds after a
/// `+` outside a declaration's list, type parameters offered (once) while a
/// signature is typed, the hover gaps (`Self`, a bound's name, an `impl`'s
/// header, `max.<u8>` as a value, an `offset_of` field), no `T = T` on
/// `Self`, the outline's type parameters, and workspace symbols.
fn generics_review(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/generics_review");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of the review's program", &d, &[r#""diagnostics":[]"#])?;
    let mut id = 1100;
    let mut ask = |s: &mut Session, method: &str, t: &str, pat: &str, delta: usize| -> Result<String, String> {
        id += 1;
        s.request(id, method, &at(&uri, pos(t, pat, 0, delta)))
    };
    // M2: a template's own name carries its parameters.
    let h = ask(s, "textDocument/hover", &text, "enum Tree", 5)?;
    has("hover on a generic enum", &h, &["Node(box Tree<T>, T, box Tree<T>) = 1"])?;
    let h = ask(s, "textDocument/hover", &text, "Node(box", 1)?;
    has("hover on a generic enum's variant", &h, &["Tree.Node(box Tree<T>, T, box Tree<T>) = 1"])?;
    let h = ask(s, "textDocument/hover", &text, "struct L", 7)?;
    has("hover on a generic struct's self-reference", &h, &["next: Option<box L<T>>"])?;
    // M9: `Self` in a generic impl's types, a bound's name, an impl's
    // header, a function value's type arguments, an `offset_of` field.
    let h = ask(s, "textDocument/hover", &text, "-> Self", 3)?;
    has("hover on Self in a generic impl", &h, &["struct Stack<T> {"])?;
    let d = ask(s, "textDocument/definition", &text, "-> Self", 3)?;
    let (sl, sc) = pos(&text, "struct Stack", 0, 7);
    has("definition of Self in a generic impl", &d, &[&format!(r#""start":{{"line":{sl},"character":{sc}}}"#)])?;
    let h = ask(s, "textDocument/hover", &text, "+ Copy>", 3)?;
    has("hover on a bound's name", &h, &["T: Copy", "plain data"])?;
    let h = ask(s, "textDocument/hover", &text, "fn same", 4)?;
    has("hover on a method of a bounded impl", &h, &["in `impl<A: PartialEq, B: PartialEq> Pair<A, B>`"])?;
    let h = ask(s, "textDocument/hover", &text, "A: PartialEq", 0)?;
    has("hover on a bounded impl's type parameter", &h, &["a type parameter of `impl<A: PartialEq, B: PartialEq> Pair<A, B>`"])?;
    let h = ask(s, "textDocument/hover", &text, "max.<u8>;", 0)?;
    has("hover on a function value with type arguments", &h, &["T = u8"])?;
    let h = ask(s, "textDocument/hover", &text, "u8>, b)", 5)?;
    has("hover on offset_of's field in generic code", &h, &["b: B", "field of struct `Pair`"])?;
    let d = ask(s, "textDocument/definition", &text, "u8>, b)", 5)?;
    let (fl, fc) = pos(&text, "b: B,", 0, 0);
    has("definition of offset_of's field in generic code", &d, &[&format!(r#""start":{{"line":{fl},"character":{fc}}}"#)])?;
    // N3: no `T = T` on `Self`.
    let h = ask(s, "textDocument/hover", &text, "Self { items", 1)?;
    has("hover on Self { .. }", &h, &["struct Stack<T> {"])?;
    lacks("hover on Self { .. }", &h, &["T = T"])?;
    let h = ask(s, "textDocument/hover", &text, "Self.new", 1)?;
    lacks("hover on Self.new()", &h, &["T = T"])?;
    // N4: the outline's details.
    let o = s.request(1090, "textDocument/documentSymbol", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)))?;
    has("the outline's type parameters", &o, &[r#""detail":"fn<T: Copy, E: Debug>(r: Result<T, E>) -> Result<T, E>""#, r#""detail":"struct<A, B>""#, r#""detail":"enum<T>""#])?;
    // N9: workspace symbols, the declarations and no instance.
    let w = s.request(1091, "workspace/symbol", r#"{"query":"stack"}"#)?;
    has("workspace symbols", &w, &[r#""name":"Stack""#, r#""name":"Stack.push""#, r#""containerName":"Stack""#])?;
    lacks("workspace symbols", &w, &[r#""name":"max""#, "Stack<i64>"])?;
    let w = s.request(1092, "workspace/symbol", r#"{"query":"FIRST"}"#)?;
    has("workspace symbols match in any case", &w, &[r#""name":"first_ok""#])?;
    // M3: signature help after `.<...>`, also in an outer call.
    let mut version = 1;
    // The document with `from` replaced by `to`, sent as a change.
    fn edit(s: &mut Session, uri: &str, version: &mut u32, text: &str, from: &str, to: &str) -> String {
        *version += 1;
        let t = text.replace(from, to);
        change(s, uri, *version, &t);
        t
    }
    let max_sig = "fn max<T: PartialOrd + Copy>(a: T, b: T) -> T";
    for (k, (line, pat, delta, want)) in [
        ("    let z = max.<u8>(", "max.<u8>(", 9, format!("{max_sig} [a: T]")),
        ("    let z = max.<i64>(1, ", "max.<i64>(1, ", 13, format!("{max_sig} [b: T]")),
        ("    print(max.<i64>(1, ", "max.<i64>(1, ", 13, format!("{max_sig} [b: T]")),
        ("    let z = Tree.Node(", "Tree.Node(", 10, "Tree.Node(box Tree<T>, T, box Tree<T>) -> Tree<T> [box Tree<T>]".to_string()),
    ]
    .into_iter()
    .enumerate()
    {
        let t = edit(s, &uri, &mut version, &text, "    // HERE\n", &format!("{line}\n"));
        let r = result(s.request(1200 + k as u32, "textDocument/signatureHelp", &at(&uri, pos(&t, pat, 0, delta))))?;
        has(&format!("signature help at `{pat}`"), &sig_label(&r), &[&want])?;
    }
    // M4: completion after `Type.<args>.`.
    for (line, pat, wants) in [
        ("    let z = Stack.<i64>.", "Stack.<i64>.", &["new", "fresh"][..]),
        ("    let z = Tree.<i64>.", "Tree.<i64>.", &["Leaf", "Node"][..]),
    ] {
        let t = edit(s, &uri, &mut version, &text, "    // HERE\n", &format!("{line}\n"));
        let c = ask(s, "textDocument/completion", &t, pat, pat.len())?;
        for w in wants {
            has(&format!("completion after `{pat}`"), &c, &[&format!(r#""label":"{w}""#)])?;
        }
        lacks(&format!("completion after `{pat}`"), &c, &[r#""label":"print""#])?;
    }
    // M5: a `+` in a body is no bound list.
    let t = edit(s, &uri, &mut version, &text, "    a < b\n", "    a < b + \n");
    let c = ask(s, "textDocument/completion", &t, "a < b + ", 8)?;
    has("completion after + in a body", &c, &[r#""label":"a""#, r#""label":"b""#, r#""label":"print""#])?;
    lacks("completion after + in a body", &c, &[r#""label":"Display""#])?;
    // ... but is in a declaration's list, also over several lines.
    let t = edit(s, &uri, &mut version, &text, "fn max<T: PartialOrd + Copy>(a: T, b: T)", "fn max<\n    T: PartialOrd + \n>(a: T, b: T)");
    let c = ask(s, "textDocument/completion", &t, "PartialOrd + \n", 13)?;
    has("completion of bounds in a list over lines", &c, &[r#""label":"Copy""#, r#""label":"Display""#])?;
    // M6: type parameters while a signature is typed, once each.
    let t = edit(s, &uri, &mut version, &text, "fn sz<T>() -> i64 {", "fn sz<T, U: Ord>(x: T, y: ");
    let c = ask(s, "textDocument/completion", &t, "(x: T, y: ", 10)?;
    has("type parameters while a signature is typed", &c, &[r#""label":"T""#, r#""label":"U""#, r#""label":"Stack""#])?;
    let t = edit(s, &uri, &mut version, &text, "fn push(var self, x: T) {", "fn push(var self, x: T, y: ");
    let c = ask(s, "textDocument/completion", &t, "x: T, y: ", 9)?;
    has("an impl's type parameter while a method is typed", &c, &[r#""label":"T""#])?;
    let t = edit(s, &uri, &mut version, &text, "        // IN\n", "        let z: \n");
    let c = ask(s, "textDocument/completion", &t, "let z: ", 7)?;
    let n = c.matches(r#""label":"T""#).count();
    if n != 1 {
        return Err(format!("a type parameter offered {n} times in a method body, not once:\n{c}"));
    }
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// An instance's error in a generic module is shown at the call in the
/// program's own file (tests/lsp/generics_instance), not at the `use`.
fn generics_instance(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/generics_instance");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    let (cl, cc) = pos(&text, "util.fill", 0, 0);
    has("an instance's error in a module", &d, &["util.kl:2:5:", "out of range for u8", &format!(r#""range":{{"start":{{"line":{cl},"character":{cc}}}"#)])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Formatting (milestone Z): `textDocument/formatting` gives the edits
/// `klc fmt` makes, one per changed run of lines; `rangeFormatting` only
/// those touching the range; a document with a syntax error gets none.
fn formatting(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let uri = format!("file://{}", dir.join("unformatted.kl").display());
    let text = "fn main() {\nlet x=1;\n    print(x);\n\n\n    let y=[1,2];\n    print(y[0]); // ok\n}\n";
    open(s, &uri, text);
    let edit = |l0: usize, l1: usize, t: &str| format!(r#"{{"range":{{"start":{{"line":{l0},"character":0}},"end":{{"line":{l1},"character":0}}}},"newText":{}}}"#, q(t));
    let f = s.request(110, "textDocument/formatting", &format!(r#"{{"textDocument":{{"uri":{}}},"options":{{"tabSize":4,"insertSpaces":true}}}}"#, q(&uri)))?;
    has("formatting", &f, &[&format!(r#""result":[{},{}]"#, edit(1, 2, "    let x = 1;\n"), edit(4, 6, "    let y = [1, 2];\n"))])?;
    // Only the lines of the range (line 5 to the start of line 6).
    let rf = s.request(
        111,
        "textDocument/rangeFormatting",
        &format!(r#"{{"textDocument":{{"uri":{}}},"range":{{"start":{{"line":5,"character":0}},"end":{{"line":6,"character":0}}}},"options":{{"tabSize":4,"insertSpaces":true}}}}"#, q(&uri)),
    )?;
    has("range formatting", &rf, &[&format!(r#""result":[{}]"#, edit(4, 6, "    let y = [1, 2];\n"))])?;
    let rf = s.request(
        112,
        "textDocument/rangeFormatting",
        &format!(r#"{{"textDocument":{{"uri":{}}},"range":{{"start":{{"line":6,"character":2}},"end":{{"line":7,"character":1}}}},"options":{{"tabSize":4,"insertSpaces":true}}}}"#, q(&uri)),
    )?;
    has("range formatting of formatted lines", &rf, &[r#""result":[]"#])?;
    // Formatted already: no edits. A syntax error: none either.
    change(s, &uri, 2, "fn main() {\n    print(1);\n}\n");
    let f = s.request(113, "textDocument/formatting", &format!(r#"{{"textDocument":{{"uri":{}}},"options":{{}}}}"#, q(&uri)))?;
    has("formatting a formatted document", &f, &[r#""result":[]"#])?;
    change(s, &uri, 3, "fn main() {\n  print(1)\n  let x = ;\n}\n");
    let f = s.request(114, "textDocument/formatting", &format!(r#"{{"textDocument":{{"uri":{}}},"options":{{}}}}"#, q(&uri)))?;
    has("formatting a document with a syntax error", &f, &[r#""result":[]"#])?;
    // The review (Z7): a CR LF document keeps its line endings, so a
    // formatted one gets no edits and a range edit stays on its line; a
    // lone CR is refused; nesting too deep is an error, not a crash.
    change(s, &uri, 4, "fn main() {\r\n    let x = 1;\r\n    print(x);\r\n}\r\n");
    let f = s.request(115, "textDocument/formatting", &format!(r#"{{"textDocument":{{"uri":{}}},"options":{{}}}}"#, q(&uri)))?;
    has("formatting a formatted CR LF document", &f, &[r#""result":[]"#])?;
    change(s, &uri, 5, "fn main() {\r\nlet x=1;\r\n    print(x);\r\nlet y=2;\r\n}\r\n");
    let rf = s.request(
        116,
        "textDocument/rangeFormatting",
        &format!(r#"{{"textDocument":{{"uri":{}}},"range":{{"start":{{"line":1,"character":0}},"end":{{"line":1,"character":3}}}},"options":{{}}}}"#, q(&uri)),
    )?;
    has("range formatting of a CR LF document", &rf, &[&format!(r#""result":[{}]"#, edit(1, 2, "    let x = 1;\r\n"))])?;
    change(s, &uri, 6, "fn main() {\r    let x = 1;\r}\r");
    let f = s.request(117, "textDocument/formatting", &format!(r#"{{"textDocument":{{"uri":{}}},"options":{{}}}}"#, q(&uri)))?;
    has("formatting a document with lone CRs", &f, &[r#""result":[]"#])?;
    let deep = format!("fn main() {{\n    let a = {}1{};\n}}\n", "(".repeat(100_000), ")".repeat(100_000));
    change(s, &uri, 7, &deep);
    let d = s.latest_diagnostics(&uri)?;
    has("nesting too deep", &d, &["this is nested too deeply"])?;
    let f = s.request(118, "textDocument/formatting", &format!(r#"{{"textDocument":{{"uri":{}}},"options":{{}}}}"#, q(&uri)))?;
    has("formatting a document nested too deeply", &f, &[r#""result":[]"#])?;
    // A chain taller than the parser's MAX_HEIGHT (KF2: 12,000 `+`s
    // overflowed klc's stack) is an error too; one of 16,384 is checked,
    // and hover finds its innermost operand.
    let long = format!("fn main() {{\n    let a = 1{};\n}}\n", " + 1".repeat(20_000));
    change(s, &uri, 8, &long);
    let d = s.latest_diagnostics(&uri)?;
    has("a chain too long", &d, &["this expression is too long"])?;
    let f = s.request(119, "textDocument/formatting", &format!(r#"{{"textDocument":{{"uri":{}}},"options":{{}}}}"#, q(&uri)))?;
    has("formatting a document with a chain too long", &f, &[r#""result":[]"#])?;
    let tall = format!("fn main() {{\n    let a = 1{};\n    print(a);\n}}\n", " + 1".repeat(16_384));
    change(s, &uri, 9, &tall);
    let d = s.latest_diagnostics(&uri)?;
    has("a chain of 16,384", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(120, "textDocument/hover", &at(&uri, (1, 12)))?;
    has("hover at the foot of a chain of 16,384", &h, &["i64"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Methods (milestone R, tests/lsp/methods): hover on a method and an
/// associated function (the receiver as declared, the doc comment),
/// definition and references from calls, completion of fields and
/// methods after `p.` (a module's private ones left out) and of
/// associated functions after `Point.` and `geo.Vec2.`, and the outline.
fn methods(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/methods");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    let geo_text = std::fs::read_to_string(dir.join("geo.kl")).unwrap();
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with methods", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(70, "textDocument/hover", &at(&uri, pos(&text, "p.shift", 0, 3)))?;
    has("hover on a method call", &h, &["fn Point.shift(var self, d: i64)", "method of `Point`", "Moves the point."])?;
    let h = s.request(71, "textDocument/hover", &at(&uri, pos(&text, "Point.origin()", 0, 7)))?;
    has("hover on an associated function", &h, &["fn Point.origin() -> Point", "associated function of `Point`", "The origin."])?;
    let h = s.request(72, "textDocument/hover", &at(&uri, pos(&text, "v.len1", 0, 3)))?;
    has("hover on a module's method", &h, &["pub fn geo.Vec2.len1(self) -> i64", "The taxicab length."])?;
    let h = s.request(73, "textDocument/hover", &at(&uri, pos(&text, "fn sum", 0, 4)))?;
    has("hover on a method's declaration", &h, &["fn Point.sum(self) -> i64"])?;
    let (sl, sc) = pos(&text, "shift(var", 0, 0);
    let d = s.request(74, "textDocument/definition", &at(&uri, pos(&text, "p.shift", 0, 3)))?;
    has("definition of a method", &d, &[&uri, &format!(r#""start":{{"line":{sl},"character":{sc}}}"#)])?;
    let (gl, gc) = pos(&geo_text, "len1(self", 0, 0);
    let d = s.request(75, "textDocument/definition", &at(&uri, pos(&text, "v.len1", 0, 3)))?;
    has("definition of a module's method", &d, &["methods/geo.kl", &format!(r#""start":{{"line":{gl},"character":{gc}}}"#)])?;
    let r = s.request(76, "textDocument/references", &at(&uri, pos(&text, "fn sum", 0, 4)))?;
    let (ul, uc) = pos(&text, "p.sum", 0, 2);
    has("references of a method", &r, &[&format!(r#""start":{{"line":{ul},"character":{uc}}}"#), &format!(r#""start":{{"line":{},"character":{}}}"#, pos(&text, "sum(self", 0, 0).0, pos(&text, "sum(self", 0, 0).1)])?;
    let typing = text.replace("    print(p.sum()", "    p.
    Point.
    v.
    geo.Vec2.
    print(p.sum()");
    change(s, &uri, 2, &typing);
    let c = s.request(77, "textDocument/completion", &at(&uri, pos(&typing, "    p.
", 0, 6)))?;
    has("completion of fields and methods", &c, &[r#""label":"x""#, r#""label":"y""#, r#""label":"sum""#, r#""detail":"fn Point.sum(self) -> i64""#, r#""label":"shift""#, r#""documentation":"Moves the point.""#])?;
    lacks("completion of fields and methods", &c, &[r#""label":"origin""#])?;
    let c = s.request(78, "textDocument/completion", &at(&uri, pos(&typing, "    Point.
", 0, 10)))?;
    has("completion of associated functions", &c, &[r#""label":"origin""#])?;
    lacks("completion of associated functions", &c, &[r#""label":"sum""#, r#""label":"x""#])?;
    let c = s.request(79, "textDocument/completion", &at(&uri, pos(&typing, "    v.
", 0, 6)))?;
    has("completion of a module's methods", &c, &[r#""label":"len1""#])?;
    lacks("completion of a module's methods", &c, &[r#""label":"hidden""#])?;
    let c = s.request(80, "textDocument/completion", &at(&uri, pos(&typing, "    geo.Vec2.
", 0, 13)))?;
    has("completion of a module's associated functions", &c, &[r#""label":"new""#])?;
    let c = s.request(81, "textDocument/completion", &at(&uri, pos(&text, "print(p.sum", 0, 0)))?;
    lacks("completion of names leaves methods out", &c, &[r#""label":"Point.sum""#, r#""label":"sum""#, r#""label":"shift""#])?;
    // `Self.` in an `impl` block: the type's associated functions (the
    // block is found in the text, which doesn't parse yet).
    let typing = text.replace("        self.x + self.y\n", "        Self.\n        self.x + self.y\n");
    change(s, &uri, 3, &typing);
    let c = s.request(83, "textDocument/completion", &at(&uri, pos(&typing, "Self.\n", 0, 5)))?;
    has("completion after Self.", &c, &[r#""label":"origin""#])?;
    // The receiver: a parameter, and not a use of the type (review of R).
    change(s, &uri, 4, &text);
    let h = s.request(84, "textDocument/hover", &at(&uri, pos(&text, "sum(self", 0, 5)))?;
    has("hover on a receiver", &h, &["self: *const Point", "parameter"])?;
    lacks("hover on a receiver", &h, &["struct Point {"])?;
    let r = s.request(85, "textDocument/references", &at(&uri, pos(&text, "struct Point", 0, 8)))?;
    let (sl, sc) = pos(&text, "sum(self", 0, 4);
    lacks("references of a type with methods", &r, &[&format!(r#""start":{{"line":{sl},"character":{sc}}}"#)])?;
    let sym = s.request(82, "textDocument/documentSymbol", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)))?;
    has("symbols with methods", &sym, &[r#""name":"Point.sum""#, r#""detail":"fn(self) -> i64""#, r#""name":"Point.shift""#, r#""detail":"fn(var self, d: i64)""#, r#""name":"Point.origin""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// `Option` and `Result` (milestone O): hover shows the instantiation
/// (`Option<i64>`) and the built-ins' documentation (`Some`, `unwrap`);
/// completion offers the variants and the types by name, and the methods
/// after `o.`; no instantiation is offered as a name; `?` errors show.
/// Milestone Q: tuples (hover, completion of `.0`, no rename of an
/// element), `from_int` on a C-like enum, names bound by nested patterns,
/// `for` patterns and `let (a, b)`.
fn quick(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "enum Color { Red, Green }\n\nfn pair() -> (i64, bool) {\n    (1, true)\n}\n\nfn main() {\n    let t = pair();\n    let (n, w) = t;\n    if let Some((k, Color.Red)) = Some((n, Color.Green)) { print(k); }\n    for (i, c) in [(1, 'a')] { print(i, c); }\n    print(t.0, w, Color.from_int(1));\n}\n";
    let uri = format!("file://{}", dir.join("quick.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with tuples", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(500, "textDocument/hover", &at(&uri, pos(text, "let t", 0, 4)))?;
    has("hover on a tuple local", &h, &["let t: (i64, bool)"])?;
    let h = s.request(501, "textDocument/hover", &at(&uri, pos(text, "t.0", 0, 2)))?;
    has("hover on a tuple's element", &h, &[".0: i64", "element 0 of the tuple `(i64, bool)`"])?;
    let h = s.request(502, "textDocument/hover", &at(&uri, pos(text, "(n, w)", 0, 4)))?;
    has("hover on a `let` pattern's name", &h, &["w: bool"])?;
    let h = s.request(503, "textDocument/hover", &at(&uri, pos(text, "print(k)", 0, 6)))?;
    has("hover on a nested pattern's name", &h, &["k: i64", "bound by `if let`"])?;
    let h = s.request(504, "textDocument/hover", &at(&uri, pos(text, "print(i, c)", 0, 9)))?;
    has("hover on a `for` pattern's name", &h, &["c: u8"])?;
    let h = s.request(505, "textDocument/hover", &at(&uri, pos(text, "from_int", 0, 1)))?;
    has("hover on from_int", &h, &["fn E.from_int(n) -> Option<E>"])?;
    let typing = text.replace("    print(t.0,", "    t.\n    Color.\n    print(t.0,");
    change(s, &uri, 2, &typing);
    let c = s.request(506, "textDocument/completion", &at(&uri, pos(&typing, "    t.\n", 0, 6)))?;
    has("completion of a tuple's elements", &c, &[r#""label":"0""#, r#""label":"1""#])?;
    let c = s.request(507, "textDocument/completion", &at(&uri, pos(&typing, "    Color.\n", 0, 10)))?;
    has("completion of from_int", &c, &[r#""label":"from_int""#, r#""label":"Red""#])?;
    change(s, &uri, 3, text);
    let r = s.request(508, "textDocument/prepareRename", &at(&uri, pos(text, "t.0", 0, 2)))?;
    has("no rename of a tuple's element (a number, not a name)", &r, &[r#""result":null"#])?;
    shorthand_rename(s)
}

/// Milestone H: hover on a packed or aligned struct shows its
/// representation, size and alignment; on `size_of`, an atomic operation
/// and an intrinsic their descriptions (the last from lib/cpu.kl's doc
/// comment above its `#[intrinsic]`); attributes don't upset the analysis.
fn hardware(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "use cpu;\n\n#[repr(C, packed)]\nstruct Hdr {\n    kind: u8,\n    len: u32,\n}\n\n#[repr(align(32))]\nstruct Line {\n    x: u64,\n}\n\nshared var hits: u32 = 0;\n\n#[unsafe(link_section = \".kl_dma\")]\n#[align(64)]\nvar BUF: [8]Line = [Line { x: 0 }; 8];\n\nfn main() {\n    let h = Hdr { kind: 1, len: 2 };\n    hits.fetch_add(1);\n    print(size_of(Hdr), h.len, cpu.cycle(), BUF[0].x);\n}\n";
    let uri = format!("file://{}", dir.join("hardware.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with attributes", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(520, "textDocument/hover", &at(&uri, pos(text, "Hdr {\n", 0, 1)))?;
    has("hover on a packed struct", &h, &["#[repr(packed)]", "struct Hdr", "size 5, align 1"])?;
    let h = s.request(521, "textDocument/hover", &at(&uri, pos(text, "[8]Line", 0, 4)))?;
    has("hover on an aligned struct", &h, &["#[repr(align(32))]", "size 32, align 32"])?;
    let h = s.request(522, "textDocument/hover", &at(&uri, pos(text, "size_of(Hdr)", 0, 2)))?;
    has("hover on size_of", &h, &["fn size_of(T)"])?;
    let h = s.request(523, "textDocument/hover", &at(&uri, pos(text, "fetch_add", 0, 2)))?;
    has("hover on an atomic operation", &h, &["fetch_add(v: T) -> T"])?;
    let h = s.request(524, "textDocument/hover", &at(&uri, pos(text, "cycle()", 0, 2)))?;
    has("hover on an intrinsic", &h, &["fn cpu.cycle() -> u64", "core-cycle counter", "an intrinsic"])?;
    // A variable's attributes (the review's T1), the section's unsafe.
    let h = s.request(525, "textDocument/hover", &at(&uri, pos(text, "BUF[0]", 0, 1)))?;
    has("hover on an aligned variable", &h, &[r#"#[unsafe(link_section = \".kl_dma\")]\n#[align(64)]\nvar BUF: [8]Line"#])?;
    Ok(())
}

/// `shared queue` (HQ3): its declaration as written, what each form does, and what follows `q.`.
fn queue(s: &mut Session) -> Result<(), String> {
    let uri = "file:///tmp/klc-lsp-queue.kl";
    let text = "struct Event { key: u8, down: bool }\n\n/// Key events.\npub shared queue events: [8]Event;\n\nevery 5 ms {\n    events.push(Event { key: 1, down: true });\n}\n\nfn main() {\n    let e = wait events within 1 s else { return };\n    print(e.key, events.pop().is_some(), events.len, events.lost);\n}\n";
    open(s, uri, text);
    let hover = |s: &mut Session, id: u32, pat: &str, delta: usize| s.request(id, "textDocument/hover", &at(uri, pos(text, pat, 0, delta)));
    let h = hover(s, 2960, "wait events", 6)?;
    has("hover on a queue", &h, &["shared queue events: [8]Event", "Key events."])?;
    lacks("hover on a queue", &h, &["Ends"])?;
    has("hover on push", &hover(s, 2961, "events.push", 8)?, &["q.push(e: T) -> bool", "T = Event"])?;
    has("hover on pop", &hover(s, 2962, "events.pop", 8)?, &["q.pop() -> Option<T>"])?;
    has("hover on len", &hover(s, 2963, "events.len", 8)?, &["q.len: i64"])?;
    has("hover on lost", &hover(s, 2964, "events.lost", 8)?, &["q.lost: u32"])?;
    let c = s.request(2965, "textDocument/completion", &at(uri, pos(text, "events.pop", 0, 7)))?;
    has("completion after `q.`", &c, &["push(e: Event) -> bool", "pop() -> Option<Event>", r#""label":"len""#, r#""label":"lost""#])?;
    lacks("completion after `q.`", &c, &["Ends", r#""label":"clone""#, r#""label":"0""#])?;
    let r = s.request(2966, "textDocument/signatureHelp", &at(uri, pos(text, "events.push(", 0, 12)))?;
    has("signature help of push", &r, &["push(e: T) -> bool"])
}

/// Milestone Q2: hover on an `x @ p` binding (a copy, and a view through
/// a view), on `u8.MAX` as a range's bound; rename of an `@` binding from
/// a use; completion unaffected inside a pattern's arm.
fn patterns_q2(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "fn show(p: *const Option<String>) {\n    match *p {\n        w @ Some(_) => print(*w),\n        None => {}\n    }\n}\n\nfn main() {\n    let o: Option<u8> = Some(7);\n    match o {\n        v @ Some(1..=9) => print(v),\n        Some(n @ 10..=u8.MAX) => print(n),\n        _ => {}\n    }\n    let (a, ..) = (1, true, 'c');\n    print(a);\n}\n";
    let uri = format!("file://{}", dir.join("patterns_q2.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with Q2's patterns", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(540, "textDocument/hover", &at(&uri, pos(text, "print(v)", 0, 6)))?;
    has("hover on an `@` binding", &h, &["v: Option<u8>", "bound by a `match` arm"])?;
    let h = s.request(541, "textDocument/hover", &at(&uri, pos(text, "w @", 0, 0)))?;
    has("hover on an `@` binding through a view", &h, &["w: *const Option<String>"])?;
    let h = s.request(542, "textDocument/hover", &at(&uri, pos(text, "print(n)", 0, 6)))?;
    has("hover on an `@` binding inside", &h, &["n: u8"])?;
    let h = s.request(543, "textDocument/hover", &at(&uri, pos(text, "MAX", 0, 1)))?;
    has("hover on a range's bound", &h, &["u8.MAX"])?;
    let h = s.request(544, "textDocument/hover", &at(&uri, pos(text, "print(a)", 0, 6)))?;
    has("hover on a binding before `..`", &h, &["a: i64"])?;
    let e = result(s.request(545, "textDocument/rename", &rename_at(&uri, pos(text, "print(v)", 0, 6), "whole")))?;
    let got = apply_edits(&e, &uri, text);
    has("rename of an `@` binding", &got, &["whole @ Some(1..=9) => print(whole),", "w @ Some(_) => print(*w),"])?;
    let e = result(s.request(546, "textDocument/rename", &rename_at(&uri, pos(text, "n @", 0, 0), "m")))?;
    let got = apply_edits(&e, &uri, text);
    has("rename of an `@` binding inside, from its declaration", &got, &["Some(m @ 10..=u8.MAX) => print(m),"])?;
    let typing = text.replace("    print(a);", "    print(a);\n    o.");
    change(s, &uri, 2, &typing);
    let c = s.request(547, "textDocument/completion", &at(&uri, pos(&typing, "    o.", 0, 6)))?;
    has("completion after a match with Q2's patterns", &c, &[r#""label":"unwrap""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Milestone Q2: range values. Hover on a range local (`Range<i64>`), its
/// type written out, a field and a method; completion after `r.` (a
/// `Range`'s fields and methods, a `RangeInclusive`'s methods only);
/// signature help for `contains`; no rename of a built-in field.
fn range_values(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "fn span(n: u8) -> RangeInclusive<u8> {\n    0..=n\n}\n\nfn main() {\n    let r = 0..10;\n    let q = span(9);\n    print(r.start, r.contains(3), q.end(), q.len());\n    for i in r.rev() {\n        print(i);\n    }\n}\n";
    let uri = format!("file://{}", dir.join("range_values.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with range values", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(550, "textDocument/hover", &at(&uri, pos(text, "let r", 0, 4)))?;
    has("hover on a range local", &h, &["Range<i64>"])?;
    let h = s.request(551, "textDocument/hover", &at(&uri, pos(text, "RangeInclusive<u8>", 0, 2)))?;
    has("hover on a range type", &h, &["RangeInclusive<T>", "both included"])?;
    let h = s.request(552, "textDocument/hover", &at(&uri, pos(text, "r.start", 0, 3)))?;
    has("hover on a range's field", &h, &["start: i64", "field of the built-in `Range<i64>`"])?;
    let h = s.request(553, "textDocument/hover", &at(&uri, pos(text, "contains", 0, 1)))?;
    has("hover on a range's method", &h, &["fn contains(self, x: T) -> bool"])?;
    let h = s.request(554, "textDocument/hover", &at(&uri, pos(text, "q.len", 0, 3)))?;
    has("hover on a range's len", &h, &["fn len(self) -> u64", "2^64"])?;
    let h = s.request(555, "textDocument/hover", &at(&uri, pos(text, "print(i)", 0, 6)))?;
    has("hover on the loop variable over a range value", &h, &["i: i64"])?;
    let sh = result(s.request(556, "textDocument/signatureHelp", &at(&uri, pos(text, "contains(3)", 0, 9))))?;
    has("signature help for contains", &sig_label(&sh), &["contains(x: T) -> bool [x: T]"])?;
    let r = s.request(557, "textDocument/prepareRename", &at(&uri, pos(text, "r.start", 0, 3)))?;
    has("no rename of a range's field", &r, &["is a field of the built-in `Range<i64>`"])?;
    let typing = text.replace("    for i in", "    r.\n    q.\n    for i in");
    change(s, &uri, 2, &typing);
    let c = s.request(558, "textDocument/completion", &at(&uri, pos(&typing, "    r.\n", 0, 6)))?;
    has("completion of a Range's members", &c, &[r#""label":"start""#, r#""label":"end""#, r#""label":"contains""#, r#""label":"is_empty""#, r#""label":"len""#])?;
    let c = s.request(559, "textDocument/completion", &at(&uri, pos(&typing, "    q.\n", 0, 6)))?;
    has("completion of a RangeInclusive's methods", &c, &[r#""label":"start""#, r#""label":"end""#, r#""label":"contains""#, r#""kind":2"#])?;
    lacks("completion of a RangeInclusive's methods", &c, &[r#""kind":5"#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Milestone Q2's hardware items: hover on the TLB intrinsics and
/// `cpu.syscall`, signature help for `syscall`, completion after `cpu.`;
/// hover on a `packed(N)` struct.
fn hardware_q2(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "use cpu;\n\n#[repr(packed(4))]\nstruct Wire {\n    tag: u8,\n    big: u64,\n}\n\nfn main() {\n    let w = Wire { tag: 1, big: 2 };\n    print(w.big);\n    unsafe {\n        cpu.tlbwi();\n        let pid = cpu.syscall(172, 0, 0, 0, 0, 0, 0);\n        print(pid);\n    }\n}\n";
    let uri = format!("file://{}", dir.join("hardware_q2.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with Q2's intrinsics", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(560, "textDocument/hover", &at(&uri, pos(text, "tlbwi", 0, 1)))?;
    has("hover on a TLB intrinsic", &h, &["unsafe fn cpu.tlbwi()", "TLB_INDEX", "an intrinsic"])?;
    let h = s.request(561, "textDocument/hover", &at(&uri, pos(text, "syscall", 0, 1)))?;
    has("hover on syscall", &h, &["unsafe fn cpu.syscall(n: u64, a0: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64) -> i64", "ENOSYS"])?;
    let h = s.request(564, "textDocument/hover", &at(&uri, pos(text, "Wire {\n", 0, 1)))?;
    has("hover on a packed(N) struct", &h, &["#[repr(packed(4))]", "struct Wire", "size 12, align 4"])?;
    let sh = result(s.request(562, "textDocument/signatureHelp", &at(&uri, pos(text, "172, 0", 0, 5))))?;
    has("signature help for syscall", &sig_label(&sh), &["[a0: u64]"])?;
    let typing = text.replace("        print(pid);", "        print(pid);\n        cpu.\n");
    change(s, &uri, 2, &typing);
    let c = s.request(563, "textDocument/completion", &at(&uri, pos(&typing, "cpu.\n", 0, 4)))?;
    has("completion of the cpu module", &c, &[r#""label":"tlbwi""#, r#""label":"tlbr""#, r#""label":"tlbp""#, r#""label":"tlbinv""#, r#""label":"syscall""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Milestone Q2's atomics: hover on `atomic.Ordering` and a variant, on
/// a bool's `fetch_nand`; signature help with an ordering; completion of
/// the orderings after `Ordering.`.
fn atomics_q2(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "use atomic.{Ordering};\n\nshared var on: bool = false;\n\nfn main() {\n    on.store(true, Ordering.Release);\n    let was = on.fetch_nand(true, Ordering.AcqRel);\n    print(was);\n}\n";
    let uri = format!("file://{}", dir.join("atomics_q2.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with orderings", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(570, "textDocument/hover", &at(&uri, pos(text, "Ordering.Release", 0, 2)))?;
    has("hover on Ordering", &h, &["enum atomic.Ordering", "Relaxed"])?;
    let h = s.request(571, "textDocument/hover", &at(&uri, pos(text, "Release)", 0, 2)))?;
    has("hover on an ordering", &h, &["atomic.Ordering.Release = 1", "variant of enum `atomic.Ordering`"])?;
    let h = s.request(572, "textDocument/hover", &at(&uri, pos(text, "fetch_nand", 0, 2)))?;
    has("hover on a bool's fetch_nand", &h, &["fetch_nand", "AtomicBool"])?;
    let sh = result(s.request(573, "textDocument/signatureHelp", &at(&uri, pos(text, "Ordering.Release", 0, 0))))?;
    has("signature help with an ordering", &sig_label(&sh), &["[order: Ordering]"])?;
    let typing = text.replace("    print(was);", "    print(was);\n    Ordering.\n");
    change(s, &uri, 2, &typing);
    let c = s.request(574, "textDocument/completion", &at(&uri, pos(&typing, "    Ordering.\n", 0, 13)))?;
    has("completion of the orderings", &c, &[r#""label":"Relaxed""#, r#""label":"AcqRel""#, r#""label":"SeqCst""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// f64 (milestone N): hover on its type, methods and constants; completion
/// of its methods after `x.` and of its constants after `f64.`.
fn floats(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "fn main() {\n    let x: f64 = 2.5;\n    let r = x.sqrt() * f64.PI;\n    print(r, u8.MAX, f64.DIGITS);\n}\n";
    let uri = format!("file://{}", dir.join("floats.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with f64", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(530, "textDocument/hover", &at(&uri, pos(text, "sqrt", 0, 1)))?;
    has("hover on an f64 method", &h, &["fn sqrt(self) -> f64", "correctly rounded"])?;
    let h = s.request(531, "textDocument/hover", &at(&uri, pos(text, "PI", 0, 1)))?;
    has("hover on an f64 constant", &h, &["f64.PI: f64 = 3.141592653589793", "Archimedes"])?;
    // An integer one (milestone Q2), of Rust's type.
    let h = s.request(537, "textDocument/hover", &at(&uri, pos(text, "DIGITS", 0, 1)))?;
    has("hover on an integer constant of f64", &h, &["f64.DIGITS: u32 = 15", "decimal digits"])?;
    let h = s.request(532, "textDocument/hover", &at(&uri, pos(text, "let r", 0, 4)))?;
    has("hover on an f64 local", &h, &["f64"])?;
    let h = s.request(533, "textDocument/hover", &at(&uri, pos(text, "MAX", 0, 1)))?;
    has("hover on an integer type's constant", &h, &["u8.MAX"])?;
    let typing = text.replace("print(r, u8.MAX, f64.DIGITS);", "print(r, u8.MAX, f64.DIGITS);\n    x.\n    f64.\n    2.0.\n");
    change(s, &uri, 2, &typing);
    let c = s.request(534, "textDocument/completion", &at(&uri, pos(&typing, "x.\n", 0, 2)))?;
    has("completion of f64's methods", &c, &[r#""label":"sqrt""#, r#""label":"atan2""#, r#""label":"to_bits""#])?;
    lacks("completion of f64's methods", &c, &[r#""label":"from_bits""#])?;
    let c = s.request(535, "textDocument/completion", &at(&uri, pos(&typing, "f64.\n", 0, 4)))?;
    has("completion of f64's constants", &c, &[r#""label":"PI""#, r#""label":"NAN""#, r#""label":"from_bits""#])?;
    has("completion of f64's constants (milestone Q2)", &c, &[r#""label":"FRAC_PI_4""#, r#""label":"LOG2_E""#, r#""label":"MANTISSA_DIGITS""#, r#""detail":"u32""#, r#""detail":"i32""#])?;
    // After a float literal (milestone N's review): its methods.
    let c = s.request(536, "textDocument/completion", &at(&uri, pos(&typing, "2.0.\n", 0, 4)))?;
    has("completion after a float literal", &c, &[r#""label":"sqrt""#, r#""label":"powi""#])?;
    Ok(())
}

/// Rename with shorthand struct patterns (milestone Q's review): `P { a }`
/// is the field `a` and a binding `a` at once, so renaming either writes
/// it out, as rust-analyzer does: the field to `P { aa: a }`, the binding
/// to `P { a: q }`.
fn shorthand_rename(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "struct P { a: i64, b: i64 }\n\nfn main() {\n    let p = P { a: 1, b: 2 };\n    let P { a, b: x } = p;\n    match p {\n        P { a, .. } if a > 0 => print(a),\n        _ => {}\n    }\n    print(a, x);\n}\n";
    let uri = format!("file://{}", dir.join("shorthand.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with shorthand patterns", &d, &[r#""diagnostics":[]"#])?;
    // The field, from its declaration: both shorthands written out.
    let e = result(s.request(509, "textDocument/rename", &rename_at(&uri, pos(text, "struct P { a", 0, 11), "aa")))?;
    let got = apply_edits(&e, &uri, text);
    has("rename of a field with shorthand patterns", &got, &["struct P { aa: i64", "P { aa: 1, b: 2 }", "let P { aa: a, b: x } = p;", "P { aa: a, .. } if a > 0 => print(a),", "print(a, x);"])?;
    // The `let`'s binding, from a use: only its shorthand.
    let e = result(s.request(510, "textDocument/rename", &rename_at(&uri, pos(text, "print(a, x)", 0, 6), "q")))?;
    let got = apply_edits(&e, &uri, text);
    has("rename of a binding in a shorthand", &got, &["let P { a: q, b: x } = p;", "P { a, .. } if a > 0 => print(a),", "print(q, x);", "struct P { a: i64"])?;
    // The arm's binding, from the guard.
    let e = result(s.request(511, "textDocument/rename", &rename_at(&uri, pos(text, "if a > 0", 0, 3), "w")))?;
    let got = apply_edits(&e, &uri, text);
    has("rename of an arm's binding in a shorthand", &got, &["P { a: w, .. } if w > 0 => print(w),", "let P { a, b: x } = p;", "print(a, x);"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

fn option(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "use text;\n\nfn half(n: i64) -> Option<i64> {\n    if n % 2 == 0 { Some(n / 2) } else { None }\n}\n\nfn main() {\n    let o = half(4);\n    let r = text.parse_int(\"7\");\n    let q = Some(r);\n    if let Some(h) = o { print(h); }\n    let Some(k) = o else { return; };\n    print(o.unwrap(), q.is_some(), k);\n}\n";
    let uri = format!("file://{}", dir.join("option.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with Option", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(90, "textDocument/hover", &at(&uri, pos(text, "o.unwrap", 0, 0)))?;
    has("hover on an Option local", &h, &["let o: Option<i64>"])?;
    let h = s.request(91, "textDocument/hover", &at(&uri, pos(text, "Some(r)", 0, 5)))?;
    has("hover on a Result local", &h, &["let r: Result<i64, text.ParseError>"])?;
    // An instantiation only a body makes (the checker adds it then).
    let h = s.request(97, "textDocument/hover", &at(&uri, pos(text, "q.is_some", 0, 0)))?;
    has("hover on an Option the body made", &h, &["let q: Option<Result<i64, text.ParseError>>"])?;
    let h = s.request(92, "textDocument/hover", &at(&uri, pos(text, "Some(n / 2)", 0, 1)))?;
    has("hover on Some", &h, &["Some(x: T) -> Option<T>", "An `Option<T>` holding `x`."])?;
    let h = s.request(93, "textDocument/hover", &at(&uri, pos(text, "o.unwrap", 0, 3)))?;
    has("hover on a built-in method", &h, &["unwrap(self: Self) -> T"])?;
    let h = s.request(94, "textDocument/hover", &at(&uri, pos(text, "Some(h)", 0, 0)))?;
    has("hover on a variant in a pattern", &h, &["Some(i64)", "variant of `Option<i64>`"])?;
    lacks("hover on a variant in a pattern", &h, &["= 1"])?;
    let h = s.request(98, "textDocument/hover", &at(&uri, pos(text, "print(h)", 0, 6)))?;
    has("hover on an `if let` binding", &h, &["h: i64", "bound by `if let`"])?;
    let h = s.request(99, "textDocument/hover", &at(&uri, pos(text, "q.is_some(), k", 0, 13)))?;
    has("hover on a let-else name", &h, &["let k: i64", "bound by `let ... else`"])?;
    let typing = text.replace("    print(o.unwrap()", "    o.\n    print(o.unwrap()");
    change(s, &uri, 2, &typing);
    let c = s.request(95, "textDocument/completion", &at(&uri, pos(&typing, "    o.\n", 0, 6)))?;
    has("completion of Option's methods", &c, &[r#""label":"is_some""#, r#""label":"unwrap_or""#, r#""label":"expect""#])?;
    lacks("completion of Option's methods", &c, &[r#""label":"is_ok""#])?;
    let c = s.request(96, "textDocument/completion", &at(&uri, pos(text, "print(o.unwrap", 0, 0)))?;
    has("completion of names with Option", &c, &[r#""label":"Some""#, r#""label":"None""#, r#""label":"Ok""#, r#""label":"Err""#, r#""label":"Option""#, r#""label":"Result""#])?;
    lacks("completion of names with Option", &c, &[r#""label":"Option<i64>""#])?;
    let bad = text.replace("print(o.unwrap(), q.is_some(), k);", "let x = o?;");
    change(s, &uri, 3, &bad);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a bad `?`", &d, &["returns early from `main`, which doesn't return an `Option` or a `Result`"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// The os module (milestone S): completion after `os.` (its functions,
/// types and the built-in `eprint`) and after a File's `.`, hovers with
/// signatures and doc comments, `()` in a result.
fn os_module(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "use os;\n\nfn main() -> Result<(), os.Error> {\n    var f = os.open(\"x.txt\")?;\n    var line: String = [];\n    let more = f.read_line(&line)?;\n    os.eprint(\"read \", more, \"\\n\");\n    free(line);\n    f.close()\n}\n";
    let uri = format!("file://{}", dir.join("osmod.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program using os", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(100, "textDocument/hover", &at(&uri, pos(text, "os.open", 0, 4)))?;
    has("hover on an os function", &h, &["fn os.open(path: str) -> Result<os.File, os.Error>", "Opens the file at `path` for reading."])?;
    let h = s.request(101, "textDocument/hover", &at(&uri, pos(text, "os.eprint", 0, 4)))?;
    has("hover on os.eprint", &h, &["os.eprint(values...)", "standard error"])?;
    let h = s.request(102, "textDocument/hover", &at(&uri, pos(text, "f.read_line", 0, 3)))?;
    has("hover on a File method", &h, &["fn os.File.read_line(var self, line: *String) -> Result<bool, os.Error>", "replacing what it held"])?;
    let h = s.request(103, "textDocument/hover", &at(&uri, pos(text, "fn main", 0, 4)))?;
    has("hover on main returning Result<(), E>", &h, &["fn main() -> Result<(), os.Error>"])?;
    let typing = text.replace("    free(line);", "    os.\n    free(line);");
    change(s, &uri, 2, &typing);
    let c = s.request(104, "textDocument/completion", &at(&uri, pos(&typing, "    os.\n", 0, 7)))?;
    has("completion after os.", &c, &[r#""label":"read_file""#, r#""label":"args""#, r#""label":"File""#, r#""label":"Error""#, r#""label":"eprint""#, r#""label":"exit""#])?;
    lacks("completion after os.", &c, &[r#""label":"kl_os_open""#, r#""label":"open_as""#])?;
    let typing = text.replace("    free(line);", "    f.\n    free(line);");
    change(s, &uri, 3, &typing);
    let c = s.request(105, "textDocument/completion", &at(&uri, pos(&typing, "    f.\n", 0, 6)))?;
    has("completion of a File's methods", &c, &[r#""label":"read_line""#, r#""label":"write""#, r#""label":"close""#])?;
    lacks("completion of a File's methods", &c, &[r#""label":"read_rest""#, r#""label":"fd""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Milestone P: `test fn` in the outline and its hover, hover and
/// completion of `format`, `assert`, `assert_eq` and `assert_ne`, and a
/// file of tests without `main` checked without error.
fn testing(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "struct P { x: i64 }\n\nfn double(n: i64) -> i64 {\n    n * 2\n}\n\n/// Doubling works.\ntest fn doubles() {\n    let s = format(P { x: 1 });\n    assert(s.len > 0);\n    assert_eq(double(2), 4);\n    assert_ne(double(2), 5);\n    free(s);\n}\n";
    let uri = format!("file://{}", dir.join("testing.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a file of tests", &d, &[r#""diagnostics":[]"#])?;
    let sym = s.request(110, "textDocument/documentSymbol", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)))?;
    has("a test in the outline", &sym, &[r#""name":"test doubles""#, r#""name":"double""#])?;
    let h = s.request(111, "textDocument/hover", &at(&uri, pos(text, "fn doubles", 0, 4)))?;
    has("hover on a test", &h, &["test fn doubles()", "`klc test` runs it", "Doubling works."])?;
    let h = s.request(112, "textDocument/hover", &at(&uri, pos(text, "format(", 0, 1)))?;
    has("hover on format", &h, &["format(values...) -> String"])?;
    let h = s.request(113, "textDocument/hover", &at(&uri, pos(text, "assert_eq", 0, 1)))?;
    has("hover on assert_eq", &h, &["fn assert_eq(left: T, right: T)", "left == right"])?;
    let h = s.request(114, "textDocument/hover", &at(&uri, pos(text, "assert_ne", 0, 1)))?;
    has("hover on assert_ne", &h, &["fn assert_ne(left: T, right: T)"])?;
    let h = s.request(115, "textDocument/hover", &at(&uri, pos(text, "assert(", 0, 1)))?;
    has("hover on assert", &h, &["fn assert(condition: bool)"])?;
    let typing = text.replace("    free(s);", "    ass\n    free(s);");
    change(s, &uri, 2, &typing);
    let c = s.request(116, "textDocument/completion", &at(&uri, pos(&typing, "    ass\n", 0, 7)))?;
    has("completion of assert", &c, &[r#""label":"assert""#, r#""label":"assert_eq""#, r#""label":"assert_ne""#])?;
    let typing = text.replace("    free(s);", "    form\n    free(s);");
    change(s, &uri, 3, &typing);
    let c = s.request(117, "textDocument/completion", &at(&uri, pos(&typing, "    form\n", 0, 8)))?;
    has("completion of format", &c, &[r#""label":"format""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// C interop (milestone F): hover on an `extern fn` (at a call and at its
/// declaration) and an `export fn`, definition from a call to the
/// declaration, library C functions (`c.free`) in completion and hover,
/// and the `unsafe` error as a diagnostic.
fn c_interop(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "use c;\n\n/// C's string length.\nextern fn strlen(s: *const u8) -> u64;\n\n/// What C calls back.\nexport fn kl_tick(n: i64) -> i64 {\n    n + 1\n}\n\nfn main() {\n    let s = c.string(\"hi\");\n    let n = unsafe { strlen(c.ptr(s)) };\n    print(n, kl_tick(1));\n    unsafe { c.free(c.malloc(1)); }\n    print(unsafe { c.str(c.ptr(s)) });\n    free(s);\n}\n";
    let uri = format!("file://{}", dir.join("ffi.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program calling C", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(60, "textDocument/hover", &at(&uri, pos(text, "strlen(c.ptr", 0, 2)))?;
    has("hover on a call of an extern fn", &h, &["extern fn strlen(s: *const u8) -> u64", "C function `strlen`: calls need `unsafe`", "C's string length."])?;
    let h = s.request(61, "textDocument/hover", &at(&uri, pos(text, "fn strlen", 0, 4)))?;
    has("hover on an extern fn's declaration", &h, &["extern fn strlen(s: *const u8) -> u64"])?;
    let h = s.request(62, "textDocument/hover", &at(&uri, pos(text, "kl_tick(1)", 0, 2)))?;
    has("hover on an export fn", &h, &["export fn kl_tick(n: i64) -> i64", "C calls it as `kl_tick`", "What C calls back."])?;
    let (dl, _) = pos(text, "extern fn strlen", 0, 0);
    let d = s.request(63, "textDocument/definition", &at(&uri, pos(text, "strlen(c.ptr", 0, 2)))?;
    has("definition of an extern fn", &d, &[&uri, &format!(r#""start":{{"line":{dl},"character":10}}"#)])?;
    let h = s.request(64, "textDocument/hover", &at(&uri, pos(text, "c.free", 0, 3)))?;
    has("hover on a library's C function", &h, &["extern fn c.free(p: *raw u8)", "C function `free`"])?;
    let h = s.request(67, "textDocument/hover", &at(&uri, pos(text, "c.str(c.ptr", 0, 3)))?;
    has("hover on an unsafe fn", &h, &["unsafe fn c.str(p: *const u8) -> str", "lifetimes: `p`: 'a; the result: 'a"])?;
    let d = s.request(65, "textDocument/definition", &at(&uri, pos(text, "c.str", 0, 3)))?;
    has("definition of a library's function", &d, &["klc/lib/", "/c.kl"])?;
    let typing = text.replace("    free(s);\n", "    free(s);\n    c.\n");
    change(s, &uri, 2, &typing);
    let c = s.request(66, "textDocument/completion", &at(&uri, pos(&typing, "    c.\n", 0, 6)))?;
    has("completion of a library's C functions", &c, &[r#""label":"string""#, r#""label":"str""#, r#""label":"free""#, r#""detail":"extern fn c.free(p: *raw u8)""#, r#""label":"str_in""#, r#""detail":"unsafe fn c.str(p: *const u8) -> str""#])?;
    lacks("completion of a library's C functions", &c, &[r#""label":"strlen""#])?;
    let unsafe_missing = text.replace("unsafe { strlen(c.ptr(s)) }", "strlen(c.ptr(s))");
    change(s, &uri, 3, &unsafe_missing);
    let d = s.latest_diagnostics(&uri)?;
    has("a C call outside `unsafe`", &d, &["calling the C function `strlen` needs an `unsafe` block"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// C interop extras (milestone Q2): hover and signature help of a variadic
/// `extern fn` (`...` the active parameter for every value after the
/// named ones); a C global's hover (at a use and its declaration),
/// definition, rename refused, and its `unsafe` error.
fn c_interop_q2(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "use c;\n\n/// C's printf.\nextern fn printf(fmt: *const u8, ...) -> i32;\n\n/// What C counts.\nextern var counter: i32;\n\nfn main() {\n    let n = unsafe { printf(c.ptr(\"%d %d\\n\\0\"), 1, 2) };\n    print(n, unsafe { counter });\n}\n";
    let uri = format!("file://{}", dir.join("ffi_q2.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program calling printf", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(1701, "textDocument/hover", &at(&uri, pos(text, "printf(c.ptr", 0, 2)))?;
    has("hover on a variadic extern fn", &h, &["extern fn printf(fmt: *const u8, ...) -> i32", "C function `printf`: calls need `unsafe`", "C's printf."])?;
    let h = s.request(1702, "textDocument/hover", &at(&uri, pos(text, "fn printf", 0, 4)))?;
    has("hover on a variadic extern fn's declaration", &h, &["extern fn printf(fmt: *const u8, ...) -> i32"])?;
    for (id, delta, want) in [(1703, 7, "[fmt: *const u8]"), (1704, 27, "[...]"), (1705, 30, "[...]")] {
        let r = result(s.request(id, "textDocument/signatureHelp", &at(&uri, pos(text, "printf(c.ptr", 0, delta))))?;
        has(&format!("signature help of printf at {delta}"), &sig_label(&r), &["extern fn printf(fmt: *const u8, ...) -> i32", want])?;
    }
    let h = s.request(1706, "textDocument/hover", &at(&uri, pos(text, "counter })", 0, 2)))?;
    has("hover on a C global", &h, &["extern var counter: i32", "C global `counter`: every use needs `unsafe`", "What C counts."])?;
    let h = s.request(1707, "textDocument/hover", &at(&uri, pos(text, "var counter", 0, 6)))?;
    has("hover on a C global's declaration", &h, &["extern var counter: i32"])?;
    let (dl, _) = pos(text, "extern var counter", 0, 0);
    let d = s.request(1708, "textDocument/definition", &at(&uri, pos(text, "counter })", 0, 2)))?;
    has("definition of a C global", &d, &[&uri, &format!(r#""start":{{"line":{dl},"character":11}}"#)])?;
    refused(s, 1709, "a C global", &uri, pos(text, "counter })", 0, 2), "count", &["`counter` is an `extern var`", "C variable's symbol"])?;
    let no_unsafe = text.replace("unsafe { counter }", "counter");
    change(s, &uri, 2, &no_unsafe);
    let d = s.latest_diagnostics(&uri)?;
    has("a C global outside `unsafe`", &d, &["using the C global `counter` needs an `unsafe` block"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Milestone Q2's C unions and bitfields: hover on a union (its fields,
/// size and alignment), on a union's field and on a bitfield (`bits N`),
/// on a struct with an unnamed bitfield; completion after `u.` and `f.`;
/// rename of a union's field and of a bitfield, from a use, everywhere it
/// is written (literal, assignment, read); document symbols; the
/// diagnostic for reading a union's field outside `unsafe`.
fn unions_q2(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "/// A number, as bits or as an f64.\nunion Num { i: i64, f: f64 }\n\n/// A C struct's flags.\nstruct Flags {\n    ready: bool bits 1,\n    mode: u8 bits 3,\n    _: u32 bits 0,\n    level: i16 bits 9,\n}\n\nfn main() {\n    var n = Num { f: 1.5 };\n    n.i = 3;\n    var fl = Flags { ready: true, mode: 2, level: -4 };\n    fl.mode = 5;\n    print(unsafe { n.i }, fl.mode, fl.level);\n}\n";
    let uri = format!("file://{}", dir.join("unions_q2.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with a union and bitfields", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(1801, "textDocument/hover", &at(&uri, pos(text, "Num { f", 0, 1)))?;
    has("hover on a union", &h, &["union Num {", "i: i64,", "f: f64,", "size 8, align 8", "A number, as bits or as an f64."])?;
    let h = s.request(1802, "textDocument/hover", &at(&uri, pos(text, "n.i = 3", 0, 2)))?;
    has("hover on a union's field", &h, &["i: i64", "field of union `Num`"])?;
    let h = s.request(1803, "textDocument/hover", &at(&uri, pos(text, "fl.mode = 5", 0, 4)))?;
    has("hover on a bitfield", &h, &["mode: u8 bits 3", "bitfield of struct `Flags`"])?;
    let h = s.request(1804, "textDocument/hover", &at(&uri, pos(text, "Flags { ready", 0, 1)))?;
    has("hover on a struct with bitfields", &h, &["struct Flags {", "ready: bool bits 1,", "_: u32 bits 0,", "level: i16 bits 9,", "size 6, align 2"])?;
    let e = result(s.request(1805, "textDocument/rename", &rename_at(&uri, pos(text, "n.i = 3", 0, 2), "bits")))?;
    let got = apply_edits(&e, &uri, text);
    has("rename of a union's field", &got, &["union Num { bits: i64, f: f64 }", "n.bits = 3;", "print(unsafe { n.bits }, fl.mode"])?;
    let e = result(s.request(1806, "textDocument/rename", &rename_at(&uri, pos(text, "fl.mode = 5", 0, 4), "kind")))?;
    let got = apply_edits(&e, &uri, text);
    has("rename of a bitfield", &got, &["    kind: u8 bits 3,", "Flags { ready: true, kind: 2, level: -4 }", "fl.kind = 5;", "fl.kind, fl.level"])?;
    let sy = s.request(1807, "textDocument/documentSymbol", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)))?;
    has("symbols of a union and bitfields", &sy, &[r#""name":"Num""#, r#""detail":"union""#, r#""name":"level""#])?;
    lacks("symbols of a union and bitfields", &sy, &[r#""name":"_""#])?;
    let typing = text.replace("    print(unsafe", "    n.\n    fl.\n    print(unsafe");
    change(s, &uri, 2, &typing);
    let c = s.request(1808, "textDocument/completion", &at(&uri, pos(&typing, "    n.\n", 0, 6)))?;
    has("completion of a union's fields", &c, &[r#""label":"i""#, r#""label":"f""#])?;
    let c = s.request(1809, "textDocument/completion", &at(&uri, pos(&typing, "    fl.\n", 0, 7)))?;
    has("completion of bitfields", &c, &[r#""label":"mode""#, r#""detail":"u8 bits 3""#, r#""detail":"i16 bits 9""#])?;
    let no_unsafe = text.replace("unsafe { n.i }", "n.i");
    change(s, &uri, 3, &no_unsafe);
    let d = s.latest_diagnostics(&uri)?;
    has("a union's field read outside `unsafe`", &d, &["using the field `i` of the union `Num` needs an `unsafe` block"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// A program of modules (tests/lsp/mods): completion of a module's `pub`
/// items after `shapes.` and in `use shapes.{`, of module names after
/// `use `, hover with doc comments, definitions in the module's file, the
/// document's own symbols, an open module's text seen by the program, and
/// problems in modules shown on the module's document when it is open,
/// else at the `use`.
fn modules(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/mods");
    let main_path = dir.join("main.kl");
    let text = std::fs::read_to_string(&main_path).unwrap();
    let uri = format!("file://{}", main_path.display());
    let shapes_path = dir.join("shapes.kl");
    let shapes_text = std::fs::read_to_string(&shapes_path).unwrap();
    let shapes_uri = format!("file://{}", shapes_path.display());
    s.notify("workspace/didChangeConfiguration", r#"{"settings":{"kl":{"target":"x86_64-linux"}}}"#);
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program of modules", &d, &[r#""diagnostics":[]"#])?;

    // Hover and definition of another module's items: its file.
    let h = s.request(40, "textDocument/hover", &at(&uri, pos(&text, "shapes.area", 0, 8)))?;
    has("hover on a module's function", &h, &["fn shapes.area(r: *const shapes.Rect) -> i64", "The area of `r`: w times h."])?;
    let h = s.request(41, "textDocument/hover", &at(&uri, pos(&text, "square(3)", 0, 1)))?;
    has("hover on a name brought in", &h, &["fn shapes.square(n: i64) -> shapes.Rect", "An `n` by `n` square."])?;
    let (al, ac) = pos(&shapes_text, "area(r", 0, 0);
    let d = s.request(42, "textDocument/definition", &at(&uri, pos(&text, "shapes.area", 0, 8)))?;
    has("definition in a module's file", &d, &[&shapes_uri, &format!(r#""start":{{"line":{al},"character":{ac}}}"#)])?;
    let (kl, kc) = pos(&shapes_text, "Kind {", 0, 0);
    let d = s.request(43, "textDocument/definition", &at(&uri, pos(&text, "shapes.Kind", 0, 8)))?;
    has("definition of a module's enum", &d, &[&shapes_uri, &format!(r#""start":{{"line":{kl},"character":{kc}}}"#)])?;

    // Completion: after `shapes.`, a module's pub items with their
    // signatures and doc comments; after `shapes.Kind.`, the variants.
    let typing = text.replace("    let k = shapes.Kind.Wide;\n", "    let k = shapes.Kind.Wide;\n    shapes.\n    let v = shapes.Kind.\n");
    change(s, &uri, 2, &typing);
    let c = s.request(44, "textDocument/completion", &at(&uri, pos(&typing, "shapes.\n", 0, 7)))?;
    has(
        "completion of a module's items",
        &c,
        &[r#""label":"area""#, r#""detail":"fn shapes.area(r: *const shapes.Rect) -> i64""#, r#""documentation":"The area of `r`: w times h.""#, r#""label":"Rect""#, r#""label":"Kind""#, r#""label":"LIMIT""#, r#""detail":"i64""#, r#""label":"square""#],
    )?;
    lacks("completion of a module's items", &c, &[r#""label":"mul""#, r#""label":"twice""#])?;
    let c = s.request(45, "textDocument/completion", &at(&uri, pos(&typing, "shapes.Kind.\n", 0, 12)))?;
    has("completion of a module's enum's variants", &c, &[r#""label":"Tall""#, r#""label":"Wide""#])?;
    // Names: the document's own, those brought in, and the modules.
    let c = s.request(46, "textDocument/completion", &at(&uri, pos(&text, "print(twice", 0, 0)))?;
    has("completion of names with modules", &c, &[r#""label":"twice""#, r#""label":"square""#, r#""label":"shapes""#, r#""detail":"module (shapes.kl)""#, r#""label":"Board""#])?;
    lacks("completion of names with modules", &c, &[r#""label":"shapes.area""#, r#""label":"area""#, r#""label":"mul""#])?;
    // After `use `: the modules there are; in `use shapes.{`: its items.
    let using = text.replace("use shapes.{square};\n", "use shapes.{square};\nuse \nuse shapes.{sq\n");
    change(s, &uri, 3, &using);
    let c = s.request(47, "textDocument/completion", &at(&uri, pos(&using, "use \n", 0, 4)))?;
    has("completion of module names", &c, &[r#""label":"shapes""#, r#""detail":"module (shapes.kl)""#, r#""label":"faulty""#, r#""label":"board""#, r#""label":"display""#])?;
    lacks("completion of module names", &c, &[r#""label":"main""#])?;
    let c = s.request(48, "textDocument/completion", &at(&uri, pos(&using, "use shapes.{sq\n", 0, 14)))?;
    has("completion in a use list", &c, &[r#""label":"square""#, r#""label":"area""#])?;
    lacks("completion in a use list", &c, &[r#""label":"mul""#])?;

    // The document's own symbols, not its modules'.
    change(s, &uri, 4, &text);
    let sym = s.request(49, "textDocument/documentSymbol", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)))?;
    has("symbols of a program of modules", &sym, &[r#""name":"twice""#, r#""name":"main""#])?;
    lacks("symbols of a program of modules", &sym, &[r#""name":"area""#, r#""name":"Rect""#, r#""name":"shapes.area""#])?;

    // The module open, changed: the program sees its text, and a problem
    // in it is shown on the module's document (once), not the program's.
    let changed = shapes_text.replace("fn mul(a: i64, b: i64) -> i64 {\n    a * b\n}", "fn mul(a: i64, b: i64) -> i64 {\n    a * b + oops\n}\n\n/// New.\npub fn cube(n: i64) -> i64 {\n    n * n * n\n}");
    open(s, &shapes_uri, &changed);
    let d = s.latest_diagnostics(&shapes_uri)?;
    has("a problem in an open module", &d, &["unknown name `oops`"])?;
    if d.matches("unknown name `oops`").count() != 1 {
        return Err(format!("a problem in an open module is shown once:\n{d}"));
    }
    let d = s.latest_diagnostics(&uri)?;
    has("the program of an open module with a problem", &d, &[r#""diagnostics":[]"#])?;
    let typing2 = text.replace("    let k = shapes.Kind.Wide;\n", "    let k = shapes.Kind.Wide;\n    shapes.\n");
    change(s, &uri, 5, &typing2);
    let c = s.request(51, "textDocument/completion", &at(&uri, pos(&typing2, "shapes.\n", 0, 7)))?;
    has("an open module's text", &c, &[r#""label":"cube""#, r#""documentation":"New.""#])?;
    // A program's own module (a document without `fn main`) is checked as
    // a module: no "no `main`" error.
    let fixed = changed.replace(" + oops", "");
    change(s, &shapes_uri, 2, &fixed);
    let d = s.latest_diagnostics(&shapes_uri)?;
    has("a module's document", &d, &[r#""diagnostics":[]"#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&shapes_uri)));

    // A problem in a module that isn't open: at the `use`, with the place.
    let user = "use faulty;\n\nfn main() {\n    print(faulty.broken(), \"\\n\");\n}\n";
    let fpath = dir.join("faulty.kl");
    let uuri = format!("file://{}", dir.join("user.kl").display());
    open(s, &uuri, user);
    let d = s.latest_diagnostics(&uuri)?;
    has(
        "a problem in a module that isn't open",
        &d,
        &[
            "faulty.kl:4:5: mismatched types",
            "faulty.kl:8:5: unknown name `missing`",
            r#""range":{"start":{"line":0,"character":0},"end":{"line":0,"character":11}}"#,
            r#""message":"the problem is here""#,
            &format!("file://{}", fpath.display()),
        ],
    )?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uuri)));

    // Two problems at one place are two diagnostics.
    let two = "fn main(x: i64) -> u8 {\n    0\n}\n";
    let turi = format!("file://{}", dir.join("two.kl").display());
    open(s, &turi, two);
    let d = s.latest_diagnostics(&turi)?;
    has("two problems at one place", &d, &["`main` takes no parameters", "`main` must return nothing, an i32 (the exit status), or a `Result<(), E>`, not u8"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&turi)));

    // A module that uses a device the program brings in (`use board;`):
    // open beside the program, it is checked in the program's context.
    let lpath = dir.join("lights.kl");
    let ltext = std::fs::read_to_string(&lpath).unwrap();
    let luri = format!("file://{}", lpath.display());
    let prog = text.replace("use shapes;\n", "use shapes;\nuse lights;\n").replace("    let r = square(3);\n", "    let r = square(3);\n    lights.on(1);\n");
    change(s, &uri, 6, &prog);
    open(s, &luri, &ltext);
    let d = s.latest_diagnostics(&luri)?;
    has("a module in its program's context", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(52, "textDocument/hover", &at(&luri, pos(&ltext, "Board.leds", 0, 7)))?;
    has("hover in a module on its program's device", &h, &["reg Board.leds : RW u16"])?;
    // Without the program, it is checked alone.
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    let d = s.latest_diagnostics(&luri)?;
    has("a module checked alone", &d, &["unknown name `Board`"])?;
    Ok(())
}

// ---- milestone L ------------------------------------------------------------------

/// The result of a response, parsed (an error's message as Err).
fn result(resp: Result<String, String>) -> Result<Json, String> {
    let resp = resp?;
    let j = Json::parse(&resp).map_err(|e| format!("a response that isn't JSON ({e}): {resp}"))?;
    if !j.get("error").is_null() {
        return Err(j.get("error").get("message").str().unwrap_or("").to_string());
    }
    Ok(j.get("result").clone())
}

fn rename_at(uri: &str, p: (usize, usize), new: &str) -> String {
    format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{},"character":{}}},"newName":{}}}"#, q(uri), p.0, p.1, q(new))
}

/// Apply the edits of a WorkspaceEdit for `uri` to `text`.
fn apply_edits(edit: &Json, uri: &str, text: &str) -> String {
    let list = edit.get("changes").get(uri).arr().to_vec();
    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    // (UTF-16 positions are bytes here: the files are ASCII.)
    let off = |p: &Json| starts[p.get("line").num().unwrap() as usize] + p.get("character").num().unwrap() as usize;
    let mut es: Vec<(usize, usize, String)> = list.iter().map(|e| (off(e.get("range").get("start")), off(e.get("range").get("end")), e.get("newText").str().unwrap().to_string())).collect();
    es.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = text.to_string();
    for (lo, hi, t) in es {
        out.replace_range(lo..hi, &t);
    }
    out
}

/// A rename that must be refused with a message containing each of
/// `wants`.
fn refused(s: &mut Session, id: u32, what: &str, uri: &str, p: (usize, usize), new: &str, wants: &[&str]) -> Result<(), String> {
    match result(s.request(id, "textDocument/rename", &rename_at(uri, p, new))) {
        Ok(r) => Err(format!("{what}: renamed, not refused: {r}")),
        Err(msg) => has(what, &msg, wants),
    }
}

/// Rename in a project of folders side by side with no `.git` and no file at its top (src/ and
/// tests/, SELF_HOSTING_PLAN §162): an item that a file of another folder uses, open or not, is
/// renamed there too, whether the client names the project's folder (`rootUri`,
/// `workspaceFolders`) or nothing, from its file and from a file that uses it.
pub fn folders_apart() -> Result<(), String> {
    // (Not in the checkout, which has a `.git`.)
    let dir = std::env::temp_dir().join(format!("kl-lsp-folders-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let util = "pub fn top() -> i64 {\n    1\n}\n";
    let main = "use util;\n\nfn local() -> i64 {\n    util.top()\n}\n\nfn main() {\n    print(local());\n}\n";
    for (p, t) in [("src/util.kl", util), ("src/main.kl", main), ("tests/deep/t.kl", "use super.super.src.util;\n\ntest fn t() {\n    assert_eq(util.top(), 1);\n}\n")] {
        let f = dir.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&f, t).map_err(|e| e.to_string())?;
    }
    let root = format!("file://{}", dir.display());
    for (what, params) in [
        ("rootUri", format!(r#"{{"processId":null,"capabilities":{{}},"rootUri":{}}}"#, q(&root))),
        ("workspaceFolders", format!(r#"{{"processId":null,"capabilities":{{}},"rootUri":null,"workspaceFolders":[{{"uri":{},"name":"p"}}]}}"#, q(&root))),
        ("no folder", r#"{"processId":null,"capabilities":{}}"#.to_string()),
    ] {
        let mut s = Session::start();
        let r = (|| {
            s.request(1, "initialize", &params)?;
            s.notify("initialized", "{}");
            let (u, m) = (format!("{root}/src/util.kl"), format!("{root}/src/main.kl"));
            open(&mut s, &u, util);
            open(&mut s, &m, main);
            for (id, uri, at) in [(2, &u, pos(util, "top", 0, 0)), (3, &m, pos(main, "top", 0, 0))] {
                match result(s.request(id, "textDocument/rename", &rename_at(uri, at, "zed"))) {
                    Ok(r) => {
                        has(what, &apply_edits(&r, &u, util), &["pub fn zed()"])?;
                        has(what, &apply_edits(&r, &m, main), &["util.zed()"])?;
                        has(what, &r.to_string(), &["tests/deep/t.kl"])?;
                    }
                    // (It reads folders above the temporary one too, maybe past its limit: of folders, or
                    // of .kl files while folders_search, run beside this, has its 10,001 there.)
                    Err(msg) if what == "no folder" && msg.contains(" has more than 10000 .kl files") => return has(what, &msg, &["may use util.kl"]),
                    Err(msg) if what == "no folder" => return has(what, &msg, &["there are too many to read"]),
                    Err(msg) => return Err(format!("{what}: {msg}")),
                }
            }
            let r = result(s.request(4, "textDocument/rename", &rename_at(&m, pos(main, "local", 0, 0), "zed")))?;
            has(what, &apply_edits(&r, &m, main), &["fn zed() -> i64", "print(zed())"])
        })();
        let _ = s.child.kill();
        let _ = s.child.wait();
        r?;
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// Rename (milestone L, tests/lsp/rename): prepareRename's range and
/// placeholder; locals, labels, fields, variants, methods, types,
/// functions and constants renamed in every file of the program (a
/// module's item also in the other program using the module, a file
/// that isn't open, and in `use m.{x}` lists), from the program's
/// document and from the module's; and every refusal.
fn rename(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/rename");
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
    let (main, util, other) = (read("main.kl"), read("util.kl"), read("other.kl"));
    let uri = |f: &str| format!("file://{}", dir.join(f).display());
    let (muri, uuri, ouri) = (uri("main.kl"), uri("util.kl"), uri("other.kl"));
    open(s, &muri, &main);
    let d = s.latest_diagnostics(&muri)?;
    has("diagnostics of the rename program", &d, &[r#""diagnostics":[]"#])?;

    // prepareRename: the name's range and text; null off a name; an error
    // on a name that can't be renamed.
    let p = result(s.request(200, "textDocument/prepareRename", &at(&muri, pos(&main, "sum += helper", 0, 9))))?;
    let (hl, hc) = pos(&main, "sum += helper", 0, 7);
    has("prepareRename", &p.to_string(), &[r#""placeholder":"helper""#, &format!(r#""start":{{"line":{hl},"character":{hc}}}"#), &format!(r#""end":{{"line":{hl},"character":{}}}"#, hc + 6)])?;
    let p = result(s.request(201, "textDocument/prepareRename", &at(&muri, pos(&main, "for i in", 0, 1))))?;
    if !p.is_null() {
        return Err(format!("prepareRename on a keyword: {p}"));
    }
    match result(s.request(202, "textDocument/prepareRename", &at(&muri, pos(&main, "print(count", 0, 1)))) {
        Err(m) => has("prepareRename on a built-in", &m, &["`print` is built into Kl"])?,
        Ok(r) => return Err(format!("prepareRename on a built-in: {r}")),
    }

    // A local: its declaration and uses, nothing else.
    let e = result(s.request(203, "textDocument/rename", &rename_at(&muri, pos(&main, "count = total", 0, 1), "n")))?;
    let got = apply_edits(&e, &muri, &main);
    has("rename of a local", &got, &["let n = total(&g, 1);", "print(n, \" \""])?;
    if e.get("changes").get(&uuri).arr().len() + e.get("changes").get(&ouri).arr().len() > 0 {
        return Err(format!("a local's rename changed other files: {e}"));
    }
    // A label.
    let e = result(s.request(204, "textDocument/rename", &rename_at(&muri, pos(&main, "break 'outer", 0, 8), "rows")))?;
    let got = apply_edits(&e, &muri, &main);
    has("rename of a label", &got, &["'rows: for i in", "break 'rows;"])?;
    let e = result(s.request(205, "textDocument/rename", &rename_at(&muri, pos(&main, "'outer: for", 0, 1), "'top")))?;
    has("rename of a label from its loop", &apply_edits(&e, &muri, &main), &["'top: for i in", "break 'top;"])?;

    // A module's function brought in with `use util.{helper}`: the list,
    // the calls, the module, and the other program (not open).
    let e = result(s.request(206, "textDocument/rename", &rename_at(&muri, pos(&main, "sum += helper", 0, 9), "double")))?;
    has("rename of a module's function: the program", &apply_edits(&e, &muri, &main), &["use util.{double};", "sum += double(j);"])?;
    has("rename of a module's function: the module", &apply_edits(&e, &uuri, &util), &["pub fn double(n: i64)", "double(double(n))"])?;
    has("rename of a module's function: the other program", &apply_edits(&e, &ouri, &other), &["util.Gauge.at(util.double(1))"])?;
    // A struct with methods: `impl`, types, literals, `Self` kept.
    let e = result(s.request(207, "textDocument/rename", &rename_at(&muri, pos(&main, "util.Gauge.at", 0, 6), "Meter")))?;
    has("rename of a struct: the module", &apply_edits(&e, &uuri, &util), &["pub struct Meter {", "impl Meter {", "-> Meter {", "Meter { level: level }"])?;
    has("rename of a struct: the programs", &apply_edits(&e, &muri, &main), &["g: *const util.Meter", "util.Meter.at(4)"])?;
    has("rename of a struct: the other program", &apply_edits(&e, &ouri, &other), &["util.Meter.at("])?;
    // A method, a field, a variant, a constant, a function.
    let e = result(s.request(208, "textDocument/rename", &rename_at(&muri, pos(&main, "g.read()", 0, 3), "level_now")))?;
    has("rename of a method", &apply_edits(&e, &uuri, &util), &["pub fn level_now(self)"])?;
    has("rename of a method: calls", &apply_edits(&e, &ouri, &other), &["print(g.level_now(),"])?;
    let e = result(s.request(209, "textDocument/rename", &rename_at(&muri, pos(&main, "Dial.High", 0, 6), "Top")))?;
    has("rename of a variant", &apply_edits(&e, &uuri, &util), &["pub enum Dial { Low, Top }"])?;
    has("rename of a variant: uses", &apply_edits(&e, &muri, &main), &["util.Dial.Top;"])?;
    let e = result(s.request(210, "textDocument/rename", &rename_at(&muri, pos(&main, "LIMIT {", 0, 1), "ROWS")))?;
    has("rename of a constant", &apply_edits(&e, &muri, &main), &["let ROWS: i64 = 3;", "0..ROWS {"])?;
    let e = result(s.request(211, "textDocument/rename", &rename_at(&muri, pos(&main, "fn total", 0, 4), "sum_up")))?;
    has("rename of a function", &apply_edits(&e, &muri, &main), &["fn sum_up(g:", "let count = sum_up(&g, 1);"])?;

    // From the module's document, with no program open: the programs
    // next to it that use it are found on disk.
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&muri)));
    open(s, &uuri, &util);
    let e = result(s.request(212, "textDocument/rename", &rename_at(&uuri, pos(&util, "level: i64", 0, 1), "height")))?;
    has("rename of a field from the module", &apply_edits(&e, &uuri, &util), &["    height: i64,", "Gauge { height: level }", "self.height > MAX"])?;
    let e = result(s.request(213, "textDocument/rename", &rename_at(&uuri, pos(&util, "pub fn quad", 0, 7), "times4")))?;
    has("rename from the module: the programs on disk", &apply_edits(&e, &muri, &main), &["util.times4(1)"])?;
    let e = result(s.request(214, "textDocument/rename", &rename_at(&uuri, pos(&util, "MAX {", 0, 0), "TOP")))?;
    has("rename of a module's constant", &apply_edits(&e, &uuri, &util), &["pub let TOP: i64 = 10;", "self.level > TOP { TOP }"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uuri)));
    open(s, &muri, &main);

    // Refusals: what isn't the program's, and clashes.
    let at_ = |pat: &str, d: usize| pos(&main, pat, 0, d);
    refused(s, 220, "a built-in", &muri, at_("print(count", 1), "show", &["`print` is built into Kl"])?;
    refused(s, 221, "an extern fn", &muri, at_("abs(-2)", 1), "absolute", &["`abs` is an `extern fn`", "C function's symbol"])?;
    refused(s, 222, "main", &muri, at_("fn main", 4), "start", &["`main` is where the program starts"])?;
    refused(s, 223, "a module", &muri, at_("util.quad", 1), "tools", &["renaming `util` renames its file, util.kl", "this editor doesn't say that it can do that"])?;
    refused(s, 224, "not a name", &muri, at_("count = total", 1), "2x", &["`2x` isn't a name"])?;
    refused(s, 225, "a keyword", &muri, at_("count = total", 1), "while", &["`while` is a keyword or a built-in name"])?;
    refused(s, 226, "a built-in name", &muri, at_("count = total", 1), "String", &["`String` is a keyword or a built-in name"])?;
    refused(s, 227, "a local hiding a local", &muri, at_("count = total", 1), "g", &["at main.kl:28:9", "`g` would hide the local variable `g` declared at main.kl:26:9"])?;
    refused(s, 228, "a local hiding a function", &muri, at_("count = total", 1), "total", &["`total` already names the function `total`"])?;
    refused(s, 229, "a parameter captured", &muri, at_("extra: i64", 1), "sum", &["`sum` is already the local variable `sum`"])?;
    refused(s, 230, "a function clashing with a constant", &muri, at_("fn total", 4), "LIMIT", &["the program's file already has a constant `LIMIT`"])?;
    refused(s, 231, "a constant hidden by a local", &muri, at_("LIMIT {", 1), "sum", &["the local variable `sum`", "would hide it"])?;
    refused(s, 232, "a label around a label", &muri, at_("'outer: for", 1), "cols", &["the loop at main.kl:12:9 inside or around it is labelled `'cols`"])?;
    refused(s, 237, "a label inside a label", &muri, at_("continue 'cols", 11), "outer", &["is labelled `'outer`"])?;
    // (A private field's name: `g.level()` is the method, SELF_HOSTING_PLAN §165.)
    let e = result(s.request(233, "textDocument/rename", &rename_at(&muri, at_("g.read()", 3), "level")))?;
    has("a method takes a private field's name", &e.to_string(), &["util.kl", "main.kl", "\"newText\":\"level\""])?;
    refused(s, 234, "a variant clash", &muri, at_("Dial.High", 6), "Low", &["enum `util.Dial` already has a variant `Low`"])?;
    refused(s, 235, "a module item clash", &muri, at_("util.quad", 6), "helper", &["module `util` already has a function `helper`"])?;
    refused(s, 236, "an item brought in", &muri, at_("fn total", 4), "helper", &["already brings in `util.helper` as `helper`"])?;

    // A program of one file: the refusals that need their own code.
    let one = "use board;\nuse text;\n\ndevice Lamp at 0xF0090000 {\n    reg level : RW u32 @ 0x0;\n}\n\nstruct P { pub x: i64 }\n\nimpl P {\n    fn get(self) -> i64 {\n        self.x\n    }\n\n    fn make() -> Self {\n        Self { x: 1 }\n    }\n}\n\nexport fn kl_tick(n: i64) -> i64 {\n    n\n}\n\nfn main() {\n    let o = Some(1);\n    let p = P.make();\n    Board.leds = 1;\n    Lamp.level = 2;\n    print(o, p.get(), text.parse_int(\"1\"), kl_tick(1));\n}\n";
    let ouri2 = format!("file://{}", dir.join("one.kl").display());
    open(s, &ouri2, one);
    let at1 = |pat: &str, d: usize| pos(one, pat, 0, d);
    refused(s, 240, "a built-in variant", &ouri2, at1("Some(1)", 1), "Just", &["`Some` is a variant of the built-in `Option`"])?;
    refused(s, 241, "klc's library", &ouri2, at1("parse_int", 1), "parse", &["`parse_int` is part of klc's library (lib/text.kl)"])?;
    refused(s, 242, "a register", &ouri2, at1("leds", 1), "lights", &["is a device or register of klc's library (lib/board.kl"])?;
    refused(s, 243, "a device", &ouri2, at1("Board.leds", 1), "Card", &["is a device or register of klc's library"])?;
    let e = result(s.request(238, "textDocument/rename", &rename_at(&ouri2, at1("Lamp.level = 2", 1), "Light")))?;
    has("rename of the program's own device", &apply_edits(&e, &ouri2, one), &["device Light at", "    Light.level = 2;"])?;
    refused(s, 244, "self", &ouri2, at1("self.x", 1), "me", &["`self` is a method's receiver"])?;
    refused(s, 245, "Self", &ouri2, at1("Self { x", 1), "Me", &["`Self` names the type of its `impl` block"])?;
    refused(s, 246, "an export fn", &ouri2, at1("kl_tick(1)", 1), "tick", &["`kl_tick` is an `export fn`", "C calls it by this name"])?;
    refused(s, 247, "a method clashing with a field", &ouri2, at1("fn get", 4), "x", &["`P` already has a field `x`"])?;
    refused(s, 248, "a method clashing with a method", &ouri2, at1("fn get", 4), "make", &["`P` already has a function `make`"])?;
    // `Self` is kept when the type is renamed.
    let e = result(s.request(249, "textDocument/rename", &rename_at(&ouri2, at1("struct P", 7), "Q")))?;
    has("rename of a type keeps Self", &apply_edits(&e, &ouri2, one), &["struct Q {", "impl Q {", "-> Self {", "Self { x: 1 }", "let p = Q.make();"])?;
    // A syntax error anywhere: refused.
    change(s, &ouri2, 2, &one.replace("    Board.leds = 1;\n", "    Board.leds = ;\n"));
    refused(s, 250, "a program with a syntax error", &ouri2, at1("let o", 4), "opt", &["has a syntax error", "fix it first"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&ouri2)));
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&muri)));
    Ok(())
}

fn sig_label(r: &Json) -> String {
    let sigs = r.get("signatures").arr();
    let i = r.get("activeSignature").num().unwrap_or(0.0) as usize;
    let s = &sigs[i.min(sigs.len().saturating_sub(1))];
    let label = s.get("label").str().unwrap_or("").to_string();
    let a = r.get("activeParameter").num().unwrap_or(0.0) as usize;
    let active = s.get("parameters").arr().get(a).map_or(String::new(), |p| {
        let l = p.get("label").arr();
        let (lo, hi) = (l[0].num().unwrap() as usize, l[1].num().unwrap() as usize);
        label.chars().skip(lo).take(hi - lo).collect()
    });
    format!("{label} [{active}] {}", s.get("documentation").get("value").str().unwrap_or(""))
}

/// Signature help (milestone L): functions, methods (the receiver not a
/// parameter), associated functions, extern fns, function values, enum
/// variants, the built-ins, nested calls, on text that doesn't parse, and
/// nothing outside a call's parentheses or in a string.
fn signature_help(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "extern fn labs(x: i64) -> i64;\n\nenum Shape { Dot, Circle(i64), Rect(i64, i64) }\n\nstruct P { x: i64 }\n\nimpl P {\n    /// A point at `x`.\n    fn at(x: i64) -> P {\n        P { x: x }\n    }\n\n    /// Moves it by `d` and `e`.\n    fn shift(var self, d: i64, e: i64) {\n        self.x += d + e;\n    }\n}\n\n/// Adds three numbers.\nfn add3(a: i64, b: i64, c: i64) -> i64 {\n    a + b + c\n}\n\nfn main() {\n    let f: fn(i64, i64, i64) -> i64 = add3;\n    var p = P.at(1);\n    p.shift(1, 2);\n    P.shift(&p, 3, 4);\n    let s = Shape.Rect(1, 2);\n    let n = add3(1, f(1, 2, 3), unsafe { labs(-1) });\n    assert_eq(n, 9);\n    print(\"(a, b\", s, n);\n    var xs: [dyn]i64 = [];\n    append(&xs, 1, 2);\n    let b = alloc([]i64, 4);\n    free(b);\n    free(xs);\n}\n";
    let uri = format!("file://{}", dir.join("sig.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of the signature program", &d, &[r#""diagnostics":[]"#])?;
    let mut id = 300;
    let mut ask = |s: &mut Session, t: &str, pat: &str, delta: usize| -> Result<Json, String> {
        id += 1;
        result(s.request(id, "textDocument/signatureHelp", &at(&uri, pos(t, pat, 0, delta))))
    };
    let cases: &[(&str, usize, &[&str])] = &[
        ("add3(1, f(", 5, &["fn add3(a: i64, b: i64, c: i64) -> i64 [a: i64] Adds three numbers."]),
        ("add3(1, f(", 8, &["fn add3(a: i64, b: i64, c: i64) -> i64 [b: i64]"]),
        ("f(1, 2, 3)", 5, &["f: fn(i64, i64, i64) -> i64 [i64]"]),
        ("labs(-1)", 5, &["extern fn labs(x: i64) -> i64 [x: i64]", "C function `labs`: calls need `unsafe`"]),
        ("labs(-1) }", 10, &["fn add3(a: i64, b: i64, c: i64) -> i64 [c: i64]"]),
        ("p.shift(1, 2)", 11, &["fn P.shift(var self, d: i64, e: i64) [e: i64] Moves it by `d` and `e`."]),
        ("P.shift(&p, 3", 13, &["fn P.shift(self: *P, d: i64, e: i64) [d: i64]"]),
        ("P.at(1)", 5, &["fn P.at(x: i64) -> P [x: i64] A point at `x`."]),
        ("Shape.Rect(1, 2)", 14, &["Shape.Rect(i64, i64) -> Shape [i64]"]),
        ("assert_eq(n, 9)", 13, &["assert_eq(left: T, right: T) [right: T]"]),
        ("print(\"(a, b\", s, n)", 18, &["print(values...) [values...]"]),
        ("append(&xs, 1, 2)", 15, &["append(xs: *[dyn]T | *String, values...) [values...]"]),
        ("alloc([]i64, 4)", 13, &["alloc([]T, n: i64) -> box []T [n: i64]"]),
        ("free(b)", 5, &["free(x: box T | box []T | [dyn]T | String) [x:"]),
    ];
    for (pat, delta, wants) in cases {
        let r = ask(s, text, pat, *delta)?;
        has(&format!("signature help at `{pat}` + {delta}"), &sig_label(&r), wants)?;
    }
    // Nothing: in a string's parentheses, outside a call, on a declaration.
    for (pat, delta) in [("print(\"(a, b\"", 10), ("let s = Shape", 4), ("fn add3(a", 8)] {
        let r = ask(s, text, pat, delta)?;
        if !r.is_null() {
            return Err(format!("signature help at `{pat}` + {delta}: {r}"));
        }
    }
    // While typing: the line doesn't parse.
    let typing = text.replace("    assert_eq(n, 9);\n", "    let m = add3(n, \n    P.shift(&p, add3(1, 2, \n");
    change(s, &uri, 2, &typing);
    let r = ask(s, &typing, "add3(n, \n", 8)?;
    has("signature help on a line being typed", &sig_label(&r), &["fn add3(a: i64, b: i64, c: i64) -> i64 [b: i64]"])?;
    let r = ask(s, &typing, "add3(1, 2, \n", 11)?;
    has("signature help in a nested call being typed", &sig_label(&r), &["fn add3(a: i64, b: i64, c: i64) -> i64 [c: i64]"])?;
    let typing = text.replace("    assert_eq(n, 9);\n", "    p.shift(\n");
    change(s, &uri, 3, &typing);
    let r = ask(s, &typing, "p.shift(\n", 8)?;
    has("signature help of a method being typed", &sig_label(&r), &["fn P.shift(var self, d: i64, e: i64) [d: i64]"])?;
    // In parentheses that group, or an array, in the arguments: the call's.
    let typing = text.replace("    assert_eq(n, 9);\n", "    let m = add3(1, (2 + \n    print([1, \n");
    change(s, &uri, 4, &typing);
    let r = ask(s, &typing, "(2 + \n", 5)?;
    has("signature help in grouping parentheses", &sig_label(&r), &["fn add3(a: i64, b: i64, c: i64) -> i64 [b: i64]"])?;
    let r = ask(s, &typing, "print([1, \n", 10)?;
    has("signature help in an array argument", &sig_label(&r), &["print(values...) [values...]"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Quick fixes over the protocol (milestone L; each fix is applied and
/// checked again by klk/tools/sh6.py's applyfix gate): a code action of kind quickfix
/// with its diagnostic and edit, for a document and for a module's
/// document; none outside the diagnostic's range.
fn quick_fixes(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp");
    let text = "fn main() {\n    let total = 1;\n    total = 2;\n    print(totl);\n}\n";
    let uri = format!("file://{}", dir.join("fixes.kl").display());
    open(s, &uri, text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics with fixes", &d, &["cannot assign to `total`", "unknown name `totl`", "did you mean `total`?"])?;
    let range = |l0: usize, c0: usize, l1: usize, c1: usize| format!(r#"{{"start":{{"line":{l0},"character":{c0}}},"end":{{"line":{l1},"character":{c1}}}}}"#);
    let ca = |r: String| format!(r#"{{"textDocument":{{"uri":{}}},"range":{r},"context":{{"diagnostics":[]}}}}"#, q(&uri));
    let a = result(s.request(400, "textDocument/codeAction", &ca(range(2, 4, 2, 9))))?;
    has("the fix of `let`", &a.to_string(), &[r#""title":"declare `total` with `var`""#, r#""kind":"quickfix""#, r#""newText":"var""#, &range(1, 4, 1, 7), "cannot assign to `total`"])?;
    lacks("the fix of `let`", &a.to_string(), &["change `totl`"])?;
    let a = result(s.request(401, "textDocument/codeAction", &ca(range(3, 10, 3, 10))))?;
    has("the fix of a misspelling", &a.to_string(), &[r#""title":"change `totl` to `total`""#, r#""newText":"total""#, &range(3, 10, 3, 14)])?;
    let a = result(s.request(402, "textDocument/codeAction", &ca(range(0, 0, 0, 2))))?;
    if !a.arr().is_empty() {
        return Err(format!("code actions where there is no problem: {a}"));
    }
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    // A module's document: the fix of a problem in it, with its program open.
    let mdir = dir.join("mods");
    let main = std::fs::read_to_string(mdir.join("main.kl")).unwrap();
    let shapes = std::fs::read_to_string(mdir.join("shapes.kl")).unwrap();
    let (muri, suri) = (format!("file://{}", mdir.join("main.kl").display()), format!("file://{}", mdir.join("shapes.kl").display()));
    open(s, &muri, &main);
    let broken = shapes.replace("    mul(r.w, r.h)\n", "    let k = 1;\n    k = 2;\n    mul(r.w, r.h) * k\n");
    open(s, &suri, &broken);
    let d = s.latest_diagnostics(&suri)?;
    has("a problem in a module's document", &d, &["cannot assign to `k`"])?;
    let (kl, _) = pos(&broken, "    k = 2;", 0, 0);
    let a = result(s.request(403, "textDocument/codeAction", &format!(r#"{{"textDocument":{{"uri":{}}},"range":{},"context":{{"diagnostics":[]}}}}"#, q(&suri), range(kl, 4, kl, 5))))?;
    has("a fix in a module's document", &a.to_string(), &[r#""title":"declare `k` with `var`""#, &suri])?;
    // A private item of a module that isn't open: `pub` added in its file.
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&suri)));
    let private = main.replace("    let a = shapes.area(&r);\n", "    let a = shapes.mul(2, 3);\n");
    change(s, &muri, 2, &private);
    let d = s.latest_diagnostics(&muri)?;
    has("a private item", &d, &["is private to module `shapes`"])?;
    let (pl, pc) = pos(&private, "mul(2", 0, 0);
    let a = result(s.request(404, "textDocument/codeAction", &format!(r#"{{"textDocument":{{"uri":{}}},"range":{},"context":{{"diagnostics":[]}}}}"#, q(&muri), range(pl, pc, pl, pc + 3))))?;
    let (ml, _) = pos(&shapes, "fn mul", 0, 0);
    has("`pub` in a module that isn't open", &a.to_string(), &[r#""title":"make `mul` `pub`""#, &suri, r#""newText":"pub ""#, &range(ml, 0, ml, 0)])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&muri)));
    Ok(())
}

/// Generic traits (milestone I, plan §28.10, tests/lsp/gtraits): hover on
/// an operator of a program's type names the `impl`'s method, and go to
/// definition reaches it; a call of a generic trait's function goes to the
/// `impl` of its arguments; the outline names an `impl` with its
/// arguments.
fn gtraits(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/gtraits");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a generic-trait program", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(1600, "textDocument/hover", &at(&uri, pos(&text, "a + a", 0, 2)))?;
    has("hover on a user operator", &h, &["add"])?;
    let def = s.request(1601, "textDocument/definition", &at(&uri, pos(&text, "a + a", 0, 2)))?;
    let (al, ac) = pos(&text, "fn add(self: Self", 0, 3);
    has("definition of a user operator: the impl's method", &def, &[&format!(r#""start":{{"line":{al},"character":{ac}}}"#)])?;
    let def = s.request(1602, "textDocument/definition", &at(&uri, pos(&text, "V.conv(true)", 0, 3)))?;
    let (bl, bc) = pos(&text, "fn conv(x: bool)", 0, 3);
    has("definition of a generic trait's call: the impl of its arguments", &def, &[&format!(r#""start":{{"line":{bl},"character":{bc}}}"#)])?;
    let o = s.request(1603, "textDocument/documentSymbol", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)))?;
    has("the outline of generic traits", &o, &[r#""name":"Conv""#, r#""name":"impl Conv<i16> for V""#, r#""name":"impl ops.Add for V""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Milestone J-b's library in the language server (plan §30.9).
/// Milestone V-a (plan §32.12): hover says whether a type parameter
/// admits views (or why it keeps its values), and what a local holding a
/// view instance views.
fn viewadapters(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/viewadapters");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with view adapters", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(5200, "textDocument/hover", &at(&uri, pos(&text, "I: Iterator<Item", 0, 0)))?;
    has("hover on a parameter admitting views", &h, &["a type parameter of `total`", "may be a view: given an iterator or a value holding a closure that holds views, it only moves, calls, views and returns it"])?;
    let h = s.request(5201, "textDocument/hover", &at(&uri, pos(&text, "keep<T>", 0, 5)))?;
    has("hover on a parameter keeping its values", &h, &["a type parameter of `keep`", "keeps it, so it can't be a view: its result `[dyn]T` holds `T` in another type (line 22)"])?;
    let h = s.request(5202, "textDocument/hover", &at(&uri, pos(&text, "Button<F> { on_press", 0, 7)))?;
    has("hover on a struct's parameter", &h, &["may be a view"])?;
    let h = s.request(5203, "textDocument/hover", &at(&uri, pos(&text, "let big", 0, 4)))?;
    has("hover on a local holding a view adapter", &h, &["a view: it holds `{closure@main.kl:30:30}`, which views `lim` (read-only); while it may be used, `lim` can't be changed but as its closures do"])?;
    let h = s.request(5204, "textDocument/hover", &at(&uri, pos(&text, "var b = Button", 0, 4)))?;
    has("hover on a local holding a `Button` of a closure", &h, &["which views `sum` (writable)"])?;
    let h = s.request(5205, "textDocument/hover", &at(&uri, pos(&text, "let r = &b", 0, 4)))?;
    has("hover on a view of a view instance", &h, &["a view of a view that holds `{closure@main.kl:33:32}`, which views `sum` (writable)", "it holds the loans of the place it views and of what that holds"])?;
    Ok(())
}

/// Cross-part stores (milestone LT1x, plan §38.28, LT1x-c): the hover on a
/// function that stores across its parameter's parts (`peek`) and on one
/// that does through a call (`first`), and none on one that doesn't
/// (`next_word`).
fn xpart(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/xpart");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with a cross-part store", &d, &[r#""diagnostics":[]"#])?;
    let tail = "its callers forget what they knew of what they lend it, and it is called only directly from plain functions";
    let h = s.request(5400, "textDocument/hover", &at(&uri, pos(&text, "lx.peek().unwrap(), \"\\n\"", 0, 3)))?;
    has("hover on a cross-part method", &h, &["it stores into one of its parameter's parts from another: ", tail])?;
    let h = s.request(5401, "textDocument/hover", &at(&uri, pos(&text, "first(&lx)", 0, 0)))?;
    has("hover on a function calling one", &h, &["it calls `Lexer.peek`, which stores into one of its parameter's parts from another: ", tail])?;
    let h = s.request(5402, "textDocument/hover", &at(&uri, pos(&text, "self.next_word()", 0, 5)))?;
    if h.contains("it stores into its parameter's parts") {
        return Err(format!("hover on `next_word` says it stores across parts: {h}"));
    }
    Ok(())
}

/// View structs (milestone V-b1, plan §37.14): the hover on a marked
/// struct (its mark, "a view struct") and an unmarked one ("static
/// text"), on a method (what its result views: held or the place), on a
/// local holding one and a view of one; the mark's quick fixes (marking a
/// struct with a view field, deleting a lifetime in a use).
fn viewstructs(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/viewstructs");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program with view structs", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(5300, "textDocument/hover", &at(&uri, pos(&text, "struct Lexer", 0, 7)))?;
    has("hover on a view struct", &h, &["struct Lexer<'a> {", "a view struct (`<'a>`): its `str` and view fields may view what it doesn't own", "Words of a text"])?;
    let h = s.request(5308, "textDocument/hover", &at(&uri, pos(&text, "enum Tok", 0, 5)))?;
    has("hover on a view enum", &h, &["enum Tok<'s>: i64 {", "a view enum (`<'s>`): its `str` and view fields may view what it doesn't own"])?;
    let h = s.request(5309, "textDocument/hover", &at(&uri, pos(&text, "let tk", 0, 4)))?;
    has("hover on a local view enum", &h, &["a view enum: it holds the loans"])?;
    let h = s.request(5301, "textDocument/hover", &at(&uri, pos(&text, "struct Person", 0, 7)))?;
    has("hover on a static struct", &h, &["struct Person {", "its `str` fields hold static text"])?;
    let h = s.request(5302, "textDocument/hover", &at(&uri, pos(&text, "lx.next_word()", 0, 3)))?;
    has("hover on a held-copy method", &h, &["its result views what `self` holds (a copy: `self` may advance while it is used)"])?;
    let h = s.request(5303, "textDocument/hover", &at(&uri, pos(&text, "lx.pos_ref()", 0, 3)))?;
    has("hover on a method returning a view of its place", &h, &["its result views `self` itself, and what it holds"])?;
    let h = s.request(5304, "textDocument/hover", &at(&uri, pos(&text, "var lx", 0, 4)))?;
    has("hover on a local view struct", &h, &["var lx: Lexer", "a view struct: it holds the loans of what its views view"])?;
    let h = s.request(5305, "textDocument/hover", &at(&uri, pos(&text, "let r = &lx", 0, 4)))?;
    has("hover on a view of a view struct", &h, &["a view of a `Lexer`, a view struct"])?;
    // The quick fixes: mark a struct holding a view field; delete a
    // lifetime written in a use.
    let broken = text.replace("struct Person {\n    name: str,\n}", "struct Person {\n    name: []const u8,\n}").replace("fn main() {", "fn len(l: *const Lexer<'a>) -> i64 {\n    l.pos\n}\n\nfn main() {");
    change(s, &uri, 2, &broken);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of the mark", &d, &["the field `Person.name` can't be a view ([]const u8)", "to hold views, mark the struct: `struct Person<'a> { .. }`", "`'a` isn't declared"])?;
    let range = |l0: usize, c0: usize, l1: usize, c1: usize| format!(r#"{{"start":{{"line":{l0},"character":{c0}}},"end":{{"line":{l1},"character":{c1}}}}}"#);
    let ca = |r: String| format!(r#"{{"textDocument":{{"uri":{}}},"range":{r},"context":{{"diagnostics":[]}}}}"#, q(&uri));
    let (fl, fc) = pos(&broken, "[]const u8", 0, 0);
    let a = result(s.request(5306, "textDocument/codeAction", &ca(range(fl, fc, fl, fc + 2))))?;
    has("the fix marking a struct", &a.to_string(), &[r#""title":"mark `Person` as holding views""#, r#""newText":"<'a>""#])?;
    let (ll, lc) = pos(&broken, "Lexer<'a>) -> i64", 0, 6);
    let a = result(s.request(5307, "textDocument/codeAction", &ca(range(ll, lc, ll, lc + 2))))?;
    has("the fix deleting a lifetime", &a.to_string(), &[r#""title":"delete the lifetime""#, r#""newText":"""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

fn closures_lib(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/closures_lib");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program using J-b's library", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(5100, "textDocument/hover", &at(&uri, pos(&text, "map(|x| x + 1)", 0, 1)))?;
    has("hover on `Iterator.map`", &h, &["fn Iterator.map<B, F: FnMut(Self.Item) -> B>(self: Self, f: F) -> iter.Map<Self, F, B>", "`F` is kept"])?;
    let h = s.request(5101, "textDocument/hover", &at(&uri, pos(&text, "o.map", 0, 3)))?;
    has("hover on `Option.map`", &h, &["fn map<U, F: FnOnce(T) -> U>(self: Self, f: F) -> Option<U>", "`f` runs only on `Some`"])?;
    let h = s.request(5102, "textDocument/hover", &at(&uri, pos(&text, "v.sort_by", 0, 3)))?;
    has("hover on `sort_by`", &h, &["xs.sort_by(f: FnMut(*const T, *const T) -> cmp.Ordering)", "`sort` by a comparison"])?;
    let h = s.request(5103, "textDocument/hover", &at(&uri, pos(&text, "v.retain", 0, 3)))?;
    has("hover on `retain`", &h, &["v.retain(f: FnMut(*const T) -> bool)"])?;
    // Signature help (the J-b tools review's MINOR 3): a built-in's, from
    // klc doc's table; `Iterator`'s with its closure's bound and
    // `Self.Item` known; a closure's `|a, b|` not counted as arguments.
    let sig = |s: &mut Session, id: u32, pat: &str, k: usize| -> Result<String, String> {
        let (l, c) = pos(&text, pat, 0, k);
        Ok(sig_label(&result(s.request(id, "textDocument/signatureHelp", &format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{l},"character":{c}}}}}"#, q(&uri))))?))
    };
    has("signature help of `Option.map`", &sig(s, 5110, "|x| x * 2", 4)?, &["map(f: FnOnce(T) -> U) -> Option<U> [f: FnOnce(T) -> U]"])?;
    has("signature help of `sort_by` in its closure's body", &sig(s, 5111, "b.cmp(a)", 2)?, &["sort_by(f: FnMut(*const T, *const T) -> cmp.Ordering) [f: FnMut(*const T, *const T) -> cmp.Ordering]"])?;
    has("signature help of `Iterator.map`", &sig(s, 5112, "|x| x + 1", 4)?, &["[f: FnMut(i64) -> B]"])?;
    // Go to definition of a sort: lib/slice.kl's function it calls (the
    // J-b tools review's NIT 5).
    let d = s.request(5113, "textDocument/definition", &at(&uri, pos(&text, "v.sort_by", 0, 3)))?;
    has("definition of `sort_by`", &d, &["slice.kl"])?;
    let h = s.request(5104, "textDocument/hover", &at(&uri, pos(&text, "find(|x|", 0, 1)))?;
    has("hover on `Iterator.find`", &h, &["fn Iterator.find<P: FnMut(*const Self.Item) -> bool>(var self, pred: P) -> Option<Self.Item>", "`P` is only called"])?;
    // Completion after `.`.
    let dot = |t: &str, pat: &str| -> String {
        let (l, c) = pos(t, pat, 0, pat.len());
        format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{l},"character":{c}}}}}"#, q(&uri))
    };
    let half = text.replace("    print(doubled, v, total, found, \"\\n\");\n", "    o.\n    v.\n    let rg = 0..3;\n    rg.\n    print(doubled, v, total, found, \"\\n\");\n");
    change(s, &uri, 2, &half);
    let c = s.request(5105, "textDocument/completion", &dot(&half, "    o."))?;
    has("completion on an `Option`", &c, &[r#""label":"map""#, r#""label":"and_then""#, r#""label":"ok_or""#, r#""label":"unwrap""#])?;
    let c = s.request(5106, "textDocument/completion", &dot(&half, "    v."))?;
    has("completion on a `[dyn]`", &c, &[r#""label":"sort""#, r#""label":"sort_by_key""#, r#""label":"retain""#, r#""label":"into_iter""#])?;
    let c = s.request(5107, "textDocument/completion", &dot(&half, "    rg."))?;
    has("completion on a range", &c, &[r#""label":"map""#, r#""label":"fold""#, r#""label":"any""#])?;
    // A lazy adapter given a closure that views a `var` (refused by J-b,
    // with `move` and the `let` copy offered).
    let lazy = text.replace("    let total: i64 = (0..4).map(|x| x + 1).sum();", "    var k = 1;\n    k += 1;\n    let total: i64 = (0..4).map(|x| x + k).sum();");
    change(s, &uri, 3, &lazy);
    // Since milestone V-a the adapter holding it is a view, and accepted:
    // no error, so no fix.
    let d = s.latest_diagnostics(&uri)?;
    has("a lazy adapter's closure reading a `var` (milestone V-a)", &d, &[r#""diagnostics":[]"#])?;
    let moved = lazy.replace("map(|x| x + k)", "map(move |x| x + k)");
    change(s, &uri, 4, &moved);
    let d = s.latest_diagnostics(&uri)?;
    has("the `move` form", &d, &[r#""diagnostics":[]"#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}


/// Milestone E (plan §35.9): hover on `collect`, the vector's methods and
/// `rev` (the loop's adapter at a `for`'s top, `DoubleEndedIterator`'s
/// elsewhere); signature help in `insert`; go to definition of `collect`
/// and `rev` (the prelude) and `pop` (lib/slice.kl); completion of the
/// vector's methods on a `[dyn]` (none on a `String`) and of `collect`,
/// `partition` and `rev` on iterators (`rev` only where the iterator goes
/// backwards).
fn collect(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/collect");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a program using E's library", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(5200, "textDocument/hover", &at(&uri, pos(&text, "collect();", 0, 1)))?;
    has("hover on `collect`", &h, &["fn Iterator.collect<B: FromIterator<Self.Item>>(self: Self) -> B", "built by klc's `impl FromIterator<T> for [dyn]T`"])?;
    let h = s.request(5201, "textDocument/hover", &at(&uri, pos(&text, "v.pop", 0, 3)))?;
    has("hover on `pop`", &h, &["v.pop() -> Option<T>", "Takes the last element out"])?;
    let h = s.request(5202, "textDocument/hover", &at(&uri, pos(&text, "v.push", 0, 3)))?;
    has("hover on `push`", &h, &["v.push(x: T)"])?;
    let h = s.request(5203, "textDocument/hover", &at(&uri, pos(&text, "(0..3).rev()", 0, 8)))?;
    has("hover on a `for`'s `rev`", &h, &["for i in (lo..hi).rev()"])?;
    let h = s.request(5204, "textDocument/hover", &at(&uri, pos(&text, "rev().collect", 0, 1)))?;
    has("hover on `DoubleEndedIterator.rev`", &h, &["fn DoubleEndedIterator.rev(self: Self) -> iter.Rev<Self>"])?;
    let (l, c) = pos(&text, "v.insert(0, 7)", 0, 12);
    let r = result(s.request(5205, "textDocument/signatureHelp", &format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{l},"character":{c}}}}}"#, q(&uri))))?;
    has("signature help of `insert`", &sig_label(&r), &["insert(i: i64, x: T)"])?;
    let d = s.request(5206, "textDocument/definition", &at(&uri, pos(&text, "v.pop", 0, 3)))?;
    has("definition of `pop`", &d, &["slice.kl"])?;
    let d = s.request(5207, "textDocument/definition", &at(&uri, pos(&text, "collect();", 0, 1)))?;
    has("definition of `collect`", &d, &["prelude.kl"])?;
    let d = s.request(5208, "textDocument/definition", &at(&uri, pos(&text, "rev().collect", 0, 1)))?;
    has("definition of `rev`", &d, &["prelude.kl"])?;
    let d = s.request(5209, "textDocument/definition", &at(&uri, pos(&text, "unzip()", 0, 1)))?;
    has("definition of `unzip`", &d, &["iter.kl"])?;
    let dot = |t: &str, pat: &str| -> String {
        let (l, c) = pos(t, pat, 0, pat.len());
        format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{l},"character":{c}}}}}"#, q(&uri))
    };
    let half = text.replace("    print(v, last, back, s, ks, vs, \"\\n\");\n", "    v.\n    s.\n    let it = (0..3).map(|x| x);\n    it.\n    let en = (0..3).enumerate();\n    en.\n    var ws: [dyn]str = [];\n    ws.\n    print(v, last, back, s, ks, vs, \"\\n\");\n");
    change(s, &uri, 2, &half);
    let c = s.request(5210, "textDocument/completion", &dot(&half, "    v."))?;
    has("completion on a `[dyn]`", &c, &[r#""label":"push""#, r#""label":"pop""#, r#""label":"insert""#, r#""label":"swap_remove""#, r#""label":"extend_from_slice""#, r#""label":"reserve""#, r#""label":"retain""#])?;
    let c = s.request(5211, "textDocument/completion", &dot(&half, "    s."))?;
    has("a `[dyn]u8`'s methods on a `String` (ST1)", &c, &[r#""label":"push""#, r#""label":"pop""#, r#""label":"insert""#, r#""label":"truncate""#, r#""label":"extend_from_slice""#])?;
    let c = s.request(5212, "textDocument/completion", &dot(&half, "    it."))?;
    has("completion on a `Map`", &c, &[r#""label":"collect""#, r#""label":"partition""#, r#""label":"unzip""#, r#""label":"rev""#, r#""label":"rfold""#])?;
    let c = s.request(5214, "textDocument/completion", &dot(&half, "    ws."))?;
    has("completion on a `[dyn]str`", &c, &[r#""label":"push""#, r#""label":"insert""#, r#""label":"truncate""#])?;
    lacks("no always-refused methods on a `[dyn]str`", &c, &[r#""label":"pop""#, r#""label":"extend""#, r#""label":"extend_from_slice""#])?;
    let c = s.request(5213, "textDocument/completion", &dot(&half, "    en."))?;
    has("completion on an `Enumerate`", &c, &[r#""label":"collect""#])?;
    lacks("no `rev` on an `Enumerate`", &c, &[r#""label":"rev""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Closures (milestone J, plan §30.9): hover on a closure (its type, kind
/// and captures), on its parameter, on a local holding one, on an `Fn`
/// bound and on a function's call-only parameter; signature help in a
/// call of a closure; completion of the enclosing locals in a body; go to
/// definition from a use of a closure local to the closure; references
/// and rename of a captured variable; the quick fixes: `move` offered for
/// a closure that only reads a `var` and not for one that writes it (JD31),
/// `var f = f;` for a parameter called as `FnMut`, `Fn(i64)` for
/// `Fn<(i64,)>`.
fn closures(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/closures");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of a closure program", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(5000, "textDocument/hover", &at(&uri, pos(&text, "|x: i64| total", 0, 0)))?;
    has("hover on a closure", &h, &["{closure@main.kl:23:15}: FnMut(i64)", "captures `total` by a writable view, `limit` by copy", "a view closure"])?;
    let h = s.request(5001, "textDocument/hover", &at(&uri, pos(&text, "|x: i64| total", 0, 1)))?;
    has("hover on a closure's parameter", &h, &["x: i64", "parameter"])?;
    let h = s.request(5002, "textDocument/hover", &at(&uri, pos(&text, "add(1)", 0, 1)))?;
    has("hover on a closure local", &h, &["let add: {closure@main.kl:23:15}", "FnMut(i64)"])?;
    let h = s.request(5003, "textDocument/hover", &at(&uri, pos(&text, "FnMut(i64)", 0, 1)))?;
    has("hover on an `Fn` bound", &h, &["trait FnMut<Args>: FnOnce<Args>", "What can be called more than once"])?;
    let h = s.request(5004, "textDocument/hover", &at(&uri, pos(&text, "fn each", 0, 4)))?;
    has("hover on a function with a call-only parameter", &h, &["fn each<F: FnMut(i64)>(n: i64, f: F)", "`F` is only called: it may be a closure that holds views"])?;
    let h = s.request(5005, "textDocument/hover", &at(&uri, pos(&text, "fn keep", 0, 4)))?;
    has("hover on a function keeping its closure", &h, &["`F` is kept"])?;
    let (cl, cc) = pos(&text, "add(1)", 0, 4);
    let r = result(s.request(5006, "textDocument/signatureHelp", &format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{cl},"character":{cc}}}}}"#, q(&uri))))?;
    has("signature help of a closure's call", &sig_label(&r), &["add: FnMut(i64) [i64]"])?;
    // In a call of an `Fn`-bounded parameter (the tools review's NIT 2).
    let (gl, gc) = pos(&text, "f(i);", 0, 2);
    let r = result(s.request(5019, "textDocument/signatureHelp", &format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{gl},"character":{gc}}}}}"#, q(&uri))))?;
    has("signature help of an `Fn`-bounded parameter's call", &sig_label(&r), &["f: FnMut(i64) [i64]"])?;
    let c = s.request(5007, "textDocument/completion", &at(&uri, pos(&text, "total += i", 0, 0)))?;
    has("completion in a closure's body", &c, &[r#""label":"total""#, r#""label":"limit""#, r#""label":"i""#])?;
    // While a closure is still being typed (the tools review's MINOR 5):
    // its parameter, and the members of its inferred parameter's type.
    let half = text.replace("    each(3, |i| total += i);\n", "    each(3, |i| total += \n");
    change(s, &uri, 30, &half);
    let (hl, hc) = pos(&half, "|i| total += ", 0, 13);
    let c = s.request(5017, "textDocument/completion", &format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{hl},"character":{hc}}}}}"#, q(&uri)))?;
    has("completion of a closure's parameter while it is typed", &c, &[r#""label":"i""#, r#""label":"total""#])?;
    let half = text.replace("    each(3, |i| total += i);\n", "    each(3, |i| i.\n");
    change(s, &uri, 31, &half);
    let (hl, hc) = pos(&half, "|i| i.", 0, 6);
    let c = s.request(5018, "textDocument/completion", &format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{hl},"character":{hc}}}}}"#, q(&uri)))?;
    has("completion after `.` on a closure's inferred parameter", &c, &[r#""label":"clone""#])?;
    change(s, &uri, 32, &text);
    let d = s.request(5008, "textDocument/definition", &at(&uri, pos(&text, "add(1)", 0, 1)))?;
    let (dl, dc) = pos(&text, "|x: i64| total", 0, 0);
    has("definition of a closure local's use", &d, &[&format!(r#""start":{{"line":{dl},"character":{dc}}}"#)])?;
    let r = s.request(5009, "textDocument/references", &format!(r#"{{"textDocument":{{"uri":{}}},"position":{},"context":{{"includeDeclaration":true}}}}"#, q(&uri), at_pos(&text, "var total", 0, 4)))?;
    let n = r.matches(r#""uri""#).count();
    if n != 4 {
        return Err(format!("references of a captured variable: {n} locations, expected 4:\n{r}"));
    }
    let r = s.request(5010, "textDocument/rename", &format!(r#"{{"textDocument":{{"uri":{}}},"position":{},"newName":"sum"}}"#, q(&uri), at_pos(&text, "var total", 0, 4)))?;
    let edits = r.matches(r#""newText":"sum""#).count();
    if edits != 4 {
        return Err(format!("rename of a captured variable: {edits} edits, expected 4:\n{r}"));
    }
    // The quick fixes.
    let ca = |t: &str, pat: &str, k: usize| {
        let (l, c) = pos(t, pat, 0, k);
        format!(r#"{{"textDocument":{{"uri":{}}},"range":{{"start":{{"line":{l},"character":{c}}},"end":{{"line":{l},"character":{}}}}},"context":{{"diagnostics":[]}}}}"#, q(&uri), c + 1)
    };
    // Since milestone V-a `keep` takes a closure holding views (its
    // `Holder` is then a view): no error, and hover says so.
    let viewed = text.replace("let h = keep(move |x| x * limit);", "var big = 4;\n    let h = keep(|x| x * big);");
    change(s, &uri, 60, &viewed);
    let d = s.latest_diagnostics(&uri)?;
    has("`keep` given a closure that views a `var` (milestone V-a)", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(5021, "textDocument/hover", &at(&uri, pos(&viewed, "fn keep", 0, 4)))?;
    has("hover on `keep`, which may be a view (milestone V-a)", &h, &["`F` is kept (the result `Holder<F>` holds `F`), and may be a view: a closure holding views makes what keeps it a view"])?;
    let reads = text.replace("let h = keep(move |x| x * limit);", "var big = 4;\n    let h = stash(|x| x * big);");
    change(s, &uri, 2, &reads);
    let a = result(s.request(5011, "textDocument/codeAction", &ca(&reads, "stash(|x| x * big)", 0)))?;
    has("the fixes for a closure reading a `var`", &a.to_string(), &[r#""title":"write `move`""#, r#""newText":"move ""#, r#""newText":"let big = big;\n    ""#])?;
    // Applied, the `let` copy compiles; with the `var` written after the
    // closure it isn't offered (the `let` would shadow it there: the
    // verification's MINOR 2), and `move` is.
    let copied = reads.replace("    let h = stash(|x| x * big);", "    let big = big;\n    let h = stash(|x| x * big);");
    change(s, &uri, 50, &copied);
    let d = s.latest_diagnostics(&uri)?;
    has("the `let` copy applied", &d, &[r#""diagnostics":[]"#])?;
    let later = reads.replace("    let h = stash(|x| x * big);", "    let h = stash(|x| x * big);\n    big += 1;");
    change(s, &uri, 51, &later);
    let a = result(s.request(5020, "textDocument/codeAction", &ca(&later, "stash(|x| x * big)", 0)))?;
    has("`move` for a `var` written after the closure", &a.to_string(), &[r#""title":"write `move`""#])?;
    lacks("no `let` copy for a `var` written after the closure", &a.to_string(), &["let big = big;"])?;
    let moved = later.replace("stash(|x| x * big)", "stash(move |x| x * big)");
    change(s, &uri, 52, &moved);
    let d = s.latest_diagnostics(&uri)?;
    has("the `move` fix applied", &d, &[r#""diagnostics":[]"#])?;
    let writes = text.replace("let h = keep(move |x| x * limit);", "let h = stash(|x| { total += x; x });");
    change(s, &uri, 3, &writes);
    let a = result(s.request(5012, "textDocument/codeAction", &ca(&writes, "stash(|x| { total", 0)))?;
    lacks("no `move` for a closure writing a `var`", &a.to_string(), &["write `move`"])?;
    let param = text.replace("    var f = f;\n    for i in 0..n {", "    for i in 0..n {");
    change(s, &uri, 4, &param);
    let a = result(s.request(5013, "textDocument/codeAction", &ca(&param, "f(i);", 0)))?;
    // As the body's first statement, not inside the loop (the tools
    // review's MINOR 1): applied, the program compiles.
    let (fl, fc) = pos(&param, "for i in 0..n {", 0, 0);
    has("the fix for an `FnMut` parameter", &a.to_string(), &[r#""newText":"var f = f;\n    ""#, &format!(r#""range":{{"start":{{"line":{fl},"character":{fc}}}"#)])?;
    let fixed = param.replace("    for i in 0..n {", "    var f = f;\n    for i in 0..n {");
    change(s, &uri, 40, &fixed);
    let d = s.latest_diagnostics(&uri)?;
    has("the `var f = f;` fix applied", &d, &[r#""diagnostics":[]"#])?;
    // Two calls: one fix, for both.
    let two = text.replace("    var f = f;\n    for i in 0..n {\n        f(i);\n    }", "    f(0);\n    f(1);");
    change(s, &uri, 41, &two);
    let a1 = result(s.request(5015, "textDocument/codeAction", &ca(&two, "f(0);", 0)))?.to_string();
    let a2 = result(s.request(5016, "textDocument/codeAction", &ca(&two, "f(1);", 0)))?.to_string();
    let n = |a: &str| a.matches(r#""newText":"var f = f;"#).count();
    if n(&a1) + n(&a2) != 1 {
        return Err(format!("the `var f = f;` fix offered other than once for two calls:\n{a1}\n{a2}"));
    }
    let angle = text.replace("fn keep<F: Fn(i64) -> i64>", "fn keep<F: Fn<(i64,)>>");
    change(s, &uri, 5, &angle);
    let a = result(s.request(5014, "textDocument/codeAction", &ca(&angle, "Fn<(i64,)>", 0)))?;
    has("the fix for `Fn<(i64,)>`", &a.to_string(), &[r#""newText":"Fn(i64)""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    // The `var f = f;` fix in a one-line body and before a `defer`, each
    // parameter once; all of them applied, the program compiles.
    let ftext = std::fs::read_to_string(dir.join("fixes.kl")).unwrap();
    let furi = format!("file://{}", dir.join("fixes.kl").display());
    open(s, &furi, &ftext);
    let fca = |t: &str, pat: &str, k: usize| {
        let (l, c) = pos(t, pat, 0, k);
        format!(r#"{{"textDocument":{{"uri":{}}},"range":{{"start":{{"line":{l},"character":{c}}},"end":{{"line":{l},"character":{}}}}},"context":{{"diagnostics":[]}}}}"#, q(&furi), c + 1)
    };
    let a = result(s.request(5021, "textDocument/codeAction", &fca(&ftext, "{ f() }", 2)))?;
    has("the `var f = f;` fix in a one-line body", &a.to_string(), &[r#""newText":"var f = f; ""#])?;
    let a = result(s.request(5022, "textDocument/codeAction", &fca(&ftext, "defer f();", 6)))?;
    has("the `var f = f;` fix before a `defer`", &a.to_string(), &[r#""newText":"var f = f;\n    ""#])?;
    let all = ftext
        .replace("{ f() }", "{ var f = f; f() }")
        .replace("    for i in 0..n {", "    var f = f;\n    for i in 0..n {")
        .replace("    each(3, |i| f(i));", "    var f = f;\n    each(3, |i| f(i));")
        .replace("        f(self.n);", "        var f = f;\n        f(self.n);")
        .replace("    defer f();", "    var f = f;\n    defer f();");
    change(s, &furi, 2, &all);
    let d = s.latest_diagnostics(&furi)?;
    has("every `var f = f;` fix applied", &d, &[r#""diagnostics":[]"#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&furi)));
    Ok(())
}

fn at_pos(text: &str, pat: &str, nth: usize, delta: usize) -> String {
    let (l, c) = pos(text, pat, nth, delta);
    format!(r#"{{"line":{l},"character":{c}}}"#)
}

/// Where rename looks for a file that uses an item from another folder when nothing has a `.git`
/// (SELF_HOSTING_PLAN §149.4): each of the client's folders, and the folders beside the file's. The
/// file that uses it is open in none of these.
pub fn folders_layouts() -> Result<(), String> {
    let util = "pub fn top() -> i64 {\n    1\n}\n";
    let own = "use util;\n\nfn main() {\n    print(util.top());\n}\n";
    let user = |path: &str| format!("use {path};\n\nfn main() {{\n    print(util.top());\n}}\n");
    let apart: Vec<(&str, String)> = vec![("src/util.kl", util.into()), ("src/main.kl", own.into()), ("tests/t.kl", user("super.src.util"))];
    let lib: Vec<(&str, String)> = vec![("lib/geo/util.kl", util.into()), ("app/main.kl", user("super.lib.geo.util"))];
    let alone: Vec<(&str, String)> = apart[..2].to_vec();
    let mut deep = alone.clone();
    deep.push(("tests/unit/geo/more/t.kl", user("super.super.super.super.src.util")));
    // (The files, the client's folders, the file to rename in, and the one in another folder.)
    let cases: Vec<(&str, &Vec<(&str, String)>, &[&str], &str, Option<&str>)> = vec![
        ("src and tests open", &apart, &["src", "tests"], "src/util.kl", Some("tests/t.kl")),
        ("src open", &apart, &["src"], "src/util.kl", Some("tests/t.kl")),
        ("tests open", &apart, &["tests"], "src/util.kl", Some("tests/t.kl")),
        ("lib/geo and app, none open", &lib, &[], "lib/geo/util.kl", Some("app/main.kl")),
        ("src open, tests/ with programs four folders down only", &deep, &["src"], "src/util.kl", Some("tests/unit/geo/more/t.kl")),
        ("only src, open", &alone, &["src"], "src/util.kl", None),
    ];
    for (i, (what, files, folders, target, by)) in cases.into_iter().enumerate() {
        // (Alone in a directory of its own: the search goes up from the project.)
        let base = std::env::temp_dir().join(format!("kl-lsp-layout-{}-{i}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("a/b/project");
        for (p, t) in files {
            let f = dir.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::write(&f, t).map_err(|e| e.to_string())?;
        }
        let root = format!("file://{}", dir.display());
        let list: Vec<String> = folders.iter().map(|f| format!(r#"{{"uri":{},"name":{}}}"#, q(&format!("{root}/{f}")), q(f))).collect();
        let mut s = Session::start();
        let r = (|| {
            s.request(1, "initialize", &format!(r#"{{"processId":null,"rootUri":null,"capabilities":{{}},"workspaceFolders":[{}]}}"#, list.join(",")))?;
            s.notify("initialized", "{}");
            let u = format!("{root}/{target}");
            open(&mut s, &u, util);
            let r = result(s.request(2, "textDocument/rename", &rename_at(&u, pos(util, "top", 0, 0), "zed")))?.to_string();
            has(what, &r, &[target])?;
            has(what, &r, &by.into_iter().collect::<Vec<_>>())?;
            if target == "src/util.kl" { has(what, &r, &["src/main.kl"]) } else { Ok(()) }
        })();
        let _ = s.child.kill();
        let _ = s.child.wait();
        r?;
        let _ = std::fs::remove_dir_all(&base);
    }
    Ok(())
}

/// Rename across folders (MF2, SELF_HOSTING_PLAN §162): each case renames `from` in the file `in_`
/// to `zed`, by a client that names the project's folder. Every file that says `from` in the end
/// must be edited, and no other; or the rename refused with the message given.
pub fn folders_users() -> Result<(), String> {
    type Files = &'static [(&'static str, &'static str)];
    let shape = "pub trait Shape {\n    fn area(self) -> i64;\n}\n";
    let hop: Files = &[
        ("lib/geo/size.kl", "pub fn unit() -> i64 {\n    1\n}\n"),
        // (Two folders on: app/ reaches it through lib/all.kl alone; t/one.kl is a module no program loads.)
        ("lib/all.kl", "use geo.size as sz;\n\npub fn whole() -> i64 {\n    sz.unit()\n}\n"),
        ("app/main.kl", "use super.lib.all;\nuse extra;\n\nfn main() {\n    print(all.whole(), extra.more());\n}\n"),
        ("app/extra.kl", "use super.lib.geo.size.{unit};\n\npub fn more() -> i64 {\n    unit()\n}\n"),
        ("t/one.kl", "use super.lib.geo.size;\n\npub fn t() -> i64 {\n    size.unit()\n}\n"),
        // (Another module of the name, with a name of its own.)
        ("other/size.kl", "pub fn unit() -> i64 {\n    2\n}\n"),
        ("other/main.kl", "use size;\n\nfn main() {\n    print(size.unit());\n}\n"),
    ];
    let traits: &[(&str, &str)] = &[
        ("lib/shape.kl", shape),
        ("a/sq.kl", "use super.lib.shape;\n\npub struct Sq { pub w: i64 }\n\nimpl shape.Shape for Sq {\n    fn area(self) -> i64 {\n        self.w\n    }\n}\n"),
        ("a/main.kl", "use super.lib.shape;\nuse sq;\n\nfn main() {\n    print(sq.Sq { w: 2 }.area());\n}\n"),
        ("b/main.kl", "use super.lib.shape;\n\nstruct Dot { n: i64 }\n\nimpl shape.Shape for Dot {\n    fn area(self) -> i64 {\n        self.n\n    }\n}\n\nfn main() {\n    print(Dot { n: 0 }.area());\n}\n"),
    ];
    let broken: Files = &[
        ("lib/size.kl", "pub fn unit() -> i64 {\n    1\n}\n"),
        ("app/main.kl", "use super.lib.size;\n\nfn main() {\n    print(size.unit(;\n}\n"),
    ];
    let wrong: Files = &[
        ("lib/size.kl", "pub fn unit() -> i64 {\n    1\n}\n"),
        ("app/t.kl", "use super.lib size;\n\nfn main() {\n    print(size.unit());\n}\n"),
        ("near/size.kl", "pub fn unit() -> i64 {\n    2\n}\n"),
        ("near/main.kl", "use size;\n\nfn main() {\n    print(size.unit());\n}\n"),
    ];
    let hop_wrong: Files = &[
        ("lib/size.kl", "pub fn unit() -> i64 {\n    1\n}\n"),
        ("lib/all.kl", "use size;\n\npub struct All { pub n: i64 }\n\npub fn whole() -> i64 {\n    size.unit()\n}\n"),
        ("lib/lone.kl", "pub fn one() -> i64 {\n    1\n}\n"),
        ("app/t.kl", "use super.lib all;\n\nfn main() {\n    print(all.whole());\n}\n"),
    ];
    // (An error of the borrow check, after the names: rename's own first analysis stops before it.)
    let late: Files = &[
        ("lib/size.kl", "pub fn unit() -> i64 {\n    1\n}\n"),
        ("app/main.kl", "use super.lib.size;\n\nfn main() {\n    let s: String = format(\"a\");\n    let t = s;\n    print(s, t, size.unit());\n}\n"),
    ];
    // (The program is the module of a program in another folder.)
    let own: Files = &[
        ("main.kl", "pub fn part() -> i64 {\n    1\n}\n\nfn main() {\n    print(part());\n}\n"),
        ("t/check.kl", "use super.main as m;\n\nfn main() {\n    print(m.part());\n}\n"),
    ];
    // (That user's edited program has its error, so it is analysed in full as it was, the 4th probe: that fails.)
    const FAILS: &str = "an internal error in the full analysis";
    let hopped: &[&str] = &["lib/geo/size.kl", "lib/all.kl", "app/extra.kl", "t/one.kl"];
    let all: &[&str] = &["lib/shape.kl", "a/sq.kl", "a/main.kl", "b/main.kl"];
    let cases: &[(&str, &[(&str, &str)], &str, &str, Result<&[&str], &str>)] = &[
        ("from the module", hop, "lib/geo/size.kl", "unit", Ok(hopped)),
        ("from a user's list", hop, "app/extra.kl", "unit", Ok(hopped)),
        ("from an `as` name's item", hop, "lib/all.kl", "unit", Ok(hopped)),
        ("a namesake", hop, "other/size.kl", "unit", Ok(&["other/size.kl", "other/main.kl"])),
        ("a trait's method", traits, "lib/shape.kl", "area", Ok(all)),
        ("an impl's method", traits, "a/sq.kl", "area", Ok(all)),
        ("a method's call", traits, "b/main.kl", "area", Ok(all)),
        ("a user with a syntax error", broken, "lib/size.kl", "unit", Err("main.kl has a syntax error")),
        ("a user whose `use` is broken", wrong, "lib/size.kl", "unit", Err("t.kl mentions `size` and has a syntax error")),
        ("its namesake, which that `use` can't mean", wrong, "near/size.kl", "unit", Ok(&["near/size.kl", "near/main.kl"])),
        ("a user of a user whose `use` is broken", hop_wrong, "lib/size.kl", "unit", Err("t.kl mentions `all` (a module that uses size.kl) and has a syntax error")),
        ("a module beside it, which that `use` can't mean", hop_wrong, "lib/lone.kl", "one", Ok(&["lib/lone.kl"])),
        ("a user with an error after the names", late, "lib/size.kl", "unit", Ok(&["lib/size.kl", "app/main.kl"])),
        (FAILS, late, "lib/size.kl", "unit", Err("klc can't analyse main.kl (an internal error), so it can't check the edits")),
        ("a program's own function", own, "main.kl", "part", Ok(&["main.kl", "t/check.kl"])),
    ];
    for (i, (what, files, in_, from, want)) in cases.iter().enumerate() {
        let base = std::env::temp_dir().join(format!("kl-lsp-users-{}-{i}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join(".git")).map_err(|e| e.to_string())?;
        for (p, t) in *files {
            let f = base.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::write(&f, t).map_err(|e| e.to_string())?;
        }
        let root = format!("file://{}", base.display());
        let mut s = Session::start_env(if *what == FAILS { &[("KLK_LSP_FAULT", "probe:4")] } else { &[] });
        let r = (|| {
            s.request(1, "initialize", &format!(r#"{{"processId":null,"capabilities":{{}},"rootUri":{}}}"#, q(&root)))?;
            s.notify("initialized", "{}");
            let text = files.iter().find(|f| f.0 == *in_).unwrap().1;
            let u = format!("{root}/{in_}");
            open(&mut s, &u, text);
            let ask = rename_at(&u, pos(text, from, 0, 0), "zed");
            let users = match want {
                Ok(users) => *users,
                Err(msg) => return match result(s.request(2, "textDocument/rename", &ask)) {
                    Ok(r) => Err(format!("renamed, not refused: {r}")),
                    Err(e) => has("the refusal", &e, &[msg]),
                },
            };
            let r = result(s.request(2, "textDocument/rename", &ask))?;
            for (p, t) in *files {
                let new = apply_edits(&r, &format!("{root}/{p}"), t);
                let to = if users.contains(p) { t.replace(from, "zed") } else { t.to_string() };
                if new != to {
                    return Err(format!("{p} is\n{new}\nnot\n{to}"));
                }
            }
            Ok(())
        })();
        let _ = s.child.kill();
        let _ = s.child.wait();
        let _ = std::fs::remove_dir_all(&base);
        r.map_err(|e| format!("{what}: {e}"))?;
    }
    Ok(())
}

/// A client that asks, ends the server's input at once while a long analysis is pending, and goes on
/// reading: it gets both answers, and the server ends with status 1 (no `shutdown` came).
pub fn input_ends() -> Result<(), String> {
    let text = format!("fn main() {{\n{}}}\n", (0..3000).map(|i| format!("    let _b{i}: i64 = \"x\";\n")).collect::<String>());
    let u = "file:///nowhere/a.kl";
    let mut child = Command::new(KLC).arg("lsp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("can't run klc lsp");
    let mut input = child.stdin.take().unwrap();
    for body in [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#.to_string(),
        format!(r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":{},"languageId":"kl","version":1,"text":{}}}}}}}"#, q(u), q(&text)),
        format!(r#"{{"jsonrpc":"2.0","id":2,"method":"textDocument/documentSymbol","params":{{"textDocument":{{"uri":{}}}}}}}"#, q(u)),
    ] {
        write!(input, "Content-Length: {}\r\n\r\n{body}", body.len()).map_err(|e| e.to_string())?;
    }
    drop(input);
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    let out = String::from_utf8_lossy(&o.stdout);
    has("the answers", &out, &[r#""id":1,"result":{"#, r#""id":2,"result":["#])?;
    if o.status.code() != Some(1) {
        return Err(format!("status {:?}, not 1", o.status.code()));
    }
    Ok(())
}

/// How far a rename looks for a file that uses the module (SELF_HOSTING_PLAN §162.1), the client's
/// folder named: past thousands of folders without a `.kl` file (a build's), whether in the project or
/// in the one beside it; and refused, saying what is too big, past 10,000 `.kl` files. A link to the
/// module's file is found.
pub fn folders_search() -> Result<(), String> {
    let base = std::env::temp_dir().join(format!("kl-lsp-search-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let util = "pub fn top() -> i64 {\n    1\n}\n";
    let user = "use super.lib.util;\n\nfn main() {\n    print(util.top());\n}\n";
    let put = |p: &str, t: &str| {
        let f = base.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).and_then(|()| std::fs::write(&f, t)).map_err(|e| e.to_string())
    };
    put("proj/lib/util.kl", util)?;
    put("proj/app/main.kl", user)?;
    put("proj/near/main.kl", "use util;\n\nfn main() {\n    print(util.top());\n}\n")?;
    std::os::unix::fs::symlink("../lib/util.kl", base.join("proj/near/util.kl")).map_err(|e| e.to_string())?;
    put("web/a/tool.kl", "use super.b.c;\n\nfn main() {}\n")?;
    for i in 0..4200 {
        for top in ["proj/target", "web/node_modules"] {
            std::fs::create_dir_all(base.join(format!("{top}/d{i}"))).map_err(|e| e.to_string())?;
        }
    }
    let root = format!("file://{}/proj", base.display());
    let ask = |id: u32, root: &str, file: &str| {
        let mut s = Session::start();
        let r = (|| {
            s.request(1, "initialize", &format!(r#"{{"processId":null,"capabilities":{{}},"rootUri":{}}}"#, q(root)))?;
            s.notify("initialized", "{}");
            let u = format!("{root}/{file}");
            open(&mut s, &u, util);
            let ask = rename_at(&u, pos(util, "top", 0, 0), "zed");
            let r = result(s.request(id, "textDocument/rename", &ask));
            let said: Vec<String> = s.notes.iter().filter(|m| m.contains("window/showMessage")).cloned().collect();
            // (Again: no second notice.)
            let _ = s.request(id + 100, "textDocument/rename", &ask)?;
            if s.notes.iter().filter(|m| m.contains("window/showMessage")).count() != said.len() {
                return Err("the notice came twice".into());
            }
            Ok::<_, String>((r, said.concat()))
        })();
        let _ = s.child.kill();
        let _ = s.child.wait();
        r
    };
    let r = (|| {
        let (r, said): (Result<Json, String>, String) = ask(2, &root, "lib/util.kl")?;
        has("many folders", &r?.to_string(), &["lib/util.kl", "app/main.kl", "near/main.kl"])?;
        if !said.is_empty() {
            return Err(format!("a notice, with nothing left out: {said}"));
        }
        // (lib/ alone, and web/ beside it with more folders than are read of such a one: a notice.)
        std::fs::create_dir_all(base.join("two")).and_then(|()| std::fs::rename(base.join("web"), base.join("two/web"))).map_err(|e| e.to_string())?;
        put("two/lib/util.kl", util)?;
        let (r, said) = ask(4, &format!("file://{}/two/lib", base.display()), "util.kl")?;
        has("a big folder beside it", &r?.to_string(), &["lib/util.kl"])?;
        has("the notice", &said, &["klc didn't look through all of the folder ", "/two/web. A use of it there, if any, isn't changed"])?;
        // (src/ alone; a user in tests/unit/, and big folders without a `.kl` file, some listed before tests/.)
        for (n, d) in ["aa", "m", "tests/unit", "node_modules", "zz_modules"].iter().enumerate() {
            for i in 0..if n == 2 { 0 } else { 4100 } {
                std::fs::create_dir_all(base.join(format!("three/{d}/d{i}"))).map_err(|e| e.to_string())?;
            }
            if n == 2 {
                put("three/tests/unit/u.kl", "use super.super.src.util;\n\nfn main() {\n    print(util.top());\n}\n")?;
            }
        }
        put("three/src/util.kl", util)?;
        let (r, said) = ask(5, &format!("file://{}/three/src", base.display()), "util.kl")?;
        has("big folders before tests/", &r?.to_string(), &["src/util.kl", "tests/unit/u.kl"])?;
        has("their notice", &said, &["klc didn't look through all of the folder ", " more beside it"])?;
        // (Six folders beside it, none too big, together over the limit of them all.)
        put("four/lib/util.kl", util)?;
        put("four/app/main.kl", user)?;
        for i in 0..6 {
            std::fs::create_dir_all(base.join(format!("four/n{i}/a/b"))).map_err(|e| e.to_string())?;
            for k in 0..1900 {
                std::fs::write(base.join(format!("four/n{i}/a/{}f{k}.kl", if k < 1800 { "" } else { "b/" })), "").map_err(|e| e.to_string())?;
            }
        }
        let (r, said) = ask(6, &format!("file://{}/four/lib", base.display()), "util.kl")?;
        has("many folders beside it", &r?.to_string(), &["lib/util.kl", "app/main.kl"])?;
        has("their notice", &said, &["klc didn't look through all of the folder ", "/four/n"])?;
        for i in 0..10_001 {
            if i % 1000 == 0 {
                std::fs::create_dir_all(base.join(format!("proj/gen/{}", i / 1000))).map_err(|e| e.to_string())?;
            }
            std::fs::write(base.join(format!("proj/gen/{}/f{i}.kl", i / 1000)), "").map_err(|e| e.to_string())?;
        }
        match ask(3, &root, "lib/util.kl")?.0 {
            Ok(r) => Err(format!("too many files: renamed, not refused: {r}")),
            Err(msg) => has("too many files", &msg, &["may use util.kl", "/proj has more than 10000 .kl files", "open a smaller folder"]),
        }
    })();
    let _ = std::fs::remove_dir_all(&base);
    r
}

/// Completion after `use`, `use geo.`, `use super.` and `use geo.shapes.`, and a file added to a
/// folder, then moved: the program that uses it is analysed again.
pub fn folders_paths() -> Result<(), String> {
    let base = std::env::temp_dir().join(format!("kl-lsp-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    // (Two folders down, with a program beside: `use super.` offers `super` by it, wherever TMPDIR is.)
    let dir = base.join("in/project");
    std::fs::create_dir_all(base.join("beside")).map_err(|e| e.to_string())?;
    std::fs::write(base.join("beside/other.kl"), "fn main() {}\n").map_err(|e| e.to_string())?;
    let main = "use geo.shapes;\n\nfn main() {\n    print(shapes.one());\n}\n";
    // (A program below the project's top goes up from its folder.)
    let test = "use super.near;\n\nfn main() {\n    print(near.N);\n}\n";
    let shapes = "use solid.cube;\n\npub fn one() -> i64 {\n    cube.side()\n}\n";
    let cube = "pub fn side() -> i64 {\n    1\n}\n";
    for (p, t) in [("main.kl", main), ("near.kl", "pub let N: i64 = 1;\n"), ("t/t.kl", test), ("geo/solid/cube.kl", cube), ("docs/note.txt", "no module\n")] {
        let f = dir.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&f, t).map_err(|e| e.to_string())?;
    }
    let root = format!("file://{}", dir.display());
    let mut s = Session::start();
    let r = (|| {
        s.request(1, "initialize", &format!(r#"{{"processId":null,"capabilities":{{}},"rootUri":{}}}"#, q(&root)))?;
        s.notify("initialized", "{}");
        let (m, g, t) = (format!("{root}/main.kl"), format!("{root}/geo/shapes.kl"), format!("{root}/t/t.kl"));
        open(&mut s, &m, main);
        has("no geo/shapes.kl", &s.latest_diagnostics(&m)?, &["geo/shapes.kl"])?;
        // Added; its folder solid/ is there.
        std::fs::write(dir.join("geo/shapes.kl"), shapes).map_err(|e| e.to_string())?;
        let mut version = 1;
        let mut again = |s: &mut Session, uri: &str, text: &str| {
            version += 1;
            s.notify("textDocument/didChange", &format!(r#"{{"textDocument":{{"uri":{},"version":{version}}},"contentChanges":[{{"text":{}}}]}}"#, q(uri), q(text)));
        };
        again(&mut s, &m, &format!("{main}\n"));
        has("geo/shapes.kl added", &s.latest_diagnostics(&m)?, &[r#""diagnostics":[]"#])?;
        open(&mut s, &g, shapes);
        open(&mut s, &t, test);
        let mut id = 10;
        for (uri, line, want, not) in [
            (&m, "use ", &[r#""label":"near""#, r#""label":"geo""#, r#""kind":19"#, r#""label":"os""#][..], &[r#""label":"docs""#][..]),
            (&m, "use geo.", &[r#""label":"shapes""#, r#""label":"solid""#], &[r#""label":"near""#, r#""label":"os""#]),
            (&m, "use geo.so", &[r#""label":"solid""#], &[]),
            (&m, "use geo.solid.", &[r#""label":"cube""#], &[r#""label":"shapes""#]),
            (&m, "use geo.solid.cube.", &[r#""insertText":"{side}""#], &[]),
            (&m, "use near.", &[r#""insertText":"{N}""#], &[]),
            (&m, "use super.", &[r#""detail":"folder (super."#], &[]),
            (&t, "use ", &[r#""label":"super""#], &[]),
            (&t, "use super.", &[r#""label":"near""#, r#""label":"geo""#], &[]),
            (&t, "use super.geo.", &[r#""label":"shapes""#], &[]),
            (&t, "use super.near.", &[r#""insertText":"{N}""#], &[]),
            (&m, "use nothing.", &[], &[r#""label""#]),
            (&g, "use ", &[r#""label":"super""#, r#""label":"solid""#], &[r#""label":"near""#]),
            (&g, "use super.", &[r#""label":"near""#, r#""label":"geo""#], &[]),
            (&g, "use super.near.", &[r#""insertText":"{N}""#], &[]),
        ] {
            let text = if *uri == m { main } else if *uri == t { test } else { shapes };
            again(&mut s, uri, &format!("{line}\n{text}"));
            id += 1;
            let c = s.request(id, "textDocument/completion", &at(uri, (0, line.len())))?;
            has(&format!("after `{line}`"), &c, want)?;
            lacks(&format!("after `{line}`"), &c, not)?;
            again(&mut s, uri, text);
        }
        // Moved: the folder's file is gone.
        s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&g)));
        std::fs::rename(dir.join("geo/shapes.kl"), dir.join("shapes.kl")).map_err(|e| e.to_string())?;
        again(&mut s, &m, &format!("{main}\n\n"));
        has("geo/shapes.kl moved", &s.latest_diagnostics(&m)?, &["geo/shapes.kl"])
    })();
    let _ = s.child.kill();
    let _ = s.child.wait();
    let _ = std::fs::remove_dir_all(&base);
    r
}

/// A document's messages say names as its own program does, whatever was analysed before it: x/a.kl
/// calls module `m` `q`, and y/f.kl, whose error is found before the modules are merged, calls it `m`.
pub fn respelt_alone() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("kl-lsp-respelt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let m = "pub struct P { a: i64 }\npub trait T {\n    fn tt(self) -> i64;\n}\npub fn gen<X: T>(x: X) -> i64 {\n    1\n}\n";
    let a = "use m as q;\n\nfn main() {\n    q.gen(1);\n}\n";
    let f = "use m;\n\nimpl m.P {\n    fn z(self) {}\n}\n\nfn main() {}\n";
    for (p, t) in [("x/m.kl", m), ("y/m.kl", m), ("x/a.kl", a), ("y/f.kl", f)] {
        let to = dir.join(p);
        std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&to, t).map_err(|e| e.to_string())?;
    }
    let mut s = Session::start();
    let r = (|| {
        s.request(1, "initialize", r#"{"processId":null,"rootUri":null,"capabilities":{}}"#)?;
        s.notify("initialized", "{}");
        let (ua, uf) = (format!("file://{}/x/a.kl", dir.display()), format!("file://{}/y/f.kl", dir.display()));
        open(&mut s, &ua, a);
        has("x/a.kl", &s.latest_diagnostics(&ua)?, &["which `m.gen` needs"])?;
        open(&mut s, &uf, f);
        has("y/f.kl after x/a.kl", &s.latest_diagnostics(&uf)?, &["a function here that takes a `m.P`"])
    })();
    let _ = s.child.kill();
    let _ = s.child.wait();
    let _ = std::fs::remove_dir_all(&dir);
    r
}
