//! Signature help (milestone L): `textDocument/signatureHelp`.
//!
//! The call around the cursor is found in the document's tokens, so it
//! works on text that doesn't parse yet: going back from the cursor, the
//! first call's `(` not closed before it (a `{` or `;` first means the
//! cursor isn't in a call's arguments; grouping parentheses and an array
//! are inside one of them), and the commas at its level before the
//! cursor give the active parameter. The callee is the
//! name (or expression) just before the `(`: what the checker recorded
//! there, in the document's analysis or, when that item didn't parse, in
//! a probe whose call is closed after its `(` (the rest of the line, or of
//! the item, left out). Functions, methods (the receiver not a parameter
//! when called on a value), associated functions, `extern fn`s, enum
//! variants, values of function type, and the built-ins (with their fixed
//! shapes; `print`, `format` and `os.eprint` take any values, shown as
//! `values...`, which stays the active parameter).

use super::*;
use crate::lexer::{self, Tok, Token};

/// One signature: its label, each parameter's place in it (UTF-16
/// offsets), its documentation, and from which parameter on the rest
/// repeat (`values...`).
struct SigInfo {
    label: String,
    params: Vec<(usize, usize)>,
    doc: String,
    variadic: Option<usize>,
}

/// Build a signature: `head` (`fn f(`), the parameters, `tail` (`) -> T`).
fn build(head: &str, params: &[String], tail: &str, doc: String, variadic: Option<usize>) -> SigInfo {
    let mut label = head.to_string();
    let mut spans = Vec::new();
    for (i, p) in params.iter().enumerate() {
        if i > 0 {
            label.push_str(", ");
        }
        let lo = label.encode_utf16().count();
        label.push_str(p);
        spans.push((lo, label.encode_utf16().count()));
    }
    label.push_str(tail);
    SigInfo { label, params: spans, doc, variadic }
}

