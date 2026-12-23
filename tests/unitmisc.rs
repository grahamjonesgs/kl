//! h2 (SELF_HOSTING_PLAN §81): the Rust klc's unit tests in src/ that unitgold.py
//! (klk/tools/unitgold.py, §75.3) can't stand for, moved here to test the same things through
//! `$KLC`: the tests whose programs unitgold.py didn't capture (timing checks, symbol names,
//! the parser's trees, the library regions, ...) and the checker tests whose assertions read
//! more than unitgold.py stores (the IR, timing). One job per original test, named
//! `unit: MODULE.TEST` after it (`cargo test ... -- unit:` runs exactly these).
//!
//! The internals the binary can't show are read through its hidden commands: `dump-ast` (the
//! parser's tree in its Debug form, `--tokens`, `--modules`: the library regions loaded),
//! `doc --markdown`, `build --emit-ll`, and `KLC_NO_J_LIBS=1` (every library region blanked).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::{output_within, show, Job, FAIL_TIMEOUT, KLC};

/// Every job of this file.
pub fn jobs(out_dir: &Path) -> Vec<Job> {
    let tests: &[(&str, fn(&Path))] = &[
        ("check.closures_tests.slice_str_walk", slice_str_walk),
        ("diag.suggestions", suggestions),
        ("dynobj_tests.ir_twice", ir_twice),
        ("generics_tests.closures_names_symbols", closures_names_symbols),
        ("generics_tests.gtraits_names_symbols", gtraits_names_symbols),
        ("generics_tests.too_deep_chain_reported_once", too_deep_chain_reported_once),
        ("generics_tests.traits_names_symbols", traits_names_symbols),
        ("libregions.blank_keeps_offsets", blank_keeps_offsets),
        ("libregions.collect_body_pinned", collect_body_pinned),
        ("libregions.loop_rev_pattern", loop_rev_pattern),
        ("libregions.regions_change_no_ir", regions_change_no_ir),
        ("libregions.regions_define_the_scan_list", regions_define_the_scan_list),
        ("libregions.scan_finds_names", scan_finds_names),
        ("libregions.views_region", views_region),
        ("json.round_trip", json_round_trip),
        ("kf10_tests.run_limited_takes_any_limit", run_limited_takes_any_limit),
        ("kf10_tests.z50_give_them_help", z50_give_them_help),
        ("kf15_tests.many_methods_with_their_own_where_are_quick", many_methods_with_their_own_where_are_quick),
        ("lt2u_tests.a_deep_program_is_refused_for_its_reason", a_deep_program_is_refused_for_its_reason),
        ("lt2u_tests.drop_walks_have_no_size_limit", drop_walks_have_no_size_limit),
        ("lt2u_tests.formable_deep", formable_deep),
        ("lt2u_tests.plainargs_walks_deep", plainargs_walks_deep),
        ("lt2u_tests.structural_lt2u_walks_deep", structural_lt2u_walks_deep),
        ("lt2u_tests.view_walks_deep", view_walks_deep),
        ("lt2u_tests.walks_visit_each_type_once", walks_visit_each_type_once),
        ("lt2u_tests.writable_dest_deep", writable_dest_deep),
        ("markdown.traits_colour_as_keywords_and_types", traits_colour_as_keywords_and_types),
        ("parser.box_precedence", box_precedence),
        ("parser.break_continue_return", break_continue_return),
        ("parser.closure_shapes", closure_shapes),
        ("parser.dyn_in_types", dyn_in_types),
        ("parser.move_scan_cases", move_scan_cases),
        // Part B: checker tests whose programs unitgold.py stores, for the assertions it
        // doesn't (the IR, timing, a file's own name).
        ("dynobj_tests.lazy_slots", lazy_slots),
        ("dynobj_tests.names_in_the_ir", names_in_the_ir),
        ("dynobj_tests.slots_and_dispatch", slots_and_dispatch),
        ("generics_tests.instance_order_and_symbols", instance_order_and_symbols),
        ("generics_tests.own_where_chains_are_linear", own_where_chains_are_linear),
        ("generics_tests.root_atomic_ordering", root_atomic_ordering),
        ("generics_tests.unused_libraries_lower_nothing", unused_libraries_lower_nothing),
        ("libregions.libraries_need_no_region", libraries_need_no_region),
        ("lt2_tests.views_region_changes_nothing", views_region_changes_nothing),
    ];
    tests
        .iter()
        .map(|&(name, f)| {
            let d = out_dir.join("unitmisc").join(name);
            let job: Job = (
                format!("unit: {name}"),
                Box::new(move || {
                    let _ = std::fs::remove_dir_all(&d);
                    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&d))).map_err(|e| {
                        e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "a panic".into())
                    })
                }),
            );
            job
        })
        .collect()
}

// ---- running klc ------------------------------------------------------------------------

/// `$KLC ARGS` in `dir` with `env` set, killed after the suite's limit.
fn klc_in(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(KLC);
    c.args(args).current_dir(dir);
    for (k, v) in env {
        c.env(k, v);
    }
    output_within(&mut c, FAIL_TIMEOUT).unwrap_or_else(|e| panic!("klc {}: {e}", args.join(" ")))
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&p, text).unwrap();
    p
}

/// The IR of `file` (relative to `dir`) for `target`, or the diagnostics.
fn ll_at(dir: &Path, file: &str, target: &str, extra: &[&str], env: &[(&str, &str)]) -> Result<String, String> {
    let mut args = vec!["build", file, "--target", target, "--emit-ll", "-o", "-"];
    args.extend_from_slice(extra);
    let o = klc_in(dir, &args, env);
    if o.status.success() {
        Ok(show(&o.stdout))
    } else {
        Err(format!("status {:?}\n{}", o.status.code(), show(&o.stderr)))
    }
}

/// `text` written to `dir/name`, built to IR for x86-64 Linux.
fn ll_of(dir: &Path, name: &str, text: &str) -> Result<String, String> {
    write(dir, name, text);
    ll_at(dir, name, "x86_64-linux", &[], &[])
}

/// A build's status and diagnostics (x86-64 Linux, IR only).
fn diags(dir: &Path, name: &str, text: &str) -> (Option<i32>, String) {
    write(dir, name, text);
    let o = klc_in(dir, &["build", name, "--target", "x86_64-linux", "--emit-ll", "-o", "/dev/null"], &[]);
    (o.status.code(), show(&o.stderr))
}

/// The refused program's diagnostics; panics if it builds.
fn refused(dir: &Path, name: &str, text: &str) -> String {
    let (st, e) = diags(dir, name, text);
    assert!(st == Some(1), "{name}: status {st:?}, want refused:\n{e}");
    e
}

/// The functions an IR defines, by their quoted symbols.
fn defined(ll: &str) -> Vec<String> {
    ll.lines().filter_map(|l| l.strip_prefix("define ")).filter_map(|l| l.split('"').nth(1)).map(str::to_string).collect()
}

/// The error lines (`FILE:L:C: error: MESSAGE`) of rendered diagnostics: their messages.
fn error_msgs(rendered: &str) -> Vec<String> {
    rendered.lines().filter_map(|l| l.split_once(": error: ").map(|(_, m)| m.to_string())).collect()
}

fn repo() -> &'static Path {
    super::repo()
}

// ---- dump-ast's Debug form ---------------------------------------------------------------

/// A value of Rust's `{:?}` form, as `klc dump-ast` prints the tree.
#[derive(Debug, Clone)]
enum V {
    Str(String),
    /// A number, `None`, a unit variant (`Add`, `Const`, ...), `true`.
    Word(String),
    /// `Name(a, b)`: a tuple variant (or a bare tuple, `Name` empty).
    Call(String, Vec<V>),
    /// `Name { f: v, .. }`.
    Struct(String, Vec<(String, V)>),
    List(Vec<V>),
    /// `{k: v}` (read past, never looked into).
    #[allow(dead_code)]
    Map(Vec<(V, V)>),
}

impl V {
    fn get(&self, f: &str) -> &V {
        match self {
            V::Struct(_, fs) => &fs.iter().find(|(k, _)| k == f).unwrap_or_else(|| panic!("no field {f} in {self:?}")).1,
            _ => panic!("no field {f} in {self:?}"),
        }
    }
    /// The variant's name.
    fn tag(&self) -> &str {
        match self {
            V::Word(w) => w,
            V::Call(n, _) | V::Struct(n, _) => n,
            _ => "",
        }
    }
    fn args(&self) -> &[V] {
        match self {
            V::Call(_, a) | V::List(a) => a,
            _ => panic!("no arguments in {self:?}"),
        }
    }
    fn arg(&self, i: usize) -> &V {
        &self.args()[i]
    }
    fn str(&self) -> &str {
        match self {
            V::Str(s) => s,
            _ => panic!("no string: {self:?}"),
        }
    }
    /// An `Expr`'s or `TypeExpr`'s kind.
    fn kind(&self) -> &V {
        self.get("kind")
    }
    /// `Some(x)`'s x.
    fn some(&self) -> Option<&V> {
        match self {
            V::Call(n, a) if n == "Some" => Some(&a[0]),
            _ => None,
        }
    }
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i] == b' ' {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.i < self.s.len() && self.s[self.i] == c {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn word(&mut self) -> String {
        self.ws();
        let st = self.i;
        while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || b"_.-+".contains(&self.s[self.i])) {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[st..self.i]).into_owned()
    }
    fn seq(&mut self, close: u8) -> Vec<V> {
        let mut v = Vec::new();
        while !self.eat(close) {
            v.push(self.value());
            self.eat(b',');
        }
        v
    }
    fn value(&mut self) -> V {
        self.ws();
        match self.s[self.i] {
            b'"' => {
                self.i += 1;
                let mut out = Vec::new();
                while self.s[self.i] != b'"' {
                    if self.s[self.i] == b'\\' {
                        self.i += 1;
                        match self.s[self.i] {
                            b'n' => out.push(b'\n'),
                            b't' => out.push(b'\t'),
                            b'r' => out.push(b'\r'),
                            b'0' => out.push(0),
                            b'u' => {
                                // \u{XXXX}
                                let close = self.s[self.i..].iter().position(|&c| c == b'}').unwrap() + self.i;
                                let hex = String::from_utf8_lossy(&self.s[self.i + 2..close]).into_owned();
                                let c = char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap();
                                out.extend_from_slice(c.to_string().as_bytes());
                                self.i = close;
                            }
                            c => out.push(c),
                        }
                    } else {
                        out.push(self.s[self.i]);
                    }
                    self.i += 1;
                }
                self.i += 1;
                V::Str(String::from_utf8_lossy(&out).into_owned())
            }
            b'\'' => {
                // A char: kept as its text.
                let st = self.i;
                self.i += 1;
                while self.s[self.i] != b'\'' {
                    if self.s[self.i] == b'\\' {
                        self.i += 1;
                    }
                    self.i += 1;
                }
                self.i += 1;
                V::Word(String::from_utf8_lossy(&self.s[st..self.i]).into_owned())
            }
            b'[' => {
                self.i += 1;
                V::List(self.seq(b']'))
            }
            b'(' => {
                self.i += 1;
                V::Call(String::new(), self.seq(b')'))
            }
            b'{' => {
                self.i += 1;
                let mut m = Vec::new();
                while !self.eat(b'}') {
                    let k = self.value();
                    assert!(self.eat(b':'), "a map's `:`");
                    let v = self.value();
                    m.push((k, v));
                    self.eat(b',');
                }
                V::Map(m)
            }
            _ => {
                let w = self.word();
                assert!(!w.is_empty(), "a value at {}: {}", self.i, String::from_utf8_lossy(&self.s[self.i..(self.i + 40).min(self.s.len())]));
                self.ws();
                if self.i < self.s.len() && self.s[self.i] == b'(' {
                    self.i += 1;
                    V::Call(w, self.seq(b')'))
                } else if self.i < self.s.len() && self.s[self.i] == b'{' && w.chars().next().is_some_and(char::is_uppercase) {
                    self.i += 1;
                    let mut fs = Vec::new();
                    while !self.eat(b'}') {
                        let k = self.word();
                        if k == ".." {
                            continue;
                        }
                        assert!(self.eat(b':'), "a field's `:` after {k}");
                        fs.push((k, self.value()));
                        self.eat(b',');
                    }
                    V::Struct(w, fs)
                } else {
                    V::Word(w)
                }
            }
        }
    }
}

