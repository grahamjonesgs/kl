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
    /// routing, `sources_of`'s). Read only by a debug build's check
    /// (borrow.rs `elision_agrees`, LD103).
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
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
    /// Milestone LT1b-2 (D3): each parameter's split, if it is one (a
    /// two-lifetime declaration by value, or a `*`/`*const` view of one);
    /// `own` and `held` still list every label.
    pub split: Vec<Option<Split>>,
    /// The result's, if it is a two-lifetime declaration by value.
    pub ret_split: Option<(DeclKey, [u32; 2])>,
    /// Milestone LT2u (LD604): an instance's `T: 'a` facts, as (the class's
    /// label, the lifetime it outlives), already in `out`; empty for a
    /// function's own regions.
    pub t_out: Vec<(u32, u32)>,
    /// Milestone LT2x (plan §38.36.2, X3, LD560): each parameter's written
    /// `box dyn Tr + 'a` bound at its type's top level (`'a` is also in
    /// `own`), and the result's (the result is then `Ret::Labels(['a])`).
    pub obj: Vec<Option<u32>>,
    pub obj_ret: Option<u32>,
    /// Milestone LT1p-c11 (plan §38.35 F8, LD739): the lifetimes the
    /// result's F8 pointee writes (`-> *const str<'a>`: `'a`), if the
    /// result is an F8 position as written: the result's `held`. An
    /// unwritten `-> *const str` has none: its `str` is static storage,
    /// whatever the view's own label.
    pub ret_f8: Vec<u32>,
}

impl FnRegions {
    pub fn outlives(&self, a: u32, b: u32) -> bool {
        self.out.get(a as usize).and_then(|r| r.get(b as usize)).copied().unwrap_or(false)
    }

    /// The result's lifetimes (none for E6-pending or no view).
    pub fn ret_labels(&self) -> &[u32] {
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

    /// Does a lifetime of `ls` reach the result lifetime `x` (milestone
    /// LT1b-2's per-lifetime routing, LD256: `'y: 'x`, `x` not `'static`)?
    pub fn reaches_label(&self, ls: &[u32], x: u32) -> bool {
        x != STATIC && ls.iter().any(|&y| self.outlives(y, x))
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
    /// the result (LD113's whole-set rule; `Ev::Ret` by labels)? (The unit
    /// tests' form of `lives_for`, which the checker asks per placeholder.)
    #[cfg(test)]
    pub fn lives_for_ret(&self, k: usize, held: bool) -> bool {
        let ls = if held { &self.held[k] } else { &self.own[k] };
        self.lives_for(k, ls, self.ret_labels())
    }

    /// May a loan of parameter `k`'s placeholder labelled `ls` (its own or
    /// held set, or a split one's one lifetime, milestone LT1b-2) be
    /// returned where the result's lifetimes are `rl` (all of them, or a
    /// split result's one, R4): each of `ls` outlives each of `rl`; with
    /// E6-pending, `k` is the candidate.
    pub fn lives_for(&self, k: usize, ls: &[u32], rl: &[u32]) -> bool {
        match &self.ret {
            Ret::E6Pending(p) => *p == k,
            Ret::Labels(_) => !ls.is_empty() && ls.iter().all(|&y| rl.iter().all(|&x| self.outlives(y, x))),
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

    pub fn show(&self, l: u32) -> String {
        format!("'{}", self.names[l as usize])
    }

    /// A written `+ 'a` object bound in the signature (milestone LT2x, T2).
    pub fn any_obj(&self) -> bool {
        self.obj_ret.is_some() || self.obj.iter().any(|o| o.is_some())
    }
}

/// While LT1a (§38.25.3's first step) was the build, every written
/// lifetime beyond V-b1's mark was refused "not yet"; LT1b-1 takes them.
const CHECKER: bool = true;

#[track_caller]
fn not_yet(span: Span, l: &str, what: &str) -> Diag {
    Diag::error(span, format!("`'{l}` {what}: Kl doesn't take a lifetime there yet"))
        .note(None, "Kl takes named lifetimes in the signatures of functions and inherent methods (`fn f<'a>(x: str<'a>) -> str<'a>`), and one lifetime per struct or enum (`struct Lexer<'a>`)")
}

/// `not_yet` where two lifetimes are declared (milestone LT1b-2): the
/// note says Kl takes two.
#[track_caller]
fn not_yet2(span: Span, l: &str, what: &str) -> Diag {
    Diag::error(span, format!("`'{l}` {what}: Kl doesn't take a lifetime there yet"))
        .note(None, "Kl takes named lifetimes in the signatures of functions and inherent methods (`fn f<'a>(x: str<'a>) -> str<'a>`), and one or two lifetimes per struct or enum (`struct Two<'a, 'b>`), written on the views its fields hold")
}

/// A struct or enum declaration, by its id (its template's, for a generic
/// one): milestone LT1b-2's key for a declaration's leaves.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum DeclKey {
    Struct(usize),
    Enum(usize),
}

/// A split position (milestone LT1b-2, plan §38.30.3 D3): a parameter whose
/// type is a two-lifetime declaration by value (`held` false) or a `*` or
/// `*const` view of one (`held`), or the result by value; the label of
/// each declared lifetime there, by the declaration's index.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    pub decl: DeclKey,
    pub held: bool,
    pub lts: [u32; 2],
}

/// The declared lifetimes of the program's structs and enums, by id.
pub struct DeclLts {
    structs: HashMap<usize, Vec<String>>,
    enums: HashMap<usize, Vec<String>>,
    /// Milestone LT1b-2 (plan §38.30.2): each two-lifetime declaration's
    /// leaves, the maximal by-value parts whose views all live for one of
    /// its lifetimes, by TH's holder paths, each with that lifetime's
    /// index. A declaration with a part of both lifetimes in one place
    /// (refused, D1) has none.
    pub leaves: HashMap<DeclKey, Vec<(Vec<u32>, u8)>>,
    /// Each part (by its declaration and its index among the parts) that
    /// holds both lifetimes in one place: where, and the type's text.
    split_errs: HashMap<(DeclKey, usize), (Span, String)>,
}

/// A declaration's lifetimes and its parts' written types, by TH's paths
/// (a field's `[k]`, a variant's value `[VARIANT | v, k]`).
type Shape<'m> = (Vec<String>, Vec<(Vec<u32>, &'m TypeExpr)>);

