//! Rename (milestone L): `textDocument/prepareRename` and
//! `textDocument/rename`.
//!
//! What is renamed is what the checker resolved: every use ide.rs recorded
//! of the definition under the cursor, its declaration, and the places the
//! checker doesn't record (`impl T` of a renamed type, `use m.{x}` lists of
//! a renamed module item). Each such span is a name as written (`x`, or
//! `m.x` for another module's item), and only the identifier equal to the
//! old name is replaced (the last, in `m.x`); a span that doesn't hold the
//! name (`Self` for its type) is left alone. Labels (`'outer`) are found in
//! the syntax tree: the loop's label and the `break`s and `continue`s
//! inside it that name it.
//!
//! A module's item is renamed in every program that uses its file: the
//! open documents with `fn main` and the files with `fn main` next to the
//! module that `use` it (each analysed); a module open on its own, with no
//! such program, is renamed in what it and its modules hold.
//!
//! Refused, with a message: what isn't the program's own (built-ins, the
//! built-in `Option`/`Result` and their variants, klc's library, devices
//! and registers), `self` and `Self`, `main`, `extern fn` and `export fn`
//! (their name is the C symbol), modules, a program with syntax errors
//! (what doesn't parse can't be searched), a new name that isn't an
//! identifier or is a keyword or built-in name, and a new name that clashes
//! (another item of the module, field or method of the type, variant of the
//! enum, label of the loops around or inside, or a local or item already
//! visible where the name is declared or used). Then, as a last check, the
//! program with the edits is analysed again: it must have no more errors,
//! and every name in it must refer to what it referred to before (the
//! renamed definition's uses to the renamed definition), or the rename is
//! refused with the first difference.

use super::*;
use crate::lexer::{self, Tok};

/// What a rename renames.
#[derive(Clone, Debug)]
pub(super) enum What {
    Def(Def),
    /// A loop's label: the span of the label's declaration (`'outer`, the
    /// quote included) and of the whole loop.
    Label { decl: Span, lp: Span },
    /// A lifetime (milestone LT3a): its declaration (`'a`, the quote
    /// included).
    Lifetime { decl: Span },
}

/// The name under the cursor, renamable.
pub(super) struct Target {
    /// The identifier (a label's without its quote), in the document.
    pub span: Span,
    pub name: String,
    pub what: What,
}

/// The words a new name can't be: keywords (the lexer's and those it
/// leaves as names), the built-in types, functions and variants, `self`,
/// `Self` and `main`.
fn reserved(name: &str) -> bool {
    KEYWORDS.contains(&name)
        || TYPES.contains(&name)
        || crate::names::BUILTIN_FUNCS.contains(&name)
        || crate::types::BUILTIN_VARIANTS.iter().any(|(v, _, _)| *v == name)
        || matches!(name, "impl" | "extern" | "export" | "self" | "Self" | "main" | "eprint")
}

/// Is `name` an identifier the lexer reads as one name?
fn identifier(name: &str) -> bool {
    let mut d = crate::diag::Diags::default();
    let toks = lexer::lex(name, 0, &mut d);
    d.list.is_empty() && toks.len() == 2 && matches!(&toks[0].tok, Tok::Ident(n) if n == name) && name != "_"
}

/// Is `name` one of the lexer's keywords (`while`)?
fn keyword(name: &str) -> bool {
    let mut d = crate::diag::Diags::default();
    let toks = lexer::lex(name, 0, &mut d);
    d.list.is_empty() && toks.len() == 2 && toks[0].span.hi as usize == name.len() && !matches!(toks[0].tok, Tok::Ident(_) | Tok::Int(_))
        && name.bytes().all(|b| b.is_ascii_alphabetic())
}

/// Is `'name` a label?
fn label_word(name: &str) -> bool {
    let mut d = crate::diag::Diags::default();
    let quoted = format!("'{name}");
    let toks = lexer::lex(&quoted, 0, &mut d);
    d.list.is_empty() && toks.len() == 2 && matches!(&toks[0].tok, Tok::Label(n) if n == name) && !name.is_empty()
}

/// The identifier tokens in `span` (in the shared position space), as
/// (span, text).
fn idents_in(a: &Analysis, span: Span) -> Vec<(Span, String)> {
    let f = a.src.file(span.lo);
    let (lo, hi) = ((span.lo as usize).saturating_sub(f.base), (span.hi as usize).saturating_sub(f.base));
    let Some(text) = f.text.get(lo..hi.max(lo)) else { return Vec::new() };
    let mut d = crate::diag::Diags::default();
    lexer::lex(text, f.base + lo, &mut d)
        .into_iter()
        .filter_map(|t| match t.tok {
            Tok::Ident(n) => Some((t.span, n)),
            _ => None,
        })
        .collect()
}

/// The last segment of a key or shown name (`geo.Vec2.len1` is `len1`).
fn last_segment(n: &str) -> &str {
    n.rsplit(['.', ':']).next().unwrap_or(n)
}

/// The name a definition is declared with.
pub(super) fn def_name(a: &Analysis, def: &Def) -> Option<String> {
    let ix = &a.index;
    Some(match def {
        Def::Local(decl) => ix.local(*decl)?.name.clone(),
        Def::Global(id) => last_segment(&ix.globals.get(*id)?.name).to_string(),
        Def::Func(id) => last_segment(&ix.funcs.get(*id)?.name).to_string(),
        Def::Struct(id) => last_segment(&ix.structs.get(*id)?.name).to_string(),
        Def::Enum(id) => last_segment(&ix.enums.get(*id)?.name).to_string(),
        Def::Field(id, i) => ix.structs.get(*id)?.fields.get(*i)?.0.clone(),
        Def::Variant(id, i) => ix.enums.get(*id)?.variants.get(*i)?.name.clone(),
        Def::Device(id) => ix.devices.get(*id)?.name.clone(),
        Def::Reg(r) => ix.regs.get(*r)?.name.clone(),
        Def::RegField(r, i) => ix.regs.get(*r)?.fields.get(*i)?.name.clone(),
        Def::Builtin(b) => b.to_string(),
        Def::Param(p) => ix.params.get(*p)?.name.clone(),
        Def::Trait(t) => last_segment(&ix.traits.name(*t)).to_string(),
        Def::AssocType(t, k) => ix.traits.defs.get(t.0)?.assoc.get(*k)?.name.clone(),
        Def::AssocConst(t, k) => ix.traits.defs.get(t.0)?.consts.get(*k)?.name.clone(),
    })
}

/// `FILE:LINE:COL` of a position, the file by its name only.
fn place(a: &Analysis, pos: u32) -> String {
    let (f, line, col) = a.src.locate(pos);
    format!("{}:{line}:{col}", f.path.rsplit('/').next().unwrap_or(&f.path))
}

/// A definition in words: "the local variable `x` (main.kl:3:9)".
fn words(a: &Analysis, def: &Def) -> String {
    let ix = &a.index;
    let name = def_name(a, def).unwrap_or_default();
    let at = def_span(a, def).map_or(String::new(), |sp| format!(" ({})", place(a, sp.lo)));
    match def {
        Def::Local(decl) => match ix.local(*decl).map(|l| l.kind) {
            Some("param") => format!("the parameter `{name}`{at}"),
            Some("for") => format!("the loop variable `{name}`{at}"),
            _ => format!("the local variable `{name}`{at}"),
        },
        // (An inherent constant, keyed `Type::NAME`: milestone I.)
        Def::Global(id) if ix.globals.get(*id).is_some_and(|g| g.name.contains("::")) => {
            format!("the inherent constant `{}`{at}", crate::modules::shown_key(&crate::names::shown(&ix.globals[*id].name)))
        }
        Def::Global(id) => {
            let shown = ix.globals.get(*id).map_or(name.clone(), |g| g.name.clone());
            format!("the top-level variable `{shown}`{at}")
        }
        Def::Func(id) if traits::trait_fn(a, *id).is_some() => {
            let (t, mi, _) = traits::trait_fn(a, *id).unwrap();
            let m = ix.traits.defs.get(t.0).map_or(name.clone(), |td| td.methods[mi].name.clone());
            format!("the method `{m}` of trait `{}`{at}", ix.traits.name(t))
        }
        Def::Func(id) => {
            let f = &ix.funcs[*id];
            let what = match &f.method {
                Some(m) if m.recv.is_some() => "method",
                Some(_) => "associated function",
                None => "function",
            };
            format!("the {what} `{}`{at}", f.name)
        }
        Def::Struct(id) => format!("the struct `{}`{at}", ix.structs[*id].name),
        Def::Enum(id) => format!("the enum `{}`{at}", ix.enums[*id].name),
        Def::Field(id, _) => format!("the field `{name}` of `{}`{at}", ix.structs[*id].name),
        Def::Variant(id, _) => format!("the variant `{}.{name}`{at}", ix.enums[*id].name),
        Def::Device(_) => format!("the device `{name}`{at}"),
        Def::Reg(_) | Def::RegField(..) => format!("the register `{name}`{at}"),
        Def::Builtin(b) => format!("the built-in `{b}`"),
        Def::Param(_) => format!("the type parameter `{name}`{at}"),
        Def::Trait(t) => format!("the trait `{}`{at}", ix.traits.name(*t)),
        Def::AssocType(t, _) => format!("the associated type `{name}` of trait `{}`{at}", ix.traits.name(*t)),
        Def::AssocConst(t, _) => format!("the associated constant `{name}` of trait `{}`{at}", ix.traits.name(*t)),
    }
}

// ---- labels ------------------------------------------------------------------

/// A loop label: its declaration (with the quote), the loop, and each
/// place it is written (the declaration and every `break`/`continue`
/// naming it).
struct LabelInfo {
    name: String,
    decl: Span,
    lp: Span,
    uses: Vec<Span>,
}

/// The labels of the items in the document.
fn labels(a: &Analysis) -> Vec<LabelInfo> {
    let mut out = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for item in &a.module.items {
        let body = match item {
            Item::Fn(f) if a.in_main(f.name.span.lo) => &f.body,
            Item::Interrupt(d) if a.in_main(d.span.lo) => &d.body,
            Item::Every(e) if a.in_main(e.span.lo) => &e.body,
            Item::Global(g) if a.in_main(g.name.span.lo) => {
                label_expr(&g.init, &mut stack, &mut out);
                continue;
            }
            _ => continue,
        };
        label_block(body, &mut stack, &mut out);
    }
    out
}

fn label_block(b: &ast::Block, stack: &mut Vec<usize>, out: &mut Vec<LabelInfo>) {
    for s in &b.stmts {
        label_stmt(s, stack, out);
    }
    if let Some(t) = &b.tail {
        label_expr(t, stack, out);
    }
}