fn parse_debug(s: &str) -> V {
    let mut p = P { s: s.as_bytes(), i: 0 };
    let v = p.value();
    p.ws();
    assert!(p.i == s.len(), "trailing text in a dump line: {}", &s[p.i..]);
    v
}

/// `klc dump-ast` of `text`: its items and its error count (as the parser tests' `parses`:
/// the lexer's and parser's errors).
struct Ast {
    items: Vec<V>,
    errors: usize,
    move_names: usize,
    dump: String,
}

fn parses(dir: &Path, text: &str) -> Ast {
    write(dir, "p.kl", text);
    let o = klc_in(dir, &["dump-ast", "p.kl"], &[]);
    let dump = show(&o.stdout);
    assert!(o.status.success() && dump.contains("\ndiagnostics\n"), "dump-ast: {:?}\n{}{}", o.status.code(), dump, show(&o.stderr));
    let mut items = Vec::new();
    let mut errors = 0;
    let mut move_names = 0;
    let mut in_diags = false;
    for l in dump.lines() {
        if l == "diagnostics" {
            in_diags = true;
        } else if l == "rendered" {
            break;
        } else if in_diags {
            // `diag LO HI error|warning MESSAGE`
            let f: Vec<&str> = l.splitn(5, ' ').collect();
            if f.first() == Some(&"diag") && f.get(3) == Some(&"error") {
                errors += 1;
            }
        } else if let Some(i) = l.strip_prefix("item ") {
            items.push(parse_debug(i));
        } else if l.starts_with("move_name ") {
            move_names += 1;
        }
    }
    Ast { items, errors, move_names, dump }
}

impl Ast {
    /// The last item, a function's declaration.
    fn last_fn(&self) -> &V {
        let it = self.items.last().expect("an item");
        assert_eq!(it.tag(), "Fn", "{it:?}");
        it.arg(0)
    }
    fn fn_ret(&self) -> &V {
        self.last_fn().get("ret").some().expect("a result type")
    }
    fn stmts(&self) -> &[V] {
        self.last_fn().get("body").get("stmts").args()
    }
    /// The last function's `i`th statement, a `let`: its initialiser.
    fn let_init(&self, i: usize) -> &V {
        let s = &self.stmts()[i];
        assert_eq!(s.tag(), "Let", "{s:?}");
        s.get("init")
    }
}

/// parser.rs's `type_text`: a type as Kl writes it.
fn type_text(t: &V) -> String {
    let lts: Vec<String> = t.get("lts").args().iter().map(|l| format!("'{}", l.get("name").str())).collect();
    let lt = |sep: &str| lts.iter().map(|l| format!("{l}{sep}")).collect::<String>();
    let kw = |k: &V| match k.tag() {
        "Const" => "const ",
        "Raw" => "raw ",
        _ => "",
    };
    let k = t.kind();
    match k.tag() {
        "Name" if !lts.is_empty() => format!("{}<{}>", k.arg(0).str(), lts.join(", ")),
        "Name" => k.arg(0).str().to_string(),
        "Generic" => format!("{}<{}>", k.arg(0).get("name").str(), lts.iter().cloned().chain(k.arg(1).args().iter().map(type_text)).collect::<Vec<_>>().join(", ")),
        "Slice" => format!("[]{}{}{}", lt(" "), kw(k.arg(1)), type_text(k.arg(0))),
        "Ptr" => format!("*{}{}{}", lt(" "), kw(k.arg(1)), type_text(k.arg(0))),
        "Box" => format!("box {}", type_text(k.arg(0))),
        "Dyn" => format!("[dyn]{}", type_text(k.arg(0))),
        "Array" => format!("[_]{}", type_text(k.arg(1))),
        "Tuple" if k.arg(0).args().len() == 1 => format!("({},)", type_text(&k.arg(0).args()[0])),
        "Tuple" => format!("({})", k.arg(0).args().iter().map(type_text).collect::<Vec<_>>().join(", ")),
        "Fn" => {
            let ps = k.arg(0).args().iter().map(type_text).collect::<Vec<_>>().join(", ");
            match k.arg(1).some() {
                Some(r) => format!("fn({ps}) -> {}", type_text(r)),
                None => format!("fn({ps})"),
            }
        }
        "Unit" => "()".into(),
        "Never" => "!".into(),
        "Object" if !lts.is_empty() => format!("dyn {} + {}", bound_text(k.arg(0)), lts.join(" + ")),
        "Object" => format!("dyn {}", bound_text(k.arg(0))),
        other => panic!("type_text: {other}"),
    }
}

/// parser.rs's `bound_text`.
fn bound_text(b: &V) -> String {
    let name = b.get("name").get("name").str();
    let args = b.get("args").args();
    let bindings = b.get("bindings").args();
    if b.get("paren").some().is_some() {
        let ps = match args.first().map(|a| a.kind()) {
            Some(k) if k.tag() == "Tuple" => k.arg(0).args().iter().map(type_text).collect::<Vec<_>>().join(", "),
            Some(k) if k.tag() == "Unit" => String::new(),
            None => String::new(),
            Some(_) => args.iter().map(type_text).collect::<Vec<_>>().join(", "),
        };
        let ret = match bindings.first() {
            Some(p) if p.arg(1).kind().tag() != "Unit" => format!(" -> {}", type_text(p.arg(1))),
            _ => String::new(),
        };
        return format!("{name}({ps}){ret}");
    }
    let mut parts: Vec<String> = args.iter().map(type_text).collect();
    parts.extend(bindings.iter().map(|p| format!("{} = {}", p.arg(0).get("name").str(), type_text(p.arg(1)))));
    if parts.is_empty() { name.to_string() } else { format!("{name}<{}>", parts.join(", ")) }
}

// ---- the library regions, through `dump-ast --modules` -----------------------------------

/// The items of the modules a program loads (`klc dump-ast --modules`): each as its module,
/// kind (`Fn`, `Struct`, ...), name, the name's span and whether it is `pub`; and each
/// module's text length.
struct Loaded {
    items: Vec<(String, String, String, String, bool)>,
    lens: Vec<(String, usize)>,
}

/// The probe programs are padded to one length, so the library's spans (counted after the
/// program's) are the same in each.
fn loaded(dir: &Path, name: &str, text: &str, none: bool) -> Loaded {
    assert!(text.len() < 400, "a probe of {} bytes", text.len());
    let padded = format!("{text:<400}\n");
    write(dir, name, &padded);
    let env: &[(&str, &str)] = if none { &[("KLC_NO_J_LIBS", "1")] } else { &[] };
    let o = klc_in(dir, &["dump-ast", "--modules", name], env);
    assert!(o.status.success(), "dump-ast --modules {name}: {}", show(&o.stderr));
    let mut module = String::new();
    let mut items = Vec::new();
    let mut lens = Vec::new();
    for l in show(&o.stdout).lines() {
        if let Some(rest) = l.strip_prefix("module ") {
            module = rest.split('"').nth(1).unwrap_or("").to_string();
        } else if let Some(rest) = l.strip_prefix("text ") {
            lens.push((module.clone(), rest.split(' ').nth(1).unwrap().parse().unwrap()));
        } else if let Some(rest) = l.strip_prefix("item ") {
            let kind = rest.split('(').next().unwrap().to_string();
            if kind == "Impl" {
                continue;
            }
            // `Kind(KindDecl { name: Ident { name: "N", span: Span { lo: A, hi: B } }, public: P`
            let Some(at) = rest.find("name: Ident { name: \"") else { continue };
            let after = &rest[at + 21..];
            let n = after.split('"').next().unwrap().to_string();
            let span = after.split("span: ").nth(1).and_then(|s| s.split(" }").next()).unwrap_or("").to_string();
            let public = rest.contains(&format!("{span} }} }}, public: true"));
            items.push((module.clone(), kind, n, span, public));
        }
    }
    Loaded { items, lens }
}

impl Loaded {
    fn has(&self, module: &str, kind: &str, name: &str) -> bool {
        self.items.iter().any(|(m, k, n, _, _)| (module.is_empty() || m == module) && k == kind && n == name)
    }
    /// The library's items not in `base` (by module, kind, name and span: a region's).
    fn minus(&self, base: &Loaded) -> Vec<(String, String, String, bool)> {
        self.items
            .iter()
            .filter(|(m, _, _, _, _)| m.starts_with('$'))
            .filter(|(m, k, n, s, _)| !base.items.iter().any(|(m2, k2, n2, s2, _)| m == m2 && k == k2 && n == n2 && s == s2))
            .map(|(m, k, n, _, p)| (m.clone(), k.clone(), n.clone(), *p))
            .collect()
    }
    /// Which region sets are loaded: J's (`Iterator.map`), E's (`FromIterator`), the views
    /// region's (`iter.Copied`).
    fn want(&self) -> (bool, bool, bool) {
        (self.has("$prelude", "Fn", "map"), self.has("$prelude", "Trait", "FromIterator"), self.has("$iter", "Struct", "Copied"))
    }
}