impl DeclLts {
    pub fn new(g: &Globals, module: &ast::Module) -> DeclLts {
        let mut out = DeclLts { structs: HashMap::new(), enums: HashMap::new(), leaves: HashMap::new(), split_errs: HashMap::new() };
        let mut shapes: HashMap<DeclKey, Shape> = HashMap::new();
        for item in &module.items {
            match item {
                Item::Struct(s) => {
                    if let Some(id) = (0..g.struct_spans.len()).find(|&i| g.struct_spans[i] == s.name.span) {
                        let names: Vec<String> = s.lifetimes.iter().map(|l| l.name.name.clone()).collect();
                        out.structs.insert(id, names.clone());
                        shapes.insert(DeclKey::Struct(id), (names, s.fields.iter().enumerate().map(|(k, f)| (vec![k as u32], &f.ty)).collect()));
                    }
                }
                Item::Enum(e) => {
                    if let Some(id) = (0..g.enum_spans.len()).find(|&i| g.enum_spans[i] == e.name.span) {
                        let names: Vec<String> = e.lifetimes.iter().map(|l| l.name.name.clone()).collect();
                        out.enums.insert(id, names.clone());
                        let parts = e.variants.iter().enumerate().flat_map(|(v, var)| var.fields.iter().flatten().enumerate().map(move |(k, t)| (vec![crate::borrow::VARIANT | v as u32, k as u32], t))).collect();
                        shapes.insert(DeclKey::Enum(id), (names, parts));
                    }
                }
                _ => {}
            }
        }
        // (Milestone LT1b-2: the two-lifetime declarations' leaves, nested
        // ones first.)
        let mut memo: HashMap<DeclKey, Option<Vec<(Vec<u32>, u8)>>> = HashMap::new();
        let mut keys: Vec<DeclKey> = shapes.iter().filter(|(_, s)| s.0.len() == 2).map(|(k, _)| *k).collect();
        keys.sort();
        for k in keys {
            out.leaves_of(g, &shapes, k, &mut memo);
        }
        // (Where a part of both lifetimes in one place isn't split, for
        // `decl`'s error: each part of each two-lifetime declaration once;
        // a nested declaration's own refusal is told at it.)
        let mut keys: Vec<DeclKey> = shapes.iter().filter(|(_, s)| s.0.len() == 2).map(|(k, _)| *k).collect();
        keys.sort();
        for k in keys {
            let (names, parts) = &shapes[&k];
            let map = |n: &str| names.iter().position(|x| x == n).map(|i| i as u8);
            for (idx, (_, te)) in parts.iter().enumerate() {
                if let Err(at) = out.split_part(g, &shapes, &mut memo, te, Vec::new(), &map, &mut Vec::new()) {
                    let inner_refused = out.decl_n(g, at).is_some_and(|(k, n)| n == 2 && memo.get(&k).is_none_or(|x| x.is_none()));
                    if !inner_refused {
                        out.split_errs.insert((k, idx), (at.span, crate::parser::type_text(at)));
                    }
                }
            }
        }
        out.leaves = memo.into_iter().filter_map(|(k, v)| v.map(|v| (k, v))).collect();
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

    /// The declaration named `n` at `at`, if it is one of the program's.
    fn key_of(&self, g: &Globals, n: &str, at: Span) -> Option<DeclKey> {
        let key = g.key(n, at);
        if let Some(id) = g.struct_ids.get(key.as_ref()).filter(|id| self.structs.contains_key(id)) {
            return Some(DeclKey::Struct(*id));
        }
        g.enum_ids.get(key.as_ref()).filter(|id| self.enums.contains_key(id)).map(|id| DeclKey::Enum(*id))
    }

    /// The lifetimes of the declaration by key.
    fn names_of(&self, k: DeclKey) -> Option<&Vec<String>> {
        match k {
            DeclKey::Struct(id) => self.structs.get(&id),
            DeclKey::Enum(id) => self.enums.get(&id),
        }
    }

    /// The number of lifetimes a written type's name takes, and its key
    /// (a struct's or enum's; None for anything else).
    fn decl_n(&self, g: &Globals, te: &TypeExpr) -> Option<(DeclKey, usize)> {
        let (n, at) = match &te.kind {
            TypeExprKind::Name(n) => (n, te.span),
            TypeExprKind::Generic(id, _) => (&id.name, id.span),
            _ => return None,
        };
        let k = self.key_of(g, n, at)?;
        Some((k, self.names_of(k).map_or(0, |v| v.len())))
    }

    /// A two-lifetime declaration's leaves (milestone LT1b-2, §38.30.2),
    /// memoized; None where a part holds both lifetimes in one place (or a
    /// nested declaration's does).
    fn leaves_of(&self, g: &Globals, shapes: &HashMap<DeclKey, Shape>, k: DeclKey, memo: &mut HashMap<DeclKey, Option<Vec<(Vec<u32>, u8)>>>) -> Option<Vec<(Vec<u32>, u8)>> {
        if let Some(x) = memo.get(&k) {
            return x.clone();
        }
        // (Visiting: a declaration holding itself by value can't be split.)
        memo.insert(k, None);
        let (names, parts) = shapes.get(&k)?;
        if names.len() != 2 {
            return None;
        }
        let map = |n: &str| names.iter().position(|x| x == n).map(|i| i as u8);
        let mut out = Vec::new();
        for (path, te) in parts {
            if self.split_part(g, shapes, memo, te, path.clone(), &map, &mut out).is_err() {
                return None;
            }
        }
        memo.insert(k, Some(out.clone()));
        Some(out)
    }

    /// Split the part `te` at `path` of a two-lifetime declaration into
    /// leaves (milestone LT1b-2, §38.30.2), `map` giving its lifetimes'
    /// indexes: a part of one lifetime is a leaf; a tuple, or a nested
    /// two-lifetime declaration by value, is split further; any other part
    /// holding both is refused (Err: the type holding them).
    #[allow(clippy::too_many_arguments)]
    fn split_part<'t>(&self, g: &Globals, shapes: &HashMap<DeclKey, Shape>, memo: &mut HashMap<DeclKey, Option<Vec<(Vec<u32>, u8)>>>, te: &'t TypeExpr, path: Vec<u32>, map: &dyn Fn(&str) -> Option<u8>, out: &mut Vec<(Vec<u32>, u8)>) -> Result<(), &'t TypeExpr> {
        let mut s = std::collections::BTreeSet::new();
        self.lts_in(g, te, map, &mut s);
        match s.len() {
            0 => return Ok(()),
            1 => {
                out.push((path, *s.iter().next().unwrap()));
                return Ok(());
            }
            _ => {}
        }
        match &te.kind {
            TypeExprKind::Tuple(es) => {
                for (i, e) in es.iter().enumerate() {
                    let mut p = path.clone();
                    p.push(i as u32);
                    self.split_part(g, shapes, memo, e, p, map, out)?;
                }
                Ok(())
            }
            TypeExprKind::Name(_) | TypeExprKind::Generic(..) => {
                let Some((k, 2)) = self.decl_n(g, te) else { return Err(te) };
                // (Its type arguments hold no view: they'd be views the
                // nested declaration's leaves don't cover, LD273.)
                if let TypeExprKind::Generic(_, args) = &te.kind {
                    let mut a = std::collections::BTreeSet::new();
                    for x in args {
                        self.lts_in(g, x, map, &mut a);
                    }
                    if !a.is_empty() {
                        return Err(te);
                    }
                }
                let inner: Vec<Option<u8>> = (0..2).map(|j| te.lts.get(j).and_then(|l| map(&l.name))).collect();
                let Some(ls) = self.leaves_of(g, shapes, k, memo) else { return Err(te) };
                for (p, j) in ls {
                    let Some(o) = inner[j as usize] else { return Err(te) };
                    out.push((path.iter().copied().chain(p).collect(), o));
                }
                Ok(())
            }
            _ => Err(te),
        }
    }

    /// The lifetimes (by `map`) of the views a type written in a
    /// declaration holds, at its view positions (`positions`).
    fn lts_in(&self, g: &Globals, te: &TypeExpr, map: &dyn Fn(&str) -> Option<u8>, out: &mut std::collections::BTreeSet<u8>) {
        let mut ps = Vec::new();
        self.positions(g, te, &mut ps);
        for (l, _) in ps {
            if let Some(i) = l.and_then(|l| map(&l.name)) {
                out.insert(i);
            }
        }
    }

    /// The view positions of a type written in a declaration (milestone
    /// LT1b-2, D1), as `Walk::walk` finds them in a signature: a view's, a
    /// `str`'s (not E3′'s static ones, behind a view or as an element), a
    /// struct's or enum's declared ones; each with its written lifetime
    /// (None: elided, or `'_`) and, for a lone elided one, where a fix
    /// writes one (`true`: `<'a>` after it; `false`: `'a ` after the
    /// sigil, at the span's start).
    fn positions<'t>(&self, g: &Globals, te: &'t TypeExpr, out: &mut Vec<(Option<&'t Ident>, Option<(Span, bool)>)>) {
        let lt = |i: usize| te.lts.get(i).filter(|l| l.name != "_");
        let bare = |e: &TypeExpr| matches!(&e.kind, TypeExprKind::Name(n) if n == "str");
        match &te.kind {
            TypeExprKind::Ptr(inner, kw) | TypeExprKind::Slice(inner, kw) => {
                if *kw == ast::ViewKw::Raw {
                    return;
                }
                let skip = if matches!(te.kind, TypeExprKind::Ptr(..)) { 1 } else { 2 };
                out.push((lt(0), Some((Span { lo: te.span.lo + skip, hi: te.span.lo + skip }, false))));
                if !bare(inner) {
                    self.positions(g, inner, out);
                }
            }
            TypeExprKind::Box(inner) => match &inner.kind {
                TypeExprKind::Slice(e, _) if !bare(e) => self.positions(g, e, out),
                TypeExprKind::Slice(..) => {}
                _ => self.positions(g, inner, out),
            },
            TypeExprKind::Dyn(e) | TypeExprKind::Array(_, e) => {
                if !bare(e) {
                    self.positions(g, e, out);
                }
            }
            TypeExprKind::Name(n) if n == "str" => out.push((lt(0), Some((Span { lo: te.span.hi, hi: te.span.hi }, true)))),
            TypeExprKind::Name(_) | TypeExprKind::Generic(..) => {
                let n = self.decl_n(g, te).map_or(0, |x| x.1);
                for i in 0..n {
                    let fix = (n == 1 && te.lts.is_empty() && matches!(te.kind, TypeExprKind::Name(_))).then_some((Span { lo: te.span.hi, hi: te.span.hi }, true));
                    out.push((lt(i), fix));
                }
                if let TypeExprKind::Generic(_, args) = &te.kind {
                    for a in args {
                        self.positions(g, a, out);
                    }
                }
            }
            TypeExprKind::Tuple(es) => {
                for e in es {
                    self.positions(g, e, out);
                }
            }
            _ => {}
        }
    }
}