fn label_stmt(s: &ast::Stmt, stack: &mut Vec<usize>, out: &mut Vec<LabelInfo>) {
    use ast::Stmt as S;
    match s {
        S::Let { init, .. } => label_expr(init, stack, out),
        S::Assign { place, value, .. } => {
            label_expr(place, stack, out);
            label_expr(value, stack, out);
        }
        S::Defer(s) => label_stmt(s, stack, out),
        S::WaitUntil(e, _) => label_expr(e, stack, out),
        S::Expr { expr, .. } => label_expr(expr, stack, out),
        S::LetElse { init, els, .. } => {
            label_expr(init, stack, out);
            if let Some(els) = els {
                label_block(els, stack, out);
            }
        }
    }
}

/// A loop with a label: walk its parts with the label on the stack.
fn label_loop(label: &Option<ast::Ident>, lp: Span, stack: &mut Vec<usize>, out: &mut Vec<LabelInfo>, inner: &mut dyn FnMut(&mut Vec<usize>, &mut Vec<LabelInfo>)) {
    match label {
        Some(l) => {
            out.push(LabelInfo { name: l.name.clone(), decl: l.span, lp, uses: vec![l.span] });
            stack.push(out.len() - 1);
            inner(stack, out);
            stack.pop();
        }
        None => inner(stack, out),
    }
}

fn label_use(l: &ast::Ident, stack: &[usize], out: &mut [LabelInfo]) {
    if let Some(&i) = stack.iter().rev().find(|&&i| out[i].name == l.name) {
        out[i].uses.push(l.span);
    }
}

fn label_expr(e: &ast::Expr, stack: &mut Vec<usize>, out: &mut Vec<LabelInfo>) {
    use ast::ExprKind as E;
    let sub = |x: &ast::Expr, stack: &mut Vec<usize>, out: &mut Vec<LabelInfo>| label_expr(x, stack, out);
    match &e.kind {
        E::Int(_) | E::Float(_) | E::Char(_) | E::Bool(_) | E::Str(_) | E::Name(_) | E::Null | E::Unit | E::Layout(..) | E::Qualified(..) => {}
        E::AddrOf(x) | E::Deref(x) | E::BoxNew(x) | E::Unary(_, x) | E::Try(x) | E::Cast(x, _) => sub(x, stack, out),
        E::Field(x, _) | E::TypeArgs(x, _) => sub(x, stack, out),
        E::Alloc(_, n) => {
            if let Some(n) = n {
                sub(n, stack, out);
            }
        }
        E::StructLit { fields, .. } => fields.iter().for_each(|(_, v)| sub(v, stack, out)),
        E::ArrayLit(xs) | E::Tuple(xs) => xs.iter().for_each(|x| sub(x, stack, out)),
        E::ArrayRepeat(x, n) | E::Binary(_, x, n) | E::Index(x, n) | E::Range(x, n, _) => {
            sub(x, stack, out);
            sub(n, stack, out);
        }
        E::Call(f, args) => {
            sub(f, stack, out);
            args.iter().for_each(|x| sub(x, stack, out));
        }
        E::Slice(x, lo, hi, _) => {
            sub(x, stack, out);
            for y in [lo, hi].into_iter().flatten() {
                sub(y, stack, out);
            }
        }
        E::If(c, then, els) => {
            sub(c, stack, out);
            label_block(then, stack, out);
            if let Some(x) = els {
                sub(x, stack, out);
            }
        }
        E::IfLet(_, x, then, els) => {
            sub(x, stack, out);
            label_block(then, stack, out);
            if let Some(x) = els {
                sub(x, stack, out);
            }
        }
        E::While(l, c, b) => label_loop(l, e.span, stack, out, &mut |st, o| {
            label_expr(c, st, o);
            label_block(b, st, o);
        }),
        E::WhileLet(l, _, x, b) => label_loop(l, e.span, stack, out, &mut |st, o| {
            label_expr(x, st, o);
            label_block(b, st, o);
        }),
        E::Loop(l, b) => label_loop(l, e.span, stack, out, &mut |st, o| label_block(b, st, o)),
        E::For(l, _, it, b) => {
            // The range or array is evaluated outside the loop.
            match it {
                ast::ForIter::Range(lo, hi, _, ops) => {
                    sub(lo, stack, out);
                    sub(hi, stack, out);
                    for op in ops {
                        if let ast::RangeOp::StepBy(k, _) = op {
                            sub(k, stack, out);
                        }
                    }
                }
                ast::ForIter::Each(x) => sub(x, stack, out),
            }
            label_loop(l, e.span, stack, out, &mut |st, o| label_block(b, st, o));
        }
        E::Block(b) | E::Critical(b) | E::Unsafe(b) => label_block(b, stack, out),
        // A closure's body sees no label outside it (milestone J, plan
        // §30.5.8).
        E::Closure(c) => label_expr(&c.body, &mut Vec::new(), out),
        // A labelled block (milestone Q): its label, as a loop's.
        E::LabeledBlock(l, b) => label_loop(&Some(l.clone()), e.span, stack, out, &mut |st, o| label_block(b, st, o)),
        E::Match(x, arms, _) => {
            sub(x, stack, out);
            for arm in arms {
                if let Some(g) = &arm.guard {
                    sub(g, stack, out);
                }
                sub(&arm.body, stack, out);
            }
        }
        E::Return(x) => {
            if let Some(x) = x {
                sub(x, stack, out);
            }
        }
        E::Break(l, x) => {
            if let Some(l) = l {
                label_use(l, stack, out);
            }
            if let Some(x) = x {
                sub(x, stack, out);
            }
        }
        E::Continue(l) => {
            if let Some(l) = l {
                label_use(l, stack, out);
            }
        }
        E::WaitChange(w) => {
            sub(&w.reg, stack, out);
            if let Some(f) = &w.from {
                sub(f, stack, out);
            }
            if let Some((t, _, b)) = &w.within {
                sub(t, stack, out);
                if let Some(b) = b {
                    label_block(b, stack, out);
                }
            }
        }
    }
}

/// The declaration of the label written at `sp` (a `break`'s or
/// `continue`'s, or the loop's own), for go to definition (milestone LT3a).
pub(super) fn label_of(a: &Analysis, sp: Span) -> Option<Span> {
    labels(a).into_iter().find(|l| l.uses.contains(&sp)).map(|l| l.decl)
}

/// Every place the label written at `sp` is written, for find references
/// (milestone LT3a).
pub(super) fn label_uses(a: &Analysis, sp: Span) -> Option<Vec<Span>> {
    labels(a).into_iter().find(|l| l.uses.contains(&sp)).map(|l| l.uses)
}

/// A label's name, without its quote.
fn label_name_span(a: &Analysis, sp: Span) -> Span {
    let quoted = a.text().as_bytes().get(sp.lo as usize) == Some(&b'\'');
    Span { lo: sp.lo + u32::from(quoted), hi: sp.hi }
}

// ---- what is under the cursor -------------------------------------------------

/// The renamable name at `off` in the document: Ok(None) where there is
/// nothing to rename, Err(why) where there is a name that can't be.
pub(super) fn target_at(a: &Analysis, off: usize) -> Result<Option<Target>, String> {
    // A lifetime (milestone LT3a).
    let lts = super::lifetimes::of(a);
    if let Some(q) = lts.at(off).filter(|q| q.kind == super::lifetimes::Kind::Lifetime) {
        return match (q.name.as_str(), q.binder) {
            ("static", _) => Err("`'static` is Kl's own lifetime (of what lives as long as the program): it can't be renamed".into()),
            ("_", _) => Err("`'_` is an elided lifetime: it names nothing to rename".into()),
            (n, None) => Err(format!("`'{n}` isn't declared here, so klc can't tell which lifetime it is: declare it first")),
            (n, Some(b)) => Ok(Some(Target { span: label_name_span(a, q.span), name: n.to_string(), what: What::Lifetime { decl: lts.binders[b].decl } })),
        };
    }
    for l in labels(a) {
        if let Some(u) = l.uses.iter().find(|u| contains(**u, off)) {
            let span = label_name_span(a, *u);
            return Ok(Some(Target { span, name: l.name.clone(), what: What::Label { decl: l.decl, lp: l.lp } }));
        }
    }
    // The word under the cursor (or just before it).
    let text = a.text();
    let b = text.as_bytes();
    let off = off.min(b.len());
    let (mut lo, mut hi) = (off, off);
    while lo > 0 && is_ident(b[lo - 1]) {
        lo -= 1;
    }
    while hi < b.len() && is_ident(b[hi]) {
        hi += 1;
    }
    let word = &text[lo..hi];
    match word {
        "self" => return Err("`self` is a method's receiver: it can't be renamed".into()),
        "Self" => return Err("`Self` names the type of its `impl` block: rename the type where it is declared".into()),
        _ => {}
    }
    // An entry of `use m.{x}`: the item it brings in.
    if let Some((sp, def)) = import_at(a, off) {
        let Some(name) = def_name(a, &def) else { return Ok(None) };
        renamable(a, &def, &name)?;
        return Ok(Some(Target { span: sp, name, what: What::Def(def) }));
    }
    let Some((span, def)) = def_at(a, off) else {
        if !word.is_empty() && a.module.mods.used(a.module.mods.at(lo as u32), word).is_some() {
            return Err(module_refusal(word));
        }
        return Ok(None);
    };
    let Some(name) = def_name(a, &def) else { return Ok(None) };
    // `let _ = ...` names nothing.
    if name == "_" {
        return Ok(None);
    }
    let ids = idents_in(a, span);
    // The identifier under the cursor: a qualified name's module is the
    // module; elsewhere in it (the dot), the name (the last, in `m.x`).
    match ids.iter().find(|(sp, _)| contains(*sp, off)) {
        Some((_, t)) if *t == name => {}
        Some((_, t)) if a.module.mods.used(a.module.mods.at(span.lo), t).is_some() => return Err(module_refusal(t)),
        Some((_, t)) if t == "Self" => return Err("`Self` names the type of its `impl` block: rename the type where it is declared".into()),
        Some(_) => return Ok(None),
        None => {}
    }
    let Some(&(id, _)) = ids.iter().rev().find(|(_, t)| *t == name) else { return Ok(None) };
    renamable(a, &def, &name)?;
    Ok(Some(Target { span: id, name, what: What::Def(def) }))
}