// The scan's lists (the Rust klc's jlib.rs, klk/libregions.kl): the names that load each region set.
const ITER_METHODS: [&str; 21] = [
    "map", "filter", "filter_map", "take_while", "skip_while", "map_while", "inspect", "flat_map", "scan", "for_each", "fold", "reduce", "any", "all", "find", "find_map", "position", "max_by_key", "min_by_key", "max_by", "min_by",
];
const ADAPTERS: [&str; 9] = ["Map", "Filter", "FilterMap", "TakeWhile", "SkipWhile", "MapWhile", "Inspect", "FlatMap", "Scan"];
const E_SCAN: [&str; 20] = [
    "collect", "partition", "unzip", "from_iter", "FromIterator", "next_back", "rev", "nth_back", "rfind", "rfold", "DoubleEndedIterator", "Rev", "pop", "insert", "remove", "swap_remove", "truncate", "clear", "extend", "extend_from_slice",
];
const V_TYPES: [&str; 5] = ["Iter", "IterMut", "Bytes", "Copied", "Cloned"];

/// Code that names a name of each region set (J's `map`, E's `collect`, the views region's
/// `.copied()`), all three then loaded; templates never made, it adds nothing to the IR.
const ALL_REGIONS: &str = "\nstruct KlUnitRegionsZz<KlZzT> { t: KlZzT }\nimpl<KlZzT> KlUnitRegionsZz<KlZzT> { fn map(self) -> i64 { 0 } fn collect(self) -> i64 { 0 } fn copied(self) -> i64 { 0 } }\nfn kl_unit_regions_zz<KlZzT>(t: KlZzT) { let z = KlUnitRegionsZz { t: t }; print(z.map() + z.collect() + z.copied()); }\n";

// ---- Part A: the tests whose programs unitgold.py didn't capture --------------------------

/// JD36 (the Rust klc's check/closures_tests.rs): lib/slice.kl's functions take `T = str`, sound
/// because each uses `T` only as its sequence's element type and behind `*const T`. The walk
/// over the file's tokens (E's region cut out), now `klc dump-ast --tokens`'s.
fn slice_str_walk(d: &Path) {
    let whole = std::fs::read_to_string(repo().join("lib/slice.kl")).unwrap();
    let (lo, hi) = (whole.find("/// `v.pop()`").expect("E's `pop`"), whole.rfind("//# end").expect("E's region's end"));
    let text = format!("{}{}", &whole[..lo], &whole[hi..]);
    assert!(text.contains("fn truncate<T>") && text.contains("fn rotate_in<T>"));
    write(d, "slice_cut.kl", &text);
    let o = klc_in(d, &["dump-ast", "--tokens", "slice_cut.kl"], &[]);
    assert!(o.status.success(), "dump-ast --tokens: {}", show(&o.stderr));
    // `tok Token { tok: Ident("T"), span: ... }`: the token's Debug form, as the test's
    // `format!("{:?}", t.tok)`.
    let toks: Vec<String> = show(&o.stdout)
        .lines()
        .filter_map(|l| l.strip_prefix("tok Token { tok: "))
        .map(|l| l.rsplit_once(", span: ").map_or(l, |(t, _)| t).to_string())
        .collect();
    assert!(toks.len() > 1000, "{} tokens", toks.len());
    let is = |i: usize, s: &str| toks.get(i).is_some_and(|t| t.contains(&format!("\"{s}\"")) || t == s);
    let mut n = 0;
    for i in 0..toks.len() {
        if !is(i, "T") {
            continue;
        }
        n += 1;
        let before: Vec<&str> = (i.saturating_sub(3)..i).map(|j| toks[j].as_str()).collect();
        let ctx = format!("{} T {}", before.join(" "), toks.get(i + 1).map_or("", String::as_str));
        let ok = (is(i + 1, "Colon") || is(i + 1, "Comma") || is(i + 1, "Gt") || is(i + 1, "RParen") || is(i + 1, "LBrace") || is(i + 1, "Semi") || is(i + 1, "Eq") || is(i + 1, "Pipe") || is(i + 1, "As"))
            && (is(i - 1, "Lt") || is(i - 1, "Comma") || is(i - 1, "RBracket") || is(i - 1, "Const") || is(i - 1, "raw"));
        assert!(ok, "lib/slice.kl names `T` outside the forms JD36 allows: {ctx}");
        assert!(!(is(i - 1, "Colon") || is(i - 1, "Arrow")), "lib/slice.kl gives a value the type `T`: {ctx}");
    }
    assert!(n > 20, "the walk saw {n} `T`s");
    for bad in ["Option<T>", ": T ", ": T,", ": T)", "-> T", "= xs[", "= v["] {
        assert!(!text.contains(bad), "lib/slice.kl has `{bad}`");
    }
}

/// The Rust klc's diag.rs's `suggest`, through the diagnostics that use it (`did you mean`): each case
/// a program whose names in scope are the candidates. (The band's agreement with the full
/// distance was a check of `distance_within` itself: klk's own `test fn suggestions`,
/// klk/diag.kl, is run too.)
fn suggestions(d: &Path) {
    let help = |name: &str, text: &str| -> Option<String> {
        let e = refused(d, &format!("{name}.kl"), text);
        e.lines().find_map(|l| l.trim().strip_prefix("= help: did you mean `").and_then(|s| s.strip_suffix("`?")).map(str::to_string))
    };
    let name_in = |n: &str, cands: &[&str]| format!("fn main() {{\n{}    print({n});\n}}\n", cands.iter().map(|c| format!("    let {c} = 1;\n    print({c});\n")).collect::<String>());
    assert_eq!(help("cuont", &name_in("cuont", &["count", "other"])), Some("count".into()));
    // A built-in type: `i16` and `i64` are both one edit away; a swap comes first.
    assert_eq!(help("i46", "fn main() {\n    let x: i46 = 1;\n}\n"), Some("i64".into()), "a swap comes first");
    assert_eq!(help("xz", &name_in("xz", &["xy"])), None, "two letters: only case");
    assert_eq!(help("XY", &name_in("XY", &["xy"])), Some("xy".into()));
    assert_eq!(help("z", &name_in("z", &["d"])), None);
    assert_eq!(help("abcd", &name_in("abcd", &["abxy"])), None);
    assert_eq!(help("parse_itn", "fn parse_int() -> i64 { 1 }\nfn parse() -> i64 { 2 }\nfn main() {\n    print(parse_itn(), parse_int(), parse());\n}\n"), Some("parse_int".into()));
    assert_eq!(help("long4", &name_in("abcdefghijk", &["abcdefghijkxyzw"])), None, "four inserted: over the limit of 3");
    assert_eq!(help("long3", &name_in("abcdefghijk", &["abcdefghijkxyz"])), Some("abcdefghijkxyz".into()));
    let o = klc_in(repo(), &["test", "klk/diag.kl", "--filter", "suggestions", "--exact"], &[]);
    assert!(o.status.success() && show(&o.stdout).contains("1 passed, 0 failed"), "klk's test fn suggestions:\n{}{}", show(&o.stdout), show(&o.stderr));
}