/// Every lifetime written in `te` (but `'_`), with nothing decided.
pub(crate) fn written(te: &TypeExpr, out: &mut Vec<Ident>) {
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
            Item::Struct(s) => decl(g, dl, dl.key_of(g, &s.name.name, s.name.span), &s.name.name, &s.lifetimes, s.fields.iter().map(|f| (f.name.name.clone(), &f.ty)), diags),
            Item::Enum(e) => decl(g, dl, dl.key_of(g, &e.name.name, e.name.span), &e.name.name, &e.lifetimes, e.variants.iter().flat_map(|v| v.fields.iter().flatten().enumerate().map(move |(k, t)| (format!("{}.{k}", v.name.name), t))), diags),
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
        let decl = dl.of(g, &h.ty.name, h.ty.span).cloned().unwrap_or_default();
        header(&h.lifetimes, &h.arg_lts, &decl, &h.ty.name, h.ty.span, false, diags);
    }
}

/// An `impl` header's lifetimes (inherent, or a trait's: LD50) against
/// the type's declaration.
fn header(lts: &[ast::LifetimeParam], args: &[Ident], decl: &[String], ty: &str, at: Span, trait_: bool, diags: &mut Diags) {
    let decl_n = decl.len();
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
    if decl_n >= 3 {
        // (The declaration is refused.)
        return;
    }
    let plural = |n: usize| if n == 1 { "lifetime" } else { "lifetimes" };
    for (i, a) in args.iter().enumerate() {
        if a.name == "_" {
            continue;
        }
        // (Milestone LT1b-2, LD260: each lifetime once.)
        if decl_n == 2 && a.name != "static" && args[..i].iter().any(|b| b.name == a.name) {
            diags.push(not_yet2(a.span, &a.name, "twice in an `impl`'s type").note(None, "an `impl` of a struct or enum with two lifetimes names each of them once (`impl<'a, 'b> Two<'a, 'b>`), or none (`impl Two`)"));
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
        let d = if decl_n == 0 { format!("`{}` takes no lifetime: it holds no views", shown(ty)) } else { format!("`{}` takes {decl_n} {}", shown(ty), plural(decl_n)) };
        diags.push(Diag::error(at, d));
    } else if decl_n == 2 && !args.is_empty() && args.len() < 2 {
        diags.push(Diag::error(args[0].span, format!("`{}` takes 2 lifetimes (`'{}`, `'{}`): write both, or none to elide them", shown(ty), decl[0], decl[1])));
    }
    for l in lts {
        if !args.iter().any(|a| a.name == l.name.name) {
            let d = if decl_n == 0 {
                format!("`'{}` isn't used by the `impl`'s type: `{}` holds no views (takes no lifetime): delete `'{}`", l.name.name, shown(ty), l.name.name)
            } else if args.iter().filter(|a| a.name != "_").count() >= decl_n {
                format!("`'{}` isn't used by the `impl`'s type: `{}` takes {decl_n} {}: delete `'{}`", l.name.name, shown(ty), plural(decl_n), l.name.name)
            } else {
                format!("`'{}` isn't used by the `impl`'s type: write `{}<'{}>`", l.name.name, shown(ty), l.name.name)
            };
            diags.push(Diag::error(l.name.span, d));
        }
    }
}

/// A struct's or enum's lifetimes (V-b1's mark, LD6) and its fields'
/// written ones (E7: the one lifetime, or `'_`). Milestone LT1b-2 (plan
/// §38.30.3 D1, LD250, LD251): two lifetimes, each view position of a
/// field written, its parts split into leaves of one lifetime; a third
/// lifetime "not yet". `ty`: the declaration's name; `fields`: each
/// field's name (a variant's value `A.0`) and type.
#[allow(clippy::too_many_arguments)]
fn decl<'t>(g: &Globals, dl: &DeclLts, key: Option<DeclKey>, ty: &str, lts: &[ast::LifetimeParam], fields: impl Iterator<Item = (String, &'t TypeExpr)>, diags: &mut Diags) {
    for l in lts.iter().skip(2) {
        diags.push(
            Diag::error(l.name.span, format!("`'{}` is a third lifetime: a struct or enum with more than two lifetimes isn't in Kl yet", l.name.name))
                .note(None, "Kl takes one or two lifetimes per struct or enum (`struct Two<'a, 'b>`): each view it holds lives for one of them"),
        );
    }
    for l in lts {
        if let Some(b) = l.bounds.first() {
            let nyt = if lts.len() >= 2 { not_yet2 } else { not_yet };
            diags.push(nyt(b.span, &b.name, "as a declaration's bound"));
        }
    }
    let one = lts.first().map(|l| l.name.name.as_str());
    let two = lts.len() == 2;
    // (Verify1 NIT 1, LD290: a declared `'_` in a two-lifetime declaration
    // names nothing a field could write; rustc's E0637.)
    if two {
        for l in lts.iter().filter(|l| l.name.name == "_") {
            diags.push(Diag::error(l.name.span, format!("`'_` can't be declared: name `{}`'s lifetime (`'a`, `'b`)", shown(ty))).note(None, "`'_` is an elided lifetime in a use; a struct's or enum's lifetimes are declared by name (Rust's E0637)"));
        }
    }
    let names: Vec<&str> = lts.iter().take(2).map(|l| l.name.name.as_str()).collect();
    let fields: Vec<(String, &TypeExpr)> = fields.collect();
    // (Milestone LT1b-2, LD281: each of two lifetimes is written in a
    // field, as V-b1's mark marks a struct holding a view; rustc's E0392.)
    if two {
        // (Core NIT 1: a lifetime written where no view of it can be, on
        // E3′'s static `str` or in a function type, is LD130's "not yet",
        // as in a signature.)
        let mut fixed = Vec::new();
        for (_, t) in &fields {
            storage_written(t, false, &mut fixed);
        }
        for (l, fnty) in &fixed {
            diags.push(not_yet2(l.span, &l.name, if *fnty { "in a function type" } else { "on a `str` kept in storage" }));
        }
        // (Used: written at a view position, `positions`.)
        let mut used: Vec<Ident> = Vec::new();
        for (_, t) in &fields {
            let mut ps = Vec::new();
            dl.positions(g, t, &mut ps);
            used.extend(ps.into_iter().filter_map(|(l, _)| l.cloned()));
        }
        let uses = |n: &str| used.iter().any(|u| u.name == n);
        // (An elided view is E7's error instead.)
        let elided = fields.iter().any(|(_, t)| {
            let mut ps = Vec::new();
            dl.positions(g, t, &mut ps);
            ps.iter().any(|(l, _)| l.is_none())
        });
        let foreign = used.iter().any(|u| !names.contains(&u.name.as_str()));
        if !elided && !foreign && fixed.is_empty() && (uses(names[0]) || uses(names[1])) {
            for l in lts.iter().take(2).filter(|l| l.name.name != "_" && !uses(&l.name.name)) {
                diags.push(Diag::error(l.name.span, format!("`{}` doesn't use `'{}`: write it on a view a field holds, or remove it", shown(ty), l.name.name)).note(None, "each of a struct's or enum's two lifetimes is the lifetime of views it holds (Rust's E0392)"));
            }
        }
    }
    for (idx, (fname, t)) in fields.into_iter().enumerate() {
        let mut ls = Vec::new();
        written(t, &mut ls);
        let mut bad = false;
        for l in ls {
            if l.name == "static" {
                diags.push(if two { not_yet2(l.span, "static", "in a field") } else { not_yet(l.span, "static", "in a field") });
                bad = true;
            } else if Some(l.name.as_str()) == one && one != Some("_") && lts.len() == 1 {
                if !CHECKER {
                    diags.push(not_yet(l.span, &l.name, "in a field"));
                }
            } else if two && names.contains(&l.name.as_str()) {
            } else if two {
                diags.push(Diag::error(l.span, format!("`'{}` isn't declared: this declaration's lifetimes are `'{}` and `'{}`", l.name, names[0], names[1])));
                bad = true;
            } else if lts.len() < 2 {
                let d = match one {
                    Some(m) if m != "_" => Diag::error(l.span, format!("`'{}` isn't declared: this declaration's lifetime is `'{m}`", l.name)).fix(format!("use `'{m}`"), vec![(l.span, format!("'{m}"))]),
                    _ => Diag::error(l.span, format!("`'{}` isn't declared: declare it, `<'{}>`", l.name, l.name)),
                };
                diags.push(d);
            }
        }
        // (Milestone LT1b-2: a nested two-lifetime declaration takes both
        // lifetimes, in any declaration.)
        bad |= nested_counts(g, dl, t, two, diags);
        if !two || lts.len() > 2 || bad {
            continue;
        }
        // E7 with two lifetimes: every view position written.
        let mut ps = Vec::new();
        dl.positions(g, t, &mut ps);
        if let Some((_, fix)) = ps.iter().find(|(l, _)| l.is_none()) {
            let at = ps.iter().find_map(|(l, f)| if l.is_none() { f.map(|f| f.0) } else { None }).unwrap_or(t.span);
            let mut d = Diag::error(if fix.is_some() { at } else { t.span }, format!("`{}` has two lifetimes: say which `{fname}` lives for", shown(ty)))
                .note(None, format!("in a struct or enum with two lifetimes, each view a field holds is written with one of them (`str<'{}>`, `*'{} T`)", names[0], names[0]));
            if ps.iter().filter(|(l, _)| l.is_none()).count() == 1
                && let Some((sp, after)) = fix
            {
                for n in &names {
                    let text = if *after { format!("<'{n}>") } else { format!("'{n} ") };
                    d = d.fix(format!("write `'{n}`"), vec![(*sp, text)]);
                }
            }
            diags.push(d);
            continue;
        }
        // (The part's split, found where the leaves were: `DeclLts::new`.)
        if let Some((at, text)) = key.and_then(|k| dl.split_errs.get(&(k, idx))) {
            diags.push(
                Diag::error(*at, format!("`{fname}` holds views of two lifetimes in one place (`{text}`): Kl doesn't take that yet"))
                    .note(None, "each part of a struct or enum with two lifetimes holds views of one of them, or is split by value into such parts (fields, tuple elements, a nested struct's or enum's parts); a view of a struct holding views, or an owner or `Option` of both, isn't split"),
            );
        }
    }
}