/// The built-ins' shapes.
fn builtin_sigs(name: &str) -> Vec<SigInfo> {
    let doc = builtin_doc(name);
    let one = |head: &str, ps: &[&str], tail: &str, variadic: Option<usize>| build(head, &ps.iter().map(|p| p.to_string()).collect::<Vec<_>>(), tail, doc.clone(), variadic);
    match name {
        "print" => vec![one("print(", &["values..."], ")", Some(0))],
        "format" => vec![one("format(", &["values..."], ") -> String", Some(0))],
        "eprint" => vec![one("os.eprint(", &["values..."], ")", Some(0))],
        "assert" => vec![one("assert(", &["condition: bool"], ")", None), one("assert(", &["condition: bool", "message: str"], ")", None)],
        "assert_eq" => vec![one("assert_eq(", &["left: T", "right: T"], ")", None)],
        "assert_ne" => vec![one("assert_ne(", &["left: T", "right: T"], ")", None)],
        "alloc" => vec![one("alloc(", &["T"], ") -> box T", None), one("alloc(", &["[]T", "n: i64"], ") -> box []T", None)],
        "free" => vec![one("free(", &["x: box T | box []T | [dyn]T | String"], ")", None)],
        "forget" => vec![one("forget(", &["x: T"], ")", None)],
        "append" => vec![one("append(", &["xs: *[dyn]T | *String", "values..."], ")", Some(1))],
        "panic" => vec![one("panic(", &["message: str"], ") -> !", None)],
        "take" => vec![one("take(", &["p: *T"], ") -> T", None)],
        "swap" => vec![one("swap(", &["a: *T", "b: *T"], ")", None)],
        "clone" => vec![one("clone(", &["x: T"], ") -> T", None)],
        "trigger" => vec![one("trigger(", &[], ")", None)],
        "Some" => vec![one("Some(", &["value: T"], ") -> Option<T>", None)],
        "Ok" => vec![one("Ok(", &["value: T"], ") -> Result<T, E>", None)],
        "Err" => vec![one("Err(", &["error: E"], ") -> Result<T, E>", None)],
        "is_some" | "is_none" | "is_ok" | "is_err" => vec![one(&format!("{name}("), &[], ") -> bool", None)],
        "unwrap" => vec![one("unwrap(", &[], ") -> T", None)],
        "unwrap_err" => vec![one("unwrap_err(", &[], ") -> E", None)],
        "expect" => vec![one("expect(", &["message: str"], ") -> T", None)],
        "unwrap_or" => vec![one("unwrap_or(", &["default: T"], ") -> T", None)],
        // The atomic operations (milestone H), with and without an
        // ordering (milestone Q2).
        "load" => vec![one("load(", &[], ") -> T", None), one("load(", &["order: Ordering"], ") -> T", None)],
        "store" => vec![one("store(", &["v: T"], ")", None), one("store(", &["v: T", "order: Ordering"], ")", None)],
        "compare_exchange" => vec![
            one("compare_exchange(", &["current: T", "new: T"], ") -> Result<T, T>", None),
            one("compare_exchange(", &["current: T", "new: T", "success: Ordering", "failure: Ordering"], ") -> Result<T, T>", None),
        ],
        "fetch_add" | "fetch_sub" | "fetch_and" | "fetch_or" | "fetch_xor" | "fetch_max" | "fetch_min" | "fetch_nand" => {
            vec![one(&format!("{name}("), &["v: T"], ") -> T", None), one(&format!("{name}("), &["v: T", "order: Ordering"], ") -> T", None)]
        }
        // A range's methods (milestone Q2).
        "Range.contains" => vec![one("contains(", &["x: T"], ") -> bool", None)],
        "Range.is_empty" => vec![one("is_empty(", &[], ") -> bool", None)],
        "Range.len" => vec![one("len(", &[], ") -> u64", None)],
        "RangeInclusive.start" => vec![one("start(", &[], ") -> T", None)],
        "RangeInclusive.end" => vec![one("end(", &[], ") -> T", None)],
        // Milestone J-b's (the tools review's MINOR 3): from klc doc's
        // table, each `Fn`-bounded parameter shown as its bound.
        _ => crate::doc_builtins::lsp(name).and_then(|(sig, _)| method_sig(sig)).map(|(head, ps, tail)| vec![build(&head, &ps, &tail, doc.clone(), None)]).unwrap_or_default(),
    }
}