/// The IR of one program made twice is the same (ordered worklist, NIT 8).
fn ir_twice(_d: &Path) {
    for name in ["dyn_basic.kl", "dyn_methods.kl", "dyn_closures.kl"] {
        let f = format!("tests/run/{name}");
        let a = ll_at(repo(), &f, "x86_64-linux", &[], &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let b = ll_at(repo(), &f, "x86_64-linux", &[], &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(a == b, "{name}");
    }
}

fn run_symbols(dir: &str) -> Vec<String> {
    let f = format!("tests/run/{dir}/main.kl");
    defined(&ll_at(repo(), &f, "x86_64-linux", &[], &[]).unwrap_or_else(|e| panic!("{f}: {e}")))
}

/// Milestone J (plan §30.7, invariant 9): a closure's body is named after its enclosing
/// function (its instance's) or global, numbered within the function or closure directly
/// around it (tests/run/closures_names).
fn closures_names_symbols(_d: &Path) {
    let defined = run_symbols("closures_names");
    let closures: Vec<&str> = defined.iter().map(String::as_str).filter(|d| d.contains("{closure#")).collect();
    let want = [
        "kl.TWICE.{closure#0}",
        "kl.util.HALF.{closure#0}",
        "kl::Fib.step.{closure#0}",
        "kl.main.{closure#0}",
        "kl.main.{closure#1}",
        "kl.main.{closure#1}.{closure#0}",
        "kl.main.{closure#1}.{closure#1}",
        "kl.util::largest<i64>.{closure#0}",
        "kl.util::largest<u8>.{closure#0}",
        // Generic in nothing: one body for every instance.
        "kl.util::largest<T>.{closure#1}",
    ];
    for w in want {
        assert_eq!(closures.iter().filter(|d| **d == w).count(), 1, "{w} in {closures:?}");
    }
    assert_eq!(closures.len(), want.len(), "{closures:?}");
}

/// Milestone I (plan §28.8, ID25): a generic trait's `impl` methods and provided bodies are
/// named with `Self` and the trait's arguments, each instance once (tests/run/gtraits_modules).
fn gtraits_names_symbols(_d: &Path) {
    let defined = run_symbols("gtraits_modules");
    for want in [
        "kl.conv::Scale<i64,i64>.scale",
        "kl.conv::Scale<geo.Pt,i64>.scale",
        "kl.conv::Scale<geo.Pt,unit.Unit>.scale",
        "kl.conv::Scale<geo.Pt,i64>.tag",
        "kl.conv::Scale<geo.Pt,unit.Unit>.tag",
        "kl::twice<geo.Pt>",
        "kl::twice<i64>",
    ] {
        assert_eq!(defined.iter().filter(|d| *d == want).count(), 1, "{want} in {defined:?}");
    }
}

/// A chain of adapters too deep to instantiate is reported once, not at every further call
/// of the chain (the core review's NIT 2): one error for each of the two chains.
fn too_deep_chain_reported_once(d: &Path) {
    let chain = ".skip(0)".repeat(40);
    let e = refused(d, "chain.kl", &format!("fn main() {{\n    let n = (0..9){chain}.count();\n    let m = (0..9){chain}.count();\n}}\n"));
    let n = error_msgs(&e).iter().filter(|m| m.contains("nested too deeply")).count();
    assert_eq!(n, 2, "{e}");
}

/// tests/run/traits_names (milestone X): every instance of a trait's method, of a provided
/// body and of a generic function across modules has a symbol of its own, named by the
/// trait's module, the trait and the type as written.
fn traits_names_symbols(_d: &Path) {
    let defined = run_symbols("traits_names");
    for want in [
        "kl.shapes::Shape<Point>.area",
        "kl.shapes::Shape<geo.Point>.area",
        "kl.shapes::Shape<shapes.Point>.area",
        "kl::Named<geo.Point>.area",
        "kl.shapes::Shape<geo.Wrap<Point>>.area",
        "kl.shapes::Shape<geo.Wrap<geo.Point>>.area",
        "kl.shapes::Shape<geo.Wrap<shapes.Point>>.area",
        "kl.shapes::Shape<Point>.describe",
        "kl.shapes::Shape<geo.Point>.describe",
        "kl.shapes::Shape<shapes.Point>.describe",
        "kl.shapes::Shape<geo.Wrap<geo.Point>>.describe",
        "kl.shapes::twice<geo.Wrap<geo.Point>>",
    ] {
        assert_eq!(defined.iter().filter(|d| *d == want).count(), 1, "{want} in {defined:?}");
    }
}

/// Blanking a region keeps every offset (the Rust klc's jlib.rs's `blank`): with no region loaded
/// (`KLC_NO_J_LIBS=1`), with J's and with all of them, each library module is as long, and
/// every item outside a region is where it is with all loaded; a region's items are there
/// exactly when it is loaded.
fn blank_keeps_offsets(d: &Path) {
    let none = loaded(d, "none.kl", "fn main() { x.map(); x.collect(); x.iter(); x.sort(); }", true);
    let j = loaded(d, "j.kl", "fn main() { x.map(); x.sort(); }", false);
    let all = loaded(d, "all.kl", "fn main() { x.map(); x.collect(); x.iter(); x.sort(); }", false);
    // (lib/slice.kl isn't loaded at all under `KLC_NO_J_LIBS=1`.)
    for m in ["$prelude", "$iter", "$slice"] {
        let len = |l: &Loaded| l.lens.iter().find(|(n, _)| n == m).map(|x| x.1);
        assert!(len(&j).is_some() && len(&j) == len(&all) && (m == "$slice" || len(&none) == len(&j)), "{m}: lengths {:?} {:?} {:?}", len(&none), len(&j), len(&all));
    }
    for (l, what) in [(&none, "no region"), (&j, "J's")] {
        let moved = l.minus(&all);
        assert!(moved.is_empty(), "with {what} loaded, items not where they are with all: {moved:?}");
    }
    assert_eq!(none.want(), (false, false, false));
    assert_eq!(j.want(), (true, false, false));
    assert_eq!(all.want(), (true, true, true));
}

/// `collect`'s body is `B.from_iter(self)`, judged at each call (plan §35.7.1, ED25): a change
/// to it must change that judgement too. And the only view instances klc's library makes
/// itself: the rules' functions' `map_while`. (Over lib/'s text, E's regions of the prelude
/// cut out as the region scan does: `//# collect` to `//# end`.)
fn collect_body_pinned(_d: &Path) {
    let read = |f: &str| std::fs::read_to_string(repo().join("lib").join(f)).unwrap();
    let prelude = read("prelude.kl");
    let mut e = String::new();
    let mut at = 0;
    while let Some(lo) = prelude[at..].find("//# collect").map(|i| i + at) {
        let hi = prelude[lo..].find("//# end").map_or(prelude.len(), |i| lo + i + 7);
        e.push_str(&prelude[lo..hi]);
        at = hi;
    }
    assert!(e.contains("    fn collect<B: FromIterator<Self.Item>>(self: Self) -> B {\n        B.from_iter(self)\n    }\n"), "E's region of the prelude:\n{e}");
    let lib = [prelude, read("iter.kl"), read("slice.kl")].concat();
    assert_eq!(lib.matches(".map_while(|").count(), 2);
}

/// The `rev` of main's `for`-loop form on a range written in place isn't E's (plan §35.8),
/// and nothing else is skipped: E's region is loaded (`klc dump-ast --modules`) or not.
fn loop_rev_pattern(d: &Path) {
    for (k, no) in ["for i in (0..n).rev() { }", "for i in (a+(b)..=c).rev().step_by(2) { }", "for i in (0..10).step_by(3).rev() { }", "for (i, j) in (0..n).rev().rev() { }"].iter().enumerate() {
        assert!(!loaded(d, &format!("no{k}.kl"), no, false).want().1, "{no}");
    }
    for (k, yes) in ["let r = (0..5).rev();", "for x in it.rev() { }", "for x in v.into_iter().rev() { }", "for i in r.rev() { }", "for i in (0..5).rev().map(f) { }", "for i in (f(0, 5)).rev() { }", "(0..5).rev()"].iter().enumerate() {
        assert!(loaded(d, &format!("yes{k}.kl"), yes, false).want().1, "{yes}");
    }
}

/// Plan §30.13 invariant 14 and §35.14 invariant 13: a program gives the same IR (plain and
/// `-g`) with every region loaded as with the scan's choice: every single-file program of
/// tests/run that names none of E's names, on x86-64. "Every region loaded" is the program
/// with `ALL_REGIONS` after it: unused code naming each set's names.
fn regions_change_no_ir(d: &Path) {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(repo().join("tests/run")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "kl")).collect();
    paths.sort();
    let names_e = |text: &str| {
        // The identifiers outside comments and strings (more than the scan's, never fewer:
        // its `for`-loop `rev` is counted).
        let mut words = std::collections::HashSet::new();
        for line in text.lines() {
            let code = line.split("//").next().unwrap();
            let mut in_str = false;
            let mut w = String::new();
            let mut prev = ' ';
            for c in code.chars().chain(std::iter::once(' ')) {
                if c == '"' && prev != '\\' {
                    in_str = !in_str;
                }
                if !in_str && (c.is_alphanumeric() || c == '_') {
                    w.push(c);
                } else if !w.is_empty() {
                    words.insert(std::mem::take(&mut w));
                }
                prev = c;
            }
        }
        E_SCAN.iter().any(|n| words.contains(*n))
    };
    assert_eq!(loaded(d, "probe.kl", ALL_REGIONS, false).want(), (true, true, true), "ALL_REGIONS loads every region");
    let todo: Vec<PathBuf> = paths.into_iter().filter(|p| !names_e(&std::fs::read_to_string(p).unwrap())).collect();
    let next = std::sync::Mutex::new(0usize);
    let done = std::sync::Mutex::new((0usize, Vec::<String>::new()));
    std::thread::scope(|s| {
        for t in 0..4 {
            let (todo, next, done) = (&todo, &next, &done);
            let dir = d.join(format!("t{t}"));
            std::fs::create_dir_all(&dir).unwrap();
            s.spawn(move || loop {
                let i = {
                    let mut n = next.lock().unwrap();
                    *n += 1;
                    *n - 1
                };
                let Some(p) = todo.get(i) else { break };
                let text = std::fs::read_to_string(p).unwrap();
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                let mut ok = true;
                for g in [false, true] {
                    let extra: &[&str] = if g { &["-g"] } else { &[] };
                    write(&dir, &name, &text);
                    let Ok(a) = ll_at(&dir, &name, "x86_64-linux", extra, &[]) else {
                        // (Not a program for the PC: a C file, the board.)
                        ok = false;
                        break;
                    };
                    write(&dir, &name, &format!("{text}{ALL_REGIONS}"));
                    match ll_at(&dir, &name, "x86_64-linux", extra, &[]) {
                        Ok(b) if a == b => {}
                        Ok(_) => done.lock().unwrap().1.push(format!("{name} (-g: {g}): the IR differs with every region loaded")),
                        Err(e) => done.lock().unwrap().1.push(format!("{name} (-g: {g}): refused with every region loaded:\n{e}")),
                    }
                }
                if ok {
                    done.lock().unwrap().0 += 1;
                }
            });
        }
    });
    let (n, bad) = done.into_inner().unwrap();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(n > 100, "only {n} programs");
}

/// Every name of the scan lists is one the regions define, and back (plan §30.11's and
/// §35.12's tests of the regions): each region's items are those a probe naming its names
/// loads beyond one that doesn't (`klc dump-ast --modules`).
fn regions_define_the_scan_list(d: &Path) {
    let none = loaded(d, "none.kl", "fn main() { x.zz(); }", false);
    let j = loaded(d, "j.kl", "fn main() { x.map(); }", false);
    let js = loaded(d, "js.kl", "fn main() { x.map(); x.sort(); }", false);
    let es = loaded(d, "es.kl", "fn main() { x.collect(); x.sort(); }", false);
    let jr = j.minus(&none);
    for m in ITER_METHODS {
        assert!(jr.iter().any(|(md, k, n, _)| md == "$prelude" && k == "Fn" && n == m), "the prelude's region defines `{m}`");
    }
    for t in ADAPTERS {
        assert!(jr.iter().any(|(md, k, n, _)| md == "$iter" && k == "Struct" && n == t), "lib/iter.kl's region defines `{t}`");
    }
    let fns = jr.iter().filter(|(md, k, _, _)| md == "$prelude" && k == "Fn").count();
    assert_eq!(fns, ITER_METHODS.len(), "the prelude's region defines only the listed methods: {jr:?}");
    assert_eq!(jr.iter().filter(|(md, k, _, _)| md == "$iter" && k == "Struct").count(), ADAPTERS.len(), "{jr:?}");
    // Outside the regions, the prelude defines none of them.
    for m in ITER_METHODS {
        assert!(!none.has("$prelude", "Fn", m), "`{m}` outside J's region");
    }
    // E's: each scan name is defined (or, for a built-in method, its helper is) in E's
    // regions, and nothing E's regions define that a program can name or call is missing from
    // the list.
    let er = es.minus(&js);
    let defined = |n: &str| er.iter().any(|(_, k, x, _)| ["Fn", "Trait", "Struct"].contains(&k.as_str()) && x == n);
    for n in E_SCAN {
        let at = match n {
            "unzip" => "unzip_of",
            "insert" => "rotate_in",
            "clear" => "truncate",
            n => n,
        };
        assert!(defined(at), "E's regions define `{at}` (for `{n}`): {er:?}");
    }
    let private = ["collect_option", "collect_result", "unzip_of", "set_dyn_len", "set_box_len", "rotate_in", "next"];
    for (m, k, n, public) in &er {
        if k == "Fn" || (["Struct", "Trait"].contains(&k.as_str()) && *public) {
            assert!(E_SCAN.contains(&n.as_str()) || private.contains(&n.as_str()), "`{n}` ({k} of {m}) of E's regions isn't a scan name");
        }
    }
    // Outside E's regions, none of E's items.
    for (k, n) in [("Trait", "FromIterator"), ("Trait", "DoubleEndedIterator"), ("Struct", "Rev"), ("Fn", "collect"), ("Fn", "pop"), ("Fn", "collect_option")] {
        assert!(!js.has("", k, n), "`{k} {n}` outside E's regions");
    }
}

/// The Rust klc's jlib.rs's scan: which names load which regions, seen in the modules loaded.
fn scan_finds_names(d: &Path) {
    let mut k = 0;
    let mut want = |text: &str| {
        k += 1;
        loaded(d, &format!("s{k}.kl"), text, false).want()
    };
    assert!(want("fn main() { (0..3).map(|x| x); }").0);
    assert!(want("let m: iter.Map<A, B, C> = x;").0);
    assert!(want("xs.sort_by_key(k)").0);
    assert_eq!(want("fn main() { let mapping = 3; print(mapping); }"), (false, false, false));
    // Words in comments and strings aren't names.
    assert_eq!(want("// all of them, any map, collect\nfn main() { print(\"find pop\"); }"), (false, false, false));
    assert_eq!(want("fn main() { for i in 0..3 { print(i); } }"), (false, false, false));
    // E's (plan §35.8): its names load J's too.
    for e in ["let v: [dyn]i64 = it.collect();", "v.pop();", "x.from_iter(y)", "let r: iter.Rev<I> = r;", "impl FromIterator<i64> for Bag {}"] {
        let w = want(e);
        assert!(w.1, "{e}");
        assert!(w.0, "{e}");
    }
    // `push` and `reserve` need no library.
    assert_eq!(want("v.push(1); v.reserve(4);"), (false, false, false));
}

/// LT2's views region (plan §38.29.4, LD410): it defines each of its types and the
/// built-ins' functions, nothing outside it does, and its names load it (and E's and J's).
fn views_region(d: &Path) {
    let e = loaded(d, "e.kl", "fn main() { x.collect(); }", false);
    let v = loaded(d, "v.kl", "fn main() { x.collect(); x.iter(); }", false);
    let vr = v.minus(&e);
    for t in V_TYPES {
        assert!(vr.iter().any(|(m, k, n, _)| m == "$iter" && k == "Struct" && n == t), "the views region defines `{t}`: {vr:?}");
    }
    for f in ["iter_of", "iter_mut_of", "of"] {
        assert!(vr.iter().any(|(m, k, n, _)| m == "$iter" && k == "Fn" && n == f), "the views region defines `fn {f}`: {vr:?}");
    }
    for t in V_TYPES {
        assert!(!e.has("$iter", "Struct", t), "`{t}` outside the views region");
    }
    // (`sum_ref_of` is outside every region, LD233.)
    let none = loaded(d, "none.kl", "fn main() { }", true);
    assert!(none.has("$iter", "Fn", "sum_ref_of") && none.has("$iter", "Fn", "product_ref_of"));
    for (k, (t, yes)) in [("fn main() { let n = v.iter().count(); }", true), ("fn main() { let x = s . bytes ( ); }", true), ("use iter;\nfn f(i: iter.Copied<A, B>) {}", true), ("fn main() { let iter = 3; let copied = iter; }", false)].iter().enumerate() {
        let w = loaded(d, &format!("n{k}.kl"), t, false).want();
        assert_eq!(w.2, *yes, "{t}");
        assert!(!yes || (w.0 && w.1), "{t}: the views region loads E's and J's");
    }
}

/// The Rust klc's json.rs's round trip: klk's JSON (klk/json.kl) has the same test, with the same text and
/// assertions (`test fn json_round_trip`); run through `klc test`.
fn json_round_trip(_d: &Path) {
    let o = klc_in(repo(), &["test", "klk/json.kl", "--filter", "json_round_trip", "--exact"], &[]);
    assert!(o.status.success() && show(&o.stdout).contains("1 passed, 0 failed"), "klk's test fn json_round_trip:\n{}{}", show(&o.stdout), show(&o.stderr));
}

/// KF11: `run_limited` (`klc test`'s limit on each test) takes any limit: the command line
/// turns each into a limit or refuses it, and never panics or leaves a test running. (The
/// in-process `run_limited` is klc's; here `klc test --timeout L`, in a bounded time.)
fn run_limited_takes_any_limit(d: &Path) {
    write(d, "t.kl", "test fn quick() { assert(1 + 1 == 2); }\nfn main() {}\n");
    for limit in ["1e305", "inf", "NaN", "0", "-1"] {
        let o = klc_in(d, &["test", "t.kl", "--timeout", limit], &[]);
        let (out, err) = (show(&o.stdout), show(&o.stderr));
        let ran = o.status.code() == Some(0) && out.contains("1 passed, 0 failed");
        let refused = o.status.code() == Some(2) && err.contains("--timeout");
        assert!(ran || refused, "--timeout {limit}: status {:?}\n{out}{err}", o.status.code());
    }
}

/// z50: the "give them" help of a trait method's call names the method's own type
/// parameters, with a method call nested in its arguments; and a plain generic call nested in
/// a trait method's arguments names all of its own.
fn z50_give_them_help(d: &Path) {
    let bag = "struct Bag { n: i64 }\nimpl FromIterator<i64> for Bag { fn from_iter<I: Iterator<Item = i64>>(it: I) -> Bag { var n = 0; for x in it { n += x; } Bag { n: n } } }\nfn gb<B: FromIterator<i64>>() -> B { (0..3).collect() }\n";
    let e = refused(d, "a.kl", &format!("{bag}fn main() {{\n    let r: [dyn][dyn]i64 = (0..3).map(|x| (0..x).rev().collect()).collect(); print(r);\n}}\n"));
    assert!(e.contains("give them: `.<TYPE, TYPE>` after the name (the method `Iterator.map` takes `<B, F>`)"), "{e}");
    let e = refused(d, "b.kl", "fn main() {\n    let r = (0..3).map(|x| (0..x).map(|y| y).collect()).collect(); print(r);\n}\n");
    assert!(e.contains("the method `Iterator.map` takes `<B, F>`"), "{e}");
    let e = refused(d, "c.kl", &format!("{bag}fn main() {{\n    let c = (0..3).map(|x| gb()).count(); print(c);\n}}\n"));
    assert!(e.contains("the method `Iterator.map` takes `<B, F>`"), "{e}");
    assert!(e.contains("give them: `.<TYPE>` after the name (`gb` takes `<B>`)"), "{e}");
    let e = refused(d, "d.kl", "fn pick<A, B>(a: A) -> A { a }\nfn main() {\n    let c = (0..3).map(|x| pick(x)).count(); print(c);\n}\n");
    assert!(e.contains("(`pick` takes `<A, B>`)"), "{e}");
    assert!(!e.contains("<Self"), "{e}");
}

/// KF15's 8,000 functions and 2,000 default methods with their own `where`: the suite's
/// `many_own_wheres` builds the same program (limit 20 s; the unit test's was 10 s).
fn many_methods_with_their_own_where_are_quick(d: &Path) {
    super::many_own_wheres(d).unwrap_or_else(|e| panic!("{e}"));
}

// ---- LT2u's type walks, 300 deep (src/lt2u_tests.rs) ---------------------------------------
//
// The unit tests called the walks on types built in the test (`[dyn]` 300 deep, `Option`,
// tuples, `*const`) and checked each walk's answer. Through the binary, each shape is the
// type of a field of `H<T>` and of a parameter of `g<T>`, both made at `T = str` (an
// instance given a plain view, which LT2u checks): the program is judged in time, accepted or
// refused for the reason the walk's answer gives, never for its depth. (A chain of `*const`
// can't be written: a pointer can't point to a view; those assertions are dropped.)

const N: usize = 300;

fn deep_h(ty: &str) -> String {
    format!(
        "struct W<T> {{ v: T }}\nstruct H<T> {{ v: T, k: Option<{ty}> }}\nfn g<T>(x: T, k: Option<{ty}>) -> T {{ x }}\nfn main() {{ let w0 = W {{ v: \"a\" }}; let s = format(\"hello\"); var t = H {{ v: s[0..2], k: None }}; print(t.v, w0.v, g(s[1..3], None), \"\\n\"); }}\n"
    )
}
fn dyns(t: &str, n: usize) -> String {
    format!("{}{t}", "[dyn]".repeat(n))
}
fn options(t: &str, n: usize) -> String {
    format!("{}{t}{}", "Option<".repeat(n), ">".repeat(n))
}
fn tuples(t: &str, n: usize) -> String {
    format!("{}{t}{}", "(".repeat(n), ", i64)".repeat(n))
}

/// Built (`want` None) or refused with `want`, within 20 s, and never for being deep.
fn judged(d: &Path, name: &str, text: &str, want: Option<&str>) {
    let start = std::time::Instant::now();
    let (st, e) = diags(d, &format!("{name}.kl"), text);
    let t = start.elapsed();
    match want {
        None => assert!(st == Some(0), "{name}: status {st:?}, want accepted:\n{e}"),
        Some(m) => assert!(st == Some(1) && error_msgs(&e).iter().any(|x| x.contains(m)), "{name}: status {st:?}, want refused with `{m}`:\n{e}"),
    }
    assert!(!e.contains("nested this deep") && !e.contains("too deep"), "{name}: refused for its depth:\n{e}");
    assert!(t < std::time::Duration::from_secs(20), "{name}: it took {t:?}");
}

const OWNER_ELEMENTS: &str = "an owner's elements can't be views";
const HOLDS_A_VIEW: &str = "it holds a view, so it is a view itself";
const HOLDS_VIEWS: &str = "it holds views, so it lives only where views live";

/// A program whose `H<str>` holds a `[dyn]` 300 deep around a marked `W<str>`: refused for
/// its own reason, past round 2's cap. (The unit test's own program.)
fn a_deep_program_is_refused_for_its_reason(d: &Path) {
    let ty = format!("{}W<T>", "[dyn]".repeat(N));
    let e = refused(d, "deep.kl", &format!("struct W<T> {{ v: T }}\nstruct H<T> {{ v: T, k: {ty} }}\nfn main() {{ let w0 = W {{ v: \"a\" }}; let s = format(\"hello\"); var t = H {{ v: s[0..2], k: [] }}; print(t.v, w0.v, \"\\n\"); }}"));
    let msgs = error_msgs(&e);
    assert!(msgs.iter().any(|m| m.contains("an owner's elements can't be views klc doesn't follow")), "{e}");
    assert!(!msgs.iter().any(|m| m.contains("nested this deep")), "{e}");
}

/// `drop_runs_code` and plainargs' `drop_code` stop only at a type already walked: a `Drop`
/// 80 tuples deep (and 300) is found, where the old 64-type limit said no. Through the binary:
/// the value is dropped, its `drop` runs, in `main` and in an instance given a plain view.
fn drop_walks_have_no_size_limit(d: &Path) {
    for n in [80, N] {
        let ty = tuples("D", n);
        let val = format!("{}D {{ n: 7 }}{}", "(".repeat(n), ", 1)".repeat(n));
        let text = format!(
            "struct D {{ n: i64 }}\nimpl Drop for D {{ fn drop(var self) {{ print(\"drop \", self.n, \"\\n\"); }} }}\nfn g<T>(x: T, k: {ty}) -> T {{ x }}\nfn main() {{\n    let s = format(\"hello\");\n    print(g(s[0..2], {val}), \"\\n\");\n    let t = {val};\n}}\n"
        );
        let f = write(d, &format!("drop{n}.kl"), &text);
        let exe = d.join(format!("drop{n}"));
        let o = klc_in(d, &["build", f.to_str().unwrap(), "--target", crate::HOST_TARGET, "-o", exe.to_str().unwrap()], &[]);
        assert!(o.status.success(), "{n} deep: {}", show(&o.stderr));
        let r = output_within(&mut Command::new(&exe), FAIL_TIMEOUT).unwrap();
        assert_eq!(show(&r.stdout), "drop 7\nhe\ndrop 7\n", "{n} deep");
    }
}

/// `formable`: `[dyn]` 300 deep of `i64` and `Option` 300 deep of `str` are formable; 17 and
/// 300 levels around a marked `W<str>` aren't (fix round 2's d17c).
fn formable_deep(d: &Path) {
    judged(d, "dyns_i64", &deep_h(&dyns("i64", N)), None);
    judged(d, "options_str", &deep_h(&options("T", N)), None);
    for n in [17, N] {
        judged(d, &format!("dyns_w{n}"), &deep_h(&dyns("W<T>", n)), Some(OWNER_ELEMENTS));
    }
}

/// plainargs' `hidden_owner`: `Option` 300 deep of `i64` hides no view; of `[dyn]W<str>`, one.
/// (`pva_writable` of `*const` chains: not writable in a program.)
fn plainargs_walks_deep(d: &Path) {
    judged(d, "options_i64", &deep_h(&options("i64", N)), None);
    judged(d, "options_dyn_w", &deep_h(&options("[dyn]W<T>", N)), Some(OWNER_ELEMENTS));
}

/// LT2u's structural walks (`holds_unmarked_instance`, `holds_marked`, `mark`, `params_in`,
/// `occurrences`) over `[dyn]` 300 deep: of `i64` nothing, of the marked `W<str>` held.
fn structural_lt2u_walks_deep(d: &Path) {
    judged(d, "dyns_i64", &deep_h(&dyns("i64", N)), None);
    judged(d, "dyns_w", &deep_h(&dyns("W<T>", N)), Some(OWNER_ELEMENTS));
}

/// types.rs's view walks 300 deep: tuples of `i64` and of `[dyn]i64` hold no view; of the
/// marked `W<str>`, a view struct; of `*i64`, a writable view; `Option`s of `W<str>`, a view
/// instance. (`held_closures` and `holds_view_instance` of `*const` chains: not writable in
/// a program.)
fn view_walks_deep(d: &Path) {
    judged(d, "tuples_i64", &deep_h(&tuples("i64", N)), None);
    judged(d, "tuples_dyn_i64", &deep_h(&tuples("[dyn]i64", N)), None);
    judged(d, "tuples_w", &deep_h(&tuples("W<T>", N)), None);
    judged(d, "tuples_ptr", &deep_h(&tuples("*i64", N)), Some(HOLDS_A_VIEW));
    judged(d, "options_w", &deep_h(&options("W<T>", N)), None);
    judged(d, "dyns_i64", &deep_h(&dyns("i64", N)), None);
}

/// The walks that may meet a type again walk each type once: a struct whose two fields are of
/// the struct before it, 30 deep (2^30 leaves, 31 types), in an instance given a plain view,
/// is judged at once.
fn walks_visit_each_type_once(d: &Path) {
    let mut src = String::from("struct S0 { a: i64, b: i64 }\n");
    for k in 1..=30 {
        src.push_str(&format!("struct S{k} {{ a: S{j}, b: S{j} }}\n", j = k - 1));
    }
    src.push_str("struct H<T> { v: T, k: Option<S30> }\nfn g<T>(x: T, k: *S30) -> T { x }\nfn w<T>(x: T, k: *[dyn]S30) -> T { x }\nfn main() { let s = format(\"hello\"); var t = H { v: s[0..2], k: None }; var v: [dyn]S30 = []; print(t.v, w(s[1..3], &v), \"\\n\"); }\n");
    judged(d, "doubling", &src, None);
}

/// `writable_dest`: `[dyn]` 300 deep of `i64` is no writable destination, of `*i64` one (a
/// view held, refused in an owner).
fn writable_dest_deep(d: &Path) {
    judged(d, "dyns_i64", &deep_h(&dyns("i64", N)), None);
    judged(d, "dyns_ptr", &deep_h(&dyns("*i64", N)), Some(HOLDS_VIEWS));
}

/// Markdown's Kl colouring (the Rust klc's markdown.rs): `trait`, `impl`, `for` and `derive` are
/// keywords, a bound's traits types; `trait` not before a name is plain. (`klc doc --markdown`'s
/// HTML: `tok-kw`, `tok-type`.)
fn traits_colour_as_keywords_and_types(d: &Path) {
    write(d, "m.md", "# T\n\n```kl\n#[derive(Ord)]\ntrait Shape: Display { }\nimpl Shape for i64 {}\nlet trait = 1;\n```\n");
    let o = klc_in(d, &["doc", "--markdown", "m.md"], &[]);
    assert!(o.status.success(), "doc --markdown: {}", show(&o.stderr));
    let html = show(&o.stdout);
    let span = |c: &str, w: &str| format!("<span class=\"tok-{c}\">{w}</span>");
    for (c, w) in [("kw", "derive"), ("type", "Ord"), ("kw", "trait"), ("kw", "for"), ("type", "Display")] {
        assert!(html.contains(&span(c, w)), "no {c} `{w}` in\n{html}");
    }
    // `trait` not before a name is plain
    assert_eq!(html.matches(&span("kw", "trait")).count(), 1, "{html}");
}

// ---- the parser (the Rust klc's parser.rs's tests, through `klc dump-ast`) ---------------------------

/// `box e` is a prefix operator (plan §36.3.3): `box x.f()` boxes the call, `box a + b` adds
/// to the box, a closure extends as far as it can, `box x as T` casts the box.
fn box_precedence(d: &Path) {
    let m = parses(d, "fn f() { let a = box x.f(); let b = box a + b; let c = box |x| x + 1; let d = box move || n; let e = box x as box dyn Shape; let g = box Point { x: 1 }; let h = -box 3; let k = box |x| x + 1 as box dyn Fn(i64) -> i64; }");
    assert_eq!(m.errors, 0, "{}", m.dump);
    let k = |i: usize| m.let_init(i).kind();
    let inner = |i: usize| k(i).arg(0).kind();
    assert!(k(0).tag() == "BoxNew" && inner(0).tag() == "Call");
    assert!(k(1).tag() == "Binary" && k(1).arg(0).tag() == "Add" && k(1).arg(1).kind().tag() == "BoxNew");
    assert!(k(2).tag() == "BoxNew" && inner(2).tag() == "Closure" && inner(2).arg(0).get("body").kind().tag() == "Binary" && inner(2).arg(0).get("body").kind().arg(0).tag() == "Add");
    assert!(k(3).tag() == "BoxNew" && inner(3).tag() == "Closure" && inner(3).arg(0).get("move_").some().is_some());
    assert!(k(4).tag() == "Cast" && inner(4).tag() == "BoxNew");
    assert!(k(5).tag() == "BoxNew" && inner(5).tag() == "StructLit");
    assert!(k(6).tag() == "Unary" && k(6).arg(0).tag() == "Neg" && k(6).arg(1).kind().tag() == "BoxNew");
    // The cast is in the closure's body (plan §36.3.3, NIT 5).
    assert!(k(7).tag() == "BoxNew" && inner(7).tag() == "Closure" && inner(7).arg(0).get("body").kind().tag() == "Binary" && inner(7).arg(0).get("body").kind().arg(0).tag() == "Add");
    // `break box x`: a value.
    assert_eq!(parses(d, "fn f() { let x = loop { break box 1; }; }").errors, 0);
    // `box` alone is still no expression.
    assert_eq!(parses(d, "fn f() { let x = box; }").errors, 1);
}

/// `break` and `continue` keep main's parse: `|` and `||` after them are binary (plan §30.3,
/// JD33); `return ||` returns a closure.
fn break_continue_return(d: &Path) {
    let m = parses(d, "fn f() { loop { break | 3; } }");
    assert_eq!(m.errors, 0, "{}", m.dump);
    let body = m.last_fn().get("body");
    let lp = match body.get("tail").some() {
        Some(t) => t.kind().clone(),
        None => body.get("stmts").arg(0).get("expr").kind().clone(),
    };
    assert_eq!(lp.tag(), "Loop", "{lp:?}");
    let first = lp.arg(1).get("stmts").arg(0).get("expr").kind();
    assert!(first.tag() == "Binary" && first.arg(0).tag() == "Or", "{first:?}");
    let l = first.arg(1).kind();
    assert!(l.tag() == "Break" && l.arg(0).tag() == "None" && l.arg(1).tag() == "None", "{l:?}");
    assert_eq!(parses(d, "fn f() { loop { break 'a || true; } while true { continue || false; } }").errors, 0);
    let m = parses(d, "fn f() { return || true; }");
    assert_eq!(m.errors, 0, "{}", m.dump);
    let r = m.stmts()[0].get("expr").kind();
    assert!(r.tag() == "Return" && r.arg(0).some().is_some_and(|x| x.kind().tag() == "Closure"), "{r:?}");
    // `break (|x| x)`: a closure value, parenthesized.
    assert_eq!(parses(d, "fn f() { loop { break (|x| x); } }").errors, 0);
}

/// The closure's body is the loosest expression; an assignment is a block holding it;
/// `a || |x| x` is a closure operand.
fn closure_shapes(d: &Path) {
    let m = parses(d, "fn f() { let g = |x| x + 1 == y; let h = |i| total += i; let k = a || |x| x; let n = move |(a, b), _: i64| -> i64 { a }; }");
    assert_eq!(m.errors, 0, "{}", m.dump);
    let closure = |i: usize| {
        let k = m.let_init(i).kind();
        assert_eq!(k.tag(), "Closure", "{k:?}");
        k.arg(0).clone()
    };
    let c = closure(0);
    assert!(c.get("body").kind().tag() == "Binary" && c.get("body").kind().arg(0).tag() == "Eq");
    let c = closure(1);
    let b = c.get("body").kind();
    assert!(b.tag() == "Block" && b.arg(0).get("stmts").arg(0).tag() == "Assign", "{b:?}");
    let k = m.let_init(2).kind();
    assert!(k.tag() == "Binary" && k.arg(0).tag() == "LogOr" && k.arg(2).kind().tag() == "Closure", "{k:?}");
    let c = closure(3);
    assert!(c.get("move_").some().is_some() && c.get("params").args().len() == 2 && c.get("ret").some().is_some());
    // `-> T` needs a block, with a fix.
    assert_eq!(parses(d, "fn f() { let g = |x| -> i64 x + 1; }").errors, 1);
    // `move |` in a file naming a value `move`: main's parse, recorded.
    let m = parses(d, "fn f() { let move = 1; let x = 2; let y = move | x; }");
    assert_eq!(m.errors, 0, "{}", m.dump);
    assert_eq!(m.move_names, 1);
}

/// `dyn` + a name starts a trait object in a type (plan §36.3.4); `dyn where` is a type named
/// `dyn`; elsewhere `dyn` is a name.
fn dyn_in_types(d: &Path) {
    let m = parses(d, "fn f() -> box dyn Shape {}");
    assert_eq!(m.errors, 0);
    let t = m.fn_ret().kind();
    assert_eq!(t.tag(), "Box");
    let o = t.arg(0).kind();
    assert!(o.tag() == "Object" && o.arg(0).get("name").get("name").str() == "Shape", "{o:?}");
    // A module's trait, generic arguments and bindings, J's sugar.
    for (src, text) in [
        ("fn f() -> *dyn shapes.Shape {}", "*dyn shapes.Shape"),
        ("fn f() -> *const dyn Sink<i64> {}", "*const dyn Sink<i64>"),
        ("fn f() -> box dyn Iterator<Item = i64> {}", "box dyn Iterator<Item = i64>"),
        ("fn f() -> box dyn Fn(i64) -> bool {}", "box dyn Fn(i64) -> bool"),
        // `->` binds to the innermost `Fn`.
        ("fn f() -> box dyn Fn() -> box dyn Fn() -> i64 {}", "box dyn Fn() -> box dyn Fn() -> i64"),
        ("fn f() -> fn(box dyn Fn() -> i64) -> i64 {}", "fn(box dyn Fn() -> i64) -> i64"),
    ] {
        let m = parses(d, src);
        assert_eq!(m.errors, 0, "{src}");
        assert_eq!(type_text(m.fn_ret()), text);
    }
    let m = parses(d, "fn f() -> box dyn Fn() -> box dyn Fn() -> i64 {}");
    assert_eq!(m.errors, 0);
    let t = m.fn_ret().kind();
    assert_eq!(t.tag(), "Box");
    let o = t.arg(0).kind();
    assert_eq!(o.tag(), "Object");
    assert_eq!(o.arg(0).get("bindings").arg(0).arg(1).kind().tag(), "Box");
    // `dyn where`: the type `dyn`, then a `where` clause.
    let m = parses(d, "struct dyn {} fn f<T>(t: T) -> dyn where T: Copy { t }");
    assert_eq!(m.errors, 0);
    let t = m.fn_ret().kind();
    assert!(t.tag() == "Name" && t.arg(0).str() == "dyn", "{t:?}");
    // `dyn` as a name: a type, a variable, `[dyn]dyn`.
    assert_eq!(parses(d, "struct dyn { x: i64 } fn f(d: *dyn) -> i64 { let dyn = 4; var v: [dyn]dyn = []; dyn }").errors, 0);
    // `dyn A + B`: one trait; after `as`, `+` is the operator.
    assert_eq!(parses(d, "fn f(x: *dyn A + B) {}").errors, 1);
    let m = parses(d, "fn f() { let y = x as box dyn A + 1; }");
    assert_eq!(m.errors, 0);
    let k = m.let_init(0).kind();
    assert!(k.tag() == "Binary" && k.arg(0).tag() == "Add" && k.arg(1).kind().tag() == "Cast", "{k:?}");
}

/// The `move` scan (plan §30.3): every case of the proof. The scan's answer is what a
/// `move |` parses as: a closure when it says None, else main's parse, recorded with the
/// `move` it found (`dump-ast`'s `move_name` lines: the operand's span, then that `move`'s).
fn move_scan_cases(d: &Path) {
    // Every `move` before `|` or `||`: closures allowed.
    for src in ["fn main() { let f = move |x| x; let g = move || 1; }", "fn move(r: *R, dx: i64) {} fn main() { move(r, 1); r.move(2); E.move; let f = move |x| x; }", "impl R { fn move(var self) {} }", "fn main() { print(m.move | x); }"] {
        let m = parses(d, &format!("{src}\nfn zz() {{ let c = move || 1; }}"));
        assert_eq!(m.move_names, 0, "{src}: {}", m.dump);
        let c = m.let_init(0).kind();
        assert!(c.tag() == "Closure" && c.arg(0).get("move_").some().is_some(), "{src}: {c:?}");
    }
    // A value named `move`, in each form that declares or brings one.
    for (src, at) in [
        ("fn main() { let move = 3; }", 16),
        ("fn main() { var move = 3; }", 16),
        ("let move: i64 = 3;", 4),
        ("fn f(move: i64) {}", 5),
        ("fn main() { match x { Some(move) => {} } }", 27),
        ("fn main() { let (move, y) = t; }", 17),
        ("fn main() { let S { move } = s; }", 20),
        ("fn main() { for move in 0..3 {} }", 16),
        ("fn main() { match x { move @ 1 => {} } }", 22),
        ("fn main() { match x { move => {} } }", 22),
        ("use m.{move};", 7),
        ("extern let move: i64;", 11),
    ] {
        let m = parses(d, &format!("{src}\nfn zz() {{ let y = move | x; }}"));
        let want = format!(", Span {{ lo: {at}, hi: {} }})", at + 4);
        let lines: Vec<&str> = m.dump.lines().filter(|l| l.starts_with("move_name ")).collect();
        assert!(lines.len() == 1 && lines[0].ends_with(&want), "{src}: want the `move` at {at}: {lines:?}");
    }
}

// ---- Part B: the checker tests' assertions unitgold.py doesn't store ----------------------

/// Lazy slots (YD9): a slot is filled exactly when a call reaches it, by a call made before
/// or after the coercion: each vtable in the IR has `a` and `b` and a null for `c`. (The
/// check that `reached` keeps every slot's function: the IR defines them.)
fn lazy_slots(d: &Path) {
    let ll = ll_of(d, "t.kl", "trait T { fn a(self) -> i64; fn b(self) -> i64; fn c(self) -> i64; }\nstruct S {}\nstruct R {}\nimpl T for S { fn a(self) -> i64 { 1 } fn b(self) -> i64 { 2 } fn c(self) -> i64 { 3 } }\nimpl T for R { fn a(self) -> i64 { 4 } fn b(self) -> i64 { 5 } fn c(self) -> i64 { 6 } }\nfn call_b(x: *const dyn T) -> i64 { x.b() }\nfn main() { let s: box dyn T = box S {}; print(s.a(), call_b(s)); let r: box dyn T = box R {}; print(r.a()); }\n").unwrap_or_else(|e| panic!("{e}"));
    let vtables: Vec<&str> = ll.lines().filter(|l| l.contains(".{vtable}\" = ")).collect();
    assert_eq!(vtables.len(), 2, "{vtables:?}");
    let defs = defined(&ll);
    for t in ["S", "R"] {
        let v = vtables.iter().find(|l| l.starts_with(&format!("@\"kl::T<{t}>.{{vtable}}\""))).unwrap_or_else(|| panic!("T<{t}>'s vtable: {vtables:?}"));
        let body = v.split_once("} { ").unwrap().1;
        let body = &body[..body.rfind(" }").unwrap()];
        let slots: Vec<&str> = body.split(", ").skip(3).collect();
        let want_a = format!("ptr @\"kl::T<{t}>.a\"");
        let want_b = format!("ptr @\"kl::T<{t}>.b\"");
        assert!(slots.len() == 3 && slots[0] == want_a && slots[1] == want_b && slots[2] == "ptr null", "T<{t}>: {v}");
        for f in ["a", "b"] {
            assert!(defs.iter().any(|x| *x == format!("kl::T<{t}>.{f}")), "T<{t}>.{f} defined");
        }
    }
}

/// The vtables' and shims' symbols (plan §36.6.2, YD27): `"kl::Shape<Sq>.{vtable}"`, a
/// by-value method's shim `.{dyn}`, internal named constants.
fn names_in_the_ir(d: &Path) {
    let text = "trait Shape {\n    fn area(self) -> i64;\n    fn take(self: Self) -> i64;\n}\nstruct Sq {\n    s: i64,\n}\nimpl Shape for Sq {\n    fn area(self) -> i64 {\n        self.s\n    }\n    fn take(self: Self) -> i64 {\n        self.s\n    }\n}\nfn main() {\n    let b: box dyn Shape = box Sq { s: 2 };\n    let f: box dyn Fn(i64) -> i64 = box |x| x + 1;\n    print(b.area(), f(1), b.take(), \"\\n\");\n}\n";
    let ll = ll_of(d, "t.kl", text).unwrap_or_else(|e| panic!("build: {e}"));
    assert!(ll.contains("@\"kl::Shape<Sq>.{vtable}\" = internal constant { ptr, i64, i64, ptr, ptr } { ptr null, i64 8, i64 8, ptr @\"kl::Shape<Sq>.area\", ptr @\"kl::Shape<Sq>.take.{dyn}\" }"), "{ll}");
    assert!(ll.contains("define internal i64 @\"kl::Shape<Sq>.take.{dyn}\"(ptr %data)"), "{ll}");
    assert!(ll.contains("@\"kl::Fn<{closure@t.kl:18:41},(i64,)>.{vtable}\""), "{ll}");
}

/// The slots of a dyn type (§36.5.2): supertraits first, a diamond's trait once, declaration
/// order; a generic method, one without a receiver and one taking `*const Self` have none.
/// Seen in the vtable of a `dyn D` whose every slot is called. (Each method's dispatch kind
/// is an internal of the checker: dropped.)
fn slots_and_dispatch(d: &Path) {
    let ll = ll_of(d, "t.kl", "trait A { fn a(self) -> i64; fn g<T>(self, t: T); fn new() -> Self; fn same(self, o: *const Self) -> bool; fn v(self: Self) -> i64; fn w(var self); }\ntrait B: A { fn b(self); }\ntrait C: A { fn c(self); }\ntrait D: B + C { fn d(self); }\nstruct S { n: i64 }\nimpl A for S { fn a(self) -> i64 { self.n } fn g<T>(self, t: T) {} fn new() -> S { S { n: 0 } } fn same(self, o: *const S) -> bool { true } fn v(self: Self) -> i64 { self.n } fn w(var self) { self.n += 1; } }\nimpl B for S { fn b(self) {} }\nimpl C for S { fn c(self) {} }\nimpl D for S { fn d(self) {} }\nfn f(x: *const dyn D) {}\nfn main() { var bx: box dyn D = box S { n: 1 }; bx.w(); bx.b(); bx.c(); bx.d(); print(bx.a(), \"\\n\"); print(bx.v(), \"\\n\"); }\n").unwrap_or_else(|e| panic!("{e}"));
    let v = ll.lines().find(|l| l.starts_with("@\"kl::D<S>.{vtable}\" = ")).unwrap_or_else(|| panic!("D<S>'s vtable:\n{ll}"));
    let names: Vec<&str> = v.split("ptr @\"kl::").skip(1).map(|s| s.split('"').next().unwrap()).map(|s| s.rsplit_once(">.").map_or(s, |x| x.1)).collect();
    assert_eq!(names, ["a", "v.{dyn}", "w", "b", "c", "d"], "{v}");
}

/// Instances are made in the order first reached, with symbols made of their parts (the
/// dumped `inst` records, unitgold.py's), and the IR of a generic program is the same each
/// time.
fn instance_order_and_symbols(d: &Path) {
    let text = "fn id<T>(x: T) -> T { x }\nstruct P<T> { v: T }\nimpl<T> P<T> { fn get<U: Copy>(self, u: U) -> U { u } }\nfn main() { let a = id(1); let b = id(true); let c = id(2); let p = P { v: 1 }; print(a, b, c, p.get(1.5), \"\\n\"); }\n";
    let a = ll_of(d, "t.kl", text).unwrap_or_else(|e| panic!("{e}"));
    let b = ll_of(d, "t.kl", text).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(a, b);
    let defs = defined(&a);
    for s in ["kl::id<i64>", "kl::id<bool>", "kl::P<i64>.get<f64>"] {
        assert!(defs.iter().any(|x| x == s), "{s} in {defs:?}");
    }
}

/// `$KLC ARGS` in `dir` under bash's `time`: (its status, its stderr, the CPU seconds it used,
/// user + system). CPU time, unlike the wall clock, hardly grows with the machine's load.
fn klc_cpu(dir: &Path, args: &[&str]) -> (Option<i32>, String, f64) {
    let mut c = Command::new("bash");
    c.arg("-c").arg("TIMEFORMAT='cpu %3U %3S'; time \"$0\" \"$@\" 2> klc-cpu.err").arg(KLC).args(args).current_dir(dir);
    let o = output_within(&mut c, FAIL_TIMEOUT).unwrap_or_else(|e| panic!("klc {}: {e}", args.join(" ")));
    let times = show(&o.stderr);
    let cpu = times
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("cpu "))
        .map(|t| t.split(' ').map(|x| x.parse::<f64>().unwrap_or_else(|_| panic!("bash's time: `{t}`"))).sum())
        .unwrap_or_else(|| panic!("no time from bash: {times}"));
    let err = std::fs::read(dir.join("klc-cpu.err")).unwrap_or_default();
    (o.status.code(), show(&err), cpu)
}