/// The lifetimes written in a declaration's field type where no view of
/// them can be (milestone LT1b-2, core NIT 1): on E3′'s static `str`
/// (behind a view, an element) and in a function type (`true`).
fn storage_written(te: &TypeExpr, storage: bool, out: &mut Vec<(Ident, bool)>) {
    let bare = |e: &TypeExpr| matches!(&e.kind, TypeExprKind::Name(n) if n == "str");
    match &te.kind {
        TypeExprKind::Fn(..) => {
            let mut ls = Vec::new();
            written(te, &mut ls);
            out.extend(ls.into_iter().map(|l| (l, true)));
        }
        TypeExprKind::Name(_) if storage && bare(te) => out.extend(te.lts.iter().filter(|l| l.name != "_" && l.name != "static").map(|l| (l.clone(), false))),
        TypeExprKind::Ptr(e, kw) | TypeExprKind::Slice(e, kw) if *kw != ast::ViewKw::Raw => storage_written(e, true, out),
        TypeExprKind::Box(e) => match &e.kind {
            TypeExprKind::Slice(x, _) => storage_written(x, true, out),
            _ => storage_written(e, false, out),
        },
        TypeExprKind::Dyn(e) | TypeExprKind::Array(_, e) => storage_written(e, true, out),
        TypeExprKind::Generic(_, args) | TypeExprKind::Tuple(args) => args.iter().for_each(|a| storage_written(a, false, out)),
        _ => {}
    }
}