/// The entry of the document's `use m.{x}` at `off`, and the item it
/// brings in.
pub(super) fn import_at(a: &Analysis, off: usize) -> Option<(Span, Def)> {
    let md = a.module.mods.list.first()?;
    let (key, sp) = md.imports.values().find(|(_, sp)| contains(*sp, off))?;
    let ix = &a.index;
    let def = if let Some(id) = ix.funcs.iter().position(|f| f.method.is_none() && f.trait_fn.is_none() && f.name == *key) {
        Def::Func(id)
    } else if let Some(id) = ix.structs.iter().position(|x| x.name == *key) {
        Def::Struct(id)
    } else if let Some(id) = ix.enums.iter().position(|x| x.name == *key && x.generic.is_none()) {
        Def::Enum(id)
    } else if let Some(id) = ix.globals.iter().position(|x| x.name == *key) {
        Def::Global(id)
    } else {
        Def::Trait(crate::types::TraitId(ix.traits.defs.iter().position(|x| x.name == *key)?))
    };
    Some((*sp, def))
}

fn module_refusal(m: &str) -> String {
    format!("`{m}` is a module, named after its file `{m}.kl`: renaming a module isn't supported (rename the file and its `use` declarations)")
}

/// Why `def` (named `name`) can't be renamed, if it can't.
fn renamable(a: &Analysis, def: &Def, name: &str) -> Result<(), String> {
    let ix = &a.index;
    match def {
        Def::Builtin(b) => {
            return Err(match crate::names::builtin_variant(b) {
                Some(e) => format!("`{b}` is a variant of the built-in `{}`: it can't be renamed", e.name()),
                None => format!("`{b}` is built into Kl: it can't be renamed"),
            });
        }
        // A tuple's element (milestone Q): `.0` is its position.
        Def::Field(id, _) if ix.structs.get(*id).is_some_and(|st| st.tuple) => {
            return Err(format!("`.{name}` is an element of a tuple, named by its position: it can't be renamed"));
        }
        // A range's `start` or `end` (milestone Q2).
        Def::Field(id, _) if ix.structs.get(*id).is_some_and(|st| st.generic.is_some()) => {
            return Err(format!("`{name}` is a field of the built-in `{}`: it can't be renamed", ix.structs[*id].name));
        }
        Def::Variant(id, _) if ix.enums[*id].generic.is_some() => {
            return Err(format!("`{name}` is a variant of the built-in `{}`: it can't be renamed", if name == "Some" || name == "None" { "Option" } else { "Result" }));
        }
        Def::Device(_) | Def::Reg(_) | Def::RegField(..) => {
            let in_lib = def_span(a, def).is_some_and(|sp| a.module.mods.list.get(a.module.mods.at(sp.lo)).is_some_and(|m| m.builtin));
            return Err(if in_lib {
                format!("`{name}` is a device or register of klc's library (lib/board.kl, generated from the board's MMIO_MAP.md): it can't be renamed")
            } else {
                format!("`{name}` is a device or register: renaming devices and registers isn't supported (handlers and `ack`s name them where klc doesn't keep track)")
            });
        }
        _ => {}
    }
    // A method of the prelude's traits, or of a trait of klc's library
    // (milestone W's review): its name is the library's.
    if let Def::Func(id) = def
        && let Some((t, _, _)) = traits::trait_fn(a, *id)
        && let Some(td) = ix.traits.defs.get(t.0)
        && a.module.mods.list.get(a.module.mods.at(td.span.lo)).is_some_and(|m| m.builtin)
    {
        return Err(format!("`{name}` is a method of {}trait `{}`, which klc's library declares: it can't be renamed", if t.prelude() { "the prelude's " } else { "" }, ix.traits.name(t)));
    }
    let Some(decl) = def_span(a, def) else { return Err(format!("klc can't find where `{name}` is declared")) };
    let m = a.module.mods.at(decl.lo);
    if let Some(md) = a.module.mods.list.get(m).filter(|md| md.builtin) {
        return Err(format!("`{name}` is part of klc's library ({}), which can't be changed: it can't be renamed", md.path));
    }
    if let Def::Func(id) = def {
        let f = &ix.funcs[*id];
        let sym = crate::names::c_symbol(&f.name);
        match f.abi {
            ast::FnAbi::Extern(_) => {
                return Err(format!(
                    "`{name}` is an `extern fn`: its name is the C function's symbol (`{sym}`), so renaming it would call another C function; rename it in the C code and in the declaration by hand"
                ));
            }
            ast::FnAbi::Export(_) => {
                return Err(format!(
                    "`{name}` is an `export fn`: C calls it by this name (its symbol `{sym}`), so renaming it would break the C code that calls it; rename it in the C code and here by hand"
                ));
            }
            ast::FnAbi::Kl | ast::FnAbi::Intrinsic => {}
        }
        if f.method.is_none() && f.name == "main" {
            return Err("`main` is where the program starts: it can't be renamed".into());
        }
    }
    // A C global (milestone Q2): its name is C's symbol, as an extern fn's.
    if let Def::Global(id) = def
        && let Some(g) = ix.globals.get(*id).filter(|g| g.extern_)
    {
        let sym = crate::names::c_symbol(&g.name);
        let word = if g.mutable { "var" } else { "let" };
        return Err(format!(
            "`{name}` is an `extern {word}`: its name is the C variable's symbol (`{sym}`), so renaming it would name another C variable; rename it in the C code and in the declaration by hand"
        ));
    }
    Ok(())
}

// ---- the edits --------------------------------------------------------------------

/// Where the name of `def` (named `name`) is written in the analysis's
/// files: the identifiers to replace, sorted.
fn occurrences(a: &Analysis, def: &Def, name: &str) -> Vec<Span> {
    let ix = &a.index;
    // A trait's method (milestone W's review): the trait's declaration of
    // it, every `impl`'s and every call of any of them.
    let mut family: Vec<Def> = traits::family(a, def).into_iter().map(Def::Func).collect();
    if family.is_empty() {
        family.push(def.clone());
    }
    let mut spans: Vec<Span> = ix.uses.iter().chain(&a.decls).filter(|(_, d)| family.contains(d)).map(|(sp, _)| *sp).collect();
    spans.extend(family.iter().filter_map(|d| def_span(a, d)));
    let mods = &a.module.mods;
    // `impl T`.
    let ty_key = match def {
        Def::Struct(id) => Some(&ix.structs[*id].name),
        Def::Enum(id) => Some(&ix.enums[*id].name),
        _ => None,
    };
    spans.extend(impl_headers(a, def));
    // `use m.{x}` of a module's item.
    let item_key = match def {
        Def::Func(id) if ix.funcs[*id].method.is_none() && ix.funcs[*id].trait_fn.is_none() => Some(ix.funcs[*id].name.clone()),
        Def::Global(id) => Some(ix.globals[*id].name.clone()),
        Def::Trait(t) => ix.traits.defs.get(t.0).map(|td| td.name.clone()),
        _ => ty_key.cloned(),
    };
    if let Some(k) = item_key.filter(|k| k.contains('.')) {
        for m in &mods.list {
            spans.extend(m.imports.values().filter(|(key, _)| *key == k).map(|(_, sp)| *sp));
        }
    }
    let mut out: Vec<Span> = spans.into_iter().filter_map(|sp| name_token(a, sp, name)).collect();
    out.sort_by_key(|s| (s.lo, s.hi));
    out.dedup();
    out
}

/// Every `impl T` header of the struct or enum `def`, an empty block's too
/// (the index has no use there for a header with lifetime arguments,
/// `impl<'a> L<'a>`: KF10).
pub(super) fn impl_headers(a: &Analysis, def: &Def) -> Vec<Span> {
    let ix = &a.index;
    let key = match def {
        Def::Struct(id) => ix.structs.get(*id).map(|x| &x.name),
        Def::Enum(id) => ix.enums.get(*id).map(|x| &x.name),
        _ => None,
    };
    let Some(k) = key else { return Vec::new() };
    a.module.impls.iter().map(|h| &h.ty).filter(|t| a.module.mods.key(&t.name, t.span.lo) == k.as_str()).map(|t| t.span).collect()
}

/// The token `name` in the span `sp` (its last), if it has one.
fn name_token(a: &Analysis, sp: Span, name: &str) -> Option<Span> {
    idents_in(a, sp).into_iter().rev().find(|(_, t)| t == name).map(|(s, _)| s)
}

/// References' spans (KF10): each narrowed to the token of `def`'s name in
/// it, as `occurrences` does for rename (a span without it, `Self` or an
/// operator, kept whole); sorted, without repeats.
pub(super) fn name_tokens(a: &Analysis, def: &Def, spans: Vec<Span>) -> Vec<Span> {
    let name = def_name(a, def);
    let mut out: Vec<Span> = spans.into_iter().map(|sp| name.as_deref().and_then(|n| name_token(a, sp, n)).unwrap_or(sp)).collect();
    out.sort_by_key(|s| (s.lo, s.hi));
    out.dedup();
    out
}

/// The file `k` of an analysis on disk (the document's path for 0), made
/// canonical if it can be; None for klc's library.
fn file_path(a: &Analysis, k: usize) -> Option<PathBuf> {
    let p = if k == 0 { PathBuf::from(uri_to_path(&a.uri)) } else { a.module.mods.list.get(k)?.disk.clone()? };
    Some(canonical(&p).unwrap_or(p))
}

/// One edit: the file, the byte range in it, the new text.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Edit {
    pub path: PathBuf,
    pub lo: usize,
    pub hi: usize,
    pub text: String,
    /// A shorthand field of a struct pattern written out (`P { a }` to
    /// `P { aa: a }` or `P { a: q }`): the length of the field's name at
    /// the start of `text`, before `: ` and the binding.
    pub label: Option<usize>,
}

/// The shorthand fields of struct patterns (`P { a }`): one span is both
/// the field's use and the binding's declaration.
fn shorthands(a: &Analysis) -> Vec<Span> {
    let fields: Vec<Span> = a.index.uses.iter().chain(&a.decls).filter(|(_, d)| matches!(d, Def::Field(..))).map(|(sp, _)| *sp).collect();
    let mut out: Vec<Span> = a.index.uses.iter().chain(&a.decls).filter(|(sp, d)| matches!(d, Def::Local(_)) && fields.contains(sp)).map(|(sp, _)| *sp).collect();
    out.sort_by_key(|s| (s.lo, s.hi));
    out.dedup();
    out
}

/// The edits replacing each of `spans` (in `a`'s files) by `new`; `old`
/// the name they hold. A shorthand field (`P { a }`) is written out, as
/// rust-analyzer does: renaming the field gives `P { new: a }`, renaming
/// the binding `P { a: new }`.
fn edits_of(a: &Analysis, def: Option<&Def>, spans: &[Span], old: &str, new: &str) -> Result<Vec<Edit>, String> {
    let short = if def.is_some() { shorthands(a) } else { Vec::new() };
    let mut out = Vec::new();
    for sp in spans {
        let k = a.module.mods.at(sp.lo);
        let f = a.src.file(sp.lo);
        let Some(path) = file_path(a, k) else {
            return Err(format!("klc would have to change its library ({}) to rename this", f.path));
        };
        let (text, label) = match def {
            Some(Def::Field(..)) if short.contains(sp) => (format!("{new}: {old}"), Some(new.len())),
            Some(Def::Local(_)) if short.contains(sp) => (format!("{old}: {new}"), Some(old.len())),
            _ => (new.to_string(), None),
        };
        out.push(Edit { path, lo: sp.lo as usize - f.base, hi: sp.hi as usize - f.base, text, label });
    }
    Ok(out)
}