/// A function's signature; `on_value`: called as `x.f(...)`, so its
/// receiver isn't a parameter.
///
/// `map`: types to substitute for its type parameters (milestone I: a
/// generic trait's method with `Self` and the trait's arguments known,
/// `fn add(self: V2<i64>, rhs: V2<i64>) -> V2<i64>`).
fn func_sig(a: &Analysis, f: &crate::ide::Sig, on_value: bool, map: &[(usize, Type)]) -> SigInfo {
    let d = a.index.defs();
    let sub = |t: &Type| if map.is_empty() { t.clone() } else { crate::types::subst(t, map, d) };
    // A method's receiver (milestone R; a trait's, W).
    let recv = f.method.as_ref().and_then(|m| m.recv).or(f.recv);
    let abi = match f.abi {
        ast::FnAbi::Kl | ast::FnAbi::Intrinsic => "",
        ast::FnAbi::Extern(_) => "extern ",
        ast::FnAbi::Export(_) => "export ",
    };
    let uns = if f.unsafe_ { "unsafe " } else { "" };
    // Its own type parameters and bounds (milestone U).
    let gens = generics_text(a, &f.generics[f.impl_generics.min(f.generics.len())..]);
    let mut head = format!("{uns}{abi}fn {}{gens}(", f.name);
    // A parameter of an `Fn`-bounded type parameter shows its bound, with
    // what is known substituted (`f: FnMut(i64) -> B` for `Iterator.map` on
    // a range: plan §30.9, milestone J-b's tools review MINOR 3).
    let fn_bound = |t: &Type| -> Option<String> {
        let Type::Param(p) = t else { return None };
        let pd = a.index.params.get(*p)?;
        let l = &a.index.traits.lang;
        let (k, args) = pd.insts.iter().filter_map(|i| Some((l.fn_kind(i.trait_)?, i.args.first()?.clone()))).max_by_key(|(k, _)| *k)?;
        let ps = crate::types::fn_args(&sub(&args), &d)?;
        let out = pd.insts.iter().find(|i| Some(i.trait_) == l.fn_once && i.args.first() == Some(&args)).and_then(|i| i.bindings.iter().find(|(k, _)| *k == 0).map(|(_, t)| sub(t)));
        let shown: Vec<String> = ps.iter().map(|t| show(a, t)).collect();
        Some(match out {
            Some(r) if r != Type::Unit => format!("{}({}) -> {}", k.name(), shown.join(", "), show(a, &r)),
            _ => format!("{}({})", k.name(), shown.join(", ")),
        })
    };
    let mut params: Vec<String> = f.params.iter().map(|(n, t)| format!("{n}: {}", fn_bound(t).unwrap_or_else(|| show(a, &sub(t))))).collect();
    if let Some(r) = recv
        && on_value
        && !params.is_empty()
    {
        params.remove(0);
        head.push_str(r.written());
        if !params.is_empty() {
            head.push_str(", ");
        }
    }
    // A C variadic function's `...` (milestone Q2) stays the active
    // parameter for every value after the named ones.
    let variadic = f.variadic.then(|| params.len());
    if f.variadic {
        params.push("...".into());
    }
    let tail = if matches!(f.ret, Type::Unit) { ")".to_string() } else { format!(") -> {}", show(a, &sub(&f.ret))) };
    let mut doc = doc_comment(a, f.span);
    if let ast::FnAbi::Extern(_) = f.abi {
        let note = format!("C function `{}`: calls need `unsafe`", crate::names::c_symbol(&f.name));
        doc = if doc.is_empty() { note } else { format!("{doc}\n\n{note}") };
    }
    build(&head, &params, &tail, doc, variadic)
}

/// A value of function type `fn(A, B) -> R`, called by `name`.
fn fn_type_sig(a: &Analysis, name: &str, t: &Type) -> Option<SigInfo> {
    // A closure (milestone J, plan §30.9): its parameters, by its kind.
    if let Some((k, ps, ret)) = crate::types::closure_sig(t, &a.index.defs()) {
        let params: Vec<String> = ps.iter().map(|t| show(a, t)).collect();
        let tail = if ret == Type::Unit { ")".to_string() } else { format!(") -> {}", show(a, &ret)) };
        let head = if name.is_empty() { format!("{}(", k.name()) } else { format!("{name}: {}(", k.name()) };
        return Some(build(&head, &params, &tail, String::new(), None));
    }
    // A value of an `Fn`-bounded type parameter (or a view of one): its
    // bound's arguments and result (milestone J, the tools review's NIT 2).
    let inner = match t {
        Type::Ptr(x, _) => x.as_ref(),
        t => t,
    };
    if let Type::Param(p) = inner
        && let Some(pd) = a.index.params.get(*p)
    {
        let l = &a.index.traits.lang;
        let d = a.index.defs();
        let (k, args) = pd.insts.iter().filter_map(|i| Some((l.fn_kind(i.trait_)?, i.args.first()?.clone()))).max_by_key(|(k, _)| *k)?;
        let ps = crate::types::fn_args(&args, &d)?;
        let out = pd.insts.iter().find(|i| Some(i.trait_) == l.fn_once && i.args.first() == Some(&args)).and_then(|i| i.bindings.iter().find(|(k, _)| *k == 0).map(|(_, t)| t.clone()));
        let params: Vec<String> = ps.iter().map(|t| show(a, t)).collect();
        let tail = match out {
            Some(r) if r != Type::Unit => format!(") -> {}", show(a, &r)),
            _ => ")".to_string(),
        };
        let head = if name.is_empty() { format!("{}(", k.name()) } else { format!("{name}: {}(", k.name()) };
        return Some(build(&head, &params, &tail, String::new(), None));
    }
    // A trait object of an `Fn` trait (milestone Y, plan §36.11; the built
    // review's tools MINOR 1): the parameters and result of its type.
    if let Type::DynPtr(dt, _) = inner {
        let d = a.index.defs();
        let k = crate::gtraits::dyn_fn_kind(dt, &d)?;
        let ps = crate::types::fn_args(dt.inst.args.first()?, &d)?;
        let l = &a.index.traits.lang;
        let out = std::iter::once(&dt.inst).chain(dt.supers.iter()).find(|i| Some(i.trait_) == l.fn_once).and_then(|i| i.bindings.first()).map(|(_, r)| r.clone());
        let params: Vec<String> = ps.iter().map(|t| show(a, t)).collect();
        let tail = match out {
            Some(r) if r != Type::Unit => format!(") -> {}", show(a, &r)),
            _ => ")".to_string(),
        };
        let head = if name.is_empty() { format!("{}(", k.name()) } else { format!("{name}: {}(", k.name()) };
        return Some(build(&head, &params, &tail, String::new(), None));
    }
    let Type::Fn(ps, ret) = t else { return None };
    let params: Vec<String> = ps.iter().map(|t| show(a, t)).collect();
    let tail = if matches!(**ret, Type::Unit) { ")".to_string() } else { format!(") -> {}", show(a, ret)) };
    let head = if name.is_empty() { "fn(".to_string() } else { format!("{name}: fn(") };
    Some(build(&head, &params, &tail, String::new(), None))
}