/// Milestone LT1b-2 (D1, D2): a two-lifetime declaration named in a
/// declaration's field takes both lifetimes (in a one-lifetime
/// declaration, none too: E7 gives both its one); its error. Whether one
/// was told.
fn nested_counts(g: &Globals, dl: &DeclLts, te: &TypeExpr, two: bool, diags: &mut Diags) -> bool {
    let mut bad = false;
    if let Some((k, 2)) = dl.decl_n(g, te) {
        let given = te.lts.len();
        if given != 2 && !(given == 0 && !two) {
            let ns = dl.names_of(k).cloned().unwrap_or_default();
            let n = match &te.kind {
                TypeExprKind::Generic(id, _) => id.name.clone(),
                TypeExprKind::Name(n) => n.clone(),
                _ => String::new(),
            };
            let at = te.lts.first().map_or(te.span, |l| l.span);
            diags.push(Diag::error(at, format!("`{}` takes 2 lifetimes (`'{}`, `'{}`): write both", shown(&n), ns[0], ns[1])));
            bad = true;
        }
    }
    let mut sub = |e: &TypeExpr| bad |= nested_counts(g, dl, e, two, diags);
    match &te.kind {
        TypeExprKind::Ptr(e, _) | TypeExprKind::Slice(e, _) | TypeExprKind::Box(e) | TypeExprKind::Dyn(e) | TypeExprKind::Array(_, e) => sub(e),
        TypeExprKind::Generic(_, args) | TypeExprKind::Tuple(args) => args.iter().for_each(sub),
        _ => {}
    }
    bad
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
    header(&im.lifetimes, &im.head.lts, decl.map_or(&[][..], |v| &v[..]), &tyname, tyspan, true, diags);
    for x in im.trait_.args.iter().chain(im.trait_.bindings.iter().map(|x| &x.1)) {
        refuse_all(x, "in an `impl`'s trait", diags);
    }
    // The `impl`'s lifetime: the header's, or the declaration's (LD6).
    let own: Option<&str> = match im.lifetimes.first() {
        Some(l) => Some(&l.name.name),
        None => decl.and_then(|v| v.first()).map(|s| s.as_str()),
    };
    // (Milestone LT1b-2, LD260: an associated type's value of a
    // two-lifetime type's `impl` names neither lifetime, written or elided:
    // VB63's "the self type's lifetime" has no single answer.)
    if decl.is_some_and(|v| v.len() == 2) {
        for (_, t) in &im.assoc {
            let mut ls = Vec::new();
            written(t, &mut ls);
            for l in &ls {
                diags.push(not_yet2(l.span, &l.name, "in an associated type of a type with two lifetimes"));
            }
            let mut ps = Vec::new();
            dl.positions(g, t, &mut ps);
            if ls.is_empty() && !ps.is_empty() {
                diags.push(Diag::error(t.span, format!("`{}` has two lifetimes: an associated type's view can't take one of them yet", shown(&tyname))).note(None, "Kl doesn't take a lifetime in an associated type of a struct or enum with two lifetimes yet"));
            }
        }
        for c in &im.consts {
            refuse_all(&c.ty, "in a constant's type", diags);
        }
        for w in &im.wheres {
            refuse_all(&w.ty, "in a `where` clause", diags);
        }
        return;
    }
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
    /// The `impl`'s lifetimes, for its receiver (LD6, LD38), by the
    /// declaration's index (milestone LT1b-2: two).
    impl_lt: Vec<u32>,
    pairs: Vec<(u32, u32)>,
    /// A lifetime written outside the receiver (`by_regions`).
    wrote: bool,
    /// The current parameter's fresh own and held lifetimes (E1′).
    fresh: [Option<u32>; 2],
    /// Milestone LT1b-2 (E1′): the current parameter's fresh lifetimes of
    /// an elided two-lifetime declaration, by its index.
    fresh2: [Option<u32>; 2],
    /// Milestone LT1b-2 (D3): each two-lifetime declaration's use the walk
    /// met (by the written type's address), with each lifetime's label
    /// (None: the result's elided one).
    seen2: Vec<(usize, [Option<u32>; 2])>,
    labels: [Vec<u32>; 3],
    ret_elided: bool,
    /// The result's F8 pointee labels, as the walk saw them (LT1p-c11);
    /// collecting while `f8_in`.
    f8_ret: Vec<u32>,
    f8_in: bool,
    receiver: bool,
    /// Where a fix declaring a lifetime inserts it, and how (`<'a>` or
    /// `'a, `).
    declare_at: (Span, bool),
    /// Elided lifetimes made so far (`'1`, `'2`, ...).
    nfresh: u32,
    /// The function's name as written (for messages).
    fname: String,
    /// The type the walk started from (a parameter's or the result's), for
    /// F8's top-level positions (milestone LT1+).
    top: *const TypeExpr,
    diags: Vec<Diag>,
}

