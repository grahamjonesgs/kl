//! Named lifetimes in the language server (milestone LT3a, plan §38.32):
//! what each `'name` of the document is, and the requests on lifetimes.
//!
//! A quoted name (`'a`; `'a'` is a character, another token) is a loop
//! label after `break` or `continue` and before `: loop`, `: while`, `:
//! for` or `: {`; anywhere else it is a lifetime. A lifetime is bound by
//! the innermost declaration of its name around it, found from the syntax
//! tree: a function's `<'a>` (the function), an `impl`'s `impl<'a>` (the
//! block), a struct's or enum's `<'a>` (the declaration, and every `impl`
//! of the type that writes no lifetime of its own, which names the
//! declared one: LD6, LD44). `'static` and `'_` are bound by nothing.
//!
//! From that: hover on a lifetime (its binder and bounds), go to its
//! definition, its references (within its binder's scope), its rename
//! (lsp_rename.rs: refused for `'static`, `'_`, an undeclared lifetime or
//! a new name that clashes), and semantic tokens (lifetime or label).
//! Hover on a function shows its signature with the elided lifetimes
//! named as Kl would write them, and the quick fix "name the lifetime"
//! answers the one-input error (E2's help, lsp_fix.rs).

use super::*;
use crate::lexer;
use crate::names::regions::{FnRegions, Ret, STATIC};

/// A quoted name's kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Lifetime,
    Label,
}

/// A quoted name of the document: its span (the quote included).
#[derive(Clone, Debug)]
pub(super) struct Quote {
    pub span: Span,
    pub name: String,
    pub kind: Kind,
    /// A label before its loop (`'outer: loop`), or a lifetime where it
    /// is declared.
    pub decl: bool,
    /// A lifetime's binder (an index of `binders`).
    pub binder: Option<usize>,
}

/// What declares a lifetime.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Owner {
    /// A function, by its header as written (`fn longest<'a>`).
    Fn(String),
    /// An `impl` block (`impl<'a> Lexer<'a>`, `impl<'a> Show for Rest<'a>`),
    /// and whether it is a trait's.
    Impl(String, bool),
    /// A struct or enum (`struct Lexer<'a>`), its type's name, and how
    /// many lifetimes it declares (milestone LT1b-2: two).
    Decl(String, String, usize),
}

/// A declared lifetime.
#[derive(Clone, Debug)]
pub(super) struct Binder {
    /// The declaration, quote included.
    pub decl: Span,
    pub name: String,
    /// The lifetimes it outlives as written (`'b: 'a`).
    pub bounds: Vec<String>,
    /// Where its name means it: the item that declares it, and for a
    /// struct's or enum's the `impl` blocks of the type that name it.
    pub scope: Vec<Span>,
    /// The part of `scope` that is the declaring item.
    pub item: Span,
    pub owner: Owner,
}

/// The document's lifetimes and labels.
pub(super) struct Lifetimes {
    pub quotes: Vec<Quote>,
    pub binders: Vec<Binder>,
}

impl Lifetimes {
    /// The quoted name at `off` (the cursor on it or just after it).
    pub fn at(&self, off: usize) -> Option<&Quote> {
        self.quotes.iter().find(|q| contains(q.span, off))
    }

    /// The quotes bound by binder `b`.
    pub fn of_binder(&self, b: usize) -> impl Iterator<Item = &Quote> {
        self.quotes.iter().filter(move |q| q.binder == Some(b))
    }
}

fn len(sp: Span) -> u32 {
    sp.hi - sp.lo
}

/// The span where a token-scanned item that starts at token `from` ends:
/// its last `}` at depth 0 (a body or a declaration's braces), or `;`.
fn item_end(toks: &[Token], from: usize) -> u32 {
    let mut depth = 0i32;
    for t in &toks[from..] {
        match t.tok {
            Tok::LParen | Tok::LBracket | Tok::LBrace => depth += 1,
            Tok::RParen | Tok::RBracket => depth -= 1,
            Tok::RBrace => {
                depth -= 1;
                if depth <= 0 {
                    return t.span.hi;
                }
            }
            Tok::Semi if depth <= 0 => return t.span.hi,
            Tok::Eof => return t.span.lo,
            _ => {}
        }
    }
    toks.last().map_or(0, |t| t.span.hi)
}

/// The text of an item's header from token `from` to its first `{`, `(`
/// or `;`, its white space made single spaces.
fn header_text(text: &str, toks: &[Token], from: usize) -> String {
    let lo = toks[from].span.lo as usize;
    let hi = toks[from..].iter().find(|t| matches!(t.tok, Tok::LBrace | Tok::LParen | Tok::Semi | Tok::Eof)).map_or(text.len(), |t| t.span.lo as usize);
    collapse(text.get(lo..hi.max(lo)).unwrap_or(""))
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").replace("< ", "<").replace(" >", ">")
}