/// The tokens of the text (comments left out), without the end.
pub(super) fn tokens(text: &str) -> Vec<Token> {
    let mut d = crate::diag::Diags::default();
    let mut t = lexer::lex(text, 0, &mut d);
    t.pop();
    t
}

/// The call around `off`: the index of its `(` in `toks`, the number of
/// commas at its level before `off` (in the argument the cursor's
/// grouping parentheses or array are), and the closers of the brackets
/// around the call that its statement leaves open (`)` or `]`, innermost
/// first).
fn call_at(toks: &[Token], off: usize) -> Option<(usize, usize, Vec<&'static str>)> {
    let before = toks.iter().take_while(|t| t.span.hi as usize <= off).count();
    let mut depth = 0i64;
    let mut commas = 0;
    let mut open = None;
    for i in (0..before).rev() {
        match toks[i].tok {
            Tok::RParen | Tok::RBracket | Tok::RBrace => depth += 1,
            Tok::LParen | Tok::LBracket | Tok::LBrace if depth > 0 => depth -= 1,
            Tok::LParen if is_call(toks, i) => {
                open = Some(i);
                break;
            }
            // In parentheses that group, or an array, inside a call's
            // arguments: that argument of the call outside.
            Tok::LParen | Tok::LBracket => commas = 0,
            Tok::LBrace => return None,
            Tok::Semi if depth == 0 => return None,
            Tok::Comma if depth == 0 => commas += 1,
            _ => {}
        }
    }
    let open = open?;
    // The commas again, forwards, leaving out a closure's parameters'
    // (`fold(0, |acc, x| ...)`: two arguments, milestone J-b's tools review
    // MINOR 3): `|` where an argument starts opens them, the next closes.
    if commas > 0 {
        commas = 0;
        let mut depth = 0i64;
        let mut params = false;
        for i in open + 1..before {
            match toks[i].tok {
                Tok::Pipe if params => params = false,
                Tok::Pipe if depth == 0 && matches!(toks[i - 1].tok, Tok::LParen | Tok::Comma) || matches!(&toks[i - 1].tok, Tok::Ident(m) if m == "move") => params = true,
                _ if params => {}
                Tok::LParen | Tok::LBracket | Tok::LBrace => depth += 1,
                Tok::RParen | Tok::RBracket | Tok::RBrace => depth -= 1,
                Tok::Comma if depth == 0 => commas += 1,
                _ => {}
            }
        }
    }
    // The brackets around it, up to its statement's start.
    let mut closers = Vec::new();
    let mut depth = 0i64;
    for i in (0..open).rev() {
        match toks[i].tok {
            Tok::RParen | Tok::RBracket | Tok::RBrace => depth += 1,
            Tok::LParen | Tok::LBracket | Tok::LBrace if depth > 0 => depth -= 1,
            Tok::LParen => closers.push(")"),
            Tok::LBracket => closers.push("]"),
            Tok::LBrace => break,
            Tok::Semi if depth == 0 => break,
            _ => {}
        }
    }
    Some((open, commas, closers))
}