/// A method's own `where` chains (IB43) cost linear time: an inherent `impl` of 50 methods
/// with a four-predicate chain and a trait of 600 methods each with a two-predicate chain
/// check quickly. The limit is 2 s of klc's CPU time, the Rust test's in-process limit (the
/// h2 review's n3: the port's 20 s of wall time, process start included, caught only gross
/// blow-ups); build/klc takes about 0.06 s for the larger, and about 0.3 s for 2,400 methods.
fn own_where_chains_are_linear(d: &Path) {
    let mut a = String::from("trait It { type Item; fn nx(var self) -> Option<Self.Item>; }\nstruct W<I> { i: I }\ntrait Src { type A; fn get(self: Self) -> Self.A; }\nimpl<I: Src> W<I> where I.A: It, I.A.Item: It, I.A.Item.Item: It, I.A.Item.Item.Item: Copy {\n");
    for k in 0..50 {
        a.push_str(&format!("    fn m{k}(self: Self) -> i64 {{ {k} }}\n"));
    }
    a.push_str("}\nfn main() {}\n");
    let mut b = String::from("trait It { type Item; fn nx(var self) -> Option<Self.Item>; }\ntrait Tr {\n    type A;\n    fn get(self: Self) -> Self.A;\n");
    for k in 0..600 {
        b.push_str(&format!("    fn m{k}(self: Self) -> i64 where Self.A: It, Self.A.Item: Copy {{ var it = self.get(); match it.nx() {{ Some(v) => {{ let w = v; let z = v; {k} }} None => 0 }} }}\n"));
    }
    b.push_str("}\nfn main() {}\n");
    for (k, (what, text)) in [("50 methods, a four-predicate chain", a), ("600 methods, a two-predicate chain", b)].into_iter().enumerate() {
        let name = format!("chain{k}.kl");
        write(d, &name, &text);
        let (st, e, cpu) = klc_cpu(d, &["build", &name, "--target", "x86_64-linux", "--emit-ll", "-o", "/dev/null"]);
        assert!(st == Some(0), "{what}: {e}");
        assert!(cpu < 2.0, "{what}: {cpu} s of CPU time");
    }
}