/// Find the document's lifetimes and labels.
pub(super) fn of(a: &Analysis) -> Lifetimes {
    let text = a.text();
    let mut d = crate::diag::Diags::default();
    let toks = lexer::lex(text, 0, &mut d);
    let at = |pos: u32| toks.iter().position(|t| t.span.lo == pos);
    let mut binders: Vec<Binder> = Vec::new();
    let add = |lps: &[ast::LifetimeParam], item: Span, owner: Owner, binders: &mut Vec<Binder>| {
        for l in lps {
            binders.push(Binder { decl: l.name.span, name: l.name.name.clone(), bounds: l.bounds.iter().map(|b| b.name.clone()).collect(), scope: vec![item], item, owner: owner.clone() });
        }
    };
    // Structs and enums first: their `impl`s add to their scopes.
    let mut decls: Vec<(String, usize)> = Vec::new();
    for it in &a.module.items {
        let (name, lps, kw) = match it {
            Item::Struct(s) => (&s.name, &s.lifetimes, if s.union.is_some() { "union" } else { "struct" }),
            Item::Enum(e) => (&e.name, &e.lifetimes, "enum"),
            _ => continue,
        };
        if !a.in_main(name.span.lo) || lps.is_empty() {
            continue;
        }
        let Some(i) = at(name.span.lo) else { continue };
        let item = Span { lo: name.span.lo, hi: item_end(&toks, i) };
        decls.push((name.name.clone(), binders.len()));
        add(lps, item, Owner::Decl(format!("{kw} {}", header_text(text, &toks, i)), name.name.clone(), lps.len()), &mut binders);
    }
    // An `impl` block: its own lifetimes, or its type's (LD6).
    // (`writes`: its header writes a lifetime argument, `impl Lexer<'a>`:
    // that one isn't the declaration's, LT3a2 n1.)
    let impl_block = |start: usize, lps: &[ast::LifetimeParam], ty: &str, trait_: bool, writes: bool, binders: &mut Vec<Binder>| {
        let item = Span { lo: toks[start].span.lo, hi: item_end(&toks, start) };
        if binders.iter().any(|b| b.item == item) {
            return;
        }
        if lps.is_empty() && writes {
            return;
        }
        if lps.is_empty() {
            // (Milestone LT1b-2: every lifetime the declaration declares.)
            if let Some(&(_, first)) = decls.iter().find(|(n, _)| n == ty) {
                let owner = binders[first].owner.clone();
                for b in first..binders.len() {
                    if binders[b].owner != owner || binders[b].item != binders[first].item {
                        break;
                    }
                    if binders[b].name != "_" && !binders[b].scope.contains(&item) {
                        binders[b].scope.push(item);
                    }
                }
            }
        } else {
            add(lps, item, Owner::Impl(header_text(text, &toks, start), trait_), binders);
        }
    };
    for h in &a.module.impls {
        if !a.in_main(h.ty.span.lo) {
            continue;
        }
        let Some(i) = at(h.ty.span.lo) else { continue };
        let Some(start) = toks[..i].iter().rposition(|t| matches!(&t.tok, Tok::Ident(k) if k == "impl")) else { continue };
        impl_block(start, &h.lifetimes, &h.ty.name, false, h.arg_lts.iter().any(|l| l.name != "_"), &mut binders);
    }
    for it in &a.module.items {
        let Item::Impl(im) = it else { continue };
        if !a.in_main(im.id) {
            continue;
        }
        let Some(start) = at(im.id) else { continue };
        let ty = match &im.head.kind {
            ast::TypeExprKind::Name(n) => n.clone(),
            ast::TypeExprKind::Generic(n, _) => n.name.clone(),
            _ => String::new(),
        };
        impl_block(start, &im.lifetimes, &ty, true, im.head.lts.iter().any(|l| l.name != "_"), &mut binders);
    }
    for it in &a.module.items {
        let Item::Fn(f) = it else { continue };
        if f.lifetimes.is_empty() || !a.in_main(f.name.span.lo) {
            continue;
        }
        let Some(i) = at(f.name.span.lo) else { continue };
        let item = Span { lo: f.name.span.lo, hi: item_end(&toks, i) };
        let head = format!("fn {}", header_text(text, &toks, i));
        add(&f.lifetimes, item, Owner::Fn(head), &mut binders);
    }
    // The quoted names.
    let mut quotes = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        let Tok::Label(name) = &t.tok else { continue };
        let prev = i.checked_sub(1).map(|j| &toks[j].tok);
        let next = toks.get(i + 1).map(|t| &t.tok);
        let after = toks.get(i + 2).map(|t| &t.tok);
        let label_def = next == Some(&Tok::Colon) && matches!(after, Some(Tok::Loop | Tok::While | Tok::For | Tok::LBrace));
        if matches!(prev, Some(Tok::Break | Tok::Continue)) || label_def {
            quotes.push(Quote { span: t.span, name: name.clone(), kind: Kind::Label, decl: label_def, binder: None });
            continue;
        }
        let pos = t.span.lo;
        // The innermost binder of the name whose scope holds it.
        let binder = if name == "static" || name == "_" {
            None
        } else {
            binders
                .iter()
                .enumerate()
                .filter(|(_, b)| b.name == *name)
                .filter_map(|(k, b)| b.scope.iter().filter(|s| s.lo <= pos && pos < s.hi).map(|s| len(*s)).min().map(|l| (l, k)))
                .min()
                .map(|(_, k)| k)
        };
        let decl = binder.is_some_and(|b| binders[b].decl == t.span);
        quotes.push(Quote { span: t.span, name: name.clone(), kind: Kind::Lifetime, decl, binder });
    }
    Lifetimes { quotes, binders }
}

// ---- hover, definition, references --------------------------------------------------

/// The hover on a lifetime at `off` (None: not a lifetime).
pub(super) fn hover(a: &Analysis, off: usize) -> Option<(Span, String)> {
    let lts = of(a);
    let q = lts.at(off)?;
    if q.kind != Kind::Lifetime {
        return None;
    }
    let text = match (q.name.as_str(), q.binder) {
        ("static", _) => format!(
            "{}\n\nthe lifetime of what lives as long as the program (string literals, constants): a view of lifetime `'static` views nothing a caller could free, and a `str<'static>` parameter may be kept in a global",
            md_code("'static")
        ),
        ("_", _) => format!("{}\n\nan elided lifetime, written: the elision rules give it one, as if nothing were written", md_code("'_")),
        (n, None) => format!("{}\n\n`'{n}` isn't declared here: declare it in the function's generics (`fn f<'{n}>`) or the `impl`'s", md_code(&format!("'{n}"))),
        (_, Some(b)) => binder_text(&lts.binders[b], q.span.lo),
    };
    Some((q.span, text))
}