/// Is the `(` at `i` a call's: after a name (not a declaration's, `fn
/// f(`), or after `)` or `]` (a function value's)?
fn is_call(toks: &[Token], i: usize) -> bool {
    match i.checked_sub(1).map(|j| &toks[j].tok) {
        Some(Tok::Ident(_)) => !(i >= 2 && matches!(toks[i - 2].tok, Tok::Fn)),
        Some(Tok::RParen | Tok::RBracket) => true,
        // `f.<T>(`: type arguments written (milestone U's review, M3).
        Some(Tok::Gt | Tok::Shr) => type_args_dot(toks, i).is_some(),
        _ => false,
    }
}

/// For the `(` at `i` after `.<...>`: the index of that `.`, so that the
/// callee's name is the token before it, as it is before a `(`.
fn type_args_dot(toks: &[Token], i: usize) -> Option<usize> {
    let mut depth = 0i64;
    for j in (0..i).rev() {
        match toks[j].tok {
            Tok::Gt => depth += 1,
            Tok::Shr => depth += 2,
            Tok::Lt => {
                depth -= 1;
                if depth == 0 {
                    return (j >= 2 && toks[j - 1].tok == Tok::Dot && matches!(toks[j - 2].tok, Tok::Ident(_))).then_some(j - 1);
                }
            }
            Tok::Semi | Tok::LBrace | Tok::RBrace => return None,
            _ => {}
        }
        if depth < 0 {
            return None;
        }
    }
    None
}

/// Where the callee's tokens end for the call whose `(` is at `i`: `i`,
/// or the `.` of `.<...>` before it.
fn callee_open(toks: &[Token], i: usize) -> usize {
    type_args_dot(toks, i).unwrap_or(i)
}

/// Probes of the text with the call at `open` closed, so that its item
/// parses: the rest of the line left out, or the rest of the item.
fn probes(text: &str, toks: &[Token], open: usize, off: usize, closers: &[&str]) -> Vec<String> {
    let at = toks[open].span.hi as usize;
    // In a `for`'s (or `if`'s, `while`'s, `match`'s) header the probe gives
    // it a body (the tools review of I-b, MINOR 2: `for x in it.take(`).
    let end = if in_header(&text[..at]) { " {}" } else { ";" };
    let close = format!("){}{end}", closers.concat());
    let eol = text[off..].find('\n').map_or(text.len(), |i| off + i);
    let mut out = vec![format!("{}{close}{}", &text[..at], &text[eol..])];
    // The braces open at the cursor, closed; then the next item.
    let mut braces = 0usize;
    for t in toks.iter().take_while(|t| (t.span.hi as usize) <= at) {
        match t.tok {
            Tok::LBrace => braces += 1,
            Tok::RBrace => braces = braces.saturating_sub(1),
            _ => {}
        }
    }
    const STARTS: &[&str] = &["fn ", "pub ", "struct ", "enum ", "impl ", "use ", "extern ", "export ", "unsafe ", "test ", "device ", "let ", "var ", "shared ", "interrupt ", "every ", "///"];
    let mut next = text.len();
    let mut i = eol;
    while i < text.len() {
        let line_end = text[i + 1..].find('\n').map_or(text.len(), |j| i + 1 + j);
        let line = &text[(i + 1).min(text.len())..line_end];
        if STARTS.iter().any(|s| line.starts_with(s)) {
            next = i + 1;
            break;
        }
        i = line_end;
    }
    out.push(format!("{}{close}{}\n{}", &text[..at], "}".repeat(braces), &text[next.min(text.len())..]));
    out
}