// ---- clashes ------------------------------------------------------------------------

/// Why renaming `def` (named `old`, written at `occ`) to `new` would clash
/// with another name, if it would.
fn clash(a: &Analysis, def: &Def, old: &str, new: &str, occ: &[Span]) -> Result<(), String> {
    let ix = &a.index;
    let mods = &a.module.mods;
    let what = words(a, def);
    let pre = format!("can't rename {what} to `{new}`");
    // A local or item already visible where the name is written.
    let visible_local = |pos: u32| -> Option<&crate::ide::Local> {
        visible_locals(a, pos as usize).into_iter().find(|l| l.name == new && Def::Local(l.decl) != *def)
    };
    let qualified = |sp: Span| -> bool {
        let f = a.src.file(sp.lo);
        let before = f.text[..(sp.lo as usize - f.base)].trim_end();
        before.strip_suffix('.').is_some_and(|b| b.trim_end().bytes().last().is_some_and(is_ident))
    };
    let item_seen = |pos: u32| -> Option<String> {
        let m = mods.at(pos);
        let own = if m == 0 { new.to_string() } else { format!("{}.{new}", mods.list[m].name) };
        if let Some(it) = mods.items.get(&own) {
            return Some(format!("the {} `{new}` ({})", it.kind, place(a, it.span.lo)));
        }
        if mods.keys.contains(&own) {
            return Some(format!("the item `{new}`"));
        }
        if let Some((k, at)) = mods.list[m].imports.get(new) {
            return Some(format!("`{k}`, brought in as `{new}` ({})", place(a, at.lo)));
        }
        if crate::names::BUILTIN_FUNCS.contains(&new) {
            return Some(format!("the built-in `{new}`"));
        }
        if mods.devices.contains(new) {
            return Some(format!("the device `{new}`"));
        }
        if let Some((_, at)) = mods.used(m, new) {
            return Some(format!("the module `{new}` (`use {new};` at {})", place(a, at.lo)));
        }
        None
    };
    match def {
        Def::Local(decl) => {
            for sp in occ {
                if let Some(l) = visible_local(sp.lo) {
                    let how = if sp == decl { "would hide" } else { "is already" };
                    let kind = if l.kind == "param" { "parameter" } else { "local variable" };
                    return Err(format!("{pre}: at {}, `{new}` {how} the {kind} `{new}` declared at {}", place(a, sp.lo), place(a, l.decl.lo)));
                }
            }
            if let Some(it) = item_seen(decl.lo) {
                return Err(format!("{pre}: `{new}` already names {it}, which a local variable of that name would hide"));
            }
        }
        // An associated type or constant (milestone I, plan §28.10): no
        // other associated item, parameter or method of its trait so
        // named; no constant clashing in an implementing type's names (its
        // inherent constants, functions, variants: `T.NAME` must mean one
        // thing).
        Def::AssocType(t, k) | Def::AssocConst(t, k) => {
            let td = &ix.traits.defs[t.0];
            let tname = ix.traits.name(*t);
            let is_type = matches!(def, Def::AssocType(..));
            let other_type = td.assoc.iter().enumerate().any(|(j, x)| x.name == new && !(is_type && j == *k));
            let other_const = td.consts.iter().enumerate().any(|(j, x)| x.name == new && !(!is_type && j == *k));
            if other_type || other_const {
                return Err(format!("{pre}: trait `{tname}` already has an associated {} `{new}`", if other_type { "type" } else { "constant" }));
            }
            if td.params.iter().any(|&p| ix.params.get(p).is_some_and(|x| x.name == new)) {
                return Err(format!("{pre}: trait `{tname}` has a type parameter `{new}`"));
            }
            if td.methods.iter().any(|m| m.name == new) {
                return Err(format!("{pre}: trait `{tname}` has a method `{new}`"));
            }
            if !is_type {
                for im in ix.traits.impls.iter().filter(|im| im.trait_ == *t) {
                    let owner = match crate::types::head_of(&im.ty, &ix.defs()) {
                        Some(crate::types::Head::Struct(sid)) => Some(ix.structs[sid].name.clone()),
                        Some(crate::types::Head::Enum(eid)) => {
                            if ix.enums[eid].variants.iter().any(|v| v.name == new) {
                                return Err(format!("{pre}: `{}` has a variant `{new}`", show(a, &im.ty)));
                            }
                            Some(ix.enums[eid].name.clone())
                        }
                        _ => None,
                    };
                    if let Some(o) = owner
                        && ix.globals.iter().any(|g| g.name == format!("{o}::{new}"))
                    {
                        return Err(format!("{pre}: `{}` has an inherent constant `{new}`", show(a, &im.ty)));
                    }
                }
            }
        }
        // A trait's method (milestone W's review): no other method of the
        // trait so named, and in each implementing type no inherent method,
        // field or variant of the name, nor another trait's method it has.
        Def::Func(id) if traits::trait_fn(a, *id).is_some() => {
            let (t, mi, _) = traits::trait_fn(a, *id).unwrap();
            let td = &ix.traits.defs[t.0];
            let tname = ix.traits.name(t);
            if let Some(o) = td.methods.iter().enumerate().find(|(k, m)| *k != mi && m.name == new) {
                let at = ix.funcs.get(o.1.func).map_or(String::new(), |f| format!(" ({})", place(a, f.span.lo)));
                return Err(format!("{pre}: trait `{tname}` already has a method `{new}`{at}"));
            }
            let d = ix.defs();
            for im in ix.traits.impls.iter().filter(|im| im.trait_ == t) {
                let shown = show(a, &im.ty);
                if let Some(o) = crate::names::owner_of(&im.ty) {
                    if let Some(g) = ix.funcs.iter().find(|g| g.method.as_ref().is_some_and(|gm| gm.owner == o && gm.name == new)) {
                        return Err(format!("{pre}: `{shown}` already has a function `{new}` ({}), which a call `x.{new}()` would reach first", place(a, g.span.lo)));
                    }
                    match o {
                        crate::names::Owner::Struct(sid) if ix.structs[sid].fields.iter().any(|(n, _)| n == new) => {
                            return Err(format!("{pre}: `{shown}` has a field `{new}`, so `x.{new}` would mean two things"));
                        }
                        crate::names::Owner::Enum(eid) if ix.enums[eid].variants.iter().any(|v| v.name == new) => {
                            return Err(format!("{pre}: `{shown}` has a variant `{new}`, so `{shown}.{new}` would mean two things"));
                        }
                        _ => {}
                    }
                }
                for (k, other) in ix.traits.defs.iter().enumerate() {
                    let ot = crate::types::TraitId(k);
                    if ot != t && other.methods.iter().any(|m| m.name == new) && crate::check::ops::satisfies(&im.ty, ot, &d, true).is_ok() {
                        return Err(format!("{pre}: `{shown}` also has trait `{}`'s method `{new}`, so `x.{new}()` would be ambiguous", ix.traits.name(ot)));
                    }
                }
            }
        }
        Def::Func(id) if ix.funcs[*id].method.is_some() => {
            let m = ix.funcs[*id].method.as_ref().unwrap();
            let owner = owner_name(a, m.owner).to_string();
            if let Some(g) = ix.funcs.iter().find(|g| g.method.as_ref().is_some_and(|gm| gm.owner == m.owner && gm.name == new)) {
                return Err(format!("{pre}: `{owner}` already has a function `{new}` ({})", place(a, g.span.lo)));
            }
            match m.owner {
                crate::names::Owner::Struct(sid) if ix.structs[sid].fields.iter().any(|(n, _)| n == new) => {
                    return Err(format!("{pre}: `{owner}` already has a field `{new}`, so `x.{new}` would mean two things"));
                }
                crate::names::Owner::Enum(eid) if ix.enums[eid].variants.iter().any(|v| v.name == new) => {
                    return Err(format!("{pre}: `{owner}` already has a variant `{new}`, so `{owner}.{new}` would mean two things"));
                }
                _ => {}
            }
        }
        Def::Field(sid, _) => {
            let st = &ix.structs[*sid];
            if st.fields.iter().any(|(n, _)| n == new) {
                return Err(format!("{pre}: struct `{}` already has a field `{new}`", st.name));
            }
            if let Some(g) = ix.funcs.iter().find(|g| g.method.as_ref().is_some_and(|gm| gm.owner == crate::names::Owner::Struct(*sid) && gm.name == new)) {
                return Err(format!("{pre}: `{}` already has a method `{new}` ({}), so `x.{new}` would mean two things", st.name, place(a, g.span.lo)));
            }
        }
        Def::Variant(eid, _) => {
            let e = &ix.enums[*eid];
            if e.variants.iter().any(|v| v.name == new) {
                return Err(format!("{pre}: enum `{}` already has a variant `{new}`", e.name));
            }
            if let Some(g) = ix.funcs.iter().find(|g| g.method.as_ref().is_some_and(|gm| gm.owner == crate::names::Owner::Enum(*eid) && gm.name == new)) {
                return Err(format!("{pre}: `{}` already has a function `{new}` ({}), so `{}.{new}` would mean two things", e.name, place(a, g.span.lo), e.name));
            }
        }
        // A type parameter (milestone U): no other of its item's, no
        // built-in type, bound or `Self`, no item its module sees.
        Def::Param(p) => {
            let pd = &ix.params[*p];
            // Its list's, and a method's and its `impl`'s together.
            let mut sibs: Vec<usize> = (0..ix.params.len()).filter(|&q| ix.params[q].of == pd.of).collect();
            for f in ix.funcs.iter().filter(|f| f.generics.contains(p)) {
                sibs.extend(f.generics.iter().copied());
            }
            if let Some(q) = sibs.iter().map(|&q| &ix.params[q]).find(|q| q.name == new) {
                return Err(format!("{pre}: its item already has a type parameter `{new}` ({})", place(a, q.span.lo)));
            }
            if crate::types::Bound::from_name(new).is_some() {
                return Err(format!("{pre}: `{new}` is the name of a bound (a trait from milestone W on)"));
            }
            if crate::types::IntTy::from_name(new).is_some() || matches!(new, "bool" | "f64" | "str" | "String" | "Option" | "Result" | "Range" | "RangeInclusive" | "Self") {
                return Err(format!("{pre}: `{new}` is a built-in type"));
            }
            if let Some(it) = item_seen(pd.span.lo) {
                return Err(format!("{pre}: `{new}` already names {it}"));
            }
        }
        // A module's item: a function, type or top-level variable.
        _ => {
            let Some(decl) = def_span(a, def) else { return Ok(()) };
            let m = mods.at(decl.lo);
            let key = |m: usize| if m == 0 { new.to_string() } else { format!("{}.{new}", mods.list[m].name) };
            let full_key = match def {
                Def::Trait(t) => ix.traits.defs.get(t.0).map_or(String::new(), |td| td.name.clone()),
                Def::Func(id) => ix.funcs[*id].name.clone(),
                Def::Global(id) => ix.globals[*id].name.clone(),
                Def::Struct(id) => ix.structs[*id].name.clone(),
                Def::Enum(id) => ix.enums[*id].name.clone(),
                _ => String::new(),
            };
            // The modules that write it unqualified: its own, and those
            // whose `use m.{x}` brings it in.
            let mut seen_in = vec![m];
            seen_in.extend(mods.list.iter().enumerate().filter(|(_, md)| md.imports.values().any(|(k, _)| *k == full_key)).map(|(j, _)| j));
            seen_in.sort();
            seen_in.dedup();
            for j in seen_in {
                let in_j = if j == 0 { "the program's file".to_string() } else { format!("module `{}`", mods.list[j].name) };
                if mods.keys.contains(&key(j)) {
                    let at = mods.items.get(&key(j)).map_or(String::new(), |it| format!(" ({})", place(a, it.span.lo)));
                    let kind = mods.items.get(&key(j)).map_or("item", |it| it.kind);
                    return Err(format!("{pre}: {in_j} already has a {kind} `{new}`{at}"));
                }
                if let Some((k, at)) = mods.list[j].imports.get(new) {
                    return Err(format!("{pre}: {in_j} already brings in `{k}` as `{new}` ({})", place(a, at.lo)));
                }
                if let Some((_, at)) = mods.used(j, new) {
                    return Err(format!("{pre}: {in_j} uses a module `{new}` ({})", place(a, at.lo)));
                }
            }
            if mods.devices.contains(new) {
                return Err(format!("{pre}: `{new}` is a device, and devices are seen in every module"));
            }
            for sp in occ.iter().filter(|sp| !qualified(**sp)) {
                if let Some(l) = visible_local(sp.lo) {
                    let kind = if l.kind == "param" { "parameter" } else { "local variable" };
                    return Err(format!("{pre}: at {}, the {kind} `{new}` (declared at {}) would hide it", place(a, sp.lo), place(a, l.decl.lo)));
                }
            }
        }
    }
    let _ = old;
    Ok(())
}