/// A binder's hover, for a use at `pos`.
fn binder_text(b: &Binder, pos: u32) -> String {
    let code = if b.bounds.is_empty() { format!("'{}", b.name) } else { format!("'{}: {}", b.name, b.bounds.iter().map(|x| format!("'{x}")).collect::<Vec<_>>().join(" + ")) };
    let outlives = match b.bounds.len() {
        0 => String::new(),
        _ => format!(": it outlives {}, so a view of lifetime `'{}` may be given where one of {} is wanted", b.bounds.iter().map(|x| format!("`'{x}`")).collect::<Vec<_>>().join(" and "), b.name, if b.bounds.len() == 1 { "that lifetime" } else { "those lifetimes" }),
    };
    let what = match &b.owner {
        Owner::Fn(h) => format!("a lifetime of `{h}`{outlives}\n\nA result of lifetime `'{n}` views what the parameters of lifetime `'{n}` view, and each caller keeps those arguments borrowed while it uses the result", n = b.name),
        Owner::Impl(h, false) => format!("the lifetime of `{h}`{outlives}: its methods may name it on their parameters and results (the lifetime of what the type holds)"),
        // (A trait's `impl`: its methods can't name it yet, LT3a2 m4.)
        Owner::Impl(h, true) => format!("the lifetime of `{h}`{outlives}: the lifetime of what the type holds, which its associated types may name; its methods can't name it yet (a trait's methods take no lifetime)"),
        Owner::Decl(h, ty, n) => {
            let here = if b.item.lo <= pos && pos < b.item.hi { String::new() } else { format!("\n\nThis `impl` of `{ty}` writes no lifetime, so its methods name the declaration's") };
            // (Milestone LT1b-2: one of two, the views written with it.)
            if *n == 2 {
                format!("one of `{ty}`'s two lifetimes, declared by `{h}`: the views its fields write with `'{}` live for it{here}", b.name)
            } else {
                format!("`{ty}`'s lifetime, declared by `{h}`: every view a `{ty}` holds lives for it{here}")
            }
        }
    };
    format!("{}\n\n{what}", md_code(&code))
}

/// Go to definition on a lifetime or a label at `off`: Some(answer) when
/// there is one there (Null for `'static`, `'_` or an undeclared one).
pub(super) fn definition(a: &Analysis, off: usize) -> Option<Json> {
    let lts = of(a);
    let q = lts.at(off)?;
    match q.kind {
        Kind::Lifetime => Some(q.binder.map_or(Json::Null, |b| location(a, lts.binders[b].decl))),
        Kind::Label => {
            let l = super::rename::label_of(a, q.span)?;
            Some(location(a, l))
        }
    }
}

/// Find references of a lifetime or a label at `off`: every quote with its
/// binder (every `'static`, for `'static`).
pub(super) fn references(a: &Analysis, off: usize) -> Option<Json> {
    let lts = of(a);
    let q = lts.at(off)?;
    let spans: Vec<Span> = match (q.kind, q.binder) {
        (Kind::Label, _) => super::rename::label_uses(a, q.span)?,
        (Kind::Lifetime, Some(b)) => lts.of_binder(b).map(|q| q.span).collect(),
        (Kind::Lifetime, None) if q.name == "static" => lts.quotes.iter().filter(|x| x.kind == Kind::Lifetime && x.name == "static").map(|q| q.span).collect(),
        (Kind::Lifetime, None) => vec![q.span],
    };
    Some(Json::Arr(spans.into_iter().map(|sp| location(a, sp)).collect()))
}

// ---- semantic tokens ---------------------------------------------------------------------

/// The semantic token types and modifiers (the legend): a lifetime or a
/// label; declared there, or `'static`.
pub(super) const TOKEN_TYPES: &[&str] = &["lifetime", "label"];
pub(super) const TOKEN_MODIFIERS: &[&str] = &["declaration", "defaultLibrary"];

/// `textDocument/semanticTokens/full`: each lifetime and label, as LSP's
/// relative five-number entries.
pub(super) fn semantic_tokens(a: &Analysis) -> Json {
    let lts = of(a);
    let text = a.text();
    let mut data = Vec::new();
    let (mut line0, mut col0) = (0usize, 0usize);
    for q in &lts.quotes {
        let (line, col) = a.lines.pos(text, q.span.lo as usize);
        let (eline, ecol) = a.lines.pos(text, q.span.hi as usize);
        if eline != line {
            continue;
        }
        let ty = if q.kind == Kind::Lifetime { 0 } else { 1 };
        let mods = u32::from(q.decl) | (u32::from(q.kind == Kind::Lifetime && q.name == "static") << 1);
        let dcol = if line == line0 { col - col0 } else { col };
        for v in [line - line0, dcol, ecol - col, ty, mods as usize] {
            data.push(n(v as f64));
        }
        (line0, col0) = (line, col);
    }
    obj(vec![("data", Json::Arr(data))])
}

// ---- the positions of a written type -------------------------------------------------------

/// Where a lifetime of a type as written is, or would be written.
#[derive(Clone, Debug)]
pub(super) struct Pos {
    /// The lifetime written there (`'_` is none).
    pub written: Option<ast::Ident>,
    /// Inside the target of a parameter's view of a view struct (its held
    /// part, E1′).
    pub held: bool,
    /// How to write one there: replace `span` by `pre`, the lifetime and
    /// `post` (an empty span inserts).
    pub span: Span,
    pub pre: String,
    pub post: String,
    /// Milestone LT1b-2: a two-lifetime declaration's lifetime here, by
    /// its declared index; or both of them at one place (`pair`: `Two`
    /// written with none, `<'a, 'b>` inserted).
    pub slot: Option<usize>,
    pub pair: bool,
}

impl Pos {
    pub fn edit(&self, lt: &str) -> (Span, String) {
        self.edit2(lt, lt)
    }

    /// The edit with a pair's two lifetimes (one place's: `lt` alone).
    pub fn edit2(&self, lt: &str, second: &str) -> (Span, String) {
        if self.pair {
            (self.span, format!("{}'{lt}, '{second}{}", self.pre, self.post))
        } else {
            (self.span, format!("{}'{lt}{}", self.pre, self.post))
        }
    }
}