/// Is the end of `before` in the header of a `for`, `while`, `if` or
/// `match` begun on its line (`for x in it.take(3).`): a probe completing
/// it there must give it a body, not end a statement.
pub(super) fn in_header(before: &str) -> bool {
    let line = before[before.rfind('\n').map_or(0, |i| i + 1)..].trim_start();
    let line = line.strip_prefix('}').map_or(line, str::trim_start);
    let line = line.strip_prefix("else ").unwrap_or(line);
    ["for ", "while ", "if ", "match "].iter().any(|k| line.starts_with(k)) && line.matches('{').count() == line.matches('}').count()
}

/// What the callee ending at `end` is, in analysis `a`: a definition
/// recorded there, else the type of the expression there.
fn callee_def(a: &Analysis, end: usize) -> Option<(Span, Def)> {
    a.index
        .uses
        .iter()
        .filter(|(sp, d)| sp.hi as usize == end && a.in_main(sp.lo) && !matches!(d, Def::Struct(_) | Def::Enum(_) | Def::Device(_)))
        .min_by_key(|(sp, _)| sp.hi - sp.lo)
        .cloned()
}

/// The signatures of the callee ending at `end` (its tokens before the
/// `(` are `toks[..open]`), in analysis `a`.
fn sigs_in(a: &Analysis, toks: &[Token], open: usize, end: usize) -> Option<Vec<SigInfo>> {
    let text = a.text();
    if let Some((sp, def)) = callee_def(a, end) {
        let name = text.get(sp.lo as usize..sp.hi as usize).unwrap_or("");
        return Some(match def {
            Def::Func(id) => {
                let f = a.index.funcs.get(id)?;
                // `x.f(...)` on a value, unless `x` is a type (`T.f(...)`).
                let on_value = open >= 3 && matches!(toks[open - 2].tok, Tok::Dot) && {
                    let base_end = toks[open - 3].span.hi as usize;
                    let is_type = matches!(&toks[open - 3].tok, Tok::Ident(n) if n == "Self")
                        || a.index.uses.iter().any(|(s, d)| s.hi as usize == base_end && matches!(d, Def::Struct(_) | Def::Enum(_)));
                    !is_type
                };
                // A trait's declaration (milestone I, plan §28.10): `Self`
                // and the trait's arguments the checker knows here.
                // (A generic `impl`'s method: the `impl`'s parameters.)
                let known = match f.trait_fn {
                    Some(crate::names::TraitFn::Decl(t, _)) => a.index.traits.defs.get(t.0).map_or(0, |td| 1 + td.params.len()),
                    Some(crate::names::TraitFn::Impl(..)) => f.impl_generics,
                    None => 0,
                };
                let mut map: Vec<(usize, Type)> = Vec::new();
                if known > 0
                    && let Some((_, targs)) = a.index.insts.iter().find(|(s, _)| *s == sp)
                {
                    map = targs.iter().filter(|(p, ty)| f.generics[..known.min(f.generics.len())].contains(p) && !ty.contains_error() && *ty != Type::Param(*p)).cloned().collect();
                }
                // A generic `impl`'s method called on a value: its
                // parameters from the value's type.
                if map.is_empty()
                    && let Some(crate::names::TraitFn::Impl(i, _)) = f.trait_fn
                    && open >= 3
                    && matches!(toks[open - 2].tok, Tok::Dot)
                    && let Some(i) = Some(i).filter(|&i| a.index.traits.impls.get(i).is_some_and(|im| !im.params.is_empty()))
                {
                    let base_end = toks[open - 3].span.hi;
                    if let Some((_, t)) = a.index.exprs.iter().filter(|(s, _)| s.hi == base_end).max_by_key(|(s, _)| s.hi - s.lo) {
                        let t = match t {
                            Type::Ptr(x, _) => (**x).clone(),
                            t => t.clone(),
                        };
                        map = crate::gtraits::impl_map(i, &t, &a.index.defs());
                    }
                }
                vec![func_sig(a, f, on_value && (f.method.as_ref().is_some_and(|m| m.recv.is_some()) || f.recv.is_some()), &map)]
            }
            // A borrowing iterator's built-in method (milestone LT3b, H1):
            // the call's instance.
            Def::Builtin(b) => match super::iter::builtin_result(a, sp, b) {
                Some(ty) => vec![build(&format!("{b}("), &[], &format!(") -> {}", show(a, &ty)), builtin_doc(b), None)],
                None => builtin_sigs(b),
            },
            Def::Variant(eid, i) => {
                let e = a.index.enums.get(eid)?;
                let v = e.variants.get(i)?;
                let ps: Vec<String> = v.fields.iter().map(|t| show(a, t)).collect();
                let doc = a.index.enum_spans.get(eid).map_or(String::new(), |sp| doc_comment(a, *sp));
                vec![build(&format!("{}.{}(", e.name, v.name), &ps, &format!(") -> {}", show(a, &e.ty(eid))), doc, None)]
            }
            Def::Local(decl) => vec![fn_type_sig(a, name, &a.index.local(decl)?.ty)?],
            Def::Global(id) => vec![fn_type_sig(a, name, a.index.globals.get(id)?.ty.as_ref()?)?],
            _ => return None,
        });
    }
    // A built-in that records no use (`alloc(...)`), by its name.
    if let Some(Tok::Ident(n)) = open.checked_sub(1).map(|i| &toks[i].tok)
        && crate::names::BUILTIN_FUNCS.contains(&n.as_str())
        && !(open >= 2 && matches!(toks[open - 2].tok, Tok::Dot))
    {
        return Some(builtin_sigs(n));
    }
    // An expression of function type (`fs[0](...)`).
    let t = a.index.exprs.iter().filter(|(sp, t)| sp.hi as usize == end && matches!(t, Type::Fn(..))).max_by_key(|(sp, _)| sp.hi - sp.lo).map(|(_, t)| t.clone())?;
    Some(vec![fn_type_sig(a, "", &t)?])
}

