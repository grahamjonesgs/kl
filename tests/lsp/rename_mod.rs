//! Renaming a module, a part, an `as` name, a device, a register and a register's field (F2, and
//! `workspace/willRenameFiles`; SELF_HOSTING_PLAN §170). Each case is a project written to a
//! directory of its own: the answer's edits must be exactly those said, or the refusal's message; then
//! they are made on the disk, with the file's rename, and each program must check and print what it
//! did before (a device's: give the same IR).

use super::*;
use std::path::Path;

type Files = &'static [(&'static str, &'static str)];
/// The files changed, each with what is replaced in it (all of it).
type Changes = &'static [(&'static str, &'static [(&'static str, &'static str)])];

/// (300 letters.)
const LONG: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

enum Want {
    /// The changes, and the file renamed (from, to).
    Done(Changes, Option<(&'static str, &'static str)>),
    /// Refused with a message that has this.
    Refused(&'static str),
    /// `willRenameFiles`: null, with a notice that has this ("": without one).
    Null(&'static str),
}
use Want::*;

struct Case {
    what: &'static str,
    files: Files,
    /// The file asked in, and the text and the occurrence of it whose start plus `d` is the cursor;
    /// `willRenameFiles`: the file, and "" .
    at: (&'static str, &'static str, usize, usize),
    new: &'static str,
    want: Want,
}

/// `caps`: the client's `workspace` capabilities.
const FULL: &str = r#"{"workspaceEdit":{"documentChanges":true,"resourceOperations":["create","rename","delete"]},"fileOperations":{"willRename":true}}"#;

fn write(base: &Path, p: &str, t: &str) -> Result<(), String> {
    let f = base.join(p);
    std::fs::create_dir_all(f.parent().unwrap()).and_then(|()| std::fs::write(&f, t)).map_err(|e| e.to_string())
}

/// What the program prints (its status and errors too).
fn output(base: &Path, p: &str) -> String {
    let o = Command::new(KLC).arg("run").arg(p).current_dir(base).output().expect("can't run klc");
    format!("{:?}\n{}{}", o.status.code(), String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

/// The program's IR for the bare board.
fn ir(base: &Path, p: &str) -> String {
    let o = Command::new(KLC).args(["build", "--target", "klausscpu-none", "--emit-ll", p, "-o", "-"]).current_dir(base).output().expect("can't run klc");
    format!("{:?}\n{}{}", o.status.code(), String::from_utf8_lossy(&o.stderr), String::from_utf8_lossy(&o.stdout))
}

/// The edits of `documentChanges` for `uri`, as `apply_edits` takes them.
fn changed(edit: &Json, uri: &str, text: &str) -> String {
    let mut out = text.to_string();
    for dc in edit.get("documentChanges").arr() {
        if dc.get("textDocument").get("uri").str() == Some(uri) {
            let list = dc.get("edits").to_string();
            let one = Json::parse(&format!(r#"{{"changes":{{{}:{list}}}}}"#, q(uri))).unwrap();
            out = apply_edits(&one, uri, &out);
        }
    }
    out
}

fn run(i: usize, tag: &str, c: &Case) -> Result<(), String> {
    let base = std::env::temp_dir().join(format!("kl-lsp-{tag}-{}-{i}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join(".git")).map_err(|e| e.to_string())?;
    for (p, t) in c.files {
        write(&base, p, t)?;
    }
    let device = tag.starts_with("device");
    let old: String = c.files.iter().find(|f| f.0 == c.at.0 && !c.at.1.is_empty()).map_or(String::new(), |f| {
        let at = f.1.match_indices(c.at.1).nth(c.at.2).map_or(0, |m| m.0) + c.at.3;
        let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        let lo = (0..at).rev().take_while(|&i| word(f.1.as_bytes()[i])).last().unwrap_or(at);
        f.1[lo..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect()
    });
    let old = old.as_str();
    let programs: Vec<&str> = c.files.iter().filter(|f| f.1.contains("fn main()")).map(|f| f.0).collect();
    // (A device's program: its IR; its tests, if it can be built alone, must pass.)
    let tests: Vec<&str> = c.files.iter().filter(|f| device && f.1.contains("test fn") && (f.1.contains("device ") || f.1.contains("use dev;") || f.1.contains("use leds;"))).map(|f| f.0).collect();
    let tested = || -> Result<(), String> {
        for p in &tests {
            let o = Command::new(KLC).arg("test").arg(p).current_dir(&base).output().expect("can't run klc");
            if !o.status.success() {
                return Err(format!("klc test {p}: {}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)));
            }
        }
        Ok(())
    };
    let look = |p: &str| if device { ir(&base, p) } else { output(&base, p) };
    let root = format!("file://{}", base.display());
    let mut s = Session::start();
    let r = (|| {
        s.request(1, "initialize", &format!(r#"{{"processId":null,"capabilities":{{"workspace":{FULL}}},"rootUri":{}}}"#, q(&root)))?;
        s.notify("initialized", "{}");
        let (in_, pat, nth, d) = c.at;
        let u = format!("{root}/{in_}");
        let got = if pat.is_empty() {
            let new = format!("{root}/{}", c.new);
            result(s.request(2, "workspace/willRenameFiles", &format!(r#"{{"files":[{{"oldUri":{},"newUri":{}}}]}}"#, q(&u), q(&new))))
        } else {
            let text = c.files.iter().find(|f| f.0 == in_).unwrap().1;
            open(&mut s, &u, text);
            let p = pos(text, pat, nth, d);
            match result(s.request(3, "textDocument/prepareRename", &at(&u, p))) {
                Ok(j) if j.is_null() => return Err("prepareRename: null".into()),
                Err(e) if !matches!(c.want, Refused(_)) => return Err(format!("prepareRename: {e}")),
                _ => {}
            }
            result(s.request(2, "textDocument/rename", &rename_at(&u, p, c.new)))
        };
        let said: String = s.notes.iter().filter(|m| m.contains("window/showMessage")).cloned().collect();
        let (changes, moved) = match (&c.want, got) {
            (Done(ch, mv), Ok(j)) => {
                for (p, t) in c.files {
                    let mut to = t.to_string();
                    for (_, rs) in ch.iter().filter(|x| x.0 == *p) {
                        for (a, b) in *rs {
                            if !to.contains(a) {
                                return Err(format!("the test's `{a}` isn't in {p}"));
                            }
                            to = to.replace(a, b);
                        }
                    }
                    let new = changed(&j, &format!("{root}/{p}"), t);
                    if new != to {
                        return Err(format!("{p} is\n{new}\nnot\n{to}"));
                    }
                }
                let last = j.get("documentChanges").arr().last().cloned().unwrap_or(Json::Null);
                let mv_got = (last.get("kind").str() == Some("rename")).then(|| (last.get("oldUri").str().unwrap_or("").to_string(), last.get("newUri").str().unwrap_or("").to_string()));
                let mv_want = if pat.is_empty() { None } else { mv.map(|(a, b)| (format!("{root}/{a}"), format!("{root}/{b}"))) };
                if mv_got != mv_want {
                    return Err(format!("the file renamed: {mv_got:?}, not {mv_want:?}"));
                }
                (j, *mv)
            }
            (Refused(m), Err(e)) => return has("the refusal", &e, &[m]),
            (Null(m), Ok(j)) if j.is_null() => return if m.is_empty() && !said.is_empty() { Err(format!("a notice: {said}")) } else { has("the notice", &said, &[m]) },
            (_, Ok(j)) => return Err(format!("answered {j}\n{said}")),
            (_, Err(e)) => return Err(format!("refused: {e}")),
        };
        tested()?;
        let before: Vec<String> = programs.iter().map(|p| look(p)).collect();
        for (p, t) in c.files {
            write(&base, p, &changed(&changes, &format!("{root}/{p}"), t))?;
        }
        if let Some((a, b)) = moved {
            std::fs::rename(base.join(a), base.join(b)).map_err(|e| e.to_string())?;
        }
        for (p, was) in programs.iter().zip(before) {
            let mended = c.what == "a file with a library's name";
            if mended == was.starts_with("Some(0)") {
                return Err(format!("{p} before: {was}"));
            }
            let p = match moved {
                Some((a, b)) if a == *p => b,
                _ => p,
            };
            // (A type's, a method's or a module's name is in the IR: the new one is as long.)
            let (now, was) = match tag {
                "device-types" => (look(p).replace(c.new, old), was),
                // (A word the IR has elsewhere too, and of another length: both read as the old, without numbers.)
                "device-tasks" => {
                    let plain = |t: &str| unit::without_numbers(&unit::replace_word(t, c.new, old));
                    (plain(&look(p)), plain(&was))
                }
                _ => (look(p), was),
            };
            if if mended { !now.starts_with("Some(0)") } else { now != was } {
                return Err(format!("{p} gives\n{now}\nnot\n{was}"));
            }
        }
        tested()
    })();
    let _ = s.child.kill();
    let _ = s.child.wait();
    let _ = std::fs::remove_dir_all(&base);
    r.map_err(|e| format!("{}: {e}", c.what))
}

fn all(tag: &str, cases: &[Case]) -> Result<(), String> {
    let bad: Vec<String> = cases.iter().enumerate().filter_map(|(i, c)| run(i, tag, c).err()).collect();
    if bad.is_empty() { Ok(()) } else { Err(bad.join("\n\n")) }
}

const SHAPES: &str = "// The module shapes: `shapes.Rect`.\nuse super.util;\n\npub struct Rect { pub w: i64 }\n\npub enum Kind { Big, Small }\n\npub trait Area {\n    fn area(self) -> i64;\n}\n\nimpl Area for Rect {\n    fn area(self) -> i64 {\n        util.twice(self.w)\n    }\n}\n\npub fn kind(r: *const Rect) -> Kind {\n    if r.w > 3 { Kind.Big } else { Kind.Small }\n}\n";
const MAIN: &str = "use geo.shapes;\nuse geo.shapes.{Rect};\nuse util;\n\nstruct Holder { shapes: i64, r: shapes.Rect }\n\nimpl shapes.Area for Holder {\n    fn area(self) -> i64 {\n        self.shapes + self.r.area()\n    }\n}\n\nfn show<T: shapes.Area>(x: *const T) -> i64 {\n    x.area()\n}\n\nfn main() {\n    // shapes.Rect, in a comment\n    let h = Holder { shapes: 1, r: shapes.Rect { w: 4 } };\n    let k = match shapes.kind(&h.r) {\n        shapes.Kind.Big => \"shapes.Big\",\n        shapes.Kind.Small => \"small\",\n    };\n    print(h.shapes, \" \", show(&h), \" \", k, \" \", util.twice(Rect { w: 1 }.w), \"\\n\");\n}\n";
/// A program with folders: `shapes` by its name, by `super`, by `as`, and a namesake.
const FOLDERS: Files = &[
    ("main.kl", MAIN),
    ("util.kl", "pub fn twice(n: i64) -> i64 {\n    2 * n\n}\n"),
    ("geo/shapes.kl", SHAPES),
    ("t/one.kl", "use super.geo.shapes as sh;\nuse super.util;\n\nfn main() {\n    let r = sh.Rect { w: util.twice(1) };\n    match sh.kind(&r) {\n        sh.Kind.Big => print(\"big\\n\"),\n        sh.Kind.Small => print(\"small\\n\"),\n    }\n}\n"),
    ("t/mod.kl", "use super.geo.shapes;\n\npub fn w(r: *const shapes.Rect) -> i64 {\n    r.w\n}\n"),
    ("net/shapes.kl", "pub fn hello() -> str {\n    \"a net\"\n}\n"),
    ("net/main.kl", "use shapes;\n\nfn main() {\n    print(shapes.hello(), \"\\n\");\n}\n"),
];
const TO_FORMS: Changes = &[
    ("main.kl", &[
        ("use geo.shapes", "use geo.forms"),
        ("r: shapes.Rect", "r: forms.Rect"),
        ("impl shapes.Area", "impl forms.Area"),
        ("T: shapes.Area", "T: forms.Area"),
        ("match shapes.kind", "match forms.kind"),
        ("        shapes.Kind", "        forms.Kind"),
    ]),
    ("t/one.kl", &[("use super.geo.shapes as sh", "use super.geo.forms as sh")]),
    ("t/mod.kl", &[("use super.geo.shapes", "use super.geo.forms"), ("const shapes.Rect", "const forms.Rect")]),
];
const MOVED: Option<(&str, &str)> = Some(("geo/shapes.kl", "geo/forms.kl"));
const PARTS: Files = &[
    ("main.kl", "use calc;\n\nfn main() {\n    print(calc.add(1, 2), \" \", calc.sub(5, 1), \"\\n\");\n}\n"),
    ("calc.kl", "part calc_sub;\npart calc_more;\n\npub fn add(a: i64, b: i64) -> i64 {\n    a + b + zero()\n}\n"),
    ("calc_sub.kl", "part of calc;\n\npub fn sub(a: i64, b: i64) -> i64 {\n    add(a, -b)\n}\n"),
    ("calc_more.kl", "part of calc;\n\nfn zero() -> i64 {\n    0\n}\n"),
];
const TO_SUMS: Changes = &[
    ("main.kl", &[("use calc;", "use sums;"), ("calc.add", "sums.add"), ("calc.sub", "sums.sub")]),
    ("calc_sub.kl", &[("part of calc;", "part of sums;")]),
    ("calc_more.kl", &[("part of calc;", "part of sums;")]),
];

/// F2 on a module, a part and an `as` name.
pub fn files() -> Result<(), String> {
    const CLASH: Files = &[
        ("main.kl", "use util;\nuse text;\nuse other.{thing};\n\nstruct Box2 { n: i64 }\n\nfn helper(count: i64) -> i64 {\n    count\n}\n\nfn main() {\n    let total = helper(1);\n    print(util.one(), total, thing(), Box2 { n: 1 }.n, text.parse_int(\"1\"));\n}\n"),
        ("util.kl", "pub fn one() -> i64 {\n    1\n}\n"),
        ("other.kl", "pub fn thing() -> i64 {\n    2\n}\n"),
        ("free.kl", "use util as u;\n\nfn main() {\n    let one = u.one();\n    print(one);\n}\n"),
    ];
    const WAITS: Files = &[
        ("util.kl", "pub fn one() -> i64 {\n    1\n}\n"),
        ("main.kl", "use util;\n\nfn main() {\n    print(util.one());\n}\n"),
        ("b.kl", "use later;\n\nfn main() {}\n"),
    ];
    const BROKEN: Files = &[
        ("util.kl", "pub fn one() -> i64 {\n    1\n}\n"),
        ("main.kl", "use util;\n\nfn main() {\n    print(util.one(;\n}\n"),
    ];
    const LIB: Files = &[
        ("uart.kl", "pub fn one() -> i64 {\n    1\n}\n"),
        ("a/main.kl", "use super.uart;\n\nfn main() {\n    print(uart.one(), \"\\n\");\n}\n"),
    ];
    const USED_IN_PART: Files = &[
        ("util.kl", "pub fn one() -> i64 {\n    1\n}\n"),
        ("lot.kl", "use util;\n\npart lot_more;\n"),
        ("lot_more.kl", "part of lot;\n\npub fn two() -> i64 {\n    let extra = util.one();\n    extra + 1\n}\n"),
        ("main.kl", "use lot as b;\n\nfn main() {\n    print(b.two(), \"\\n\");\n}\n"),
    ];
    let at = |f, p, d| (f, p, 0, d);
    all("module", &[
        Case { what: "from its `use`", files: FOLDERS, at: at("main.kl", "geo.shapes", 5), new: "forms", want: Done(TO_FORMS, MOVED) },
        Case { what: "from a name before a dot", files: FOLDERS, at: at("main.kl", "shapes.kind", 1), new: "forms", want: Done(TO_FORMS, MOVED) },
        Case { what: "from a type", files: FOLDERS, at: at("t/mod.kl", "shapes.Rect", 0), new: "forms", want: Done(TO_FORMS, MOVED) },
        Case { what: "from a `use` with `as`", files: FOLDERS, at: at("t/one.kl", "geo.shapes", 6), new: "forms", want: Done(TO_FORMS, MOVED) },
        Case { what: "from a `use` with a list", files: FOLDERS, at: at("main.kl", "shapes.{Rect}", 2), new: "forms", want: Done(TO_FORMS, MOVED) },
        Case { what: "a namesake", files: FOLDERS, at: at("net/main.kl", "shapes;", 0), new: "forms", want: Done(&[("net/main.kl", &[("shapes", "forms")])], Some(("net/shapes.kl", "net/forms.kl"))) },
        Case { what: "used by `super` and beside", files: FOLDERS, at: at("geo/shapes.kl", "util.twice", 1), new: "maths", want: Done(&[
            ("main.kl", &[("use util", "use maths"), ("util.twice", "maths.twice")]),
            ("geo/shapes.kl", &[("super.util", "super.maths"), ("util.twice", "maths.twice")]),
            ("t/one.kl", &[("super.util", "super.maths"), ("util.twice", "maths.twice")]),
        ], Some(("util.kl", "maths.kl"))) },
        Case { what: "an `as` name", files: FOLDERS, at: at("t/one.kl", "as sh", 3), new: "geom", want: Done(&[("t/one.kl", &[("as sh", "as geom"), (" sh.", " geom.")])], None) },
        Case { what: "an `as` name from a use", files: FOLDERS, at: at("t/one.kl", "sh.Rect", 1), new: "geom", want: Done(&[("t/one.kl", &[("as sh", "as geom"), (" sh.", " geom.")])], None) },
        Case { what: "a module with parts", files: PARTS, at: at("main.kl", "calc", 0), new: "sums", want: Done(TO_SUMS, Some(("calc.kl", "sums.kl"))) },
        Case { what: "from `part of`", files: PARTS, at: at("calc_sub.kl", "calc", 0), new: "sums", want: Done(TO_SUMS, Some(("calc.kl", "sums.kl"))) },
        Case { what: "a part", files: PARTS, at: at("calc.kl", "calc_sub", 0), new: "calc_minus", want: Done(&[("calc.kl", &[("part calc_sub", "part calc_minus")])], Some(("calc_sub.kl", "calc_minus.kl"))) },
        Case { what: "a library's name, given up", files: LIB, at: at("a/main.kl", "uart", 0), new: "serial", want: Done(&[("a/main.kl", &[("uart", "serial")])], Some(("uart.kl", "serial.kl"))) },
        Case { what: "a file with a library's name", files: &[("uart.kl", "pub fn one() -> i64 {\n    1\n}\n"), ("main.kl", "use uart;\n\nfn main() {\n    print(uart.one(), \"\\n\");\n}\n")], at: at("main.kl", "uart", 0), new: "serial", want: Done(&[("main.kl", &[("uart", "serial")])], Some(("uart.kl", "serial.kl"))) },
        Case { what: "from a part of a module that uses it", files: USED_IN_PART, at: at("lot_more.kl", "util.one", 1), new: "tools", want: Done(&[
            ("lot.kl", &[("use util", "use tools")]),
            ("lot_more.kl", &[("util.one", "tools.one")]),
        ], Some(("util.kl", "tools.kl"))) },
        Case { what: "a name that a part of a module that uses it has", files: USED_IN_PART, at: at("lot.kl", "util", 0), new: "extra", want: Refused("lot_more.kl has a local variable `extra`") },
        // Refusals.
        Case { what: "a file there", files: CLASH, at: at("main.kl", "util", 0), new: "other", want: Refused("there is a file other.kl beside it already") },
        Case { what: "a library's name", files: CLASH, at: at("main.kl", "util", 0), new: "fmt", want: Refused("klc has a library `fmt`") },
        Case { what: "a keyword", files: CLASH, at: at("main.kl", "util", 0), new: "while", want: Refused("`while` is a keyword or a built-in name") },
        Case { what: "`super`", files: CLASH, at: at("main.kl", "util", 0), new: "super", want: Refused("`super` is a keyword") },
        Case { what: "a bound's name", files: CLASH, at: at("main.kl", "util", 0), new: "Ord", want: Refused("`Ord` is a keyword or a built-in name") },
        Case { what: "not a name", files: CLASH, at: at("main.kl", "util", 0), new: "my-util", want: Refused("`my-util` isn't a name a module can have") },
        Case { what: "a path", files: CLASH, at: at("main.kl", "util", 0), new: "geo.util", want: Refused("`geo.util` isn't a name a module can have") },
        Case { what: "a function's name", files: CLASH, at: at("main.kl", "util", 0), new: "helper", want: Refused("in main.kl, `helper` already names the function `helper`") },
        Case { what: "a type's name", files: CLASH, at: at("main.kl", "util", 0), new: "Box2", want: Refused("`Box2` already names the struct `Box2`") },
        Case { what: "a name brought in", files: CLASH, at: at("main.kl", "util", 0), new: "thing", want: Refused("`other.thing`, brought in as `thing`") },
        Case { what: "a local's name", files: CLASH, at: at("main.kl", "util", 0), new: "total", want: Refused("main.kl has a local variable `total`") },
        Case { what: "a parameter's name", files: CLASH, at: at("main.kl", "util", 0), new: "count", want: Refused("main.kl has a parameter `count`") },
        Case { what: "a library", files: CLASH, at: at("main.kl", "text.parse", 0), new: "txt", want: Refused("`text` is one of klc's libraries") },
        Case { what: "an `as` name that a local has", files: CLASH, at: at("free.kl", "as u", 3), new: "one", want: Refused("free.kl has a local variable `one`") },
        Case { what: "a `use` that waits for the name", files: WAITS, at: at("main.kl", "util", 0), new: "later", want: Refused("b.kl names a module `later` already") },
        Case { what: "a name too long for a file", files: CLASH, at: at("main.kl", "util", 0), new: LONG, want: Refused("a file's name has at most 255 letters") },
        Case { what: "a program that doesn't parse", files: BROKEN, at: at("main.kl", "util", 0), new: "tools", want: Refused("main.kl has a syntax error") },
    ])
}

/// The file renamed in the editor's explorer.
pub fn explorer() -> Result<(), String> {
    const LOST: Files = &[("util.kl", "pub fn one() -> i64 {\n    1\n}\n"), ("main.kl", "use util\n\nfn main() {\n    print(util.one());\n}\n")];
    const LOST_FAR: Files = &[("util.kl", "pub fn one() -> i64 {\n    1\n}\n"), ("t/main.kl", "use super.util\n\nfn main() {\n    print(util.one());\n}\n")];
    const QUIET: Files = &[("alone.kl", "pub fn one() -> i64 {\n    1\n}\n"), ("notes.txt", "")];
    let at = |f| (f, "", 0, 0);
    all("explorer", &[
        Case { what: "a module", files: FOLDERS, at: at("geo/shapes.kl"), new: "geo/forms.kl", want: Done(TO_FORMS, MOVED) },
        Case { what: "a module with parts", files: PARTS, at: at("calc.kl"), new: "sums.kl", want: Done(TO_SUMS, Some(("calc.kl", "sums.kl"))) },
        Case { what: "a part", files: PARTS, at: at("calc_sub.kl"), new: "calc_minus.kl", want: Done(&[("calc.kl", &[("part calc_sub", "part calc_minus")])], Some(("calc_sub.kl", "calc_minus.kl"))) },
        Case { what: "a program", files: PARTS, at: at("main.kl"), new: "app-1.kl", want: Null("") },
        Case { what: "a program, beside a file that doesn't parse", files: &[("main.kl", "fn main() {}\n"), ("broken.kl", "fn main( {}\n")], at: at("main.kl"), new: "app.kl", want: Null("") },
        Case { what: "a module nothing uses", files: QUIET, at: at("alone.kl"), new: "fmt.kl", want: Null("") },
        Case { what: "another file", files: QUIET, at: at("notes.txt"), new: "n.txt", want: Null("") },
        Case { what: "the only user's `use` broken", files: LOST, at: at("util.kl"), new: "tools.kl", want: Null("the `use`s of util.kl weren't changed: main.kl mentions `util` and has a syntax error") },
        Case { what: "the only user's `use` broken, a move", files: LOST, at: at("util.kl"), new: "geo/util.kl", want: Null("the `use`s of util.kl weren't changed") },
        Case { what: "the only user's `use` broken, in another folder", files: LOST_FAR, at: at("util.kl"), new: "tools.kl", want: Null("main.kl mentions `util` and has a syntax error") },
        Case { what: "a clash", files: FOLDERS, at: at("util.kl"), new: "fmt.kl", want: Null("the `use`s of util.kl weren't changed: can't rename the module `util` to `fmt`: klc has a library `fmt`") },
        Case { what: "a move", files: FOLDERS, at: at("util.kl"), new: "geo/util.kl", want: Null("only for a new name in the same folder, not for a move") },
        Case { what: "not a .kl file any more", files: FOLDERS, at: at("util.kl"), new: "util.old", want: Null("the `use`s of util.kl weren't changed") },
    ])
}

const DEV: &str = "enum Mode: u8 { Off = 0, On = 1 }\n\ndevice Lamp at 0xF0090000 {\n    reg level : RW u32 @ 0x0;\n    reg status : RW u32 @ 0x8 {\n        ready: bit 0,\n        mode: bits 1..1 as Mode,\n    }\n    interrupt done = 1 ack Lamp.status = 2;\n}\n\ndevice Fan at 0xF00A0000 {\n    reg level : RW u32 @ 0x0;\n}\n";

/// Devices, registers and their fields.
pub fn devices() -> Result<(), String> {
    // A test, not a program, with a Lamp of its own: beside, in another folder, and what may be one.
    const LIB: (&str, &str) = ("lib.kl", "pub fn high() -> bool {\n    Lamp.level > 3\n}\n");
    const USER: (&str, &str) = ("main.kl", "use dev;\nuse lib;\n\nfn main() {\n    print(lib.high());\n}\n");
    const TEST: &str = "use lib;\n\ndevice Lamp at 0xF00B0000 {\n    reg level : RW u32 @ 0x0;\n    reg glow : RW u32 @ 0x8;\n}\n\ndevice Light at 0xF00C0000 {\n    reg level : RW u32 @ 0x0;\n}\n\ntest fn t() {\n    Lamp.level = 9;\n    assert_eq(lib.high(), true);\n}\n";
    const TESTED: Files = &[("dev.kl", DEV), LIB, USER, ("lib_test.kl", TEST)];
    const TESTED_FAR: Files = &[("dev.kl", DEV), LIB, USER, ("t/m.kl", "use super.lib;\n\ndevice Lamp at 0xF00B0000 {\n    reg level : RW u32 @ 0x0;\n}\n\ntest fn t() {\n    assert_eq(lib.high(), false);\n}\n")];
    const TESTED_BY_USE: Files = &[("dev.kl", DEV), LIB, USER, ("dev2.kl", "device Lamp at 0xF00B0000 {\n    reg level : RW u32 @ 0x0;\n}\n"), ("lib_test.kl", "use lib;\nuse dev2;\n\ntest fn t() {\n    assert_eq(lib.high(), false);\n}\n")];
    const OWN_BROKEN: Files = &[("dev.kl", DEV), LIB, USER, ("b.kl", "use lib;\n\ndevice Lamp at 0xF00B0000 {\n    reg level : RW u32 @ 0x0;\n}\n\nfn main( {\n    print(lib.high());\n}\n")];
    const USE_BROKEN: Files = &[("dev.kl", DEV), LIB, USER, ("b.kl", "use lib\n\ndevice Lamp at 0xF00B0000 {\n    reg level : RW u32 @ 0x0;\n}\n\nfn main() {\n    print(lib.high());\n}\n")];
    const COMMENTED: Files = &[("dev.kl", DEV), LIB, USER, ("lib_test.kl", "use lib;\n\ndevice /* the */ Lamp at 0xF00B0000 {\n    reg level : RW u32 @ 0x0;\n}\n\ndevice // the\n    Light at 0xF00C0000 {\n    reg level : RW u32 @ 0x0;\n}\n\ntest fn t() {\n    assert(!lib.high());\n}\n")];
    const UNRELATED: Files = &[("dev.kl", DEV), LIB, USER, ("broken.kl", "// main.kl's lib\nfn main( {}\n")];
    // Tests that have no other Lamp: one uses dev, one can't be built alone.
    const TESTED_SAME: Files = &[("dev.kl", DEV), LIB, ("mid.kl", "use lib;\n\npub fn low() -> bool {\n    !lib.high()\n}\n\ntest fn m() {\n    assert(low());\n}\n"), ("main.kl", "use dev;\nuse mid;\n\nfn main() {\n    print(mid.low());\n}\n"), ("lib_test.kl", "use lib;\nuse dev;\n\ntest fn t() {\n    assert(!lib.high());\n}\n")];
    const D: Files = &[
        ("dev.kl", DEV),
        ("lib.kl", "pub fn high() -> bool {\n    Lamp.level > 3\n}\n"),
        ("main.kl", "use dev;\nuse lib;\nuse board;\n\nfn helper() {}\n\nfn dim(n: u32) {\n    Lamp.level = n;\n    Fan.level = Lamp.level;\n}\n\ninterrupt Lamp.done {\n    Lamp.level = 0;\n}\n\nfn main() {\n    let light: u32 = 1;\n    dim(light);\n    helper();\n    if Lamp.status.ready && lib.high() {\n        Lamp.status.ready = false;\n        wait until Lamp.level == 0;\n    }\n}\n"),
    ];
    // (lib.kl, used by a program with a Lamp of its own.)
    const TWO: Files = &[
        ("dev.kl", DEV),
        ("lib.kl", "pub fn high() -> bool {\n    Lamp.level > 3\n}\n"),
        ("main.kl", "use dev;\nuse lib;\n\nfn main() {\n    print(lib.high());\n}\n"),
        ("other.kl", "use lib;\n\ndevice Lamp at 0xF00B0000 {\n    reg level : RW u32 @ 0x0;\n}\n\nfn main() {\n    print(lib.high());\n}\n"),
    ];
    let at = |f, p, d| (f, p, 0, d);
    const LIGHT: Changes = &[("dev.kl", &[("Lamp", "Light")]), ("lib.kl", &[("Lamp", "Light")]), ("main.kl", &[("Lamp", "Light")])];
    const STATE: Changes = &[("dev.kl", &[("status", "state")]), ("main.kl", &[("status", "state")])];
    all("device", &[
        Case { what: "a device", files: D, at: at("dev.kl", "Lamp", 0), new: "Light", want: Done(LIGHT, None) },
        Case { what: "from a use", files: D, at: at("main.kl", "Lamp.level", 1), new: "Light", want: Done(LIGHT, None) },
        Case { what: "a register", files: D, at: at("dev.kl", "level", 0), new: "glow", want: Done(&[("dev.kl", &[("level : RW u32 @ 0x0;\n    reg status", "glow : RW u32 @ 0x0;\n    reg status")]), ("lib.kl", &[("level", "glow")]), ("main.kl", &[("Lamp.level", "Lamp.glow")])], None) },
        Case { what: "a register an `ack` names", files: D, at: at("main.kl", "status", 0), new: "state", want: Done(STATE, None) },
        Case { what: "a field", files: D, at: at("main.kl", "ready", 0), new: "up", want: Done(&[("dev.kl", &[("ready", "up")]), ("main.kl", &[("ready", "up")])], None) },
        Case { what: "from a handler's header", files: D, at: at("main.kl", "Lamp.done", 1), new: "Light", want: Done(LIGHT, None) },
        Case { what: "from an `ack`'s device", files: D, at: at("dev.kl", "Lamp.status", 1), new: "Light", want: Done(LIGHT, None) },
        Case { what: "from an `ack`'s register", files: D, at: at("dev.kl", "Lamp.status", 6), new: "state", want: Done(STATE, None) },
        Case { what: "tests with the same device", files: TESTED_SAME, at: at("dev.kl", "Lamp", 0), new: "Light", want: Done(&[("dev.kl", &[("Lamp", "Light")]), ("lib.kl", &[("Lamp", "Light")])], None) },
        Case { what: "a test's own device", files: TESTED, at: at("dev.kl", "Lamp", 0), new: "Light", want: Refused("lib.kl names it, and is used by lib_test.kl too, which doesn't use dev.kl") },
        Case { what: "a register of a test's own device", files: TESTED, at: at("dev.kl", "level", 0), new: "glow", want: Refused("lib.kl names it, and is used by lib_test.kl too, which doesn't use dev.kl") },
        Case { what: "a test's own device, in another folder", files: TESTED_FAR, at: at("dev.kl", "Lamp", 0), new: "Light", want: Refused("m.kl too, which doesn't use dev.kl") },
        Case { what: "a test's own device, by a `use`", files: TESTED_BY_USE, at: at("dev.kl", "Lamp", 0), new: "Light", want: Refused("lib.kl names it, and is used by lib_test.kl too, which doesn't use dev.kl") },
        Case { what: "another program that doesn't parse", files: OWN_BROKEN, at: at("dev.kl", "Lamp", 0), new: "Light", want: Refused("b.kl has a syntax error, fix it first") },
        Case { what: "another program, its `use` broken", files: USE_BROKEN, at: at("dev.kl", "Lamp", 0), new: "Light", want: Refused("b.kl has a syntax error, fix it first") },
        Case { what: "a test's own device, a comment in its declaration", files: COMMENTED, at: at("dev.kl", "Lamp", 0), new: "Light", want: Refused("lib.kl names it, and is used by lib_test.kl too, which doesn't use dev.kl") },
        Case { what: "a file that has nothing to do with it and doesn't parse", files: UNRELATED, at: at("dev.kl", "Lamp", 0), new: "Light", want: Done(&[("dev.kl", &[("Lamp", "Light")]), ("lib.kl", &[("Lamp", "Light")])], None) },
        Case { what: "a program's own device, beside a file that doesn't parse", files: &[("main.kl", "device Lamp at 0xF00B0000 {\n    reg level : RW u32 @ 0x0;\n}\n\nfn main() {\n    Lamp.level = 1;\n}\n"), ("broken.kl", "fn main( {}\n")], at: at("main.kl", "Lamp", 0), new: "Light", want: Done(&[("main.kl", &[("Lamp", "Light")])], None) },
        Case { what: "a function, beside a broken file that names the module", files: &[("lib.kl", "pub fn help() {}\n"), ("main.kl", "use lib;\n\nfn main() {\n    lib.help();\n}\n"), ("broken.kl", "use lib\nfn main( {}\n")], at: at("lib.kl", "help", 0), new: "aid", want: Refused("broken.kl mentions `lib` and has a syntax error") },
        Case { what: "a register's clash", files: D, at: at("dev.kl", "level", 0), new: "status", want: Refused("device `Lamp` already has a register `status`") },
        Case { what: "an interrupt's name", files: D, at: at("dev.kl", "level", 0), new: "done", want: Refused("device `Lamp` already has an interrupt `done`") },
        Case { what: "a field's clash", files: D, at: at("dev.kl", "ready", 0), new: "mode", want: Refused("register `Lamp.status` already has a field `mode`") },
        Case { what: "another device", files: D, at: at("dev.kl", "Lamp", 0), new: "Fan", want: Refused("`Fan` already names the device `Fan`") },
        Case { what: "a library's device", files: D, at: at("dev.kl", "Lamp", 0), new: "Board", want: Refused("`Board` already names the device `Board`") },
        Case { what: "a function", files: D, at: at("dev.kl", "Lamp", 0), new: "helper", want: Refused("in main.kl, `helper` already names the function `helper`") },
        Case { what: "a local that would hide it", files: D, at: at("dev.kl", "Lamp", 0), new: "light", want: Refused("the local variable `light` (declared at main.kl:17:9) would hide it") },
        Case { what: "a module's name", files: D, at: at("dev.kl", "Lamp", 0), new: "lib", want: Refused("`lib` already names the module `lib`") },
        Case { what: "another program's device of the name", files: TWO, at: at("dev.kl", "Lamp", 0), new: "Light", want: Refused("lib.kl names it, and is used by other.kl too, which doesn't use dev.kl") },
    ])
}

/// Tasks, and what their waits name: `run`, `wait until`, `wait change`, `wait REG = v` and `wait REG within`;
/// and new names that are words of this syntax. (`run;` starts every task, so no function or task may be `run` there.)
pub fn tasks() -> Result<(), String> {
    const T: Files = &[
        ("dev.kl", "pub device type Led {\n    reg color : RW u8 @ 0x00;\n    reg mode  : RW u8 @ 0x08;\n}\n\ndevice Left: Led at 0xF009_0000;\ndevice Right: Led at 0xF009_0010;\n\ndevice Port at 0xF0A0_0000 {\n    reg tx     : W u8 @ 0x00 when !status.busy;\n    reg rx     : R u8 @ 0x08 consuming when !status.empty;\n    reg status : R u8 @ 0x10 { busy: bit 0, empty: bit 1 }\n    reg count  : RW u32 @ 0x18;\n}\n"),
        ("m.kl", "pub task beat {\n    wait 1 ms;\n}\n\npub fn tock() {}\n"),
        ("main.kl", "use dev;\nuse dev.{Led};\nuse m;\n\nfn help() {}\n\nfn glow(lamp: Led, by: u8) {\n    lamp.color = by;\n    wait 1 ms;\n    lamp.mode = lamp.color;\n}\n\ntask blink {\n    glow(Left, 1);\n    wait until Port.count == 3;\n    let c = wait change Port.status.busy within 5 ms;\n    let d = wait change Port.count from 2;\n    wait Port.tx = 65;\n    let r = wait Port.rx within 2 ms;\n    if c.is_some() && d > 2 && r.is_some() {\n        wait Port.tx = 66;\n    }\n}\n\ntask other {\n    glow(Right, 2);\n    let level = Port.count;\n    wait Port.tx = 67;\n    help();\n    m.tock();\n    wait level ms;\n}\n\nfn both() {\n    run blink, other;\n}\n\nfn main() {\n    both();\n    run other, m.beat;\n    run blink;\n    run;\n}\n"),
    ];
    all("device-tasks", &[
        Case { what: "a device tasks wait for", files: T, at: ("dev.kl", "Port", 0, 0), new: "Gate", want: Done(&[("dev.kl", &[("Port", "Gate")]), ("main.kl", &[("Port", "Gate")])], None) },
        Case { what: "a device, from `wait until`", files: T, at: ("main.kl", "until Port", 0, 6), new: "Gate", want: Done(&[("dev.kl", &[("Port", "Gate")]), ("main.kl", &[("Port", "Gate")])], None) },
        Case { what: "a device, from `wait change`", files: T, at: ("main.kl", "change Port", 0, 7), new: "Gate", want: Done(&[("dev.kl", &[("Port", "Gate")]), ("main.kl", &[("Port", "Gate")])], None) },
        Case { what: "a device, from `wait REG = v`", files: T, at: ("main.kl", "wait Port.tx", 0, 5), new: "Gate", want: Done(&[("dev.kl", &[("Port", "Gate")]), ("main.kl", &[("Port", "Gate")])], None) },
        Case { what: "a device, from `wait REG within`", files: T, at: ("main.kl", "wait Port.rx", 0, 5), new: "Gate", want: Done(&[("dev.kl", &[("Port", "Gate")]), ("main.kl", &[("Port", "Gate")])], None) },
        Case { what: "a register `wait until` reads", files: T, at: ("dev.kl", "count", 0, 0), new: "total", want: Done(&[("dev.kl", &[("count", "total")]), ("main.kl", &[("count", "total")])], None) },
        Case { what: "a register, from `wait change`", files: T, at: ("main.kl", "Port.count from", 0, 5), new: "total", want: Done(&[("dev.kl", &[("count", "total")]), ("main.kl", &[("count", "total")])], None) },
        Case { what: "a register, from `wait REG = v`", files: T, at: ("main.kl", "Port.tx", 1, 5), new: "outb", want: Done(&[("dev.kl", &[("tx", "outb")]), ("main.kl", &[("tx", "outb")])], None) },
        Case { what: "a register, from `wait REG within`", files: T, at: ("main.kl", "Port.rx", 0, 5), new: "inb", want: Done(&[("dev.kl", &[("rx", "inb")]), ("main.kl", &[("rx", "inb")])], None) },
        Case { what: "a register `when` and `wait change` name", files: T, at: ("dev.kl", "status", 0, 0), new: "states", want: Done(&[("dev.kl", &[("status", "states")]), ("main.kl", &[("status", "states")])], None) },
        Case { what: "a field `when` and `wait change` name", files: T, at: ("main.kl", "busy", 0, 0), new: "full", want: Done(&[("dev.kl", &[("busy", "full")]), ("main.kl", &[("busy", "full")])], None) },
        Case { what: "a device a task gives to a function", files: T, at: ("main.kl", "glow(Right", 0, 5), new: "Eastx", want: Done(&[("dev.kl", &[("Right", "Eastx")]), ("main.kl", &[("Right", "Eastx")])], None) },
        Case { what: "a device type of a parameter", files: T, at: ("main.kl", "lamp: Led", 0, 6), new: "Lam", want: Done(&[("dev.kl", &[("Led", "Lam")]), ("main.kl", &[("Led", "Lam")])], None) },
        Case { what: "a parameter of a device type", files: T, at: ("main.kl", "lamp: Led", 0, 0), new: "bulb", want: Done(&[("main.kl", &[("lamp", "bulb")])], None) },
        Case { what: "a type's register, from a parameter", files: T, at: ("main.kl", "lamp.mode", 0, 5), new: "kind", want: Done(&[("dev.kl", &[("mode", "kind")]), ("main.kl", &[("mode", "kind")])], None) },
        Case { what: "a task, and each `run` of it", files: T, at: ("main.kl", "task blink", 0, 5), new: "flash", want: Done(&[("main.kl", &[("blink", "flash")])], None) },
        Case { what: "a task, from a `run`", files: T, at: ("main.kl", "blink, other", 0, 0), new: "flash", want: Done(&[("main.kl", &[("blink", "flash")])], None) },
        Case { what: "a module's task", files: T, at: ("m.kl", "beat", 0, 0), new: "tick", want: Done(&[("m.kl", &[("beat", "tick")]), ("main.kl", &[("beat", "tick")])], None) },
        Case { what: "a module's task, from a `run`", files: T, at: ("main.kl", "m.beat", 0, 2), new: "tick", want: Done(&[("m.kl", &[("beat", "tick")]), ("main.kl", &[("beat", "tick")])], None) },
        Case { what: "a module whose task is run", files: T, at: ("main.kl", "use m;", 0, 4), new: "n", want: Done(&[("main.kl", &[("use m;", "use n;"), ("m.beat", "n.beat"), ("m.tock", "n.tock")])], Some(("m.kl", "n.kl"))) },
        Case { what: "a module, from `run m.beat`", files: T, at: ("main.kl", "m.beat", 0, 0), new: "n", want: Done(&[("main.kl", &[("use m;", "use n;"), ("m.beat", "n.beat"), ("m.tock", "n.tock")])], Some(("m.kl", "n.kl"))) },
        Case { what: "a task named as a function", files: T, at: ("main.kl", "blink", 0, 0), new: "help", want: Refused("`help`") },
        Case { what: "a function named as a task", files: T, at: ("main.kl", "help", 0, 0), new: "blink", want: Refused("`blink`") },
        Case { what: "a device named as a task", files: T, at: ("dev.kl", "Left", 0, 0), new: "blink", want: Refused("`blink`") },
        Case { what: "a task named as a device", files: T, at: ("main.kl", "blink", 0, 0), new: "Port", want: Refused("`Port`") },
        Case { what: "a function named `run`, beside `run;`", files: T, at: ("main.kl", "help", 0, 0), new: "run", want: Refused("`run`") },
        Case { what: "a task named `run`, beside `run;`", files: T, at: ("main.kl", "blink", 0, 0), new: "run", want: Refused("`run`") },
        Case { what: "a local named `ms`", files: T, at: ("main.kl", "level", 0, 0), new: "ms", want: Done(&[("main.kl", &[("level", "ms")])], None) },
        Case { what: "a register named `run`", files: T, at: ("dev.kl", "mode", 0, 0), new: "run", want: Done(&[("dev.kl", &[("mode", "run")]), ("main.kl", &[("mode", "run")])], None) },
        Case { what: "a device named `run`", files: T, at: ("dev.kl", "Left", 0, 0), new: "run", want: Done(&[("dev.kl", &[("Left", "run")]), ("main.kl", &[("Left", "run")])], None) },
        Case { what: "a device named `task`", files: T, at: ("dev.kl", "Left", 0, 0), new: "task", want: Done(&[("dev.kl", &[("Left", "task")]), ("main.kl", &[("Left", "task")])], None) },
        Case { what: "a module named `run`", files: T, at: ("main.kl", "use m;", 0, 4), new: "run", want: Done(&[("main.kl", &[("use m;", "use run;"), ("m.beat", "run.beat"), ("m.tock", "run.tock")])], Some(("m.kl", "run.kl"))) },
        Case { what: "a function named `task`", files: T, at: ("main.kl", "help", 0, 0), new: "task", want: Done(&[("main.kl", &[("help", "task")])], None) },
        Case { what: "a register named `when`", files: T, at: ("dev.kl", "count", 0, 0), new: "when", want: Done(&[("dev.kl", &[("count", "when")]), ("main.kl", &[("count", "when")])], None) },
        Case { what: "a device named `wait`", files: T, at: ("dev.kl", "Port", 0, 0), new: "wait", want: Refused("is a keyword or a built-in name") },
    ])
}

/// Device types and their devices, `when` rules, and the registers a hardware test names (`mock.set`).
pub fn device_types() -> Result<(), String> {
    const LEDS: &str = "/// One light.\npub device type Led {\n    reg color : RW u12 @ 0x00 { r: bits 11..8, g: bits 7..4, b: bits 3..0 }\n    reg mode  : RW u8 @ 0x08;\n}\n\ndevice Left: Led at 0xF009_0000 {\n    interrupt done = 1 ack Left.mode = 2;\n}\ndevice Right: Led at 0xF009_0010;\n\nimpl Led {\n    pub fn red(self) {\n        self.color.r = 15;\n        self.mode = 1;\n    }\n}\n";
    const D: Files = &[
        ("leds.kl", LEDS),
        ("port.kl", "device Port at 0xF0A0_0000 {\n    reg tx     : W u8 @ 0x00 when !status.busy;\n    reg rx     : R u8 @ 0x08 consuming when !status.empty;\n    reg size   : RW u16 @ 0x10 when run & 1 == 0 keeps;\n    reg run    : RW u32 @ 0x18 when !status.busy || run == 0;\n    reg status : R u8 @ 0x20 { busy: bit 0, empty: bit 1 }\n}\n\npub fn send(c: u8) {\n    wait Port.tx = c;\n    let _ = wait Port.rx within 5 ms else { 0 };\n    wait until !Port.status.busy;\n}\n"),
        ("main.kl", "use leds;\nuse leds.{Led};\nuse port;\n\nstruct Two { a: Led, b: leds.Led }\n\nfn show(led: Led) {\n    led.color.g = 2;\n    led.red();\n}\n\ninterrupt Left.done {\n}\n\nfn main() {\n    show(Left);\n    Left.color = 0;\n    let t = Two { a: Left, b: Right };\n    t.a.color.b = 1;\n    let all = [Left, Right];\n    for l in all {\n        l.color = 3;\n    }\n    port.send(1);\n}\n"),
        ("lamp_test.kl", "use mock;\nuse leds;\nuse leds.{Led};\n\nfn prog() {\n    loop {\n        Left.color = 5;\n        wait 1 ms;\n    }\n}\n\ntest fn t() {\n    mock.start(prog);\n    mock.set(Right.color.r, 1);\n    mock.run_for(5 ms);\n    assert_eq(mock.last(Left.color), Some(5));\n    mock.after(2 ms, || mock.set(Right.color, 0));\n}\n"),
    ];
    // (lib.kl names a device, `Left`: lib_test.kl's is another, of another type.)
    const OWN: Files = &[
        ("leds.kl", LEDS),
        ("lib.kl", "pub fn dark() -> bool {\n    Left.color == 0\n}\n"),
        ("main.kl", "use leds;\nuse lib;\n\nfn main() {\n    print(lib.dark());\n}\n"),
        ("lib_test.kl", "use lib;\n\ndevice type Bulb {\n    reg color : RW u8 @ 0x00;\n    reg shade : RW u8 @ 0x08;\n}\n\ndevice Left: Bulb at 0xF009_0100;\n\ntest fn t() {\n    Left.color = 1;\n    assert(!lib.dark());\n}\n"),
    ];
    // (The words of a device type's declaration, as names: the editor review's T1.)
    const TYPE: &str = "device type Led {\n    reg color : RW u8 @ 0x00 when !stat.busy keeps { lo: bits 3..0 }\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n}\n\ndevice Left: Led at 0xF0A0_0000;\n";
    const W: Files = &[("leds.kl", TYPE), ("main.kl", "use leds;\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2));\n}\n")];
    const WBIT: Files = &[("leds.kl", TYPE), ("main.kl", "use leds;\n\nfn bit(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = bit(1) as u8;\n    print(bit(2));\n}\n")];
    const WWHEN: Files = &[("leds.kl", TYPE), ("main.kl", "use leds;\n\nfn when(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = when(1) as u8;\n    print(when(2));\n}\n")];
    const WTYPE: Files = &[("leds.kl", TYPE), ("main.kl", "use leds;\n\nfn type(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = type(1) as u8;\n    print(type(2));\n}\n")];
    const PLAIN: Files = &[("m.kl", "pub enum Mode: u8 { Off = 0, On = 1 }\n"), ("main.kl", "use m;\n\ndevice Left at 0xF0A0_0000 {\n    reg color : RW u8 @ 0x00 when !stat.busy keeps { lo: bits 1..0 as m.Mode }\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n}\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2));\n}\n")];
    let at = |f, p, d| (f, p, 0, d);
    const LED: Changes = &[("leds.kl", &[("Led", "Lam")]), ("main.kl", &[("Led", "Lam")]), ("lamp_test.kl", &[("Led", "Lam")])];
    const LEFT: Changes = &[("leds.kl", &[("Left", "West")]), ("main.kl", &[("Left", "West")]), ("lamp_test.kl", &[("Left", "West")])];
    const COLOR: Changes = &[("leds.kl", &[("color", "shade")]), ("main.kl", &[("color", "shade")]), ("lamp_test.kl", &[("color", "shade")])];
    all("device-types", &[
        Case { what: "a device type", files: D, at: at("leds.kl", "Led", 0), new: "Lam", want: Done(LED, None) },
        Case { what: "a device type, from a use", files: D, at: at("main.kl", "Led)", 0), new: "Lam", want: Done(LED, None) },
        Case { what: "a device of a type", files: D, at: at("leds.kl", "Left", 0), new: "West", want: Done(LEFT, None) },
        Case { what: "a device as a value", files: D, at: at("main.kl", "Left)", 0), new: "West", want: Done(LEFT, None) },
        Case { what: "a device a test names", files: D, at: at("lamp_test.kl", "Left", 0), new: "West", want: Done(LEFT, None) },
        Case { what: "a type's register", files: D, at: at("leds.kl", "color", 0), new: "shade", want: Done(COLOR, None) },
        Case { what: "a type's register, from a value", files: D, at: at("main.kl", "led.color", 4), new: "shade", want: Done(COLOR, None) },
        Case { what: "a type's register, from `mock.set`", files: D, at: at("lamp_test.kl", "Right.color", 6), new: "shade", want: Done(COLOR, None) },
        Case { what: "a type's register an `ack` names", files: D, at: at("leds.kl", "Left.mode", 5), new: "kind", want: Done(&[("leds.kl", &[("mode", "kind")])], None) },
        Case { what: "a type's method", files: D, at: at("main.kl", "led.red", 4), new: "rud", want: Done(&[("leds.kl", &[("fn red", "fn rud")]), ("main.kl", &[("led.red", "led.rud")])], None) },
        Case { what: "a type's module", files: D, at: at("main.kl", "leds", 0), new: "lite", want: Done(&[("main.kl", &[("leds", "lite")]), ("lamp_test.kl", &[("leds", "lite")])], Some(("leds.kl", "lite.kl"))) },
        Case { what: "a register a rule names", files: D, at: at("port.kl", "status", 0), new: "states", want: Done(&[("port.kl", &[("status", "states")])], None) },
        Case { what: "a field a rule names", files: D, at: at("port.kl", "busy", 0), new: "full", want: Done(&[("port.kl", &[("busy", "full")])], None) },
        Case { what: "a register, from a rule", files: D, at: at("port.kl", "run & 1", 0), new: "go", want: Done(&[("port.kl", &[("run", "go")])], None) },
        Case { what: "a device waited for", files: D, at: at("port.kl", "wait Port.tx", 5), new: "Gate", want: Done(&[("port.kl", &[("Port", "Gate")])], None) },
        Case { what: "a type's register's clash", files: D, at: at("leds.kl", "color", 0), new: "mode", want: Refused("device type `Led` already has a register `mode`") },
        Case { what: "a register named as a method", files: D, at: at("leds.kl", "color", 0), new: "red", want: Refused("`leds.Led` has a register `red`, so it can't have a method of that name") },
        Case { what: "a device named as its type", files: D, at: at("leds.kl", "Left", 0), new: "Led", want: Refused("`Led` already names") },
        Case { what: "a type named as a device", files: D, at: at("leds.kl", "Led", 0), new: "Right", want: Refused("`Right` is a device, and devices are seen in every module") },
        Case { what: "a type's register, a test's own device", files: OWN, at: at("leds.kl", "color", 0), new: "shade", want: Refused("lib.kl names it, and is used by lib_test.kl too, which doesn't use leds.kl") },
        Case { what: "a device of a type, a test's own device", files: OWN, at: at("leds.kl", "Left", 0), new: "West", want: Refused("lib.kl names it, and is used by lib_test.kl too, which doesn't use leds.kl") },
    ])?;
    // (Beside an error in the declaration: a name klc didn't check there isn't passed over.)
    all("device-types", &[
        Case { what: "a rule's unknown field of a device", files: &[("main.kl", "device Left at 0xF0A0_0000 {\n    reg color : RW u8 @ 0x00 when !stat.nope;\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n}\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2), Left.stat.busy);\n}\n")], at: at("main.kl", "stat  :", 0), new: "state", want: Refused("`stat` at main.kl:2:36 isn't checked because of an error at main.kl:2:41") },
        Case { what: "a rule that isn't one of a device", files: &[("main.kl", "device Left at 0xF0A0_0000 {\n    reg color : RW u8 @ 0x00 when stat + 1;\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n}\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2), Left.stat.busy);\n}\n")], at: at("main.kl", "stat  :", 0), new: "state", want: Refused("`stat` at main.kl:2:35 isn't checked because of an error at main.kl:2:35") },
        Case { what: "a constant in a rule of a device", files: &[("main.kl", "let BSY: u8 = 1;\n\ndevice Left at 0xF0A0_0000 {\n    reg color : RW u8 @ 0x00 when stat & BSY == 0;\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n}\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2), Left.stat.busy);\n}\n")], at: at("main.kl", "BSY", 0), new: "BZY", want: Refused("`BSY` at main.kl:4:42 isn't checked because of an error at main.kl:4:35") },
        Case { what: "to a name in a wrong rule of a device", files: &[("main.kl", "device Left at 0xF0A0_0000 {\n    reg color : RW u8 @ 0x00 when !stat.nope;\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n}\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2), Left.stat.busy);\n}\n")], at: at("main.kl", "mask", 0), new: "nope", want: Refused("`nope` at main.kl:2:41 isn't checked because of an error at main.kl:2:41") },
        Case { what: "the type of a register declared twice of a device", files: &[("main.kl", "enum Mode: u8 { Off = 0, On = 1 }\n\ndevice Left at 0xF0A0_0000 {\n    reg color : RW u8 @ 0x00 when !stat.busy;\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n    reg md    : RW u8 @ 0x10 { m: bits 1..0 as Mode }\n    reg md    : RW u8 @ 0x18 { m: bits 1..0 as Mode }\n}\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2), Left.stat.busy);\n}\n")], at: at("main.kl", "Mode", 0), new: "Mood", want: Refused("isn't checked because of an error at") },
        Case { what: "a rule's unknown field of a device type", files: &[("main.kl", "device type Led {\n    reg color : RW u8 @ 0x00 when !stat.nope;\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n}\n\ndevice Left: Led at 0xF0A0_0000;\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2), Left.stat.busy);\n}\n")], at: at("main.kl", "stat  :", 0), new: "state", want: Refused("`stat` at main.kl:2:36 isn't checked because of an error at main.kl:2:41") },
        Case { what: "a rule that isn't one of a device type", files: &[("main.kl", "device type Led {\n    reg color : RW u8 @ 0x00 when stat + 1;\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n}\n\ndevice Left: Led at 0xF0A0_0000;\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2), Left.stat.busy);\n}\n")], at: at("main.kl", "stat  :", 0), new: "state", want: Refused("`stat` at main.kl:2:35 isn't checked because of an error at main.kl:2:35") },
        Case { what: "a constant in a rule of a device type", files: &[("main.kl", "let BSY: u8 = 1;\n\ndevice type Led {\n    reg color : RW u8 @ 0x00 when stat & BSY == 0;\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n}\n\ndevice Left: Led at 0xF0A0_0000;\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2), Left.stat.busy);\n}\n")], at: at("main.kl", "BSY", 0), new: "BZY", want: Refused("`BSY` at main.kl:4:42 isn't checked because of an error at main.kl:4:35") },
        Case { what: "to a name in a wrong rule of a device type", files: &[("main.kl", "device type Led {\n    reg color : RW u8 @ 0x00 when !stat.nope;\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n}\n\ndevice Left: Led at 0xF0A0_0000;\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2), Left.stat.busy);\n}\n")], at: at("main.kl", "mask", 0), new: "nope", want: Refused("`nope` at main.kl:2:41 isn't checked because of an error at main.kl:2:41") },
        Case { what: "the type of a register declared twice of a device type", files: &[("main.kl", "enum Mode: u8 { Off = 0, On = 1 }\n\ndevice type Led {\n    reg color : RW u8 @ 0x00 when !stat.busy;\n    reg stat  : R u8 @ 0x08 { busy: bit 0 }\n    reg md    : RW u8 @ 0x10 { m: bits 1..0 as Mode }\n    reg md    : RW u8 @ 0x18 { m: bits 1..0 as Mode }\n}\n\ndevice Left: Led at 0xF0A0_0000;\n\nfn mask(n: i64) -> i64 {\n    1 << n\n}\n\nfn main() {\n    wait Left.color = mask(1) as u8;\n    print(mask(2), Left.stat.busy);\n}\n")], at: at("main.kl", "Mode", 0), new: "Mood", want: Refused("isn't checked because of an error at") },
    ])?;
    // (Words the IR has elsewhere too, `type`: compared as the tasks' are.)
    all("device-tasks", &[
        Case { what: "a type's register named `when`", files: W, at: ("leds.kl", "color", 0, 0), new: "when", want: Done(&[("leds.kl", &[("color", "when")]), ("main.kl", &[("color", "when")])], None) },
        Case { what: "a function named `bit`, beside a device type", files: W, at: ("main.kl", "mask", 0, 0), new: "bit", want: Done(&[("main.kl", &[("mask", "bit")])], None) },
        Case { what: "a function named `bits`, beside a device type", files: W, at: ("main.kl", "mask", 0, 0), new: "bits", want: Done(&[("main.kl", &[("mask", "bits")])], None) },
        Case { what: "a function named `when`, beside a device type", files: W, at: ("main.kl", "mask", 0, 0), new: "when", want: Done(&[("main.kl", &[("mask", "when")])], None) },
        Case { what: "a function named `type`, beside a device type", files: W, at: ("main.kl", "mask", 0, 0), new: "type", want: Done(&[("main.kl", &[("mask", "type")])], None) },
        Case { what: "a function named `keeps`, beside a device type", files: W, at: ("main.kl", "mask", 0, 0), new: "keeps", want: Done(&[("main.kl", &[("mask", "keeps")])], None) },
        Case { what: "a function `bit` renamed, beside a device type", files: WBIT, at: ("main.kl", "fn bit", 0, 3), new: "mask", want: Done(&[("main.kl", &[("bit", "mask")])], None) },
        Case { what: "a function `when` renamed, beside a device type", files: WWHEN, at: ("main.kl", "fn when", 0, 3), new: "mask", want: Done(&[("main.kl", &[("when", "mask")])], None) },
        Case { what: "a function `type` renamed, beside a device type", files: WTYPE, at: ("main.kl", "fn type", 0, 3), new: "mask", want: Done(&[("main.kl", &[("type", "mask")])], None) },
        Case { what: "the type of a field, from another module", files: PLAIN, at: ("m.kl", "Mode", 0, 0), new: "Mood", want: Done(&[("m.kl", &[("Mode", "Mood")]), ("main.kl", &[("Mode", "Mood")])], None) },
        Case { what: "a function named `bit`, beside a device", files: PLAIN, at: ("main.kl", "mask", 0, 0), new: "bit", want: Done(&[("main.kl", &[("mask", "bit")])], None) },
        Case { what: "a function named `bits`, beside a device", files: PLAIN, at: ("main.kl", "mask", 0, 0), new: "bits", want: Done(&[("main.kl", &[("mask", "bits")])], None) },
        Case { what: "a function named `when`, beside a device", files: PLAIN, at: ("main.kl", "mask", 0, 0), new: "when", want: Done(&[("main.kl", &[("mask", "when")])], None) },
        Case { what: "a function named `keeps`, beside a device", files: PLAIN, at: ("main.kl", "mask", 0, 0), new: "keeps", want: Done(&[("main.kl", &[("mask", "keeps")])], None) },
    ])
}

/// What a project that can't be written as text has: users that aren't UTF-8, more files than klc reads,
/// a link to nothing at the new name, and an example that names its module.
pub fn doubts() -> Result<(), String> {
    let util = "/// One.\n/// ```kl\n/// use util;\n/// ```\npub fn one() -> i64 {\n    1\n}\n";
    let main = b"use util;\n\nfn main() {\n    print(util.one());\n}\n// \xff\n".to_vec();
    let far = b"use super.util;\n\nfn main() {\n    print(util.one());\n}\n// \xff\n".to_vec();
    for (i, (what, user, want)) in [("beside", Some(("main.kl", main)), "main.kl mentions `util` and isn't UTF-8 text"), ("far", Some(("t/main.kl", far)), "main.kl mentions `util` and isn't UTF-8 text"), ("many", None, "has more than 10000 .kl files"), ("link", Some(("main.kl", b"use util;\n\nfn main() {}\n".to_vec())), "")].into_iter().enumerate() {
        // (A folder of its own: `folders_apart` reads the folders beside its own.)
        let base = std::env::temp_dir().join(format!("kl-lsp-doubts-{}-{i}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join(".git")).map_err(|e| e.to_string())?;
        write(&base, "util.kl", util)?;
        if let Some((p, t)) = &user {
            let f = base.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).and_then(|()| std::fs::write(&f, t)).map_err(|e| e.to_string())?;
        } else {
            for d in 0..101 {
                std::fs::create_dir_all(base.join(format!("d{d}"))).map_err(|e| e.to_string())?;
                for k in 0..100 {
                    std::fs::write(base.join(format!("d{d}/f{k}.kl")), "").map_err(|e| e.to_string())?;
                }
            }
        }
        let root = format!("file://{}", base.display());
        let u = format!("{root}/util.kl");
        let mut s = Session::start();
        let r = (|| {
            s.request(1, "initialize", &format!(r#"{{"processId":null,"capabilities":{{"workspace":{FULL}}},"rootUri":{}}}"#, q(&root)))?;
            if want.is_empty() {
                std::os::unix::fs::symlink("nowhere", base.join("tools.kl")).map_err(|e| e.to_string())?;
                let m = format!("{root}/main.kl");
                open(&mut s, &m, "use util;\n\nfn main() {}\n");
                let e = result(s.request(2, "textDocument/rename", &rename_at(&m, (0, 5), "tools"))).err().unwrap_or_default();
                has("a link to nothing", &e, &["there is a file tools.kl beside it already"])?;
                result(s.request(3, "textDocument/rename", &rename_at(&m, (0, 5), "maths")))?;
                let said = s.notes.join("\n");
                return has("an example", &said, &["an example in the doc comments of util.kl names `util` (line 3)"]);
            }
            for to in ["tools.kl", "geo/util.kl"] {
                s.notes.clear();
                let j = result(s.request(2, "workspace/willRenameFiles", &format!(r#"{{"files":[{{"oldUri":{},"newUri":{}}}]}}"#, q(&u), q(&format!("{root}/{to}")))))?;
                let said: String = s.notes.iter().filter(|m| m.contains("window/showMessage")).cloned().collect();
                has(what, &j.to_string(), &["null"])?;
                has(what, &said, &["the `use`s of util.kl weren't changed: ", if to == "tools.kl" { want } else { "not for a move" }])?;
            }
            Ok(())
        })();
        let _ = s.child.kill();
        let _ = s.child.wait();
        let _ = std::fs::remove_dir_all(&base);
        r.map_err(|e: String| format!("{what}: {e}"))?;
    }
    Ok(())
}

/// What a client that can't rename files is told, and what this one can.
pub fn clients() -> Result<(), String> {
    let base = std::env::temp_dir().join(format!("kl-lsp-client-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let main = "use util as u;\n\nfn main() {\n    print(u.one());\n}\n";
    let util = "pub fn one() -> i64 {\n    1\n}\n";
    std::fs::create_dir_all(base.join(".git")).map_err(|e| e.to_string())?;
    write(&base, "main.kl", main)?;
    write(&base, "util.kl", util)?;
    let root = format!("file://{}", base.display());
    let r = (|| {
        for full in [false, true] {
            let mut s = Session::start();
            let caps = if full { FULL } else { r#"{"workspaceEdit":{"documentChanges":true}}"# };
            let i = s.request(1, "initialize", &format!(r#"{{"processId":null,"capabilities":{{"workspace":{caps}}},"rootUri":{}}}"#, q(&root)))?;
            let u = format!("{root}/main.kl");
            open(&mut s, &u, main);
            let p = pos(main, "util", 0, 0);
            let prep = result(s.request(2, "textDocument/prepareRename", &super::at(&u, p)));
            let ren = result(s.request(3, "textDocument/rename", &rename_at(&u, p, "tools")));
            let alias = result(s.request(4, "textDocument/rename", &rename_at(&u, pos(main, "u;", 0, 0), "t")))?;
            // (An unsaved text of util.kl's: the names in it are the ones that count.)
            open(&mut s, &format!("{root}/util.kl"), "use fresh;\n\npub fn one() -> i64 {\n    fresh.one()\n}\n");
            open(&mut s, &format!("{root}/fresh.kl"), util);
            let unsaved = result(s.request(5, "textDocument/rename", &rename_at(&format!("{root}/util.kl"), (0, 5), "stale")));
            let _ = s.child.kill();
            let _ = s.child.wait();
            has("an `as` name, whatever the client", &alias.to_string(), &["\"newText\":\"t\""])?;
            if full {
                has("willRename offered", &i, &["\"willRename\":{\"filters\"", "**/*.kl"])?;
                has("prepareRename", &prep?.to_string(), &["\"placeholder\":\"util\""])?;
                has("rename", &ren?.to_string(), &["\"kind\":\"rename\"", "/tools.kl"])?;
                has("a file never saved", &unsaved.err().unwrap_or_default(), &["fresh.kl isn't on the disk yet"])?;
            } else {
                lacks("willRename not offered", &i, &["willRename"])?;
                has("prepareRename's refusal", &prep.err().unwrap_or_default(), &["this editor doesn't say that it can do that"])?;
                has("the refusal", &ren.err().unwrap_or_default(), &["this editor doesn't say that it can do that"])?;
            }
        }
        // A link to the module's file.
        std::os::unix::fs::symlink("util.kl", base.join("lnk.kl")).map_err(|e| e.to_string())?;
        write(&base, "main.kl", "use lnk;\n\nfn main() {\n    print(lnk.one());\n}\n")?;
        write(&base, "two.kl", main)?;
        let mut s = Session::start();
        s.request(1, "initialize", &format!(r#"{{"processId":null,"capabilities":{{"workspace":{FULL}}},"rootUri":{}}}"#, q(&root)))?;
        let u = format!("{root}/two.kl");
        open(&mut s, &u, main);
        let by_link = result(s.request(2, "textDocument/rename", &rename_at(&u, (0, 5), "tools")));
        let _ = s.child.kill();
        let _ = s.child.wait();
        has("used through a link", &by_link.err().unwrap_or_default(), &["main.kl:1:5 uses it through a link"])
    })();
    let _ = std::fs::remove_dir_all(&base);
    r
}
