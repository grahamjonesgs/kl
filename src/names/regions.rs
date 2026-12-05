//! Named lifetimes in signatures and declarations (milestone LT1, plan
//! §38.3–§38.5, §38.25): the written lifetimes' checks at the names level,
//! and `Regions`, a side table per function giving each parameter's
//! lifetimes and its result's, with elision (E1′–E9) applied. Lifetimes
//! never enter `Type` (LD26): borrow.rs, loans.rs and own.rs read this
//! table, nothing that lowers does.
//!
//! What LT1's first cut takes (LT1a + LT1b-1): lifetimes in the signatures
//! of functions and inherent methods (`fn f<'a, 'b: 'a>`, `*'a T`, `[]'a
//! T`, `str<'a>`, `Lexer<'a>`, `'static`, `'_`), one lifetime per struct or
//! enum (V-b1's mark, now nameable in its fields), and an `impl`'s
//! lifetime (`impl<'a> Lexer<'a>`, LD6). Everything else written is
//! refused "not yet" (§38.25.3: each step refuses what it doesn't handle).

use super::*;
use crate::ast::Ident;

/// The lifetime with no loans.
pub const STATIC: u32 = 0;

/// A function's result, by lifetimes.
#[derive(Clone, Debug, PartialEq)]
pub enum Ret {
    /// Not a view (or its elision failed, which is reported).
    NotView,
    /// The lifetimes at its view positions (empty, or `STATIC` only: it
    /// views nothing a parameter views).
    Labels(Vec<u32>),
    /// E6′ (LD102): the elided result of the one candidate parameter `k`,
    /// a view of a rule 4 target; borrow.rs's `held_classes` decides
    /// between its own lifetime and its target's.
    E6Pending(usize),
}

/// A function's `Regions` (plan §38.5.1).
#[derive(Clone, Debug)]
pub struct FnRegions {
    /// A trait's method, or a trait `impl`'s (LD35: they take the trait's
    /// routing, `sources_of`'s).
    pub trait_fn: bool,
    /// Calls and returns are routed by these regions, not by `sources_of`:
    /// the signature writes a lifetime (beyond the `impl`'s, on the
    /// receiver), or E5 chose the receiver.
    pub by_regions: bool,
    /// Each lifetime's name, by index (`STATIC` first; elided ones are
    /// `'1`, `'2`, ...).
    pub names: Vec<String>,
    /// Each parameter's own lifetimes (the positions of its own value, E1′
    /// with LD118) and held ones (inside the target of its top-level view
    /// of a rule 4 target). E3′'s static storage positions are in neither.
    pub own: Vec<Vec<u32>>,
    pub held: Vec<Vec<u32>>,
    pub ret: Ret,
    /// The outlives relation, closed (LD33): `out[a][b]` is `'a: 'b`.
    pub out: Vec<Vec<bool>>,
}

impl FnRegions {
    pub fn outlives(&self, a: u32, b: u32) -> bool {
        self.out.get(a as usize).and_then(|r| r.get(b as usize)).copied().unwrap_or(false)
    }

    /// The result's lifetimes (none for E6-pending or no view).
    fn ret_labels(&self) -> &[u32] {
        match &self.ret {
            Ret::Labels(l) => l,
            _ => &[],
        }
    }

    /// Does a set of lifetimes reach the result: some `'y` of it with `'y:
    /// 'x` for some result lifetime `'x` (LD33's routing)?
    fn reaches(&self, ls: &[u32]) -> bool {
        ls.iter().any(|&y| self.ret_labels().iter().any(|&x| x != STATIC && self.outlives(y, x)))
    }

    /// Does the result route from parameter `k` (own or held)?
    pub fn routes(&self, k: usize) -> bool {
        match &self.ret {
            Ret::E6Pending(p) => *p == k,
            Ret::Labels(_) => self.reaches(&self.own[k]) || self.reaches(&self.held[k]),
            Ret::NotView => false,
        }
    }

    /// The parameters the result routes from (`sources_of` for a function
    /// routed by its regions).
    pub fn sources(&self) -> Vec<usize> {
        (0..self.own.len()).filter(|&k| self.routes(k)).collect()
    }

    /// The result routes from `k`'s held lifetimes only (LD20: a held
    /// result, judged by `held_classes`).
    pub fn held_only(&self, k: usize) -> bool {
        match &self.ret {
            Ret::E6Pending(p) => *p == k,
            Ret::Labels(_) => !self.reaches(&self.own[k]) && self.reaches(&self.held[k]),
            Ret::NotView => false,
        }
    }

    /// May a loan of parameter `k`'s placeholder (its own, or its held
    /// one) be returned: every lifetime of it outlives every lifetime of
    /// the result (LD113's whole-set rule; `Ev::Ret` by labels)?
    pub fn lives_for_ret(&self, k: usize, held: bool) -> bool {
        match &self.ret {
            Ret::E6Pending(p) => *p == k,
            Ret::Labels(rl) => {
                let ls = if held { &self.held[k] } else { &self.own[k] };
                !ls.is_empty() && ls.iter().all(|&y| rl.iter().all(|&x| self.outlives(y, x)))
            }
            Ret::NotView => false,
        }
    }