/// The source text of a span (in its own file).
fn src_text(a: &Analysis, sp: Span) -> &str {
    let f = a.src.file(sp.lo);
    f.text.get((sp.lo as usize).saturating_sub(f.base)..(sp.hi as usize).saturating_sub(f.base)).unwrap_or("")
}

/// How many lifetimes the struct or enum named at `name` declares (0 for
/// any other type).
fn declared_lts(a: &Analysis, name: Span) -> usize {
    let ix = &a.index;
    let def = ix.uses.iter().find(|(sp, d)| sp.lo >= name.lo && sp.hi <= name.hi && matches!(d, Def::Struct(_) | Def::Enum(_))).map(|(_, d)| d.clone());
    let decl = match def {
        Some(Def::Struct(id)) => {
            let id = ix.structs.get(id).and_then(|s| s.inst.as_ref()).map_or(id, |(b, _)| *b);
            ix.struct_spans.get(id).copied()
        }
        Some(Def::Enum(id)) => ix.enum_spans.get(id).copied(),
        _ => None,
    };
    let Some(decl) = decl else { return 0 };
    a.module
        .items
        .iter()
        .find_map(|it| match it {
            Item::Struct(s) if s.name.span == decl => Some(s.lifetimes.len()),
            Item::Enum(e) if e.name.span == decl => Some(e.lifetimes.len()),
            _ => None,
        })
        .unwrap_or(0)
}

fn bare_str(te: &ast::TypeExpr) -> bool {
    matches!(&te.kind, ast::TypeExprKind::Name(n) if n == "str")
}

/// The lifetime positions of a written type, in the order names/regions.rs
/// walks them (its `Walk::walk`): a view's (`*'a`, `[]'a`, but a raw
/// one's), a `str`'s (but one kept in storage: behind a view, an element),
/// a view struct's or enum's; none in a `fn` type or a trait object.
/// `top_held`: `te` is a parameter's view of a view struct, whose target's
/// positions are held.
pub(super) fn positions(a: &Analysis, te: &ast::TypeExpr, top_held: bool) -> Vec<Pos> {
    let mut out = Vec::new();
    walk(a, te, false, top_held, &mut out);
    out
}

fn written(te: &ast::TypeExpr) -> Option<ast::Ident> {
    te.lts.first().filter(|l| l.name != "_").cloned()
}

/// A position whose lifetime is `te.lts[0]` when written: `'_` is
/// replaced, else `pre 'x post` is inserted at `at`.
fn pos_at(te: &ast::TypeExpr, held: bool, at: u32, pre: &str, post: &str) -> Pos {
    match te.lts.first() {
        Some(l) if l.name == "_" => Pos { written: None, held, span: l.span, pre: String::new(), post: String::new(), slot: None, pair: false },
        _ => Pos { written: written(te), held, span: Span { lo: at, hi: at }, pre: pre.into(), post: post.into(), slot: None, pair: false },
    }
}

/// Milestone LT1b-2: the positions of a two-lifetime declaration's use at
/// `te`: both written (or `'_`), one each; none written, one pair
/// inserted at `at` (`pre`, `post` around it).
fn pos_two(te: &ast::TypeExpr, held: bool, at: u32, pre: &str, post: &str, out: &mut Vec<Pos>) {
    if te.lts.len() == 2 {
        for (j, l) in te.lts.iter().enumerate() {
            let written = (l.name != "_").then(|| l.clone());
            let span = if written.is_some() { Span { lo: l.span.hi, hi: l.span.hi } } else { l.span };
            out.push(Pos { written, held, span, pre: String::new(), post: String::new(), slot: Some(j), pair: false });
        }
    } else if te.lts.is_empty() {
        out.push(Pos { written: None, held, span: Span { lo: at, hi: at }, pre: pre.into(), post: post.into(), slot: None, pair: true });
    }
}

fn walk(a: &Analysis, te: &ast::TypeExpr, held: bool, top_held: bool, out: &mut Vec<Pos>) {
    use ast::TypeExprKind as K;
    let text = src_text(a, te.span);
    match &te.kind {
        K::Ptr(inner, kw) | K::Slice(inner, kw) => {
            if *kw == ast::ViewKw::Raw {
                return;
            }
            // Just after `*` or `[]`.
            let sigil = if matches!(te.kind, K::Ptr(..)) { text.find('*').map(|i| i + 1) } else { text.find(']').map(|i| i + 1) };
            let Some(k) = sigil else { return };
            out.push(pos_at(te, held, te.span.lo + k as u32, "", " "));
            if !bare_str(inner) {
                walk(a, inner, held || top_held, false, out);
            }
        }
        K::Box(inner) => match &inner.kind {
            K::Slice(e, _) if !bare_str(e) => walk(a, e, held, false, out),
            K::Slice(..) => {}
            _ => walk(a, inner, held, false, out),
        },
        K::Dyn(e) | K::Array(_, e) => {
            if !bare_str(e) {
                walk(a, e, held, false, out);
            }
        }
        K::Name(n) if n == "str" => {
            if te.lts.is_empty() {
                out.push(pos_at(te, held, te.span.hi, "<", ">"));
            } else {
                out.push(pos_at(te, held, te.span.hi, "", ""));
            }
        }
        // (Milestone LT1b-2: both lifetimes of a two-lifetime one; `Self`
        // stays as written.)
        K::Name(_) if declared_lts(a, te.span) == 2 => {
            if text != "Self" {
                pos_two(te, held, te.span.hi, "<", ">", out);
            }
        }
        K::Name(n) => {
            if declared_lts(a, te.span) == 1 {
                if text == "Self" {
                    // `Self` has its lifetime elided (LD136): write the type.
                    out.push(Pos { written: None, held, span: te.span, pre: format!("{n}<"), post: ">".into(), slot: None, pair: false });
                } else if te.lts.is_empty() {
                    out.push(pos_at(te, held, te.span.hi, "<", ">"));
                } else {
                    out.push(pos_at(te, held, te.span.hi, "", ""));
                }
            }
        }
        K::Generic(id, args) if declared_lts(a, id.span) == 2 => {
            let open = text.find('<').map_or(id.span.hi, |i| te.span.lo + i as u32 + 1);
            pos_two(te, held, open, "", ", ", out);
            for x in args {
                walk(a, x, held, false, out);
            }
        }
        K::Generic(id, args) => {
            if declared_lts(a, id.span) == 1 {
                let open = text.find('<').map_or(id.span.hi, |i| te.span.lo + i as u32 + 1);
                if te.lts.is_empty() {
                    out.push(pos_at(te, held, open, "", ", "));
                } else {
                    out.push(pos_at(te, held, open, "", ""));
                }
            }
            for x in args {
                walk(a, x, held, false, out);
            }
        }
        K::Tuple(es) => {
            for e in es {
                walk(a, e, held, false, out);
            }
        }
        K::Fn(..) | K::Object(_) | K::Qualified(..) | K::Unit | K::Never => {}
    }
}