pub(super) fn signature_help(a: &Analysis, uri: &str, off: usize, target: &Target) -> Json {
    let text = a.text();
    let off = off.min(text.len());
    let toks = tokens(text);
    // Not inside a string, a character or a comment.
    if toks.iter().any(|t| (t.span.lo as usize) < off && off < t.span.hi as usize && matches!(t.tok, Tok::Str(_) | Tok::Char(_))) {
        return Json::Null;
    }
    let prev = toks.iter().take_while(|t| t.span.hi as usize <= off).last().map_or(0, |t| t.span.hi as usize);
    if text.get(prev..off).is_some_and(|gap| gap.contains("//") || gap.contains("/*")) {
        return Json::Null;
    }
    let Some((open, commas, closers)) = call_at(&toks, off) else { return Json::Null };
    // The callee: what ends just before the `(` (`is_call`).
    let co = callee_open(&toks, open);
    let end = toks[co - 1].span.hi as usize;
    let mut sigs = sigs_in(a, &toks, co, end);
    if sigs.is_none() {
        for probe in probes(text, &toks, open, off, &closers) {
            let p = analyze(uri, &probe, *target, &a.open, &probe_context(a), a.program.clone());
            let ptoks = tokens(p.text());
            let Some(popen) = ptoks.iter().position(|t| t.span.lo == toks[open].span.lo && t.tok == Tok::LParen) else { continue };
            sigs = sigs_in(&p, &ptoks, callee_open(&ptoks, popen), end);
            if sigs.is_some() {
                break;
            }
        }
    }
    let Some(sigs) = sigs.filter(|s| !s.is_empty()) else { return Json::Null };
    // The signature: the first with enough parameters.
    let active_sig = sigs.iter().position(|s| s.variadic.is_some() || s.params.len() > commas).unwrap_or(sigs.len() - 1);
    let s = &sigs[active_sig];
    let active = match s.variadic {
        Some(_) => commas.min(s.params.len().saturating_sub(1)),
        None => commas,
    };
    let list = sigs
        .iter()
        .map(|s| {
            let params = s.params.iter().map(|&(lo, hi)| obj(vec![("label", Json::Arr(vec![n(lo as f64), n(hi as f64)]))])).collect();
            let mut f = vec![("label", Json::Str(s.label.clone())), ("parameters", Json::Arr(params))];
            if !s.doc.is_empty() {
                f.push(("documentation", obj(vec![("kind", Json::Str("markdown".into())), ("value", Json::Str(s.doc.clone()))])));
            }
            obj(f)
        })
        .collect();
    obj(vec![("signatures", Json::Arr(list)), ("activeSignature", n(active_sig as f64)), ("activeParameter", n(active as f64))])
}

