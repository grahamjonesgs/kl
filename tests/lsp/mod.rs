//! `klc lsp`: a scripted session over its stdin and stdout, as an editor
//! would drive it: initialize, open documents, change them, and ask for
//! diagnostics, hovers, definitions, references, completion, symbols and
//! formatting.
//! The program asked about is tests/lsp/sample.kl.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use super::KLC;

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
        let mut child = Command::new(KLC).arg("lsp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("can't run klc lsp");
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

pub fn session() -> Result<(), String> {
    let mut s = Session::start();
    let r = script(&mut s);
    let _ = s.child.kill();
    let _ = s.child.wait();
    r
}

fn script(s: &mut Session) -> Result<(), String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lsp/sample.kl");
    let text = std::fs::read_to_string(&path).unwrap();
    let uri = format!("file://{}", path.display());

    let init = s.request(1, "initialize", r#"{"processId":null,"capabilities":{},"initializationOptions":{"target":"x86_64-linux"}}"#)?;
    has("initialize", &init, &[r#""hoverProvider":true"#, r#""definitionProvider":true"#, r#""referencesProvider":true"#, r#""triggerCharacters":["."]"#, r#""documentSymbolProvider":true"#, r#""change":1"#, r#""documentFormattingProvider":true"#, r#""documentRangeFormattingProvider":true"#])?;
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
    has("definition of a register", &d, &["klc/lib/board.kl"])?;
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

    // The target: a register Linux doesn't allow.
    let hw = "use board;\nfn main() {\n    Uart.tx_data = 65;\n}\n";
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
    has("definition in the second library", &d, &["klc/lib/display.kl"])?;
    let d = s.request(33, "textDocument/definition", &at(turi, pos(two, "Seg7", 0, 1)))?;
    has("definition in the first library", &d, &["klc/lib/board.kl"])?;
    let clash = two.replace("fn main", "struct Seg7 {}\nfn main");
    change(s, turi, 2, &clash);
    let d = s.diagnostics(turi)?;
    let (cl, cc) = pos(&clash, "Seg7 {}", 0, 0);
    has(
        "a clash with a library",
        &d,
        &["`Seg7` is already defined by `use board;`", &format!(r#""range":{{"start":{{"line":{cl},"character":{cc}}}"#), "klc/lib/board.kl"],
    )?;

    modules(s)?;
    c_interop(s)?;
    methods(s)?;
    option(s)?;
    os_module(s)?;
    testing(s)?;
    formatting(s)?;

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

/// Formatting (milestone Z): `textDocument/formatting` gives the edits
/// `klc fmt` makes, one per changed run of lines; `rangeFormatting` only
/// those touching the range; a document with a syntax error gets none.
fn formatting(s: &mut Session) -> Result<(), String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lsp");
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
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Methods (milestone R, tests/lsp/methods): hover on a method and an
/// associated function (the receiver as declared, the doc comment),
/// definition and references from calls, completion of fields and
/// methods after `p.` (a module's private ones left out) and of
/// associated functions after `Point.` and `geo.Vec2.`, and the outline.
fn methods(s: &mut Session) -> Result<(), String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lsp/methods");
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
fn option(s: &mut Session) -> Result<(), String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lsp");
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
    has("hover on Some", &h, &["Some(x): an Option<T> holding x"])?;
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
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lsp");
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
    has("completion of a File's methods", &c, &[r#""label":"read_line""#, r#""label":"write""#, r#""label":"close""#, r#""label":"fd""#])?;
    lacks("completion of a File's methods", &c, &[r#""label":"read_rest""#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));
    Ok(())
}

/// Milestone P: `test fn` in the outline and its hover, hover and
/// completion of `format`, `assert`, `assert_eq` and `assert_ne`, and a
/// file of tests without `main` checked without error.
fn testing(s: &mut Session) -> Result<(), String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lsp");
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
    has("hover on assert_eq", &h, &["assert_eq(left, right)", "left == right"])?;
    let h = s.request(114, "textDocument/hover", &at(&uri, pos(text, "assert_ne", 0, 1)))?;
    has("hover on assert_ne", &h, &["assert_ne(left, right)"])?;
    let h = s.request(115, "textDocument/hover", &at(&uri, pos(text, "assert(", 0, 1)))?;
    has("hover on assert", &h, &["assert(condition)"])?;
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
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lsp");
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
    has("hover on an unsafe fn", &h, &["unsafe fn c.str(p: *const u8) -> str"])?;
    let d = s.request(65, "textDocument/definition", &at(&uri, pos(text, "c.str", 0, 3)))?;
    has("definition of a library's function", &d, &["klc/lib/c.kl"])?;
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

/// A program of modules (tests/lsp/mods): completion of a module's `pub`
/// items after `shapes.` and in `use shapes.{`, of module names after
/// `use `, hover with doc comments, definitions in the module's file, the
/// document's own symbols, an open module's text seen by the program, and
/// problems in modules shown on the module's document when it is open,
/// else at the `use`.
fn modules(s: &mut Session) -> Result<(), String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lsp/mods");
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