// ---- names klc didn't check ---------------------------------------------------------

/// The direct sub-expressions of `e`, and the blocks in it.
fn parts(e: &ast::Expr) -> (Vec<&ast::Expr>, Vec<&ast::Block>) {
    use ast::ExprKind as E;
    let mut xs: Vec<&ast::Expr> = Vec::new();
    let mut bs: Vec<&ast::Block> = Vec::new();
    match &e.kind {
        E::Int(_) | E::Float(_) | E::Char(_) | E::Bool(_) | E::Str(_) | E::Name(_) | E::Null | E::Unit | E::Continue(_) | E::Layout(..) | E::Qualified(..) => {}
        E::AddrOf(x) | E::Deref(x) | E::BoxNew(x) | E::Unary(_, x) | E::Try(x) | E::Cast(x, _) | E::Field(x, _) | E::TypeArgs(x, _) => xs.push(x),
        E::Alloc(_, n) => xs.extend(n.as_deref()),
        E::StructLit { fields, .. } => xs.extend(fields.iter().map(|(_, v)| v)),
        E::ArrayLit(v) | E::Tuple(v) => xs.extend(v.iter()),
        E::Range(x, y, _) => xs.extend([&**x, &**y]),
        E::ArrayRepeat(x, y) | E::Binary(_, x, y) | E::Index(x, y) => xs.extend([&**x, &**y]),
        E::Call(f, args) => {
            xs.push(f);
            xs.extend(args.iter());
        }
        E::Slice(x, lo, hi, _) => {
            xs.push(x);
            xs.extend(lo.as_deref());
            xs.extend(hi.as_deref());
        }
        E::If(c, t, els) | E::IfLet(_, c, t, els) => {
            xs.push(c);
            bs.push(t);
            xs.extend(els.as_deref());
        }
        E::While(_, c, b) | E::WhileLet(_, _, c, b) => {
            xs.push(c);
            bs.push(b);
        }
        E::Loop(_, b) | E::Block(b) | E::Critical(b) | E::Unsafe(b) | E::LabeledBlock(_, b) => bs.push(b),
        E::For(_, _, it, b) => {
            match it {
                ast::ForIter::Range(lo, hi, _, ops) => {
                    xs.extend([&**lo, &**hi]);
                    for op in ops {
                        if let ast::RangeOp::StepBy(k, _) = op {
                            xs.push(k);
                        }
                    }
                }
                ast::ForIter::Each(x) => xs.push(x),
            }
            bs.push(b);
        }
        E::Match(x, arms, _) => {
            xs.push(x);
            for arm in arms {
                xs.extend(arm.guard.as_ref());
                xs.push(&arm.body);
            }
        }
        E::Return(x) | E::Break(_, x) => xs.extend(x.as_deref()),
        E::Closure(c) => xs.push(&c.body),
        E::WaitChange(w) => {
            xs.push(&w.reg);
            xs.extend(w.from.as_ref());
            if let Some((t, _, b)) = &w.within {
                xs.push(t);
                bs.extend(b.as_ref());
            }
        }
    }
    (xs, bs)
}

/// The expressions of a block's statements.
fn block_parts(b: &ast::Block) -> (Vec<&ast::Expr>, Vec<&ast::Block>) {
    use ast::Stmt as S;
    let mut xs: Vec<&ast::Expr> = Vec::new();
    let mut bs: Vec<&ast::Block> = Vec::new();
    let mut stmts: Vec<&ast::Stmt> = b.stmts.iter().collect();
    while let Some(st) = stmts.pop() {
        match st {
            S::Let { init, .. } => xs.push(init),
            S::Assign { place, value, .. } => xs.extend([place, value]),
            S::Defer(s) => stmts.push(s),
            S::WaitUntil(e, _) => xs.push(e),
            S::Expr { expr, .. } => xs.push(expr),
            S::LetElse { init, els, .. } => {
                xs.push(init);
                bs.extend(els.iter());
            }
        }
    }
    xs.extend(b.tail.as_deref());
    (xs, bs)
}

/// The spans of names that are syntax, not uses klc records: the `use`
/// declarations, `impl T` headers, devices, handlers' headers and the
/// units of `wait change ... within T ms`.
fn syntax_spans(a: &Analysis) -> Vec<Span> {
    let mut out: Vec<Span> = a.module.impls.iter().map(|h| h.ty.span).collect();
    for m in &a.module.mods.list {
        out.extend(m.uses.iter().map(|(_, _, sp)| *sp));
        out.extend(m.imports.values().map(|(_, sp)| *sp));
    }
    let mut blocks: Vec<&ast::Block> = Vec::new();
    let mut exprs: Vec<&ast::Expr> = Vec::new();
    for item in &a.module.items {
        match item {
            Item::Trait(_) | Item::Impl(_) => {}
            Item::Device(d) => {
                let mut sp = d.name.span.to(d.base.1);
                for r in &d.regs {
                    sp = sp.to(r.name.span).to(r.offset.1);
                    r.modes.iter().for_each(|(_, _, s)| sp = sp.to(*s));
                    r.attrs.iter().for_each(|x| sp = sp.to(x.span));
                    r.fields.iter().for_each(|f| sp = sp.to(f.span));
                }
                for q in &d.irqs {
                    sp = sp.to(q.name.span).to(q.source.1);
                    if let Some((dv, rg, v)) = &q.ack {
                        sp = sp.to(dv.span).to(rg.span).to(v.1);
                    }
                }
                out.push(sp);
            }
            Item::Interrupt(d) => {
                out.push(d.span);
                blocks.push(&d.body);
            }
            Item::Every(e) => {
                out.push(e.span);
                blocks.push(&e.body);
            }
            Item::Fn(f) => blocks.push(&f.body),
            Item::Global(g) => exprs.push(&g.init),
            // Milestone Q2: the words `union` and `bits N`, and the `_` of
            // an unnamed bitfield.
            Item::Struct(sd) => {
                out.extend(sd.union);
                for f in &sd.fields {
                    out.extend(f.bits.map(|b| b.1));
                    if f.bits.is_some() && f.name.name == "_" {
                        out.push(f.name.span);
                    }
                }
            }
            Item::Enum(_) => {}
        }
    }
    loop {
        if let Some(e) = exprs.pop() {
            if let ast::ExprKind::WaitChange(w) = &e.kind
                && let Some((_, unit, _)) = &w.within
            {
                out.push(unit.span);
            }
            let (xs, bs) = parts(e);
            exprs.extend(xs);
            blocks.extend(bs);
        } else if let Some(b) = blocks.pop() {
            let (xs, bs) = block_parts(b);
            exprs.extend(xs);
            blocks.extend(bs);
        } else {
            break;
        }
    }
    out
}