/// A program whose own file is atomic.kl (milestone X's review, NIT 8) hides no library: an
/// ordering of its own enum gets the words it got before milestone X. (The file's name is
/// what the test is about; unitgold.py stores the program under another.)
fn root_atomic_ordering(d: &Path) {
    let text = "pub enum Ordering { Relaxed, Acquire, Release, AcqRel, SeqCst }\nshared var count: i64 = 0;\nfn main() {\n    count.fetch_add(1, Ordering.Relaxed);\n}\n";
    let e = refused(d, "prog/atomic.kl", text);
    assert!(e.contains("the ordering is an `atomic.Ordering`, not Ordering"), "{e}");
    assert!(!e.contains("hides") && !e.contains("rename"), "{e}");
}

/// Milestone I-b (plan §28.12): a program using none of the new libraries lowers nothing of
/// them.
fn unused_libraries_lower_nothing(d: &Path) {
    let text = "struct P { x: i64 }\nfn main() {\n    var s = 0;\n    for i in 0..4 {\n        s += i;\n    }\n    let xs = [1, 2];\n    for x in xs {\n        s += x;\n    }\n    print(P { x: s }, \"\\n\");\n}\n";
    let ll = ll_of(d, "t.kl", text).unwrap_or_else(|e| panic!("{e}"));
    for w in ["iter.", "Iterator", "Sum", "ops.", "From<"] {
        assert!(!ll.contains(w), "`{w}` in the IR of a program that uses none of it");
    }
}