/// `te`'s text with `edits` (spans in the shared position space, inside
/// `te`) made, its white space made single spaces.
fn edited(a: &Analysis, te: &ast::TypeExpr, edits: &[(Span, String)]) -> String {
    let mut t = src_text(a, te.span).to_string();
    let mut es: Vec<&(Span, String)> = edits.iter().filter(|(sp, _)| sp.lo >= te.span.lo && sp.hi <= te.span.hi).collect();
    es.sort_by_key(|(sp, _)| std::cmp::Reverse(sp.lo));
    for (sp, x) in es {
        let (lo, hi) = ((sp.lo - te.span.lo) as usize, (sp.hi - te.span.lo) as usize);
        if hi <= t.len() && t.is_char_boundary(lo) && t.is_char_boundary(hi) {
            t.replace_range(lo..hi, x);
        }
    }
    collapse(&t)
}

/// The declaration of the function whose name is at `name`.
fn fn_decl(a: &Analysis, name: Span) -> Option<&ast::FnDecl> {
    a.module.items.iter().find_map(|it| match it {
        Item::Fn(f) if f.name.span == name => Some(f),
        _ => None,
    })
}

// ---- the hover on a function: its signature with every lifetime --------------------------

/// The names the elided lifetimes get: `'a`, `'b`, ... that the function
/// doesn't use.
fn fresh_names(r: &FnRegions) -> Vec<Option<String>> {
    let elided = |n: &str| n.starts_with(|c: char| c.is_ascii_digit());
    let used: Vec<&str> = r.names.iter().filter(|n| !elided(n)).map(|s| s.as_str()).collect();
    let mut pool = (b'a'..=b'z').map(|c| (c as char).to_string()).chain((1..).map(|k| format!("a{k}"))).filter(|n| !used.contains(&n.as_str()));
    r.names.iter().map(|n| if elided(n) { pool.next() } else { None }).collect()
}

/// A lifetime's name as shown (an elided one by its fresh name).
fn shown(r: &FnRegions, fresh: &[Option<String>], l: u32) -> String {
    match fresh.get(l as usize).and_then(|x| x.as_ref()) {
        Some(f) => f.clone(),
        None => r.names[l as usize].clone(),
    }
}