impl Walk<'_> {
    fn new_lt(&mut self, name: String) -> u32 {
        self.names.push(name);
        (self.names.len() - 1) as u32
    }

    /// One view position: its written lifetime (or none), in `region`,
    /// inside the views `enclosing`. `slot`: a two-lifetime declaration's
    /// lifetime by its index (milestone LT1b-2; elided, it takes E1′'s
    /// fresh lifetime of that index), None anywhere else;
    /// `receiver_impl`: the receiver's type, whose elided ones are the
    /// `impl`'s (by `slot`'s index, the first for None).
    fn pos(&mut self, w: Option<&Ident>, region: Region, enclosing: &[u32], receiver_impl: bool, slot: Option<usize>) -> Option<u32> {
        let j = slot.unwrap_or(0);
        let l = match w.filter(|w| w.name != "_") {
            None if receiver_impl && self.impl_lt.len() > j => self.impl_lt[j],
            None => match region {
                Region::Ret => {
                    self.ret_elided = true;
                    return None;
                }
                Region::Own | Region::Held => {
                    // (E1′ with two: a declared lifetime's own fresh one.)
                    let (two, i) = match slot {
                        Some(j) => (true, j),
                        None => (false, if region == Region::Own { 0 } else { 1 }),
                    };
                    let cell = if two { self.fresh2 } else { self.fresh };
                    match cell[i] {
                        Some(l) => l,
                        None => {
                            self.nfresh += 1;
                            let l = self.new_lt(self.nfresh.to_string());
                            if two { self.fresh2[i] = Some(l) } else { self.fresh[i] = Some(l) }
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
                            .fix("delete the lifetime", vec![(self.g.lt_cut(w.span), String::new())]),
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
        if self.f8_in && region == Region::Ret && !self.f8_ret.contains(&l) {
            self.f8_ret.push(l);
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
                let label = self.pos(te.lts.first(), region, enclosing, false, None);
                if let Some(l) = label {
                    enclosing.push(l);
                }
                let inner_region = if top_held { Region::Held } else { region };
                // (LT1p-c11, LD739: the result's F8 pointee's labels.)
                let f8_top = region == Region::Ret && std::ptr::eq(te, self.top) && f8_sig(te);
                if f8_top {
                    self.f8_in = true;
                }
                // (Milestone LT1+, F8, LD539, LD545: at the top of a parameter
                // or the result, a `str` behind a view may name a lifetime.)
                if Self::bare_str(inner) && std::ptr::eq(te, self.top) && f8_sig(te) {
                    self.g.f8.set(true);
                    self.pos(inner.lts.first(), inner_region, enclosing, false, None);
                } else if Self::bare_str(inner) {
                    self.static_pos(inner);
                } else {
                    self.walk(inner, inner_region, enclosing, false);
                }
                self.f8_in = false;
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
                self.pos(te.lts.first(), region, enclosing, false, None);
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
                        self.pos(te.lts.first(), region, enclosing, recv, None);
                    }
                    // Milestone LT1b-2 (D2): both lifetimes, or none.
                    2 => {
                        let recv = self.receiver;
                        if te.lts.len() != 2 && !te.lts.is_empty() {
                            // (Told once: the receiver's type is the `impl`'s
                            // header, which `header` checks. The ones written
                            // are taken, none elided: no elision error after
                            // the count's, MINOR 5.)
                            if !recv {
                                let at = te.lts.first().map_or(te.span, |l| l.span);
                                self.diags.push(Diag::error(at, format!("`{}` takes 2 lifetimes (`'{}`, `'{}`): write both, or none to elide them", shown(n), dl[0], dl[1])).note(None, "Rust's E0107"));
                            }
                            for l in te.lts.iter().take(2) {
                                self.pos(Some(l), region, enclosing, recv, None);
                            }
                        } else {
                            let mut ls = [None, None];
                            for (j, l) in ls.iter_mut().enumerate() {
                                *l = self.pos(te.lts.get(j), region, enclosing, recv, Some(j));
                            }
                            self.seen2.push((te as *const TypeExpr as usize, ls));
                        }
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

/// Milestone LT1b-2 (D3): the two-lifetime declaration a parameter's or
/// result's written type `te` is (by value: `false`) or views (a `*` or
/// `*const` of one: `true`), with the labels the walk gave its lifetimes
/// (None: the result's elided one); None when the resolved type `t` isn't
/// that declaration's (a `Self`, a projection: not split, LT1's whole).
fn split_at(dl: &DeclLts, g: &Globals, seen: &[(usize, [Option<u32>; 2])], te: &TypeExpr, t: &Type, d: &Defs) -> Option<(DeclKey, bool, [Option<u32>; 2])> {
    let (inner, held, tt) = match (&te.kind, t) {
        (TypeExprKind::Ptr(e, ast::ViewKw::Plain | ast::ViewKw::Const), Type::Ptr(x, View::Mut | View::Const)) => (&**e, true, &**x),
        _ => (te, false, t),
    };
    let (k, 2) = dl.decl_n(g, inner)? else { return None };
    let id = match tt {
        Type::Struct(id) => DeclKey::Struct(d.structs[*id].inst.as_ref().map_or(*id, |x| x.0)),
        Type::Tagged(id) | Type::Enum(id) => DeclKey::Enum(d.enums[*id].inst.as_ref().map_or(*id, |x| x.0)),
        _ => return None,
    };
    if id != k {
        return None;
    }
    let ls = seen.iter().find(|x| x.0 == inner as *const TypeExpr as usize)?.1;
    Some((k, held, ls))
}

fn refuse_all_into(te: &TypeExpr, what: &str, out: &mut Vec<Diag>) {
    let mut ls = Vec::new();
    written(te, &mut ls);
    for l in ls {
        out.push(not_yet(l.span, &l.name, what));
    }
}

/// The lifetimes declared around function `f` and by it (milestone LT3b,
/// M7, LD469): its `impl`'s (the header's, or its type's declared ones)
/// and its own, which LD139's help must not declare again.
pub fn around(g: &Globals, dl: &DeclLts, f: &ast::FnDecl) -> Vec<String> {
    let mut out: Vec<String> = f.lifetimes.iter().map(|l| l.name.name.clone()).collect();
    if let Some(m) = &f.method {
        out.extend(m.lifetimes.iter().map(|l| l.name.name.clone()));
        out.extend(dl.of(g, &m.ty.name, m.ty.span).cloned().unwrap_or_default());
    }
    out
}

/// The fix "write `'static` for `'a`" of `'a: 'static` (KF16): the
/// parameter deleted (`item_cut`), and `'static` written for each `'a` in
/// the rest of the signature.
fn static_for(g: &Globals, f: &ast::FnDecl, lp: &ast::LifetimeParam) -> Vec<(Span, String)> {
    let name = &lp.name.name;
    let last = lp.bounds.last().map_or(lp.name.span.hi, |b| b.span.hi);
    let mut out = vec![(g.lt_cut(Span { lo: lp.name.span.lo, hi: last }), String::new())];
    let mut ls = Vec::new();
    for p in &f.params {
        written(&p.ty, &mut ls);
    }
    if let Some(r) = &f.ret {
        written(r, &mut ls);
    }
    for gp in &f.generics {
        for b in &gp.bounds {
            bound_written(b, &mut ls);
        }
    }
    for w in &f.wheres {
        written(&w.ty, &mut ls);
        for b in &w.bounds {
            bound_written(b, &mut ls);
        }
    }
    for x in f.lifetimes.iter().filter(|x| x.name.name != *name) {
        ls.extend(x.bounds.iter().cloned());
    }
    ls.extend(f.t_outlives.iter().map(|(_, l)| l.clone()));
    let mut at: Vec<Span> = ls.into_iter().filter(|l| l.name == *name).map(|l| l.span).collect();
    at.sort_by_key(|s| (s.lo, s.hi));
    at.dedup();
    out.extend(at.into_iter().map(|s| (s, "'static".to_string())));
    out
}

/// A bound's written lifetimes (its arguments' and bindings').
fn bound_written(b: &ast::BoundRef, out: &mut Vec<Ident>) {
    for a in &b.args {
        written(a, out);
    }
    for (_, t) in &b.bindings {
        written(t, out);
    }
}

/// Function `id`'s regions (E1′–E9), with the names-level errors of its
/// written lifetimes. None for a function no lifetime routing applies to
/// (no view parameter or result).
#[allow(clippy::too_many_arguments)]
pub fn of_fn(g: &Globals, dl: &DeclLts, f: &ast::FnDecl, id: usize, params: &[Type], ret: &Type, diags: &mut Diags) -> Option<FnRegions> {
    let defs = g.defs();
    let trait_fn = g.funcs[id].trait_fn.is_some();
    let mut w = Walk { g, dl, names: vec!["static".to_string()], env: Vec::new(), impl_lt: Vec::new(), pairs: Vec::new(), wrote: false, fresh: [None, None], fresh2: [None, None], seen2: Vec::new(), labels: [Vec::new(), Vec::new(), Vec::new()], ret_elided: false, f8_ret: Vec::new(), f8_in: false, receiver: false, declare_at: (Span::default(), true), nfresh: 0, fname: shown(&f.name.name).rsplit(['.', ':']).next().unwrap_or("").to_string(), top: std::ptr::null(), diags: Vec::new() };
    w.declare_at = match (f.lifetimes.first(), f.generics.first()) {
        (Some(l), _) => (Span { lo: l.name.span.lo, hi: l.name.span.lo }, false),
        (None, Some(g0)) => (Span { lo: g0.span.lo, hi: g0.span.lo }, false),
        (None, None) => (Span { lo: f.name.span.hi, hi: f.name.span.hi }, true),
    };
    // The `impl`'s lifetime (LD6): its header's, or its type's declared one.
    // (Milestone LT1b-2, D2: two, by the type's positions in the header,
    // `impl<'p, 'q> Two<'q, 'p>`, or the declaration's names.)
    if let Some(m) = &f.method {
        let decl = dl.of(g, &m.ty.name, m.ty.span).cloned().unwrap_or_default();
        // (The receiver's type is written with the header's arguments,
        // `Two<'q, 'p>`, so its positions take them; `impl Two` gives it
        // the declaration's, by index.)
        let lts: Vec<String> = if decl.len() == 2 {
            if m.lifetimes.is_empty() { decl.clone() } else { m.lifetimes.iter().map(|l| l.name.name.clone()).collect() }
        } else {
            match m.lifetimes.first() {
                Some(l) => vec![l.name.name.clone()],
                None => decl.iter().filter(|_| decl.len() == 1).cloned().filter(|n| n != "_").collect(),
            }
        };
        for n in lts {
            let l = w.new_lt(n.clone());
            w.env.push((n, l));
            w.impl_lt.push(l);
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
                        .fix(format!("write `'static` for `'{}`", lp.name.name), static_for(g, f, lp)),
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
    let mut split: Vec<Option<Split>> = Vec::new();
    let mut obj: Vec<Option<u32>> = Vec::new();
    // Milestone LT2x (X1, X3, LD560, LD580): a written `+ 'a` at the top
    // level of a parameter's or the result's type, in a function or
    // inherent method that isn't generic, is a position of `'a` (a trait's
    // method, a generic function, a nested one keep "not yet" in `walk`).
    let generic = !g.funcs[id].generics.is_empty();
    let obj_lt = |te: &TypeExpr, w: &Walk| -> Option<u32> {
        if trait_fn || generic {
            return None;
        }
        let TypeExprKind::Box(inner) = &te.kind else { return None };
        let TypeExprKind::Object(_) = &inner.kind else { return None };
        let l = inner.lts.first().filter(|l| l.name != "_" && l.name != "static")?;
        w.env.iter().rev().find(|(n, _)| *n == l.name).map(|x| x.1)
    };
    for (k, p) in f.params.iter().enumerate() {
        w.fresh = [None, None];
        w.fresh2 = [None, None];
        w.labels[0].clear();
        w.labels[1].clear();
        w.receiver = k == 0 && recv.is_some();
        let pt = params.get(k).cloned().unwrap_or(Type::Error);
        // (Milestone LT1+, F8: an F8 position's target is held, as a view
        // struct's.)
        let f8 = f8_sig(&p.ty) && crate::types::f8_ptr(&pt, &crate::types::Defs { f8: true, ..defs });
        let top_held = (crate::types::viewed_struct(&pt, &defs).is_some() && matches!(p.ty.kind, TypeExprKind::Ptr(..) | TypeExprKind::Slice(..))) || f8;
        let o = obj_lt(&p.ty, &w);
        obj.push(o);
        w.top = &p.ty;
        match o {
            Some(l) => {
                w.wrote = true;
                w.labels[0].push(l);
            }
            None => w.walk(&p.ty, Region::Own, &mut Vec::new(), top_held),
        }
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
        // (Milestone LT1b-2, D3: a split parameter.)
        split.push(split_at(dl, g, &w.seen2, &p.ty, &pt, &defs).and_then(|(decl, held, ls)| Some(Split { decl, held, lts: [ls[0]?, ls[1]?] })));
    }
    w.receiver = false;
    let obj_ret = f.ret.as_ref().and_then(|rt| obj_lt(rt, &w));
    if let Some(rt) = &f.ret {
        w.top = rt;
        match obj_ret {
            Some(l) => {
                w.wrote = true;
                w.labels[2].push(l);
            }
            None => w.walk(rt, Region::Ret, &mut Vec::new(), false),
        }
    }
    // (Milestone LT1b-2, D3: a split result, its elided lifetimes given
    // the elision's answer below.)
    let ret_seen = f.ret.as_ref().and_then(|rt| split_at(dl, g, &w.seen2, rt, ret, &defs)).filter(|x| !x.1);
    let mut elided_answer: Option<u32> = None;
    let mut ret_labels = std::mem::take(&mut w.labels[2]);
    let mut by_regions = w.wrote;
    // Trait methods take no written lifetime in LT1 (LD35's compare isn't
    // built): "not yet". (LD739 relies on this, its argument 4: a `dyn`
    // call's callee has no F8 result.)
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
    let mut ret_r = if crate::types::view_like(ret, &defs) || obj_ret.is_some() { Ret::Labels(Vec::new()) } else { Ret::NotView };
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
            ([], _) => {
                ret_labels.push(STATIC);
                elided_answer = Some(STATIC);
            }
            // E6′: one parameter, a view of a rule 4 target, two lifetimes.
            ([k], _) if vs(*k) && own[*k].len() <= 1 && held[*k].len() == 1 && ret_labels.is_empty() => ret_r = Ret::E6Pending(*k),
            (_, [l]) => {
                ret_labels.push(*l);
                elided_answer = Some(*l);
            }
            // E5: the receiver (inherent methods only).
            _ if recv.is_some_and(|r| r != ast::Recv::Value) && cands.contains(&0) && !trait_fn && CHECKER => {
                by_regions = true;
                if vs(0) && own[0].len() <= 1 && held[0].len() == 1 && ret_labels.is_empty() {
                    ret_r = Ret::E6Pending(0);
                } else if own[0].len() == 1 {
                    ret_labels.push(own[0][0]);
                    elided_answer = Some(own[0][0]);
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
    // (Milestone LT1b-2, E2: a split candidate's several lifetimes are
    // named even with nothing written, LD259.)
    // (Not a trait's method, which routes as the trait, LD131: its result
    // views the whole of what the receiver holds, LT1's, LD283.)
    // (With several candidates, the one-input rule tells it: verify1
    // NIT 3, one error at the span.)
    let cands = crate::types::view_sources(params, ret, &defs).unwrap_or_default();
    let split_cand = name_it && !trait_fn && cands.len() == 1 && cands.iter().any(|&k| split.get(k).is_some_and(|s| s.is_some()));
    if name_it {
        ret_r = Ret::NotView;
        if by_regions || split_cand {
            let at = f.ret.as_ref().map_or(f.name.span, |r| r.span);
            let full = shown(&f.name.name);
            let fname = full.rsplit(['.', ':']).next().unwrap_or("").to_string();
            let with = |n: &str| g.lt_text(ret, false).replace("'a", &format!("'{n}"));
            // (LT1f-3: the `impl`'s lifetime when there is one, LD136's
            // `Self`; else one of the function's own; else a new one.)
            // (Milestone LT1b-2: an `impl` of two lifetimes; its own type as
            // the result, `Self`, takes both.)
            let impl_key = f.method.as_ref().and_then(|m| dl.key_of(g, &m.ty.name, m.ty.span));
            let ret_key = match ret {
                Type::Struct(id) => Some(DeclKey::Struct(defs.structs[*id].inst.as_ref().map_or(*id, |x| x.0))),
                Type::Tagged(id) | Type::Enum(id) => Some(DeclKey::Enum(defs.enums[*id].inst.as_ref().map_or(*id, |x| x.0))),
                _ => None,
            };
            let impl_two = (w.impl_lt.len() == 2).then(|| f.method.as_ref().map(|m| shown(&m.ty.name))).flatten();
            let help = match (w.impl_lt.first().copied(), f.lifetimes.first()) {
                (Some(_), None) if impl_two.is_some() && impl_key.is_some() && impl_key == ret_key => {
                    let (a, b) = (&w.names[w.impl_lt[0] as usize], &w.names[w.impl_lt[1] as usize]);
                    format!("the `impl`'s lifetimes are `'{a}` and `'{b}`: write them on the result, `-> {}<'{a}, '{b}>`, and on the parameters it views (`Self` has its lifetimes elided)", impl_two.unwrap())
                }
                (Some(_), None) if impl_two.is_some() => {
                    let (a, b) = (&w.names[w.impl_lt[0] as usize], &w.names[w.impl_lt[1] as usize]);
                    format!("the `impl`'s lifetimes are `'{a}` and `'{b}`: write the one the result lives for on it, `-> {}`, and on the parameters it views", with(a))
                }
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
    let ret_split = match (&ret_r, ret_seen) {
        (Ret::Labels(_), Some((decl, _, ls))) => {
            let a = |x: Option<u32>| x.or(elided_answer);
            a(ls[0]).zip(a(ls[1])).map(|(x, y)| (decl, [x, y]))
        }
        _ => None,
    };
    Some(FnRegions { trait_fn, by_regions, names: w.names, own, held, ret: ret_r, out, split, ret_split, obj, obj_ret, t_out: Vec::new(), ret_f8: w.f8_ret })
}

/// Is `te`, the whole type of a parameter or the result, an F8 position
/// as written (milestone LT1+, plan §38.35 F8, LD539, LD545): a view (not
/// raw) whose target writes a lifetime other than `'static`? Only at the
/// top: one nested in a tuple, `Option`, `Result` or array keeps the
/// "kept in storage" refusal (LD545).
pub fn f8_sig(te: &TypeExpr) -> bool {
    match &te.kind {
        TypeExprKind::Ptr(inner, kw) if *kw != ast::ViewKw::Raw => {
            let mut ls = Vec::new();
            written(inner, &mut ls);
            ls.iter().any(|l| l.name != "static" && l.name != "_")
        }
        _ => false,
    }
}