/// klc's own libraries need no region (plan §35.8, ED29): a program using each, with every
/// region blanked (`KLC_NO_J_LIBS=1`), builds with the IR it has with them all loaded (the
/// program with `ALL_REGIONS` after it).
fn libraries_need_no_region(d: &Path) {
    // the Rust klc's driver.rs's LIBRARY_NAMES.
    const LIBS: [&str; 21] = ["board", "display", "uart", "fmt", "text", "random", "c", "os", "cpu", "atomic", "hash", "collections", "process", "ascii", "fs", "child", "iter", "fixed", "ops", "num", "cmp"];
    assert_eq!(loaded(d, "probe.kl", ALL_REGIONS, false).want(), (true, true, true), "ALL_REGIONS loads every region");
    let mut n = 0;
    for lib in LIBS {
        assert!(repo().join(format!("lib/{lib}.kl")).exists(), "lib/{lib}.kl");
        for target in ["x86_64-linux", "klausscpu-none"] {
            let text = format!("use {lib};\nfn main() {{}}\n");
            write(d, "t.kl", &format!("{text}{ALL_REGIONS}"));
            let all = ll_at(d, "t.kl", target, &[], &[]);
            write(d, "t.kl", &text);
            let none = ll_at(d, "t.kl", target, &[], &[("KLC_NO_J_LIBS", "1")]);
            assert!(all.is_ok() == none.is_ok(), "`use {lib};` for {target}: builds with every region loaded and not: {all:?} {none:?}");
            if let (Ok(a), Ok(b)) = (all, none) {
                assert!(a == b, "`use {lib};` for {target}: the IR differs with the regions");
                n += 1;
            }
        }
    }
    assert!(n > 10, "only {n} builds");
}