/// The safety net after the edits (the review's MAJOR 2): every
/// identifier `old` or `new` in the files of `a` must be one of the edits,
/// or a name klc recorded (a use or declaration of anything, or syntax);
/// else it is in code klc didn't check (after an error), whose names
/// aren't known, and the rename is refused naming the place and the
/// error. An unknown name (an error at exactly that name) is known to be
/// nothing: the last check (`verify`) judges whether the rename would
/// capture it.
fn unchecked_names(a: &Analysis, edits: &[Edit], old: &str, new: &str) -> Result<(), String> {
    let mut covered: Vec<Span> = a.index.uses.iter().chain(&a.decls).map(|(sp, _)| *sp).collect();
    covered.extend(syntax_spans(a));
    for (k, f) in a.src.files.iter().enumerate() {
        if a.module.mods.list.get(k).is_some_and(|m| m.builtin) || !(f.text.contains(old) || f.text.contains(new)) {
            continue;
        }
        let path = file_path(a, k);
        let mut d = crate::diag::Diags::default();
        let toks = lexer::lex(&f.text, f.base, &mut d);
        for (k, t) in toks.iter().enumerate() {
            let Tok::Ident(name) = &t.tok else { continue };
            if name != old && name != new || KEYWORDS.contains(&name.as_str()) {
                continue;
            }
            // A word that is a keyword only where it stands (milestone W's
            // review): `trait NAME`, `impl NAME`/`impl<`, `#[derive(`.
            let next = toks.get(k + 1).map(|x| &x.tok);
            let prev = k.checked_sub(1).map(|j| &toks[j].tok);
            let contextual = match name.as_str() {
                "trait" => matches!(next, Some(Tok::Ident(_))),
                "impl" => matches!(next, Some(Tok::Ident(_) | Tok::Lt)),
                "derive" => matches!(prev, Some(Tok::LBracket)) && k >= 2 && matches!(toks[k - 2].tok, Tok::Hash),
                _ => false,
            };
            if contextual {
                continue;
            }
            let (lo, hi) = (t.span.lo as usize - f.base, t.span.hi as usize - f.base);
            if edits.iter().any(|e| Some(&e.path) == path.as_ref() && e.lo <= lo && hi <= e.hi) {
                continue;
            }
            // Recorded: a span holding the token (most are just the name).
            if covered.iter().any(|s| s.lo <= t.span.lo && t.span.hi <= s.hi) {
                continue;
            }
            let unknown = a.diags.iter().any(|d| !d.warning && d.span == t.span && d.msg.starts_with("unknown ") && d.msg.contains(&format!("`{name}`")));
            if unknown {
                continue;
            }
            // The error that stopped the checker: the nearest one before it
            // in the file, else the file's first, else any.
            let errors: Vec<&crate::diag::Diag> = a.diags.iter().filter(|d| !d.warning).collect();
            let in_file = |d: &&&crate::diag::Diag| (d.span.lo as usize) >= f.base && (d.span.lo as usize) <= f.base + f.text.len();
            let why = errors
                .iter()
                .filter(in_file)
                .filter(|d| d.span.lo <= t.span.lo)
                .max_by_key(|d| d.span.lo)
                .or_else(|| errors.iter().find(in_file))
                .or_else(|| errors.first());
            let because = match why {
                Some(d) => format!("isn't checked because of an error at {} ({})", place(a, d.span.lo), d.msg.lines().next().unwrap_or("")),
                None => "is a name klc doesn't keep track of".to_string(),
            };
            return Err(format!("`{name}` at {} {because}: klc can't tell what it names, so it can't rename safely; fix that first", place(a, t.span.lo)));
        }
    }
    Ok(())
}

// ---- the check after the edits ---------------------------------------------------

/// Edits of one file as (lo, hi, the new text's length), sorted.
type Shifts = Vec<(usize, usize, usize)>;

/// Map positions of an analysis's files through edits.
struct Mapper {
    /// Per file: its old base, its new base, and its edits.
    files: Vec<(usize, usize, Shifts)>,
}

impl Mapper {
    fn map(&self, pos: u32) -> u32 {
        let pos = pos as usize;
        let Some((ob, nb, edits)) = self.files.iter().rev().find(|(ob, _, _)| *ob <= pos) else { return pos as u32 };
        let r = pos - ob;
        let mut shift: isize = 0;
        for &(lo, hi, n) in edits {
            let d = n as isize - (hi - lo) as isize;
            if r >= hi {
                shift += d;
            } else if r > lo {
                // Inside an edit: its end.
                return (*nb as isize + hi as isize + shift + d) as u32;
            } else {
                break;
            }
        }
        (*nb as isize + r as isize + shift) as u32
    }

    fn span(&self, sp: Span) -> Span {
        Span { lo: self.map(sp.lo), hi: self.map(sp.hi) }
    }
}

/// Check the program of analysis `a` with `edits` made: no more errors,
/// and every name refers to what it did. `rename`: for messages.
pub(super) fn verify(a: &Analysis, edits: &[Edit], target: Target_, rename: &str) -> Result<(), String> {
    verify_with(a, edits, target, rename).map(|_| ())
}

/// The texts of analysis `a`'s files with `edits` made, and the open
/// documents to analyse them with (None when no edit is in `a`'s files).
/// Shared by rename and LT3b's quick fixes (milestone LT3b, LD458); the
/// caller analyses them in its own frame (a frame more under the analysis
/// pushed a deep program's, tests/run/gtraits_adapter_chain20.kl's in a
/// debug build, past a test thread's stack).
fn edited(a: &Analysis, edits: &[Edit]) -> Result<Option<(Vec<String>, Vec<OpenDoc>)>, String> {
    let n = a.src.files.len();
    let paths: Vec<Option<PathBuf>> = (0..n).map(|k| file_path(a, k)).collect();
    let mine: Vec<&Edit> = edits.iter().filter(|e| paths.iter().any(|p| p.as_ref() == Some(&e.path))).collect();
    if mine.is_empty() {
        return Ok(None);
    }
    // The new texts.
    let mut texts: Vec<String> = Vec::new();
    for (k, f) in a.src.files.iter().enumerate() {
        let mut t = f.text.clone();
        let mut es: Vec<&&Edit> = mine.iter().filter(|e| paths[k].as_ref() == Some(&e.path)).collect();
        es.sort_by_key(|e| std::cmp::Reverse(e.lo));
        for e in es {
            if e.hi > t.len() || !t.is_char_boundary(e.lo) || !t.is_char_boundary(e.hi) {
                return Err("the edits don't fit the files (they changed meanwhile?)".into());
            }
            t.replace_range(e.lo..e.hi, &e.text);
        }
        texts.push(t);
    }
    let mut open = a.open.clone();
    for k in 1..n {
        let Some(p) = &paths[k] else { continue };
        if texts[k] == a.src.files[k].text {
            continue;
        }
        match open.iter_mut().find(|d| same_file(&d.path, p)) {
            Some(d) => d.text = Rc::new(texts[k].clone()),
            None => open.push(OpenDoc { path: p.clone(), uri: path_to_uri(&p.to_string_lossy()), text: Rc::new(texts[k].clone()) }),
        }
    }
    Ok(Some((texts, open)))
}

/// The map of positions from analysis `a` to `b`, its program analysed
/// again with `edits` made; an error when the program's modules changed.
fn mapper_to(a: &Analysis, b: &Analysis, edits: &[Edit], rename: &str) -> Result<Mapper, String> {
    let n = a.src.files.len();
    if b.src.files.len() != n || b.src.files.iter().zip(&a.src.files).any(|(x, y)| x.path != y.path) {
        return Err(format!("{rename}: the program's modules would change"));
    }
    let paths: Vec<Option<PathBuf>> = (0..n).map(|k| file_path(a, k)).collect();
    let mut mapper = Mapper { files: Vec::new() };
    for (k, path) in paths.iter().enumerate() {
        let mut es: Shifts = edits.iter().filter(|e| path.as_ref() == Some(&e.path)).map(|e| (e.lo, e.hi, e.text.len())).collect();
        es.sort();
        mapper.files.push((a.src.files[k].base, b.src.files[k].base, es));
    }
    Ok(mapper)
}

/// Can a quick fix of LT3b (milestone LT3b, plan §38.34.11, LD458, LD459)
/// be offered: the program with `edits` (in `a`'s position space) checks
/// with no error but those it had, less `fixed`? Messages are compared
/// with each closure's `{closure@file:line:col}` read as `{closure}`, since
/// an edit may move a closure (the verification's NIT 5); a message the
/// edit changes otherwise withholds the fix (fail closed).
pub(super) fn fix_checks(a: &Analysis, edits: &[(Span, String)], fixed: &crate::diag::Diag, target: Target_) -> bool {
    let mut es = Vec::new();
    for (sp, text) in edits {
        let k = a.module.mods.at(sp.lo);
        let (Some(path), Some(f)) = (file_path(a, k), a.src.files.get(k)) else { return false };
        let (Some(lo), Some(hi)) = ((sp.lo as usize).checked_sub(f.base), (sp.hi as usize).checked_sub(f.base)) else { return false };
        es.push(Edit { path, lo, hi, text: text.clone(), label: None });
    }
    let Ok(Some((texts, open))) = edited(a, &es) else { return false };
    let b = analyze(&a.uri, &texts[0], target, &open, &probe_context(a), a.program.clone());
    let Ok(mapper) = mapper_to(a, &b, &es, "the fix") else { return false };
    let norm = |m: &str| -> String {
        let mut out = String::new();
        let mut rest = m;
        while let Some(i) = rest.find("{closure@") {
            out.push_str(&rest[..i]);
            out.push_str("{closure}");
            rest = rest[i..].find('}').map_or("", |j| &rest[i + j + 1..]);
        }
        out.push_str(rest);
        out
    };
    let old: Vec<(u32, String)> = a.diags.iter().filter(|d| !d.warning && !(d.span == fixed.span && d.msg == fixed.msg)).map(|d| (mapper.map(d.span.lo), norm(&d.msg))).collect();
    b.diags.iter().filter(|d| !d.warning).all(|d| {
        let m = norm(&d.msg);
        old.iter().any(|(p, om)| *p == d.span.lo && *om == m)
    })
}