/// The function `f`'s signature with every lifetime written, the elided
/// ones named as Kl would write them (`fn src<'a, 'b>(p: *'a const
/// Lexer<'b>) -> str<'b>`), and the hover's line on them. None for a
/// function without lifetimes (its plain signature is shown).
pub(super) fn signature(a: &Analysis, f: &crate::ide::Sig) -> Option<(String, String)> {
    let r = f.regions.as_deref()?;
    let fd = fn_decl(a, f.span)?;
    let names: Vec<String> = f.params.iter().map(|(n, _)| n.clone()).collect();
    // Elided lifetimes are named only for a result that views something
    // (else they say nothing to a caller) and outside a trait's methods
    // (where Kl takes no written lifetime yet: LT3a2, m1). A signature
    // that names none then is shown as written (with the lifetimes it
    // writes, m3); one of another module by its types (LD331: written
    // text there would lack the module's names).
    let view_ret = match &r.ret {
        Ret::E6Pending(_) => true,
        Ret::Labels(l) => !l.is_empty(),
        Ret::NotView => false,
    };
    let trait_fn = f.trait_fn.is_some() || fd.method.as_ref().is_some_and(|m| m.trait_.is_some());
    let fill_ok = view_ret && !trait_fn;
    let own_module = a.module.mods.at(fd.name.span.lo) == 0;
    if !own_module || (!fill_ok && !crate::names::regions::writes_lifetimes(fd)) {
        return Some((super::signature(a, f), line(r, &fresh_names(r), &names, &[], false)));
    }
    let defs = a.index.defs();
    let fresh = fresh_names(r);
    let recv = fd.method.as_ref().and_then(|m| m.recv.map(|x| x.0)).or(f.recv);
    let mut used_fresh: Vec<u32> = Vec::new();
    let mut ps: Vec<String> = Vec::new();
    for (k, p) in fd.params.iter().enumerate() {
        if k == 0
            && let Some(rv) = recv
        {
            ps.push(rv.written().to_string());
            continue;
        }
        let pt = f.params.get(k).map(|x| &x.1);
        let top_held = pt.is_some_and(|t| crate::types::viewed_struct(t, &defs).is_some()) && matches!(p.ty.kind, ast::TypeExprKind::Ptr(..) | ast::TypeExprKind::Slice(..));
        let mut edits = Vec::new();
        // (Own and held: the plain elided lifetime and a pair's two, as
        // met, and how many of the set's elided ones are taken.)
        let mut cursor: [([Option<u32>; 3], usize); 2] = [([None; 3], 0), ([None; 3], 0)];
        for pos in positions(a, &p.ty, top_held).into_iter().filter(|_| fill_ok) {
            if pos.written.is_some() {
                continue;
            }
            // (Milestone LT1b-2: a split parameter's declared lifetimes by
            // index, its E1′ pair.)
            let split = r.split.get(k).and_then(|x| x.as_ref());
            if let Some(sp) = split
                && (pos.pair || pos.slot.is_some())
            {
                let ls: Vec<u32> = if pos.pair { sp.lts.to_vec() } else { vec![sp.lts[pos.slot.unwrap_or(0)]] };
                let names: Vec<String> = ls.iter().map(|&l| shown(r, &fresh, l)).collect();
                edits.push(pos.edit2(&names[0], names.last().unwrap()));
                for l in ls {
                    if fresh.get(l as usize).is_some_and(|f| f.is_some()) && !used_fresh.contains(&l) {
                        used_fresh.push(l);
                    }
                }
                continue;
            }
            let set = if pos.held { r.held.get(k) } else { r.own.get(k) };
            // (Milestone LT1b-2, verify2 NIT 2: an unsplit two-lifetime
            // use's elided lifetimes, in the order the elision made them:
            // the parameter's one plain elided lifetime, and the pair's
            // two, each made at its first position.)
            let elided: Vec<u32> = set.map_or(Vec::new(), |s| s.iter().copied().filter(|&l| r.names[l as usize].starts_with(|c: char| c.is_ascii_digit())).collect());
            let c = if pos.held { &mut cursor[1] } else { &mut cursor[0] };
            let take = |slot: usize, c: &mut ([Option<u32>; 3], usize)| -> Option<u32> {
                if c.0[slot].is_none() {
                    c.0[slot] = elided.get(c.1).copied();
                    c.1 += 1;
                }
                c.0[slot]
            };
            if pos.pair || pos.slot.is_some() {
                let ls: Vec<u32> = if pos.pair { [take(1, c), take(2, c)].into_iter().flatten().collect() } else { take(1 + pos.slot.unwrap_or(0), c).into_iter().collect() };
                if let (Some(&x), Some(&y)) = (ls.first(), ls.last()) {
                    edits.push(pos.edit2(&shown(r, &fresh, x), &shown(r, &fresh, y)));
                    for l in ls {
                        if !used_fresh.contains(&l) {
                            used_fresh.push(l);
                        }
                    }
                }
                continue;
            }
            if let Some(l) = take(0, c) {
                edits.push(pos.edit(&shown(r, &fresh, l)));
                if !used_fresh.contains(&l) {
                    used_fresh.push(l);
                }
            }
        }
        ps.push(format!("{}: {}", p.name.name, edited(a, &p.ty, &edits)));
    }
    if f.variadic {
        ps.push("...".into());
    }
    // The result: its elided positions get the lifetime elision gave it.
    let mut e6_written = false;
    let ret = match &fd.ret {
        Some(rt) => {
            let poss = positions(a, rt, false);
            let fill: Option<(String, Option<u32>)> = match &r.ret {
                Ret::Labels(ls) => {
                    let written: Vec<u32> = poss.iter().filter_map(|p| p.written.as_ref()).filter_map(|w| r.names.iter().position(|n| *n == w.name).map(|i| i as u32)).collect();
                    let new: Vec<u32> = ls.iter().copied().filter(|l| !written.contains(l)).collect();
                    match (&new[..], &written[..]) {
                        ([l], _) | ([], [l]) => Some((shown(r, &fresh, *l), Some(*l))),
                        _ => None,
                    }
                }
                Ret::E6Pending(_) => Some(("_".to_string(), None)),
                Ret::NotView => None,
            };
            // A lifetime only the receiver has (E5, or held elision on the
            // receiver) can't be written on `self`: the result is left as
            // Kl writes it, the line says whose it is.
            let fill = match (fill, &r.ret) {
                _ if !fill_ok => None,
                (_, Ret::E6Pending(0)) if recv.is_some() => None,
                (Some((_, Some(l))), _) if fresh.get(l as usize).is_some_and(|f| f.is_some()) && !used_fresh.contains(&l) => None,
                (f, _) => f,
            };
            e6_written = fill.as_ref().is_some_and(|(x, _)| x == "_");
            let mut edits = Vec::new();
            if let Some((x, l)) = &fill {
                for pos in poss.iter().filter(|p| p.written.is_none()) {
                    edits.push(pos.edit(x));
                }
                if let Some(l) = *l
                    && fresh.get(l as usize).is_some_and(|f| f.is_some())
                    && !used_fresh.contains(&l)
                {
                    used_fresh.push(l);
                }
            }
            format!(" -> {}", edited(a, rt, &edits))
        }
        None => String::new(),
    };
    // Its generics as written, with the elided lifetimes it now names.
    let text = a.src.file(fd.name.span.lo);
    let toks = {
        let mut d = crate::diag::Diags::default();
        lexer::lex(src_text(a, Span { lo: fd.name.span.lo, hi: (text.base + text.text.len()) as u32 }), fd.name.span.lo as usize, &mut d)
    };
    let mut gens = String::new();
    if toks.get(1).is_some_and(|t| t.tok == Tok::Lt) {
        let mut depth = 0;
        for t in &toks[1..] {
            match t.tok {
                Tok::Lt => depth += 1,
                Tok::Gt => depth -= 1,
                Tok::Shr => depth -= 2,
                Tok::LParen | Tok::LBrace | Tok::Semi | Tok::Eof => break,
                _ => {}
            }
            if depth <= 0 {
                gens = collapse(src_text(a, Span { lo: toks[1].span.lo, hi: t.span.hi }));
                break;
            }
        }
    }
    // Its `where` clause as written (LT3a2, M1): from `where` to the body.
    let mut wheres = String::new();
    let mut depth = 0i32;
    let mut from: Option<u32> = None;
    for t in &toks {
        match &t.tok {
            Tok::LParen | Tok::LBracket => depth += 1,
            Tok::RParen | Tok::RBracket => depth -= 1,
            Tok::Ident(w) if w == "where" && depth == 0 && from.is_none() => from = Some(t.span.lo),
            Tok::LBrace | Tok::Semi | Tok::Eof if depth == 0 => {
                if let Some(lo) = from {
                    wheres = format!(" {}", collapse(&without_comments(src_text(a, Span { lo, hi: t.span.lo }))).trim_end_matches(','));
                }
                break;
            }
            _ => {}
        }
    }
    used_fresh.sort();
    let added: Vec<String> = used_fresh.iter().map(|&l| format!("'{}", shown(r, &fresh, l))).collect();
    if !added.is_empty() {
        gens = if gens.is_empty() {
            format!("<{}>", added.join(", "))
        } else {
            // After the declared lifetimes, before the type parameters.
            let inner = gens.strip_prefix('<').and_then(|g| g.strip_suffix('>')).unwrap_or("").to_string();
            let n_lts = fd.lifetimes.len();
            let parts = split_top(&inner);
            let (lts, rest) = parts.split_at(n_lts.min(parts.len()));
            let all: Vec<String> = lts.iter().cloned().chain(added.iter().cloned()).chain(rest.iter().cloned()).collect();
            format!("<{}>", all.join(", "))
        };
    }
    let abi = match f.abi {
        ast::FnAbi::Kl | ast::FnAbi::Intrinsic => "",
        ast::FnAbi::Extern(_) => "extern ",
        ast::FnAbi::Export(_) => "export ",
    };
    let uns = if f.unsafe_ { "unsafe " } else { "" };
    let public = if f.method.as_ref().is_some_and(|m| m.public) { "pub " } else { "" };
    let test = if f.test { "test " } else { "" };
    let sig = format!("{public}{uns}{abi}{test}fn {}{gens}({}){ret}{wheres}", f.name, ps.join(", "));
    Some((sig, line(r, &fresh, &names, &used_fresh, e6_written)))
}