/// The views region changes nothing for a program that names a views name for its own method
/// (plan §38.29.12.6): the IR is the same with the region loaded (as the program names it)
/// and blanked (`KLC_NO_J_LIBS=1`).
fn views_region_changes_nothing(d: &Path) {
    for (k, text) in [
        "struct S { v: [dyn]i64 }\nimpl S { fn iter(self) -> i64 { self.v.len } }\nfn main() { var s = S { v: [] }; s.v.push(2); print(s.iter(), \"\\n\"); }\n",
        "trait Tr { fn copied(self) -> i64; }\nimpl Tr for i64 { fn copied(self) -> i64 { *self + 1 } }\nfn main() { let x: i64 = 4; print(x.copied(), \"\\n\"); }\n",
    ]
    .iter()
    .enumerate()
    {
        assert!(loaded(d, &format!("probe{k}.kl"), text.trim_end(), false).want().2, "{text} names a views name");
        write(d, "t.kl", text);
        let a = ll_at(d, "t.kl", "x86_64-linux", &[], &[]);
        let b = ll_at(d, "t.kl", "x86_64-linux", &[], &[("KLC_NO_J_LIBS", "1")]);
        assert!(a.is_ok() && a == b, "{text}: the IR differs with the views region: {a:?}");
    }
}