    /// Parameter `k`'s own value, or its target's held part, is at a
    /// `'static` position (LD31: the argument must be static there).
    /// (LT1f-1: by the outlives closure, as the routing and `Ev::Ret` are:
    /// a lifetime that outlives `'static` is `'static`, Rust's meaning.)
    pub fn static_own(&self, k: usize) -> bool {
        self.own.get(k).is_some_and(|l| l.iter().any(|&x| self.outlives(x, STATIC)))
    }
    pub fn static_held(&self, k: usize) -> bool {
        self.held.get(k).is_some_and(|l| l.iter().any(|&x| self.outlives(x, STATIC)))
    }

    /// A written `'static` anywhere in the parameters (LD36).
    /// Are all of parameter `k`'s own (or held) lifetimes `'static`?
    pub fn all_static(&self, k: usize, held: bool) -> bool {
        let ls = if held { self.held.get(k) } else { self.own.get(k) };
        ls.is_some_and(|l| !l.is_empty() && l.iter().all(|&x| self.outlives(x, STATIC)))
    }

    pub fn any_static(&self) -> bool {
        (0..self.own.len()).any(|k| self.static_own(k) || self.static_held(k))
    }

    /// The hover's line (milestone LT1, §38.7.4): each parameter's
    /// lifetimes and the result's, elided ones numbered (`'1`).
    pub fn describe(&self, names: &[String]) -> Option<String> {
        let set = |ls: &[u32]| ls.iter().map(|&l| self.show(l)).collect::<Vec<_>>().join(" + ");
        let mut ps = Vec::new();
        for (k, n) in names.iter().enumerate() {
            let (o, h) = (self.own.get(k).map_or(&[][..], |v| &v[..]), self.held.get(k).map_or(&[][..], |v| &v[..]));
            match (o.is_empty(), h.is_empty()) {
                (true, true) => {}
                (false, true) => ps.push(format!("`{n}`: {}", set(o))),
                (_, false) => ps.push(format!("`{n}`: {}, what it holds {}", set(o), set(h))),
            }
        }
        if ps.is_empty() {
            return None;
        }
        let ret = match &self.ret {
            Ret::NotView => String::new(),
            Ret::Labels(l) if l.is_empty() => String::new(),
            Ret::Labels(l) => format!("; the result: {}", set(l)),
            Ret::E6Pending(k) => format!("; the result: `{}`'s (held elision, E6)", names.get(*k).map_or("", |s| s.as_str())),
        };
        // The relations between named lifetimes, declared or implied
        // (`'b: 'a`), and whether any is elided (LT1f-4).
        let named = |l: usize| l != STATIC as usize && !self.names[l].starts_with(|c: char| c.is_ascii_digit());
        let mut rel = Vec::new();
        for a in 0..self.names.len() {
            for b in 0..self.names.len() {
                if a != b && named(a) && named(b) && self.out[a][b] && !self.out[b][a] {
                    rel.push(format!("{}: {}", self.show(a as u32), self.show(b as u32)));
                }
            }
        }
        let rel = if rel.is_empty() { String::new() } else { format!(" (where {})", rel.join(", ")) };
        let elided = self.names.iter().any(|n| n.starts_with(|c: char| c.is_ascii_digit()));
        let head = if elided { "lifetimes (elided ones numbered)" } else { "lifetimes" };
        Some(format!("{head}: {}{ret}{rel}", ps.join("; ")))
    }

    pub fn show(&self, l: u32) -> String {
        format!("'{}", self.names[l as usize])
    }

    /// The result's lifetimes, shown (for messages).
    pub fn ret_shown(&self) -> String {
        if let Ret::E6Pending(_) = self.ret {
            return "its view parameter's (elided)".to_string();
        }
        self.ret_labels().iter().map(|&l| format!("`{}`", self.show(l))).collect::<Vec<_>>().join(" and ")
    }

    /// The lifetimes of parameter `k`'s placeholder, shown.
    pub fn labels_shown(&self, k: usize, held: bool) -> String {
        let ls = if held { &self.held[k] } else { &self.own[k] };
        ls.iter().map(|&l| format!("`{}`", self.show(l))).collect::<Vec<_>>().join(" and ")
    }
}

/// While LT1a (§38.25.3's first step) was the build, every written
/// lifetime beyond V-b1's mark was refused "not yet"; LT1b-1 takes them.
const CHECKER: bool = true;

fn not_yet(span: Span, l: &str, what: &str) -> Diag {
    Diag::error(span, format!("`'{l}` {what}: Kl doesn't take a lifetime there yet"))
        .note(None, "Kl takes named lifetimes in the signatures of functions and inherent methods (`fn f<'a>(x: str<'a>) -> str<'a>`), and one lifetime per struct or enum (`struct Lexer<'a>`)")
}

/// The declared lifetimes of the program's structs and enums, by id.
pub struct DeclLts {
    structs: HashMap<usize, Vec<String>>,
    enums: HashMap<usize, Vec<String>>,
}

