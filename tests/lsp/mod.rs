//! `klc lsp`: a scripted session over its stdin and stdout, as an editor
//! would drive it: initialize, open documents, change them, and ask for
//! diagnostics, hovers, definitions, references, completion and symbols.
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
    has("initialize", &init, &[r#""hoverProvider":true"#, r#""definitionProvider":true"#, r#""referencesProvider":true"#, r#""triggerCharacters":["."]"#, r#""documentSymbolProvider":true"#, r#""change":1"#])?;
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
    let two = "use board;\nuse display;\nfn main() {\n    let p = display_text(\"HI\");\n    Seg7.all = DISPLAY_DP as u32;\n    print(p);\n}\n";
    let turi = "file:///tmp/kl-lsp-test/two.kl";
    open(s, turi, two);
    let d = s.diagnostics(turi)?;
    has("diagnostics with two libraries", &d, &[r#""diagnostics":[]"#])?;
    let h = s.request(30, "textDocument/hover", &at(turi, pos(two, "display_text", 0, 2)))?;
    has("hover on a library's function", &h, &["fn display_text(s: str) -> u64"])?;
    let h = s.request(31, "textDocument/hover", &at(turi, pos(two, "DISPLAY_DP", 0, 2)))?;
    has("hover on a library's constant", &h, &["DISPLAY_DP: u8"])?;
    let d = s.request(32, "textDocument/definition", &at(turi, pos(two, "display_text", 0, 2)))?;
    has("definition in the second library", &d, &["klc/lib/display.kl"])?;
    let d = s.request(33, "textDocument/definition", &at(turi, pos(two, "Seg7", 0, 1)))?;
    has("definition in the first library", &d, &["klc/lib/board.kl"])?;
    let c = s.request(34, "textDocument/completion", &at(turi, pos(two, "print(p)", 0, 0)))?;
    has("completion from both libraries", &c, &[r#""label":"display_glyph""#, r#""label":"DISPLAY_BLANK""#, r#""label":"Seg7""#, r#""label":"p""#])?;
    let clash = two.replace("fn main", "fn display_hex() {}\nfn main");
    change(s, turi, 2, &clash);
    let d = s.diagnostics(turi)?;
    let (cl, cc) = pos(&clash, "display_hex", 0, 0);
    has(
        "a clash with a library",
        &d,
        &["`display_hex` is already defined by `use display;`", &format!(r#""range":{{"start":{{"line":{cl},"character":{cc}}}"#), "klc/lib/display.kl"],
    )?;

    // An unknown request, then a clean exit.
    let e = s.request(24, "textDocument/formatting", r#"{"textDocument":{"uri":"x"}}"#)?;
    has("an unknown request", &e, &[r#""code":-32601"#])?;
    let r = s.request(25, "shutdown", "null")?;
    has("shutdown", &r, &[r#""result":null"#])?;
    s.notify("exit", "null");
    match s.child.wait() {
        Ok(st) if st.success() => Ok(()),
        other => Err(format!("klc lsp didn't exit cleanly: {other:?}")),
    }
}