/// A method's call shape from its signature in klc doc's table
/// (`fn map<U, F: FnOnce(T) -> U>(self: Self, f: F) -> Option<U>`, or
/// `xs.sort_by(f: ...)   (also ...)`): `map(`, its parameters but the
/// receiver (an `Fn`-bounded one as its bound: `f: FnOnce(T) -> U`), and
/// `) -> Option<U>`. None if it has no parentheses.
fn method_sig(sig: &str) -> Option<(String, Vec<String>, String)> {
    let sig = sig.split("   (").next().unwrap_or(sig);
    let split = |s: &str| -> Vec<String> {
        let (mut out, mut cur, mut depth) = (Vec::new(), String::new(), 0i32);
        for c in s.chars() {
            match c {
                '(' | '<' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                '>' if !cur.ends_with('-') => depth -= 1,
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
    };
    let s = sig.strip_prefix("fn ").unwrap_or(sig);
    // The name, after a receiver (`xs.`), before generics or `(`.
    let start = s.find(|c: char| c == '<' || c == '(')?;
    let name = s[..start].rsplit('.').next()?.to_string();
    let mut rest = &s[start..];
    let mut bounds: Vec<(String, String)> = Vec::new();
    if rest.starts_with('<') {
        let mut depth = 0i32;
        let mut end = 0;
        for (i, c) in rest.char_indices() {
            match c {
                '<' | '(' => depth += 1,
                ')' => depth -= 1,
                '>' if !rest[..i].ends_with('-') => {
                    depth -= 1;
                    if depth == 0 {
                        end = i;
                        break;
                    }
                }
                _ => {}
            }
        }
        for g in split(&rest[1..end]) {
            if let Some((n, b)) = g.split_once(':') {
                bounds.push((n.trim().to_string(), b.trim().to_string()));
            }
        }
        rest = &rest[end + 1..];
    }
    let open = rest.find('(')?;
    let mut depth = 0i32;
    let mut close = None;
    for (i, c) in rest.char_indices().skip(open) {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    let params: Vec<String> = split(&rest[open + 1..close])
        .into_iter()
        .filter(|p| !p.starts_with("self"))
        .map(|p| match p.split_once(':') {
            Some((n, t)) => match bounds.iter().find(|(g, b)| g == t.trim() && b.starts_with("Fn")) {
                Some((_, b)) => format!("{}: {b}", n.trim()),
                None => p,
            },
            None => p,
        })
        .collect();
    Some((format!("{name}("), params, rest[close..].trim_end().to_string()))
}