/// `verify`, giving the new analysis and the map of positions to it (None
/// when no edit is in `a`'s files).
fn verify_with(a: &Analysis, edits: &[Edit], target: Target_, rename: &str) -> Result<Option<(Analysis, Mapper)>, String> {
    let Some((texts, open)) = edited(a, edits)? else { return Ok(None) };
    let b = analyze(&a.uri, &texts[0], target, &open, &probe_context(a), a.program.clone());
    let mapper = mapper_to(a, &b, edits, rename)?;
    let paths: Vec<Option<PathBuf>> = (0..a.src.files.len()).map(|k| file_path(a, k)).collect();
    let mine: Vec<&Edit> = edits.iter().filter(|e| paths.iter().any(|p| p.as_ref() == Some(&e.path))).collect();
    // No new errors.
    let errors = |x: &Analysis| x.diags.iter().filter(|d| !d.warning).count();
    if errors(&b) > errors(a) {
        let old: Vec<(u32, &str)> = a.diags.iter().filter(|d| !d.warning).map(|d| (mapper.map(d.span.lo), d.msg.as_str())).collect();
        let d = b.diags.iter().filter(|d| !d.warning).find(|d| !old.iter().any(|(p, m)| *p == d.span.lo && *m == d.msg)).or_else(|| b.diags.iter().find(|d| !d.warning));
        let msg = d.map_or(String::new(), |d| format!(": {} at {}", d.msg, place(&b, d.span.lo)));
        return Err(format!("{rename} would make an error{msg}"));
    }
    // The same meaning. A shorthand field written out (`P { a }` to
    // `P { aa: a }`): its field is now the name before the colon, its
    // binding the one after.
    let labels: Vec<(Span, u32)> = mine
        .iter()
        .filter_map(|e| {
            let k = paths.iter().position(|p| p.as_ref() == Some(&e.path))?;
            let base = a.src.files[k].base;
            Some((Span { lo: (base + e.lo) as u32, hi: (base + e.hi) as u32 }, e.label? as u32))
        })
        .collect();
    let map_span = |sp: Span, field: bool| {
        let m = mapper.span(sp);
        match labels.iter().find(|(s, _)| *s == sp) {
            Some(&(_, n)) if field => Span { lo: m.lo, hi: m.lo + n },
            Some(&(_, n)) => Span { lo: m.lo + n + 2, hi: m.hi },
            None => m,
        }
    };
    let map_def = |d: &Def| match d {
        Def::Local(sp) => Def::Local(map_span(*sp, false)),
        d => d.clone(),
    };
    let key = |sp: &Span, d: &Def| (sp.lo, sp.hi, format!("{d:?}"));
    let mut old: Vec<(u32, u32, String)> = a.index.uses.iter().chain(&a.decls).map(|(sp, d)| key(&map_span(*sp, matches!(d, Def::Field(..))), &map_def(d))).collect();
    let mut new: Vec<(u32, u32, String)> = b.index.uses.iter().chain(&b.decls).map(|(sp, d)| key(sp, d)).collect();
    old.sort();
    old.dedup();
    new.sort();
    new.dedup();
    if old != new {
        let text_at = |x: &Analysis, lo: u32, hi: u32| {
            let f = x.src.file(lo);
            f.text.get(lo as usize - f.base..(hi as usize).saturating_sub(f.base)).unwrap_or("").to_string()
        };
        let find = |x: &Analysis, lo: u32, hi: u32| -> Option<Def> {
            x.index.uses.iter().chain(&x.decls).find(|(sp, _)| sp.lo == lo && sp.hi == hi).map(|(_, d)| d.clone())
        };
        let before = |lo: u32, hi: u32| -> Option<Def> {
            a.index.uses.iter().chain(&a.decls).find(|(sp, d)| map_span(*sp, matches!(d, Def::Field(..))) == Span { lo, hi }).map(|(_, d)| d.clone())
        };
        if let Some((lo, hi, _)) = new.iter().find(|e| !old.contains(e)) {
            let name = text_at(&b, *lo, *hi);
            let now = find(&b, *lo, *hi).map_or("something else".to_string(), |d| words(&b, &d));
            let was = before(*lo, *hi).map_or("nothing (an unknown name)".to_string(), |d| words(a, &d));
            return Err(format!("{rename} would change what `{name}` at {} refers to: it is {was}, and would be {now}", place(&b, *lo)));
        }
        if let Some((lo, hi, _)) = old.iter().find(|e| !new.contains(e)) {
            let name = text_at(&b, *lo, *hi);
            let was = before(*lo, *hi).map_or("something".to_string(), |d| words(a, &d));
            return Err(format!("{rename} would change what `{name}` at {} refers to (it is {was})", place(&b, *lo)));
        }
    }
    Ok(Some((b, mapper)))
}

/// The target type's name in this module (crate::target::Target clashes
/// with the rename's).
type Target_ = crate::target::Target;

// ---- the requests ------------------------------------------------------------------

impl Server {
    /// A new analysis of the open document `uri`, as `with_analysis` makes.
    fn fresh(&mut self, uri: &str) -> Option<Analysis> {
        let text = self.docs.get(uri)?.text.clone();
        let (context, program) = self.program_of(uri);
        let open = self.open_docs();
        Some(analyze(uri, &text, self.target, &open, &context, program))
    }