impl DeclLts {
    pub fn new(g: &Globals, module: &ast::Module) -> DeclLts {
        let mut out = DeclLts { structs: HashMap::new(), enums: HashMap::new() };
        for item in &module.items {
            match item {
                Item::Struct(s) => {
                    if let Some(id) = (0..g.struct_spans.len()).find(|&i| g.struct_spans[i] == s.name.span) {
                        out.structs.insert(id, s.lifetimes.iter().map(|l| l.name.name.clone()).collect());
                    }
                }
                Item::Enum(e) => {
                    if let Some(id) = (0..g.enum_spans.len()).find(|&i| g.enum_spans[i] == e.name.span) {
                        out.enums.insert(id, e.lifetimes.iter().map(|l| l.name.name.clone()).collect());
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The lifetimes of the struct or enum named `n` at `at` (None: not
    /// one of the program's).
    fn of(&self, g: &Globals, n: &str, at: Span) -> Option<&Vec<String>> {
        let key = g.key(n, at);
        if let Some(id) = g.struct_ids.get(key.as_ref()) {
            return self.structs.get(id);
        }
        if let Some(id) = g.enum_ids.get(key.as_ref()) {
            return self.enums.get(id);
        }
        None
    }
}

/// Every lifetime written in `te` (but `'_`), with nothing decided.
fn written(te: &TypeExpr, out: &mut Vec<Ident>) {
    // (A trait object's `+ 'static` is E8's default, as `of_fn` reads it:
    // nothing written, LT1f-5.)
    let object = matches!(te.kind, TypeExprKind::Object(_));
    out.extend(te.lts.iter().filter(|l| l.name != "_" && !(object && l.name == "static")).cloned());
    let bound = |b: &ast::BoundRef, out: &mut Vec<Ident>| {
        for a in &b.args {
            written(a, out);
        }
        for (_, t) in &b.bindings {
            written(t, out);
        }
    };
    match &te.kind {
        TypeExprKind::Array(_, e) | TypeExprKind::Slice(e, _) | TypeExprKind::Ptr(e, _) | TypeExprKind::Box(e) | TypeExprKind::Dyn(e) => written(e, out),
        TypeExprKind::Fn(ps, r) => {
            for p in ps {
                written(p, out);
            }
            if let Some(r) = r {
                written(r, out);
            }
        }
        TypeExprKind::Qualified(t, b, _) => {
            written(t, out);
            bound(b, out);
        }
        TypeExprKind::Generic(_, args) | TypeExprKind::Tuple(args) => {
            for a in args {
                written(a, out);
            }
        }
        TypeExprKind::Object(b) => bound(b, out),
        TypeExprKind::Name(_) | TypeExprKind::Unit | TypeExprKind::Never => {}
    }
}

/// Does `f`'s signature write a lifetime (but `'_`)?
pub fn writes_lifetimes(f: &ast::FnDecl) -> bool {
    let mut ls = Vec::new();
    for p in &f.params {
        written(&p.ty, &mut ls);
    }
    if let Some(r) = &f.ret {
        written(r, &mut ls);
    }
    !ls.is_empty() || !f.lifetimes.is_empty()
}

/// Refuse every lifetime written in `te` "not yet" (`what` says where).
fn refuse_all(te: &TypeExpr, what: &str, diags: &mut Diags) {
    let mut ls = Vec::new();
    written(te, &mut ls);
    for l in ls {
        diags.push(not_yet(l.span, &l.name, what));
    }
}

/// The names-level checks of the lifetimes written outside function
/// signatures (§38.3.3): declarations, `impl` headers, associated types;
/// "not yet" for every other place (globals, bounds, `where`, traits).
pub fn check_items(g: &Globals, dl: &DeclLts, module: &ast::Module, diags: &mut Diags) {
    for item in &module.items {
        match item {
            Item::Struct(s) => decl(&s.lifetimes, s.fields.iter().map(|f| &f.ty), diags),
            Item::Enum(e) => decl(&e.lifetimes, e.variants.iter().flat_map(|v| v.fields.iter().flatten()), diags),
            Item::Global(gd) => {
                if let Some(t) = &gd.ty {
                    refuse_all(t, "in a top-level variable's type", diags);
                }
            }
            Item::Trait(t) => {
                for a in &t.assoc {
                    for b in &a.bounds {
                        for x in b.args.iter().chain(b.bindings.iter().map(|x| &x.1)) {
                            refuse_all(x, "in a trait's bound", diags);
                        }
                    }
                }
                for c in &t.consts {
                    refuse_all(&c.ty, "in a constant's type", diags);
                }
                for p in &t.params {
                    if let Some(d) = &p.default {
                        refuse_all(d, "in a trait's parameter", diags);
                    }
                }
                for b in &t.supers {
                    for x in b.args.iter().chain(b.bindings.iter().map(|x| &x.1)) {
                        refuse_all(x, "in a supertrait", diags);
                    }
                }
            }
            Item::Impl(im) => trait_impl(g, dl, im, diags),
            Item::Fn(f) => {
                for gp in &f.generics {
                    for b in &gp.bounds {
                        for x in b.args.iter().chain(b.bindings.iter().map(|x| &x.1)) {
                            refuse_all(x, "in a bound", diags);
                        }
                    }
                }
                for w in &f.wheres {
                    refuse_all(&w.ty, "in a `where` clause", diags);
                    for b in &w.bounds {
                        for x in b.args.iter().chain(b.bindings.iter().map(|x| &x.1)) {
                            refuse_all(x, "in a `where` clause", diags);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // Inherent `impl` headers (LD6): `impl<'a> Lexer<'a>`, the type's own
    // lifetimes, each once.
    for h in &module.impls {
        let decl_n = dl.of(g, &h.ty.name, h.ty.span).map_or(0, |v| v.len());
        header(&h.lifetimes, &h.arg_lts, decl_n, &h.ty.name, h.ty.span, false, diags);
    }
}

/// An `impl` header's lifetimes (inherent, or a trait's: LD50) against
/// the type's declaration.
fn header(lts: &[ast::LifetimeParam], args: &[Ident], decl_n: usize, ty: &str, at: Span, trait_: bool, diags: &mut Diags) {
    if !CHECKER {
        for l in lts.iter().map(|l| &l.name).chain(args.iter().filter(|a| a.name != "_")) {
            diags.push(not_yet(l.span, &l.name, "in an `impl`'s header"));
        }
        return;
    }
    for l in lts {
        if let Some(b) = l.bounds.first() {
            let d = if trait_ {
                Diag::error(b.span, format!("a trait `impl` is for every `{ty}`: put the constraint on the method")).note(None, "a trait's `impl` applies to every lifetime its type is used with (the checker never chooses an `impl` by lifetimes)")
            } else {
                not_yet(b.span, &b.name, "as an `impl`'s bound")
            };
            diags.push(d);
        }
    }
    if decl_n >= 2 {
        // (The declaration is refused.)
        return;
    }
    for a in args {
        if a.name == "_" {
            continue;
        }
        if a.name == "static" {
            let d = if trait_ {
                Diag::error(a.span, format!("a trait `impl` is for every `{ty}`: put the constraint on the method")).note(None, "a trait's `impl` applies to every lifetime its type is used with (the checker never chooses an `impl` by lifetimes)")
            } else {
                not_yet(a.span, "static", "in an `impl`'s type")
            };
            diags.push(d);
        } else if !lts.iter().any(|l| l.name.name == a.name) {
            diags.push(Diag::error(a.span, format!("`'{}` isn't declared: add it to the `impl`, `impl<'{}>`", a.name, a.name)));
        }
    }
    if args.len() > decl_n {
        let at = args.first().map_or(at, |a| a.span);
        let d = if decl_n == 0 { format!("`{}` takes no lifetime: it holds no views", shown(ty)) } else { format!("`{}` takes {decl_n} lifetime", shown(ty)) };
        diags.push(Diag::error(at, d));
    }
    for l in lts {
        if !args.iter().any(|a| a.name == l.name.name) {
            let d = if decl_n == 0 {
                format!("`'{}` isn't used by the `impl`'s type: `{}` holds no views (takes no lifetime): delete `'{}`", l.name.name, shown(ty), l.name.name)
            } else if args.iter().filter(|a| a.name != "_").count() >= decl_n {
                format!("`'{}` isn't used by the `impl`'s type: `{}` takes {decl_n} lifetime: delete `'{}`", l.name.name, shown(ty), l.name.name)
            } else {
                format!("`'{}` isn't used by the `impl`'s type: write `{}<'{}>`", l.name.name, shown(ty), l.name.name)
            };
            diags.push(Diag::error(l.name.span, d));
        }
    }
}

/// A struct's or enum's lifetimes (V-b1's mark, LD6) and its fields'
/// written ones (E7: the one lifetime, or `'_`).
fn decl<'t>(lts: &[ast::LifetimeParam], fields: impl Iterator<Item = &'t TypeExpr>, diags: &mut Diags) {
    for l in lts.iter().skip(1) {
        diags.push(
            Diag::error(l.name.span, format!("`'{}` is a second lifetime: a struct or enum with two lifetimes isn't in Kl yet", l.name.name))
                .note(None, "Kl takes one lifetime per struct or enum (`struct Lexer<'a>`): every view it holds lives for it"),
        );
    }
    for l in lts {
        if let Some(b) = l.bounds.first() {
            diags.push(not_yet(b.span, &b.name, "as a declaration's bound"));
        }
    }
    let one = lts.first().map(|l| l.name.name.as_str());
    for t in fields {
        let mut ls = Vec::new();
        written(t, &mut ls);
        for l in ls {
            if l.name == "static" {
                diags.push(not_yet(l.span, "static", "in a field"));
            } else if Some(l.name.as_str()) == one && one != Some("_") && lts.len() == 1 {
                if !CHECKER {
                    diags.push(not_yet(l.span, &l.name, "in a field"));
                }
            } else if lts.len() < 2 {
                let d = match one {
                    Some(m) if m != "_" => Diag::error(l.span, format!("`'{}` isn't declared: this declaration's lifetime is `'{m}`", l.name)).fix(format!("use `'{m}`"), vec![(l.span, format!("'{m}"))]),
                    _ => Diag::error(l.span, format!("`'{}` isn't declared: declare it, `<'{}>`", l.name, l.name)),
                };
                diags.push(d);
            }
        }
    }
}

/// A trait's `impl`: its header (LD50), its associated types' values
/// (E7: the self type's lifetime), and "not yet" elsewhere.
fn trait_impl(g: &Globals, dl: &DeclLts, im: &ast::ImplDecl, diags: &mut Diags) {
    let (tyname, tyspan) = match &im.head.kind {
        TypeExprKind::Name(n) => (n.clone(), im.head.span),
        TypeExprKind::Generic(n, args) => {
            for a in args {
                refuse_all(a, "in an `impl`'s type argument", diags);
            }
            (n.name.clone(), n.span)
        }
        _ => {
            refuse_all(&im.head, "in an `impl`'s type", diags);
            (String::new(), im.head.span)
        }
    };
    let decl = dl.of(g, &tyname, tyspan);
    header(&im.lifetimes, &im.head.lts, decl.map_or(0, |v| v.len()), &tyname, tyspan, true, diags);
    for x in im.trait_.args.iter().chain(im.trait_.bindings.iter().map(|x| &x.1)) {
        refuse_all(x, "in an `impl`'s trait", diags);
    }
    // The `impl`'s lifetime: the header's, or the declaration's (LD6).
    let own: Option<&str> = match im.lifetimes.first() {
        Some(l) => Some(&l.name.name),
        None => decl.and_then(|v| v.first()).map(|s| s.as_str()),
    };
    for (_, t) in &im.assoc {
        let mut ls = Vec::new();
        written(t, &mut ls);
        for l in ls {
            if Some(l.name.as_str()) == own && own != Some("_") && CHECKER {
                continue;
            }
            diags.push(not_yet(l.span, &l.name, "in an associated type"));
        }
    }
    for c in &im.consts {
        refuse_all(&c.ty, "in a constant's type", diags);
    }
    for w in &im.wheres {
        refuse_all(&w.ty, "in a `where` clause", diags);
    }
}

/// A lifetime position's answer, before the result's elision.
#[derive(Clone, Copy, PartialEq)]
enum Region {
    Own,
    Held,
    Ret,
}

struct Walk<'g> {
    g: &'g Globals,
    dl: &'g DeclLts,
    names: Vec<String>,
    /// The lifetimes in scope: the `impl`'s, then the function's own.
    env: Vec<(String, u32)>,
    /// The `impl`'s lifetime, for its receiver (LD6, LD38).
    impl_lt: Option<u32>,
    pairs: Vec<(u32, u32)>,
    /// A lifetime written outside the receiver (`by_regions`).
    wrote: bool,
    /// The current parameter's fresh own and held lifetimes (E1′).
    fresh: [Option<u32>; 2],
    labels: [Vec<u32>; 3],
    ret_elided: bool,
    receiver: bool,
    /// Where a fix declaring a lifetime inserts it, and how (`<'a>` or
    /// `'a, `).
    declare_at: (Span, bool),
    /// Elided lifetimes made so far (`'1`, `'2`, ...).
    nfresh: u32,
    /// The function's name as written (for messages).
    fname: String,
    diags: Vec<Diag>,
}

impl Walk<'_> {
    fn new_lt(&mut self, name: String) -> u32 {
        self.names.push(name);
        (self.names.len() - 1) as u32
    }

    /// One view position: its written lifetime (or none), in `region`,
    /// inside the views `enclosing`.
    fn pos(&mut self, w: Option<&Ident>, region: Region, enclosing: &[u32], receiver_impl: bool) -> Option<u32> {
        let l = match w.filter(|w| w.name != "_") {
            None if receiver_impl && self.impl_lt.is_some() => self.impl_lt.unwrap(),
            None => match region {
                Region::Ret => {
                    self.ret_elided = true;
                    return None;
                }
                Region::Own | Region::Held => {
                    let i = if region == Region::Own { 0 } else { 1 };
                    match self.fresh[i] {
                        Some(l) => l,
                        None => {
                            self.nfresh += 1;
                            let n = self.nfresh.to_string();
                            let l = self.new_lt(n);
                            self.fresh[i] = Some(l);
                            l
                        }
                    }
                }
            },
            Some(w) if w.name == "static" => {
                if !self.receiver {
                    self.wrote = true;
                }
                STATIC
            }
            Some(w) => match self.env.iter().rev().find(|(n, _)| *n == w.name) {
                Some(&(_, l)) => {
                    if !self.receiver {
                        self.wrote = true;
                    }
                    l
                }
                // (A receiver's: the `impl` header's error, LT1f-4.)
                None if self.receiver => return None,
                None => {
                    let (at, alone) = self.declare_at;
                    let text = if alone { format!("<'{}>", w.name) } else { format!("'{}, ", w.name) };
                    let fname = &self.fname;
                    self.diags.push(
                        Diag::error(w.span, format!("`'{}` isn't declared: add it to the function's generics, `fn {fname}<'{}>`", w.name, w.name))
                            .note(None, "every lifetime a signature uses is declared in its `<..>`, before the type parameters (Rust's E0261)")
                            .fix(format!("declare `'{}`", w.name), vec![(at, text)])
                            .fix("delete the lifetime", vec![(w.span, String::new())]),
                    );
                    return None;
                }
            },
        };
        let i = match region {
            Region::Own => 0,
            Region::Held => 1,
            Region::Ret => 2,
        };
        if !self.labels[i].contains(&l) {
            self.labels[i].push(l);
        }
        if region != Region::Ret {
            for &e in enclosing {
                self.pairs.push((l, e));
            }
        }
        Some(l)
    }

    /// A bare `str` at one of E3′'s static storage positions: `'static`,
    /// written or not (LD101, LD120; LD130: a written other lifetime there
    /// is "not yet").
    fn static_pos(&mut self, te: &TypeExpr) {
        for l in &te.lts {
            if l.name != "_" && l.name != "static" {
                self.diags.push(
                    not_yet(l.span, &l.name, "on a `str` kept in storage")
                        .note(None, "a `str` behind a view, or an element of an array, a slice or a `[dyn]`, is a static string (`str<'static>`)"),
                );
            }
        }
    }

    fn bare_str(te: &TypeExpr) -> bool {
        matches!(&te.kind, TypeExprKind::Name(n) if n == "str")
    }

    /// Walk a parameter's or the result's type. `held`: the target of this
    /// top-level view is a rule 4 target, its positions held.
    fn walk(&mut self, te: &TypeExpr, region: Region, enclosing: &mut Vec<u32>, top_held: bool) {
        match &te.kind {
            // E9 (LD119): a `fn` type's positions are its own.
            TypeExprKind::Fn(..) => {
                let mut ls = Vec::new();
                written(te, &mut ls);
                for l in ls {
                    self.diags.push(not_yet(l.span, &l.name, "in a function type"));
                }
            }
            TypeExprKind::Ptr(inner, kw) | TypeExprKind::Slice(inner, kw) => {
                if *kw == ast::ViewKw::Raw {
                    for l in te.lts.iter().filter(|l| l.name != "_") {
                        self.diags.push(Diag::error(l.span, format!("a raw pointer has no lifetime (`'{}`): the compiler doesn't check what it points at", l.name)).fix("delete the lifetime", vec![(l.span, String::new())]));
                    }
                    return;
                }
                if let Some(l) = te.lts.get(1) {
                    self.diags.push(Diag::error(l.span, "a view has one lifetime"));
                }
                let label = self.pos(te.lts.first(), region, enclosing, false);
                if let Some(l) = label {
                    enclosing.push(l);
                }
                let inner_region = if top_held { Region::Held } else { region };
                if Self::bare_str(inner) {
                    self.static_pos(inner);
                } else {
                    self.walk(inner, inner_region, enclosing, false);
                }
                if label.is_some() {
                    enclosing.pop();
                }
            }
            TypeExprKind::Box(inner) => match &inner.kind {
                TypeExprKind::Slice(e, _) => {
                    if Self::bare_str(e) {
                        self.static_pos(e);
                    } else {
                        self.walk(e, region, enclosing, false);
                    }
                }
                _ => self.walk(inner, region, enclosing, false),
            },
            TypeExprKind::Dyn(e) | TypeExprKind::Array(_, e) => {
                if Self::bare_str(e) {
                    self.static_pos(e);
                } else {
                    self.walk(e, region, enclosing, false);
                }
            }
            TypeExprKind::Name(n) if n == "str" => {
                if let Some(l) = te.lts.get(1) {
                    self.diags.push(Diag::error(l.span, "a `str` has one lifetime"));
                }
                self.pos(te.lts.first(), region, enclosing, false);
            }
            TypeExprKind::Name(n) | TypeExprKind::Generic(Ident { name: n, .. }, _) => {
                let at = match &te.kind {
                    TypeExprKind::Generic(id, _) => id.span,
                    _ => te.span,
                };
                let dl = self.dl.of(self.g, n, at).cloned().unwrap_or_default();
                match dl.len() {
                    0 => {
                        if let Some(l) = te.lts.iter().find(|l| l.name != "_") {
                            let d = if matches!(n.as_str(), "Option" | "Result") || matches!(te.kind, TypeExprKind::Generic(..)) {
                                format!("`{}` takes no lifetime: write it on its type argument (`{}<str<'{}>>`)", shown(n), shown(n), l.name)
                            } else {
                                format!("`{}` takes no lifetime: it holds no views", shown(n))
                            };
                            self.diags.push(Diag::error(l.span, d));
                        }
                    }
                    1 => {
                        if te.lts.len() > 1 {
                            self.diags.push(Diag::error(te.lts[1].span, format!("`{}` takes 1 lifetime (`'{}`)", shown(n), dl[0])));
                        }
                        let recv = self.receiver;
                        self.pos(te.lts.first(), region, enclosing, recv);
                    }
                    // (Refused at the declaration.)
                    _ => {}
                }
                if let TypeExprKind::Generic(_, args) = &te.kind {
                    for a in args {
                        self.walk(a, region, enclosing, false);
                    }
                }
            }
            TypeExprKind::Tuple(es) => {
                for e in es {
                    self.walk(e, region, enclosing, false);
                }
            }
            // E8: `box dyn Tr` is `+ 'static`, `*'p dyn Tr` is `+ 'p`; a
            // written bound other than the default is "not yet".
            TypeExprKind::Object(b) => {
                for l in &te.lts {
                    if l.name != "_" && l.name != "static" {
                        self.diags.push(not_yet(l.span, &l.name, "as a trait object's bound"));
                    }
                }
                for x in b.args.iter().chain(b.bindings.iter().map(|x| &x.1)) {
                    refuse_all_into(x, "in a trait object's trait", &mut self.diags);
                }
            }
            TypeExprKind::Qualified(..) | TypeExprKind::Unit | TypeExprKind::Never => {
                let mut ls = Vec::new();
                written(te, &mut ls);
                for l in ls {
                    self.diags.push(not_yet(l.span, &l.name, "here"));
                }
            }
        }
    }
}

fn refuse_all_into(te: &TypeExpr, what: &str, out: &mut Vec<Diag>) {
    let mut ls = Vec::new();
    written(te, &mut ls);
    for l in ls {
        out.push(not_yet(l.span, &l.name, what));
    }
}

/// Function `id`'s regions (E1′–E9), with the names-level errors of its
/// written lifetimes. None for a function no lifetime routing applies to
/// (no view parameter or result).
#[allow(clippy::too_many_arguments)]
pub fn of_fn(g: &Globals, dl: &DeclLts, f: &ast::FnDecl, id: usize, params: &[Type], ret: &Type, diags: &mut Diags) -> Option<FnRegions> {
    let defs = g.defs();
    let trait_fn = g.funcs[id].trait_fn.is_some();
    let mut w = Walk { g, dl, names: vec!["static".to_string()], env: Vec::new(), impl_lt: None, pairs: Vec::new(), wrote: false, fresh: [None, None], labels: [Vec::new(), Vec::new(), Vec::new()], ret_elided: false, receiver: false, declare_at: (Span::default(), true), nfresh: 0, fname: shown(&f.name.name).rsplit(['.', ':']).next().unwrap_or("").to_string(), diags: Vec::new() };
    w.declare_at = match (f.lifetimes.first(), f.generics.first()) {
        (Some(l), _) => (Span { lo: l.name.span.lo, hi: l.name.span.lo }, false),
        (None, Some(g0)) => (Span { lo: g0.span.lo, hi: g0.span.lo }, false),
        (None, None) => (Span { lo: f.name.span.hi, hi: f.name.span.hi }, true),
    };
    // The `impl`'s lifetime (LD6): its header's, or its type's declared one.
    if let Some(m) = &f.method {
        let lt = match m.lifetimes.first() {
            Some(l) => Some(l.name.name.clone()),
            None => dl.of(g, &m.ty.name, m.ty.span).filter(|v| v.len() == 1).map(|v| v[0].clone()).filter(|n| n != "_"),
        };
        if let Some(n) = lt {
            let l = w.new_lt(n.clone());
            w.env.push((n, l));
            w.impl_lt = Some(l);
        }
    }
    for lp in &f.lifetimes {
        if let Some((n, _)) = w.env.iter().find(|(n, _)| *n == lp.name.name) {
            w.diags.push(Diag::error(lp.name.span, format!("`'{n}` is already the `impl`'s lifetime here: name it differently")).note(None, "a method's lifetimes may not shadow its `impl`'s (Rust's E0496)"));
            continue;
        }
        let l = w.new_lt(lp.name.name.clone());
        w.env.push((lp.name.name.clone(), l));
        if CHECKER {
            w.wrote = true;
        } else {
            w.diags.push(not_yet(lp.name.span, &lp.name.name, "declared"));
        }
    }
    for lp in &f.lifetimes {
        let Some(&(_, a)) = w.env.iter().find(|(n, _)| *n == lp.name.name) else { continue };
        for b in &lp.bounds {
            match b.name.as_str() {
                "static" => w.diags.push(
                    not_yet(b.span, "static", "as a lifetime's bound")
                        .note(None, "a lifetime that outlives `'static` is `'static`: write `'static` in its place")
                        .fix(format!("write `'static` for `'{}`", lp.name.name), vec![(b.span, String::new())]),
                ),
                n => match w.env.iter().find(|(x, _)| x == n) {
                    Some(&(_, bl)) => w.pairs.push((a, bl)),
                    None => w.diags.push(Diag::error(b.span, format!("`'{n}` isn't declared: add it to the function's generics, `fn {}<'{n}>`", w.fname))),
                },
            }
        }
    }
    let recv = f.method.as_ref().and_then(|m| m.recv.map(|r| r.0));
    let mut own = Vec::new();
    let mut held = Vec::new();
    for (k, p) in f.params.iter().enumerate() {
        w.fresh = [None, None];
        w.labels[0].clear();
        w.labels[1].clear();
        w.receiver = k == 0 && recv.is_some();
        let pt = params.get(k).cloned().unwrap_or(Type::Error);
        let top_held = crate::types::viewed_struct(&pt, &defs).is_some() && matches!(p.ty.kind, TypeExprKind::Ptr(..) | TypeExprKind::Slice(..));
        w.walk(&p.ty, Region::Own, &mut Vec::new(), top_held);
        // (A view whose positions the walk didn't see, a projection or a
        // type parameter's `Self`: one own lifetime; a rule 4 target's
        // view one held lifetime too. E1′.)
        if top_held && w.labels[1].is_empty() {
            w.nfresh += 1;
            let l = w.new_lt(w.nfresh.to_string());
            w.labels[1].push(l);
        }
        if w.labels[0].is_empty() && crate::types::view_like(&pt, &defs) {
            w.nfresh += 1;
            let l = w.new_lt(w.nfresh.to_string());
            w.labels[0].push(l);
        }
        own.push(std::mem::take(&mut w.labels[0]));
        held.push(std::mem::take(&mut w.labels[1]));
    }
    w.receiver = false;
    if let Some(rt) = &f.ret {
        w.walk(rt, Region::Ret, &mut Vec::new(), false);
    }
    let mut ret_labels = std::mem::take(&mut w.labels[2]);
    let mut by_regions = w.wrote;
    // Trait methods take no written lifetime in LT1 (LD35's compare isn't
    // built): "not yet".
    if trait_fn && by_regions {
        for p in &f.params {
            refuse_all_into(&p.ty, "in a trait's method", &mut w.diags);
        }
        if let Some(rt) = &f.ret {
            refuse_all_into(rt, "in a trait's method", &mut w.diags);
        }
        for lp in &f.lifetimes {
            w.diags.push(not_yet(lp.name.span, &lp.name.name, "on a trait's method"));
        }
        by_regions = false;
    }
    if !CHECKER && by_regions {
        // (LT1a: reported above or here.)
        for p in &f.params {
            refuse_all_into(&p.ty, "in a signature", &mut w.diags);
        }
        if let Some(rt) = &f.ret {
            refuse_all_into(rt, "in a signature", &mut w.diags);
        }
        by_regions = false;
    }
    // The result's elision (E2, E4, E5, E6′).
    let mut ret_r = if crate::types::view_like(ret, &defs) { Ret::Labels(Vec::new()) } else { Ret::NotView };
    let view_ret = ret_r != Ret::NotView;
    let mut name_it = false;
    if view_ret && ret_labels.is_empty() {
        w.ret_elided = true;
    }
    if view_ret && w.ret_elided {
        let cands = crate::types::view_sources(params, ret, &defs).unwrap_or_default();
        let mut lts: Vec<u32> = Vec::new();
        for &k in &cands {
            for &l in own[k].iter().chain(held[k].iter()) {
                if !lts.contains(&l) {
                    lts.push(l);
                }
            }
        }
        let vs = |k: usize| crate::types::viewed_struct(&params[k], &defs).is_some();
        match (&cands[..], &lts[..]) {
            // E4: no candidate, `'static` (main's error for a view that
            // isn't a str stays one_input's).
            ([], _) => ret_labels.push(STATIC),
            // E6′: one parameter, a view of a rule 4 target, two lifetimes.
            ([k], _) if vs(*k) && own[*k].len() <= 1 && held[*k].len() == 1 && ret_labels.is_empty() => ret_r = Ret::E6Pending(*k),
            (_, [l]) => ret_labels.push(*l),
            // E5: the receiver (inherent methods only).
            _ if recv.is_some_and(|r| r != ast::Recv::Value) && cands.contains(&0) && !trait_fn && CHECKER => {
                by_regions = true;
                if vs(0) && own[0].len() <= 1 && held[0].len() == 1 && ret_labels.is_empty() {
                    ret_r = Ret::E6Pending(0);
                } else if own[0].len() == 1 {
                    ret_labels.push(own[0][0]);
                } else {
                    name_it = true;
                }
            }
            _ => name_it = true,
        }
    }
    if let Ret::Labels(l) = &mut ret_r {
        *l = ret_labels;
    }
    if name_it {
        ret_r = Ret::NotView;
        if by_regions {
            let at = f.ret.as_ref().map_or(f.name.span, |r| r.span);
            let full = shown(&f.name.name);
            let fname = full.rsplit(['.', ':']).next().unwrap_or("").to_string();
            let with = |n: &str| g.lt_text(ret, false).replace("'a", &format!("'{n}"));
            // (LT1f-3: the `impl`'s lifetime when there is one, LD136's
            // `Self`; else one of the function's own; else a new one.)
            let help = match (w.impl_lt, f.lifetimes.first()) {
                (Some(l), None) => {
                    let n = &w.names[l as usize];
                    format!("the `impl`'s lifetime is `'{n}`: write it on the result, `-> {}`, and on the parameters it views (`Self` has its lifetime elided)", with(n))
                }
                (_, Some(lp)) => format!("write one of `{fname}`'s lifetimes on the result, `-> {}`, and on the parameters it views", with(&lp.name.name)),
                (None, None) => format!("for example `fn {fname}<'a>(..) -> {}`, with `'a` on the parameters it views", with("a")),
            };
            w.diags.push(Diag::error(at, format!("`{full}` returns a view, but its parameters have several lifetimes it could view: name the lifetime the result lives for")).help(help));
        }
    }
    // The outlives relation (LD33): declared and implied pairs, `'static`
    // first, reflexive and transitive.
    let n = w.names.len();
    let mut out = vec![vec![false; n]; n];
    for (a, row) in out.iter_mut().enumerate() {
        row[a] = true;
    }
    for row in out[STATIC as usize].iter_mut() {
        *row = true;
    }
    for &(a, b) in &w.pairs {
        out[a as usize][b as usize] = true;
    }
    for k in 0..n {
        for i in 0..n {
            if out[i][k] {
                for j in 0..n {
                    if out[k][j] {
                        out[i][j] = true;
                    }
                }
            }
        }
    }
    for d in w.diags {
        diags.push(d);
    }
    let any_view = view_ret || params.iter().any(|t| crate::types::view_like(t, &defs));
    if !any_view && !by_regions {
        return None;
    }
    Some(FnRegions { trait_fn, by_regions, names: w.names, own, held, ret: ret_r, out })
}