/// `s` without its comments (`//` to the line's end, `/* .. */`).
fn without_comments(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("//") {
            rest = r.find('\n').map_or("", |i| &r[i..]);
        } else if let Some(r) = rest.strip_prefix("/*") {
            rest = r.find("*/").map_or("", |i| &r[i + 2..]);
            out.push(' ');
        } else {
            let c = rest.chars().next().unwrap();
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// A generics list's entries (split at its top-level commas).
fn split_top(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// The hover's line: each parameter's lifetimes and the result's, the
/// relations between named ones, and which are elided.
fn line(r: &FnRegions, fresh: &[Option<String>], names: &[String], shown_elided: &[u32], e6_written: bool) -> String {
    let set = |ls: &[u32]| ls.iter().map(|&l| format!("'{}", shown(r, fresh, l))).collect::<Vec<_>>().join(" + ");
    let mut ps = Vec::new();
    for (k, n) in names.iter().enumerate() {
        let (o, h) = (r.own.get(k).map_or(&[][..], |v| &v[..]), r.held.get(k).map_or(&[][..], |v| &v[..]));
        // (Milestone LT1b-2: a split parameter's parts are read each at
        // its own lifetime.)
        let apart = if r.split.get(k).is_some_and(|x| x.is_some()) { " (each part read at its own lifetime)" } else { "" };
        match (o.is_empty(), h.is_empty()) {
            (true, true) => {}
            (false, true) => ps.push(format!("`{n}`: {}{apart}", set(o))),
            (_, false) => ps.push(format!("`{n}`: {}, what it holds {}{apart}", set(o), set(h))),
        }
    }
    let ret = match &r.ret {
        Ret::Labels(l) if !l.is_empty() => format!("; the result: {}", set(l)),
        Ret::E6Pending(k) => {
            let n = names.get(*k).map_or("", |s| s.as_str());
            let how = if e6_written { "held elision; written `'_` above" } else { "held elision" };
            format!("; the result: what `{n}` holds, or `{n}` itself, as its body decides ({how})")
        }
        _ => String::new(),
    };
    let named = |l: usize| l != STATIC as usize && fresh.get(l).is_none_or(|x| x.is_none());
    let mut rel = Vec::new();
    for x in 0..r.names.len() {
        for y in 0..r.names.len() {
            if x != y && named(x) && named(y) && r.out[x][y] && !r.out[y][x] {
                rel.push(format!("'{}: '{}", r.names[x], r.names[y]));
            }
        }
    }
    let rel = if rel.is_empty() { String::new() } else { format!(" (where {})", rel.join(", ")) };
    let mut out = if ps.is_empty() && ret.is_empty() { String::new() } else { format!("lifetimes: {}{ret}{rel}", ps.join("; ")) };
    // (The elided lifetimes the signature shows by name, LT3a3.)
    let all_elided: Vec<String> = shown_elided.iter().map(|&l| format!("`'{}`", shown(r, fresh, l))).collect();
    if !all_elided.is_empty() {
        out = format!("{out}\n\nelided lifetimes, named here: {}", all_elided.join(", "));
    }
    out
}

// ---- the quick fix "name the lifetime" ------------------------------------------------------

/// The quick fix of the one-input error that names the parameters it could
/// view (E2's help, LD139): declare `'a` and write it at every view
/// position of those parameters and of the result.
pub(super) fn name_it_fix(a: &Analysis, d: &crate::diag::Diag) -> Vec<(String, Vec<(Span, String)>)> {
    name_it_fixes(a, d).unwrap_or_default()
}

fn name_it_fixes(a: &Analysis, d: &crate::diag::Diag) -> Option<Vec<(String, Vec<(Span, String)>)>> {
    if !d.helps.iter().any(|h| h.starts_with("or name the lifetime the result lives for")) || !a.in_main(d.span.lo) {
        return None;
    }
    let list = d.msg.split_once("view parameters it could view (")?.1.split_once("):")?.0;
    let cands: Vec<&str> = list.split(", ").map(|x| x.trim_matches('`')).collect();
    let fd = a.module.items.iter().find_map(|it| match it {
        Item::Fn(f) if f.ret.as_ref().is_some_and(|r| r.span == d.span) => Some(f),
        _ => None,
    })?;
    let sig = a.index.funcs.iter().find(|s| s.span == fd.name.span)?;
    let defs = a.index.defs();
    // A name no lifetime around it has.
    let lts = of(a);
    let around: Vec<&str> = lts.binders.iter().filter(|b| b.scope.iter().any(|s| s.lo <= fd.name.span.lo && fd.name.span.lo < s.hi)).map(|b| b.name.as_str()).collect();
    let name = (b'a'..=b'z').map(|c| (c as char).to_string()).find(|n| !around.contains(&n.as_str()))?;
    // Each candidate's positions, and whether it is a view of a view struct.
    let mut params: Vec<(Vec<Pos>, bool)> = Vec::new();
    let recv = fd.method.as_ref().and_then(|m| m.recv);
    for (k, p) in fd.params.iter().enumerate() {
        if !cands.contains(&p.name.name.as_str()) {
            continue;
        }
        // A receiver's type isn't written: no fix.
        if k == 0 && recv.is_some() {
            return None;
        }
        let pt = sig.params.get(k).map(|x| &x.1)?;
        let top_held = crate::types::viewed_struct(pt, &defs).is_some() && matches!(p.ty.kind, ast::TypeExprKind::Ptr(..) | ast::TypeExprKind::Slice(..));
        params.push((positions(a, &p.ty, top_held).into_iter().filter(|x| x.written.is_none()).collect(), top_held));
    }
    let rt = fd.ret.as_ref()?;
    let rets: Vec<(Span, String)> = positions(a, rt, false).iter().filter(|x| x.written.is_none()).map(|x| x.edit(&name)).collect();
    if rets.is_empty() || params.iter().all(|(ps, _)| ps.is_empty()) {
        return None;
    }
    let decl = match (fd.lifetimes.first(), fd.generics.first()) {
        (Some(l), _) => (Span { lo: l.name.span.lo, hi: l.name.span.lo }, format!("'{name}, ")),
        (None, Some(g)) => (Span { lo: g.span.lo, hi: g.span.lo }, format!("'{name}, ")),
        (None, None) => (Span { lo: fd.name.span.hi, hi: fd.name.span.hi }, format!("<'{name}>")),
    };
    // The edits: `held_only` writes a view of a view struct's lifetime on
    // what it holds only (`*const Lexer<'a>`, LT3a2 m5), else on every
    // view position (LD139's help, `*'a const Lexer<'a>`).
    let edits = |held_only: bool| -> Vec<(Span, String)> {
        let mut out: Vec<(Span, String)> = params.iter().flat_map(|(ps, th)| ps.iter().filter(move |x| !(held_only && *th) || x.held).map(|x| x.edit(&name))).collect();
        out.extend(rets.iter().cloned());
        out.push(decl.clone());
        out
    };
    let title = format!("name the lifetime the result lives for (`'{name}`)");
    let mut out = Vec::new();
    if params.iter().any(|(_, th)| *th) {
        // The held form first: it lets the struct change while the result
        // lives, as `src_of` in the guide does.
        out.push((format!("{title}, on what the view structs hold"), edits(true)));
        out.push((format!("{title}, on the views of the structs too"), edits(false)));
    } else {
        out.push((title, edits(false)));
    }
    Some(out)
}

/// T3 (milestone LT1+, plan §38.35, LD525): on main's "can't store `t` in
/// `self.f`" where `t` is a parameter whose type has a view with no
/// written lifetime, name it with a lifetime in scope (`t: str` → `t:
/// str<'a>`), making the function a setter. The edits for each lifetime,
/// unchecked: the caller offers only those with which the program checks.
pub(super) fn setter_fix(a: &Analysis, d: &crate::diag::Diag) -> Vec<(String, Vec<(Span, String)>)> {
    setter_fixes(a, d).unwrap_or_default()
}

fn setter_fixes(a: &Analysis, d: &crate::diag::Diag) -> Option<Vec<(String, Vec<(Span, String)>)>> {
    if !d.msg.starts_with("can't store `") || !d.msg.contains("may only take views of what it holds") || !a.in_main(d.span.lo) {
        return None;
    }
    let stored = d.msg.strip_prefix("can't store `")?.split_once("` in `")?.0;
    let fd = a.module.items.iter().find_map(|it| match it {
        Item::Fn(f) if f.body.span.lo <= d.span.lo && d.span.hi <= f.body.span.hi => Some(f),
        _ => None,
    })?;
    let recv = fd.method.as_ref().and_then(|m| m.recv);
    let (k, p) = fd.params.iter().enumerate().find(|(_, p)| p.name.name == stored)?;
    if k == 0 && recv.is_some() {
        return None;
    }
    let ps: Vec<Pos> = positions(a, &p.ty, false).into_iter().filter(|x| x.written.is_none()).collect();
    if ps.is_empty() {
        return None;
    }
    // The lifetimes in scope at the function: its own and its `impl`'s
    // (a struct's, named or not).
    let lts = of(a);
    let mut names: Vec<String> = lts.binders.iter().filter(|b| b.scope.iter().any(|s| s.lo <= fd.name.span.lo && fd.name.span.lo < s.hi)).map(|b| b.name.clone()).collect();
    if names.is_empty() {
        names.push("a".to_string());
    }
    names.dedup();
    Some(
        names
            .iter()
            .map(|n| (format!("name `{stored}`'s lifetime `'{n}`: the function stores it (a setter)"), ps.iter().map(|x| x.edit(n)).collect()))
            .collect(),
    )
}
