//! The language server on trait code: the fixes of milestone W's tools
//! review (tests/lsp/traits_review_c/main.kl and geo.kl): what answers a
//! trait method's call and an operation (`==`, `<`, `print`, `drop`) in
//! hover, go to definition, go to implementation and references; a
//! trait's declaration in its hover; bounds by name; completion of a
//! trait's, a type parameter's and a type's trait functions, of the
//! prelude's methods on any type, of a `Formatter`'s, of traits after
//! `impl `, in `#[derive(` and after `trait X:`, and of an `impl`'s missing
//! methods; signature help on a trait's method; the outline and workspace
//! symbols; rename of a trait's method and of a trait brought in by
//! `use m.{T}`; the missing methods' quick fix in another module's words;
//! klc's `cmp` kept apart from a program's own `cmp.kl`.

use super::*;

/// A Location starting at (`l`, `c`).
fn at_pos(p: (usize, usize)) -> String {
    format!(r#""start":{{"line":{},"character":{}}}"#, p.0, p.1)
}

pub(super) fn traits_review_c(s: &mut Session) -> Result<(), String> {
    let dir = crate::repo().join("tests/lsp/traits_review_c");
    let text = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let uri = format!("file://{}", dir.join("main.kl").display());
    let guri = format!("file://{}", dir.join("geo.kl").display());
    open(s, &uri, &text);
    let d = s.latest_diagnostics(&uri)?;
    has("diagnostics of the traits program", &d, &[r#""diagnostics":[]"#])?;
    let hover = |s: &mut Session, id: u32, pat: &str, nth: usize, delta: usize| s.request(id, "textDocument/hover", &at(&uri, pos(&text, pat, nth, delta)));

    // Hover: a trait's declaration, what answers a call, bounds by name,
    // no `$cmp`, no `Self = Self`, `Self` in a trait, the operations.
    let h = hover(s, 2000, "trait Shape", 0, 7)?;
    has("hover on a trait: its methods", &h, &["trait Shape {", "fn area(self) -> i64;", "fn twice(self) -> i64 { ... }", "fn scale(self, k: i64, j: i64) -> i64 { ... }", "Something with an area."])?;
    let h = hover(s, 2001, "trait Named", 0, 7)?;
    has("hover on a trait with a supertrait", &h, &["trait Named: Shape {", "fn name(self) -> str;"])?;
    let h = hover(s, 2002, "s.area()", 0, 3)?;
    has("hover on a call: the impl answering it", &h, &["fn Square.area(self) -> i64", "method of trait `Shape`, answered here by `impl Shape for Square`"])?;
    let h = hover(s, 2003, "r.twice()", 0, 3)?;
    has("hover on a call of a provided method", &h, &["answered here by the trait's provided body"])?;
    let h = hover(s, 2004, "x.twice()", 0, 3)?;
    has("hover on a call in generic code", &h, &["answered by the implementation of each type `T` is made for"])?;
    let h = hover(s, 2005, "s.cmp(&z)", 0, 3)?;
    has("hover on a derived method", &h, &["derived here (`#[derive(Ord)]` on `Square`)", "cmp.Ordering"])?;
    lacks("hover on a derived method", &h, &["$cmp"])?;
    let h = hover(s, 2006, "let o = ", 0, 4)?;
    has("hover on an Ordering", &h, &["let o: cmp.Ordering"])?;
    lacks("hover on an Ordering", &h, &["$cmp"])?;
    let h = hover(s, 2007, "fn total", 0, 3)?;
    has("hover: a program's trait as a bound", &h, &["fn total<T: Named>(x: *const T) -> i64"])?;
    lacks("hover: a program's trait as a bound", &h, &["?"])?;
    let h = hover(s, 2008, "T: Shape + PartialEq", 0, 0)?;
    has("hover on a type parameter", &h, &["T: Shape + PartialEq"])?;
    let h = hover(s, 2009, "Shape + PartialEq", 0, 9)?;
    has("hover on a prelude trait: its declaration", &h, &["trait PartialEq {", "fn ne(self, other: *const Self) -> bool { ... }"])?;
    let h = hover(s, 2010, "self.area() * 2", 0, 6)?;
    lacks("hover in a provided body", &h, &["Self = Self"])?;
    let h = hover(s, 2011, "fn zero() -> Self;", 0, 14)?;
    has("hover on `Self` in a trait", &h, &["Self: Zero"])?;
    let h = hover(s, 2012, "r == r", 0, 2)?;
    has("hover on `==`", &h, &["fn Rect.eq(self, other: *const Rect) -> bool", "`==` on `Rect` calls `eq` of `impl PartialEq for Rect`"])?;
    let h = hover(s, 2013, "s < s", 0, 2)?;
    has("hover on a derived `<`", &h, &["`<` on `Square`: klc's code, from `#[derive(PartialOrd)]` on `Square`"])?;
    let h = hover(s, 2014, "print(r == r", 0, 1)?;
    has("hover on `print`", &h, &["`print` on `Rect` calls `fmt` of `impl Display for Rect`", "fn print(values...)"])?;
    let h = hover(s, 2015, "drop(h)", 0, 1)?;
    has("hover on `drop`", &h, &["`drop` on `Holder` calls `drop` of `impl Drop for Holder`"])?;

    // Go to definition: an operation to its implementation, a call with a
    // known `Self` to the impl's method, a prelude trait to klc's copy.
    let def = |s: &mut Session, id: u32, pat: &str, nth: usize, delta: usize| s.request(id, "textDocument/definition", &at(&uri, pos(&text, pat, nth, delta)));
    let eq_at = pos(&text, "fn eq(self", 0, 3);
    let fmt_at = pos(&text, "fn fmt(self", 0, 3);
    let drop_at = pos(&text, "fn drop(var self)", 0, 3);
    let derive_at = pos(&text, "PartialOrd, Ord)]", 0, 0);
    let rect_area = pos(&text, "fn area(self) -> i64 {", 1, 3);
    let sq_area = pos(&text, "fn area(self) -> i64 {", 0, 3);
    has("definition of `==`", &def(s, 2020, "r == r", 0, 2)?, &[&at_pos(eq_at)])?;
    has("definition of a derived `<`", &def(s, 2021, "s < s", 0, 2)?, &[&at_pos(derive_at)])?;
    has("definition of `print`", &def(s, 2022, "print(r == r", 0, 1)?, &[&at_pos(fmt_at)])?;
    has("definition of `drop`", &def(s, 2023, "drop(h)", 0, 1)?, &[&at_pos(drop_at)])?;
    has("definition of `Shape.area(&r)`", &def(s, 2024, "Shape.area(&r)", 0, 7)?, &[&at_pos(rect_area)])?;
    has("definition of `Zero.zero()`", &def(s, 2025, "Zero.zero()", 0, 6)?, &[&at_pos(pos(&text, "fn zero() -> Self {", 0, 3))])?;
    has("definition of a prelude trait", &def(s, 2026, "Shape + PartialEq", 0, 9)?, &["klc/lib/", "/prelude.kl"])?;

    // Go to implementation.
    let imp = |s: &mut Session, id: u32, pat: &str, nth: usize, delta: usize| s.request(id, "textDocument/implementation", &at(&uri, pos(&text, pat, nth, delta)));
    let i = imp(s, 2030, "trait Shape", 0, 7)?;
    has("implementations of a trait", &i, &[&at_pos(pos(&text, "Shape for Square", 0, 0)), &at_pos(pos(&text, "Shape for Rect", 0, 0))])?;
    let i = imp(s, 2031, "s.area()", 0, 3)?;
    has("implementation at a call on a known type", &i, &[&at_pos(sq_area)])?;
    lacks("implementation at a call on a known type", &i, &[&at_pos(rect_area)])?;
    let i = imp(s, 2032, "fn area(self) -> i64 {", 0, 3)?;
    has("implementation from an impl's method: the trait's", &i, &[&at_pos(pos(&text, "fn area(self) -> i64;", 0, 3))])?;
    let i = imp(s, 2033, "fn area(self) -> i64;", 0, 3)?;
    has("implementations of a trait's method", &i, &[&at_pos(sq_area), &at_pos(rect_area)])?;
    let i = imp(s, 2034, "s.cmp(&z)", 0, 3)?;
    has("implementation of a derived method: the derive", &i, &[&at_pos(pos(&text, "Ord)]", 0, 0))])?;

    // References: the operations running an implementation, a trait's
    // `use m.{T}` entry, nothing of klc's prelude for a prelude bound.
    let refs = |s: &mut Session, id: u32, pat: &str, nth: usize, delta: usize| s.request(id, "textDocument/references", &at(&uri, pos(&text, pat, nth, delta)));
    has("references of an impl's `eq`: the `==`", &refs(s, 2040, "fn eq(self", 0, 3)?, &[&at_pos(pos(&text, "== r,", 0, 0))])?;
    has("references of an impl's `fmt`: the `print`", &refs(s, 2041, "fn fmt(self", 0, 3)?, &[&at_pos(pos(&text, "print(r == r", 0, 0))])?;
    has("references of a trait brought in by `use m.{T}`", &refs(s, 2042, "Perim}", 0, 0)?, &[&at_pos(pos(&text, "Perim}", 0, 0)), &guri])?;
    lacks("references of a prelude bound", &refs(s, 2043, "Shape + PartialEq", 0, 9)?, &["prelude.kl"])?;

    // Signature help on a trait's method called with `.`: the receiver
    // isn't a parameter.
    let sh = result(s.request(2050, "textDocument/signatureHelp", &at(&uri, pos(&text, "s.scale(1, 2)", 0, 11))))?;
    has("signature help on a trait's method", &sig_label(&sh), &["[j: i64]"])?;

    // The outline: a trait's and an `impl`'s methods under them only.
    let o = s.request(2051, "textDocument/documentSymbol", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)))?;
    has("the outline", &o, &[r#""name":"impl Shape for Square""#, r#""name":"area","kind":6"#, r#""detail":"fn(self) -> i64""#, r#""detail":"trait: Shape""#])?;
    lacks("the outline", &o, &["impl#", r#""name":"Shape.area""#])?;
    let w = s.request(2052, "workspace/symbol", r#"{"query":"Shape"}"#)?;
    has("workspace symbols: traits", &w, &[r#""name":"Shape","kind":11"#])?;
    let w = s.request(2053, "workspace/symbol", r#"{"query":"Perim"}"#)?;
    has("workspace symbols: a module's trait", &w, &[r#""name":"geo.Perim","kind":11"#])?;

    // Completion.
    let complete = |s: &mut Session, id: u32, version: &mut u32, typed: &str, pat: &str, delta: usize| -> Result<String, String> {
        *version += 1;
        change(s, &uri, *version, typed);
        s.request(id, "textDocument/completion", &at(&uri, pos(typed, pat, 0, delta)))
    };
    let mut v = 1;
    let c = complete(s, 2060, &mut v, &text.replace("    x.twice() + x.area()", "    x.\n    x.twice() + x.area()"), "    x.\n", 6)?;
    has("completion on a bounded type parameter (with supertraits)", &c, &[r#""label":"area""#, r#""label":"twice""#, r#""label":"scale""#, r#""label":"name""#])?;
    let c = complete(s, 2061, &mut v, &text.replace("    var h = ", "    p.\n    var h = "), "    p.\n", 6)?;
    has("completion of the prelude's methods on a struct", &c, &[r#""label":"a""#, r#""label":"eq""#, r#""label":"ne""#, r#""label":"clone""#, "fn eq(self, other: *const Self) -> bool (trait PartialEq)"])?;
    lacks("completion of the prelude's methods on a struct", &c, &[r#""label":"fmt""#, r#""label":"drop""#, r#""label":"partial_cmp""#])?;
    let c = complete(s, 2062, &mut v, &text.replace("    var h = ", "    n.\n    var h = "), "    n.\n", 6)?;
    has("completion on an i64", &c, &[r#""label":"max""#, r#""label":"cmp""#, r#""label":"clone""#, r#""label":"lt""#])?;
    let c = complete(s, 2063, &mut v, &text.replace("        f.write(self.w", "        f.\n        f.write(self.w"), "        f.\n", 10)?;
    has("completion on a Formatter", &c, &[r#""label":"write""#, r#""label":"write_debug""#])?;
    let c = complete(s, 2064, &mut v, &text.replace("    var h = ", "    Shape.\n    var h = "), "    Shape.\n", 10)?;
    has("completion after `Shape.`", &c, &[r#""label":"area""#, r#""label":"twice""#, r#""label":"scale""#])?;
    let c = complete(s, 2065, &mut v, &text.replace("    T.zero()", "    T.\n    T.zero()"), "    T.\n", 6)?;
    has("completion after `T.`", &c, &[r#""label":"zero""#, "fn zero() -> Self (trait Zero)"])?;
    let c = complete(s, 2066, &mut v, &text.replace("    var h = ", "    Square.\n    var h = "), "    Square.\n", 11)?;
    has("completion after a type: its traits' functions", &c, &[r#""label":"area""#, r#""label":"zero""#, r#""label":"name""#])?;
    let c = complete(s, 2067, &mut v, &text.replace("        self.area() * 2", "        Self.\n        self.area() * 2"), "        Self.\n", 13)?;
    has("completion after `Self.` in a trait", &c, &[r#""label":"area""#, r#""label":"scale""#])?;
    let c = complete(s, 2068, &mut v, &text.replace("struct Plain { a: i64 }", "impl \nstruct Plain { a: i64 }"), "impl \n", 5)?;
    has("completion after `impl `", &c, &[r#""label":"Shape""#, r#""label":"Named""#, r#""label":"Zero""#, r#""label":"Perim""#, r#""label":"Display""#, r#""label":"Plain""#])?;
    lacks("completion after `impl `", &c, &[r#""label":"print""#])?;
    let c = complete(s, 2069, &mut v, &text.replace("struct Plain { a: i64 }", "#[derive(Clone, ]\nstruct Plain { a: i64 }"), "Clone, ]", 7)?;
    has("completion in `#[derive(`", &c, &[r#""label":"PartialOrd""#, r#""label":"Ord""#, r#""label":"Debug""#])?;
    lacks("completion in `#[derive(`", &c, &[r#""label":"Display""#, r#""label":"Drop""#, r#""label":"Clone""#, r#""label":"Shape""#])?;
    let c = complete(s, 2070, &mut v, &text.replace("/// A shape with a name.\ntrait Named: Shape {", "trait Named: \n"), "trait Named: ", 13)?;
    has("completion of supertraits", &c, &[r#""label":"Shape""#, r#""label":"Ord""#])?;
    let typed = text.replace("struct Plain { a: i64 }", "impl Named for Rect {\n    \n}\n\nstruct Plain { a: i64 }");
    let c = complete(s, 2071, &mut v, &typed, "impl Named for Rect {\n    \n", 26)?;
    has("completion of an impl's missing method", &c, &[r#""label":"name""#, r#""insertText":"fn name(self) -> str {\n    panic(\"not implemented\");\n}""#])?;
    let typed = text.replace("struct Plain { a: i64 }", "impl Named for Rect {\n    fn \n}\n\nstruct Plain { a: i64 }");
    let c = complete(s, 2072, &mut v, &typed, "impl Named for Rect {\n    fn \n", 29)?;
    has("completion of an impl's missing method after `fn `", &c, &[r#""insertText":"name(self) -> str {\n    panic(\"not implemented\");\n}""#])?;
    let c = complete(s, 2073, &mut v, &text.replace("    var h = ", "    \n    var h = "), "    \n    var h", 4)?;
    has("completion at a statement: the program's traits and `drop`", &c, &[r#""label":"Shape","kind":8"#, r#""label":"drop""#])?;
    lacks("completion at a statement: not the prelude's traits", &c, &[r#""label":"Display""#])?;

    // The missing methods' fix in the `impl`'s module's words.
    let typed = text.replace("struct Plain { a: i64 }", "impl geo.Near for Plain {}\n\nstruct Plain { a: i64 }");
    v += 1;
    change(s, &uri, v, &typed);
    let d = s.latest_diagnostics(&uri)?;
    has("a missing method", &d, &["`impl geo.Near` is missing the method `near`"])?;
    let (nl, nc) = pos(&typed, "geo.Near for Plain", 0, 4);
    let a = result(s.request(2080, "textDocument/codeAction", &format!(r#"{{"textDocument":{{"uri":{}}},"range":{{"start":{{"line":{nl},"character":{nc}}},"end":{{"line":{nl},"character":{nc}}}}},"context":{{"diagnostics":[]}}}}"#, q(&uri))))?;
    let fixed = apply_edits(&a.arr().iter().find(|x| x.get("title").str() == Some("implement the missing method")).ok_or("no fix")?.get("edit"), &uri, &typed);
    has("the missing method's fix: the module's types qualified, on a line of its own", &fixed, &["impl geo.Near for Plain {\n    fn near(self, p: *const geo.Point, d: geo.Dir) -> Option<geo.Point> {\n        panic(\"not implemented\");\n    }\n}"])?;
    v += 1;
    change(s, &uri, v, &fixed);
    let d = s.latest_diagnostics(&uri)?;
    has("the missing method's fix compiles", &d, &[r#""diagnostics":[]"#])?;
    let ouri = format!("file://{}", dir.join("ord.kl").display());
    let ord = "#[derive(PartialOrd)]\nstruct X { a: i64 }\n\nimpl Ord for X {}\n\nfn main() {}\n";
    open(s, &ouri, ord);
    let d = s.latest_diagnostics(&ouri)?;
    has("a missing `cmp`", &d, &["`impl Ord` is missing the method `cmp`"])?;
    let a = result(s.request(2081, "textDocument/codeAction", &format!(r#"{{"textDocument":{{"uri":{}}},"range":{{"start":{{"line":3,"character":5}},"end":{{"line":3,"character":5}}}},"context":{{"diagnostics":[]}}}}"#, q(&ouri))))?;
    let fixed = apply_edits(&a.arr().iter().find(|x| x.get("title").str() == Some("implement the missing method")).ok_or("no fix")?.get("edit"), &ouri, ord);
    has("the missing `cmp`: `use cmp;` added", &fixed, &["use cmp;\n#[derive(PartialOrd)]", "    fn cmp(self, other: *const Self) -> cmp.Ordering {\n"])?;
    change(s, &ouri, 2, &fixed);
    let d = s.latest_diagnostics(&ouri)?;
    has("the missing `cmp`'s fix compiles", &d, &[r#""diagnostics":[]"#])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&ouri)));
    v += 1;
    change(s, &uri, v, &text);

    // Rename: a trait's method from its declaration, an `impl` and a call;
    // the refusals; a trait brought in by `use geo.{Perim}`; a local to a
    // word that is a keyword only before a name.
    let renamed = result(s.request(2090, "textDocument/rename", &rename_at(&uri, pos(&text, "fn area(self) -> i64;", 0, 3), "surface")))?;
    let after = apply_edits(&renamed, &uri, &text);
    has("rename of a trait's method", &after, &["fn surface(self) -> i64;", "self.surface() * 2", "x.surface()", "Shape.surface(&r)", "print(s.surface()"])?;
    if after.matches("fn surface(self) -> i64 {").count() != 2 || after.contains("area(") {
        return Err(format!("rename of a trait's method: not every `impl`'s:\n{after}"));
    }
    for (id, pat, delta) in [(2091, "s.area()", 3), (2092, "fn area(self) -> i64 {", 3)] {
        let r = result(s.request(id, "textDocument/rename", &rename_at(&uri, pos(&text, pat, 0, delta), "surface")))?;
        if apply_edits(&r, &uri, &text) != after {
            return Err(format!("rename of a trait's method from `{pat}`: not the same edits: {r}"));
        }
    }
    let area = pos(&text, "fn area(self) -> i64;", 0, 3);
    refused(s, 2093, "rename to another method of the trait", &uri, area, "twice", &["trait `Shape` already has a method `twice`"])?;
    refused(s, 2094, "rename to a prelude method", &uri, area, "eq", &["also has trait `PartialEq`'s method `eq`"])?;
    // (`side` is a private field: `s.side()` is the method, SELF_HOSTING_PLAN §165.)
    let r = result(s.request(2095, "textDocument/rename", &rename_at(&uri, area, "side")))?;
    has("rename to a private field's name", &apply_edits(&r, &uri, &text), &["fn side(self) -> i64;", "s.side()", "self.side * self.side"])?;
    refused(s, 2096, "rename of a prelude trait's method", &uri, eq_at, "same", &["`eq` is a method of the prelude's trait `PartialEq`"])?;
    let r = result(s.request(2097, "textDocument/rename", &rename_at(&uri, pos(&text, "Perim}", 0, 0), "Edge")))?;
    has("rename of a trait brought in by `use m.{T}`", &apply_edits(&r, &uri, &text), &["use geo.{Edge};"])?;
    has("rename of a trait brought in by `use m.{T}`: its module", &r.to_string(), &[&guri])?;
    let r = result(s.request(2098, "textDocument/rename", &rename_at(&uri, pos(&text, "let s = ", 0, 4), "trait")))?;
    has("rename of a local to `trait`", &apply_edits(&r, &uri, &text), &["let trait = Square", "print(trait.area()"])?;
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&uri)));

    // A program with its own cmp.kl: its `max` offered once, not klc's.
    let cdir = crate::repo().join("tests/lsp/traits_review_c_cmp");
    let ctext = std::fs::read_to_string(cdir.join("main.kl")).unwrap();
    let curi = format!("file://{}", cdir.join("main.kl").display());
    let typed = ctext.replace("    print(max(3, 4)", "    m\n    print(max(3, 4)");
    open(s, &curi, &typed);
    let c = s.request(2099, "textDocument/completion", &at(&curi, pos(&typed, "    m\n", 0, 5)))?;
    if c.matches(r#""label":"max""#).count() != 1 || !c.contains("fn cmp.max(a: i64, b: i64) -> i64") {
        return Err(format!("completion with a program's own cmp.kl: its `max` once, not klc's:\n{c}"));
    }
    s.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(&curi)));
    Ok(())
}