    /// The analyses that see the file `decl` (a module): every file with
    /// `fn main` in its directory (and every open document) whose program
    /// loads it, directly or through other modules; and the modules there
    /// that use it but no such program reaches, each analysed as a module.
    /// An open document is read from its editor. Refused: a directory of
    /// more than `MAX_SCAN` `.kl` files, and a file that mentions the
    /// module but can't be analysed (unreadable, or klc failed on it) or
    /// doesn't parse while not loading it (klc can't tell whether it would).
    fn programs_using(&mut self, decl: &Path) -> Result<Vec<Analysis>, String> {
        let stem = decl.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let open = self.open_docs();
        let mut paths: Vec<PathBuf> = match decl.parent().map(std::fs::read_dir) {
            Some(Ok(rd)) => rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "kl")).collect(),
            _ => Vec::new(),
        };
        if paths.len() > MAX_SCAN {
            return Err(format!(
                "{} has more than {MAX_SCAN} .kl files: klc doesn't analyse them all to find what uses {stem}.kl, so it won't rename its items (rename them by hand)",
                decl.parent().map_or(String::new(), |d| d.display().to_string())
            ));
        }
        paths.sort();
        for d in &open {
            if !paths.iter().any(|p| same_file(p, &d.path)) {
                paths.push(d.path.clone());
            }
        }
        let loads = |a: &Analysis| a.module.mods.list.iter().skip(1).any(|m| m.disk.as_ref().is_some_and(|d| same_file(d, decl)));
        let (mut programs, mut modules): (Vec<Analysis>, Vec<Analysis>) = (Vec::new(), Vec::new());
        for p in paths {
            if same_file(&p, decl) {
                continue;
            }
            let name = p.file_name().map_or(String::new(), |f| f.to_string_lossy().into_owned());
            let (uri, text) = match open.iter().find(|d| same_file(&d.path, &p)) {
                Some(d) => (d.uri.clone(), d.text.as_ref().clone()),
                None => {
                    let uri = path_to_uri(&canonical(&p).unwrap_or(p.clone()).to_string_lossy());
                    match std::fs::read(&p) {
                        Ok(bytes) => match String::from_utf8(bytes) {
                            Ok(t) => (uri, t),
                            Err(e) if has_word(&String::from_utf8_lossy(e.as_bytes()), &stem) => {
                                return Err(format!("{name} mentions `{stem}` but isn't UTF-8 text, so klc can't tell whether it uses {stem}.kl: rename by hand"));
                            }
                            Err(_) => continue,
                        },
                        Err(_) => continue,
                    }
                }
            };
            let mentions = has_word(&text, &stem);
            let program = has_main(&text);
            if !program && !mentions {
                continue;
            }
            let a = analyze(&uri, &text, self.target, &open, &[], None);
            if a.diags.iter().any(|d| d.msg.starts_with("klc's checker failed")) {
                return Err(format!("klc can't analyse {name} (an internal error), so it can't tell whether it uses {stem}.kl: rename by hand, and please report it"));
            }
            if !loads(&a) {
                if mentions && !parses(&text) {
                    return Err(format!("{name} mentions `{stem}` and has a syntax error, so klc can't tell whether it uses {stem}.kl: fix it first"));
                }
                continue;
            }
            if program { programs.push(a) } else { modules.push(a) }
        }
        // A module some kept analysis loads is renamed there.
        let file_of = |a: &Analysis| PathBuf::from(uri_to_path(&a.uri));
        let loaded_by = |x: &Analysis, a: &Analysis| a.module.mods.list.iter().skip(1).any(|m| m.disk.as_ref().is_some_and(|d| same_file(d, &file_of(x))));
        let keep: Vec<bool> = modules.iter().map(|m| !programs.iter().chain(modules.iter()).any(|a| !std::ptr::eq(a, m) && loaded_by(m, a))).collect();
        let mut keep = keep.into_iter();
        modules.retain(|_| keep.next().unwrap_or(true));
        programs.extend(modules);
        Ok(programs)
    }

    /// `textDocument/prepareRename`: the name's range and text, null where
    /// nothing can be renamed, or an error saying why the name can't be.
    pub(super) fn prepare_rename(&mut self, p: &Json) -> Result<Json, String> {
        let uri = p.get("textDocument").get("uri").str().unwrap_or("").to_string();
        let pos = p.get("position");
        let (line, col) = (pos.get("line").num().unwrap_or(0.0) as usize, pos.get("character").num().unwrap_or(0.0) as usize);
        let r = self.with_analysis(&uri, |a, _| {
            let off = a.lines.offset(a.text(), line, col);
            target_at(a, off).map(|t| t.map(|t| obj(vec![("range", range(a, t.span)), ("placeholder", s(t.name))])))
        });
        match r {
            Some(Ok(Some(j))) => Ok(j),
            Some(Ok(None)) | None => Ok(Json::Null),
            Some(Err(e)) => Err(e),
        }
    }

    /// `textDocument/rename`: a WorkspaceEdit (`changes`, by URI), or an
    /// error saying why not.
    pub(super) fn rename(&mut self, p: &Json) -> Result<Json, String> {
        let uri = p.get("textDocument").get("uri").str().unwrap_or("").to_string();
        let pos = p.get("position");
        let (line, col) = (pos.get("line").num().unwrap_or(0.0) as usize, pos.get("character").num().unwrap_or(0.0) as usize);
        let new = p.get("newName").str().unwrap_or("").trim().to_string();
        let Some(doc) = self.fresh(&uri) else { return Err("the document isn't open".into()) };
        let off = doc.lines.offset(doc.text(), line, col);
        let Some(t) = target_at(&doc, off)? else { return Err("there is no name here to rename".into()) };
        if let What::Lifetime { decl } = t.what {
            return self.rename_lifetime(&doc, decl, &t.name, &new);
        }
        let new = match &t.what {
            What::Label { .. } | What::Lifetime { .. } => new.strip_prefix('\'').unwrap_or(&new).to_string(),
            What::Def(_) => new,
        };
        let shown_new = if matches!(t.what, What::Label { .. }) { format!("'{new}") } else { new.clone() };
        let is_label = matches!(t.what, What::Label { .. });
        if !is_label && (reserved(&new) || keyword(&new)) {
            return Err(format!("`{new}` is a keyword or a built-in name of Kl: pick another name"));
        }
        if !(if is_label { label_word(&new) } else { identifier(&new) }) {
            return Err(format!("`{shown_new}` isn't a name: a name is letters, digits and `_`, not starting with a digit"));
        }
        if new == t.name {
            let key = if self.doc_changes { "documentChanges" } else { "changes" };
            return Ok(obj(vec![(key, if self.doc_changes { Json::Arr(Vec::new()) } else { obj(Vec::new()) })]));
        }
        // The programs to rename in: the document's, or those using the
        // module the definition is in.
        let (use_doc, others) = match &t.what {
            What::Label { .. } | What::Lifetime { .. } | What::Def(Def::Local(_)) => (true, Vec::new()),
            What::Def(def) => {
                let decl = def_span(&doc, def).ok_or("klc can't find the declaration")?;
                let k = doc.module.mods.at(decl.lo);
                let decl_file = file_path(&doc, k).ok_or("the declaration is in klc's library")?;
                let doc_is_program = doc.module.items.iter().any(|i| matches!(i, Item::Fn(f) if f.name.name == "main" && f.method.is_none()));
                if doc_is_program && k == 0 {
                    (true, Vec::new())
                } else {
                    // The document itself, when the scan has it, from the scan
                    // (it reads the same open text).
                    let v = self.programs_using(&decl_file)?;
                    let scanned = v.iter().any(|a| a.uri == doc.uri);
                    (!scanned && (doc_is_program || v.is_empty()), v)
                }
            }
        };
        let analyses: Vec<&Analysis> = std::iter::once(&doc).filter(|_| use_doc).chain(others.iter()).collect();
        // The program must parse: what doesn't parse isn't searched.
        for a in &analyses {
            for (k, f) in a.src.files.iter().enumerate() {
                if a.module.mods.list.get(k).is_some_and(|m| m.builtin) {
                    continue;
                }
                let mut d = crate::diag::Diags::default();
                let toks = lexer::lex(&f.text, f.base, &mut d);
                crate::parser::parse(toks, &mut d);
                if let Some(e) = d.list.iter().find(|e| !e.warning) {
                    return Err(format!("{} has a syntax error ({}: {}): fix it first, since what doesn't parse can't be searched for the name", f.path.rsplit('/').next().unwrap_or(&f.path), place(a, e.span.lo), e.msg));
                }
            }
        }
        let what = match &t.what {
            What::Def(d) => words(&doc, d),
            What::Label { .. } => format!("the label `'{}`", t.name),
            // (A lifetime was renamed above, by `rename_lifetime`.)
            What::Lifetime { .. } => format!("the lifetime `'{}`", t.name),
        };
        let rename = format!("renaming {what} to `{shown_new}`");
        let mut all: Vec<Edit> = Vec::new();
        for &a in &analyses {
            let spans = match &t.what {
                What::Lifetime { .. } => Vec::new(),
                What::Label { decl, lp } => {
                    let ls = labels(a);
                    if let Some(o) = ls.iter().find(|l| l.decl != *decl && l.name == new && (contains(*lp, l.lp.lo as usize) || contains(l.lp, lp.lo as usize))) {
                        return Err(format!("can't rename the label `'{}` to `'{new}`: the loop at {} inside or around it is labelled `'{new}`", t.name, place(a, o.decl.lo)));
                    }
                    ls.iter().find(|l| l.decl == *decl).map_or(Vec::new(), |l| l.uses.iter().map(|u| label_name_span(a, *u)).collect())
                }
                What::Def(def) => {
                    // The same definition in this analysis: by where it is declared.
                    let def = if std::ptr::eq(a, &doc) { def.clone() } else { same_def(&doc, def, a).ok_or_else(|| format!("{rename}: it isn't found in {}", a.uri))? };
                    let occ = occurrences(a, &def, &t.name);
                    clash(a, &def, &t.name, &new, &occ)?;
                    occ
                }
            };
            let def = match &t.what {
                What::Def(def) if std::ptr::eq(a, &doc) => Some(def.clone()),
                What::Def(def) => same_def(&doc, def, a),
                What::Label { .. } | What::Lifetime { .. } => None,
            };
            for e in edits_of(a, def.as_ref(), &spans, &t.name, &new)? {
                if !all.contains(&e) {
                    all.push(e);
                }
            }
        }
        if let What::Def(_) = &t.what {
            for &a in &analyses {
                unchecked_names(a, &all, &t.name, &new)?;
            }
        }
        for &a in &analyses {
            verify(a, &all, self.target, &rename)?;
        }
        self.edits_json(all)
    }

    /// A rename's edits as a WorkspaceEdit: `changes` by URI, or
    /// `documentChanges` with each open document's version.
    fn edits_json(&mut self, mut all: Vec<Edit>) -> Result<Json, String> {
        // The edits by URI: an open document's, else the file's.
        let mut by_uri: Vec<(String, Vec<Json>)> = Vec::new();
        let open = self.open_docs();
        all.sort_by(|x, y| (&x.path, x.lo).cmp(&(&y.path, y.lo)));
        for e in &all {
            let (uri, text) = match open.iter().find(|d| same_file(&d.path, &e.path)) {
                Some(d) => (d.uri.clone(), d.text.as_ref().clone()),
                None => (path_to_uri(&e.path.to_string_lossy()), std::fs::read_to_string(&e.path).map_err(|x| format!("can't read {}: {x}", e.path.display()))?),
            };
            let lines = Lines::new(&text);
            let pos = |off: usize| {
                let (l, c) = lines.pos(&text, off);
                obj(vec![("line", n(l as f64)), ("character", n(c as f64))])
            };
            let edit = obj(vec![("range", obj(vec![("start", pos(e.lo)), ("end", pos(e.hi))])), ("newText", s(e.text.clone()))]);
            match by_uri.iter_mut().find(|(u, _)| *u == uri) {
                Some((_, v)) => v.push(edit),
                None => by_uri.push((uri, vec![edit])),
            }
        }
        if self.doc_changes {
            // Each document with its version (null for a file that isn't
            // open), so the client can refuse edits made for older text.
            let list = by_uri
                .into_iter()
                .map(|(u, v)| {
                    let version = self.docs.get(&u).and_then(|d| d.version).map_or(Json::Null, n);
                    obj(vec![("textDocument", obj(vec![("uri", s(u)), ("version", version)])), ("edits", Json::Arr(v))])
                })
                .collect();
            return Ok(obj(vec![("documentChanges", Json::Arr(list))]));
        }
        let changes = Json::Obj(by_uri.into_iter().map(|(u, v)| (u, Json::Arr(v))).collect());
        Ok(obj(vec![("changes", changes)]))
    }

    /// Rename the lifetime declared at `decl` (milestone LT3a): every
    /// quote it binds, in the document. Refused for `'static` and `'_` as
    /// new names, a new name that isn't a lifetime's, one that clashes (a
    /// lifetime of that name declared or written where the renamed one
    /// is in scope), and then as `verify` refuses, or when a lifetime of
    /// the edited text would be bound otherwise.
    fn rename_lifetime(&mut self, doc: &Analysis, decl: Span, old: &str, new: &str) -> Result<Json, String> {
        use super::lifetimes::{of, Kind};
        let new = new.strip_prefix('\'').unwrap_or(new);
        match new {
            "static" => return Err("`'static` is Kl's own lifetime: pick another name".into()),
            "_" => return Err("`'_` is the elided lifetime: pick a name".into()),
            _ => {}
        }
        if !label_word(new) || !new.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            return Err(format!("`'{new}` isn't a lifetime: a lifetime is `'` and a name (letters, digits and `_`, not starting with a digit)"));
        }
        if new == old {
            return self.edits_json(Vec::new());
        }
        if !parses(doc.text()) {
            return Err("the document has a syntax error: fix it first, since what doesn't parse can't be searched for the lifetime".into());
        }
        let lts = of(doc);
        let Some(b) = lts.binders.iter().position(|x| x.decl == decl) else { return Err("klc can't find the lifetime's declaration".into()) };
        let binder = &lts.binders[b];
        let meets = |s: &Span| binder.scope.iter().any(|x| x.lo < s.hi && s.lo < x.hi);
        if let Some(o) = lts.binders.iter().enumerate().find(|(k, x)| *k != b && x.name == new && x.scope.iter().any(&meets)).map(|(_, x)| x) {
            return Err(format!("can't rename `'{old}` to `'{new}`: `'{new}` is a lifetime declared at {}, which `'{old}`'s uses would then mean", place(doc, o.decl.lo)));
        }
        if let Some(q) = lts.quotes.iter().find(|q| q.kind == Kind::Lifetime && q.name == new && meets(&q.span)) {
            return Err(format!("can't rename `'{old}` to `'{new}`: `'{new}` is written at {}, where `'{old}` is in scope", place(doc, q.span.lo)));
        }
        let path = file_path(doc, 0).ok_or("the document has no file")?;
        let all: Vec<Edit> = lts.of_binder(b).map(|q| Edit { path: path.clone(), lo: q.span.lo as usize + 1, hi: q.span.hi as usize, text: new.to_string(), label: None }).collect();
        let rename = format!("renaming the lifetime `'{old}` to `'{new}`");
        if let Some((nb, mapper)) = verify_with(doc, &all, self.target, &rename)? {
            // Every lifetime bound as before: the renamed ones by the renamed
            // declaration, the others by theirs.
            let nl = of(&nb);
            let count = |l: &super::lifetimes::Lifetimes| l.quotes.iter().filter(|q| q.kind == Kind::Lifetime).count();
            if count(&nl) != count(&lts) {
                return Err(format!("{rename}: klc would see another number of lifetimes"));
            }
            for q in lts.quotes.iter().filter(|q| q.kind == Kind::Lifetime) {
                let m = mapper.span(q.span);
                let was = q.binder.map(|k| mapper.span(lts.binders[k].decl));
                let now = nl.quotes.iter().find(|x| x.span == m && x.kind == Kind::Lifetime).map(|x| x.binder.map(|k| nl.binders[k].decl));
                if now != Some(was) {
                    return Err(format!("{rename} would change which lifetime `'{}` at {} is", q.name, place(doc, q.span.lo)));
                }
            }
        }
        self.edits_json(all)
    }
}


/// How many `.kl` files of a directory the rename of a module's item
/// analyses at most (`programs_using`).
const MAX_SCAN: usize = 400;

/// Does `text` have the word `w` (an identifier token's text, roughly)?
fn has_word(text: &str, w: &str) -> bool {
    !w.is_empty()
        && text.match_indices(w).any(|(i, _)| {
            let b = text.as_bytes();
            (i == 0 || !is_ident(b[i - 1])) && !b.get(i + w.len()).is_some_and(|c| is_ident(*c))
        })
}

/// Does `text` lex and parse without an error?
fn parses(text: &str) -> bool {
    let mut d = crate::diag::Diags::default();
    let toks = lexer::lex(text, 0, &mut d);
    crate::parser::parse(toks, &mut d);
    !d.has_errors()
}

/// The definition of analysis `b` that is `def` of analysis `a` (the
/// same declaration in the same file).
pub(super) fn same_def(a: &Analysis, def: &Def, b: &Analysis) -> Option<Def> {
    let decl = def_span(a, def)?;
    let k = a.module.mods.at(decl.lo);
    let path = file_path(a, k)?;
    let kb = (0..b.src.files.len()).find(|&j| file_path(b, j).is_some_and(|p| same_file(&p, &path)))?;
    let shift = b.src.files[kb].base as i64 - a.src.files[k].base as i64;
    let at = Span { lo: (decl.lo as i64 + shift) as u32, hi: (decl.hi as i64 + shift) as u32 };
    let cand = b.index.uses.iter().chain(&b.decls).map(|(_, d)| d).find(|d| def_span(b, d) == Some(at) && std::mem::discriminant(*d) == std::mem::discriminant(def))?;
    Some(cand.clone())
}
