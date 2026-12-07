//! LT2's tools (milestone LT3b, plan §38.34): the borrowing iterators'
//! built-in methods (`iter`, `iter_mut`, `bytes`, `copied`, `cloned`) with
//! the instance a call makes (H1), what an adapter over one holds (H4),
//! the types a program can't write yet, go to definition of the five
//! (H7), and two quick fixes, each offered only when the edited program
//! checks with no new error (LD458, LD459): "collect `String`s" on R3′'s
//! `[dyn]str` (QF1), and `(*w).f` for a field read through a view of a
//! view (QF2).

use super::*;

/// The borrowing iterators' built-in methods (milestone LT2).
const BUILTINS: [&str; 5] = ["iter", "iter_mut", "bytes", "copied", "cloned"];

/// The line of a type a program can't write yet (LD453, the review's
/// MINOR 3).
pub(super) const UNWRITABLE: &str = "klc's type: a program can't write it (an adapter of klc's library given a view, plan §38.29)";

/// Can't a program write type `t` yet: an instance of one of klc's
/// lib/*.kl generic structs (`iter.Copied<..>`, not the built-in `Option`
/// or `Result`) with a type argument U refuses (a view, or a type holding
/// one), at any depth? (The verification's NIT 2.)
pub(super) fn unwritable(a: &Analysis, t: &Type) -> bool {
    fn walk(a: &Analysis, t: &Type, d: &crate::types::Defs, depth: usize) -> bool {
        if depth > 16 {
            return false;
        }
        match t {
            Type::Struct(id) => {
                let Some(s) = a.index.structs.get(*id) else { return false };
                let Some((tm, args)) = s.inst.as_ref() else { return false };
                let lib = a.index.structs.get(*tm).is_some_and(|x| x.name.starts_with('$'));
                // (One of klc's view structs given a read-only plain view is
                // written as any type: milestone LT2u, LD607.)
                let views = a.index.structs.get(*tm).is_some_and(|x| x.views);
                let refused = |x: &Type| crate::check::ops::storable_arg(x, d).is_err() && (!views || crate::check::plainargs::pva_writable(x, d) || crate::types::closure_held(x, d));
                (lib && args.iter().any(refused)) || args.iter().any(|x| walk(a, x, d, depth + 1))
            }
            Type::Tagged(id) | Type::Enum(id) => a.index.enums.get(*id).and_then(|e| e.generic.as_ref()).is_some_and(|(_, args)| args.iter().any(|x| walk(a, x, d, depth + 1))),
            Type::Ptr(e, _) | Type::Slice(e, _) | Type::Dyn(e) | Type::Array(e, _) => walk(a, e, d, depth + 1),
            _ => false,
        }
    }
    walk(a, t, &a.index.defs(), 0)
}

/// H1 (LD451): a built-in method's call as checked, `xs.iter() ->
/// iter.Iter<i64>`, with its element; for the hover and signature help
/// at the method's name `span`.
pub(super) fn builtin_instance(a: &Analysis, span: Span, b: &str) -> Option<String> {
    let ty = &builtin_result(a, span, b)?;
    let recv = match b {
        "bytes" => "s",
        "copied" | "cloned" => "it",
        _ => "xs",
    };
    let mut out = md_code(&format!("{recv}.{b}() -> {}", show(a, ty)));
    // The element: `T` of `Iter<T>`, or of `Copied<I, T>`.
    let elem = match ty {
        Type::Struct(id) => a.index.structs.get(*id).and_then(|s| s.inst.as_ref()).and_then(|(_, args)| args.last().cloned()),
        _ => None,
    };
    if let Some(x) = elem.filter(|_| b != "bytes") {
        out.push_str(&format!("\n\n`T = {}`, the element", show(a, &x)));
    }
    if unwritable(a, ty) {
        out.push_str(&format!("\n\n{UNWRITABLE}"));
    }
    Some(out)
}

/// The type a call of built-in method `b` (its name at `span`) makes, as
/// checked: the smallest expression holding the name and ending after it
/// (the receiver ends before it), one of lib/iter.kl's types.
pub(super) fn builtin_result(a: &Analysis, span: Span, b: &str) -> Option<Type> {
    if !BUILTINS.contains(&b) {
        return None;
    }
    let (_, ty) = a.index.exprs.iter().filter(|(sp, t)| sp.lo <= span.lo && sp.hi > span.hi && matches!(t, Type::Struct(_))).min_by_key(|(sp, _)| sp.hi - sp.lo)?;
    crate::types::template_name(ty, &a.index.defs()).is_some_and(|n| n.starts_with("$iter.")).then(|| ty.clone())
}

/// H4 (LD454): the borrowing iterators a value of type `t` holds, as the
/// hover of a view instance lists them.
pub(super) fn held_iterators(a: &Analysis, t: &Type) -> Vec<String> {
    crate::types::borrowing_iters(t, &a.index.defs()).iter().map(|b| format!("`{}` (klc's borrowing iterator: it holds the loans of the sequence it iterates)", show(a, b))).collect()
}

/// H7 (LD457): go to definition of a built-in method opens the library
/// code that makes it (lib/iter.kl's `iter_of`, `iter_mut_of`, `Bytes.of`,
/// `struct Copied`, `struct Cloned`).
pub(super) fn definition(a: &Analysis, b: &str) -> Option<Span> {
    let ix = &a.index;
    let key = |n: &str| crate::modules::shown_key(n).replace("::", ".");
    match b {
        "iter" | "iter_mut" | "bytes" => {
            let want = match b {
                "iter" => "iter.iter_of",
                "iter_mut" => "iter.iter_mut_of",
                _ => "iter.Bytes.of",
            };
            ix.funcs.iter().find(|f| key(&f.name) == want).map(|f| f.span)
        }
        "copied" | "cloned" => {
            let want = if b == "copied" { "iter.Copied" } else { "iter.Cloned" };
            (0..ix.structs.len()).find(|&i| ix.structs.get(i).is_some_and(|s| s.inst.is_none() && key(&s.name) == want)).and_then(|i| ix.struct_spans.get(i).copied())
        }
        _ => None,
    }
}

// ---- the quick fixes ------------------------------------------------------------------

/// The text of span `sp` (in the analysis's position space), with the file
/// it is in.
fn text_of(a: &Analysis, sp: Span) -> Option<&str> {
    let f = a.src.file(sp.lo);
    f.text.get((sp.lo as usize).checked_sub(f.base)?..(sp.hi as usize).checked_sub(f.base)?)
}

/// QF1 (LD458): "collect `String`s (`.map(|s| format(s))`)" on R3′'s
/// error at a `collect` into a written `[dyn]str` or a `partition`:
/// `.map(|s| format(s))` before the method, and `[dyn]String` for each
/// `[dyn]str` of the written target. The edits, unchecked.
fn collect_strings(a: &Analysis, d: &crate::diag::Diag) -> Option<(String, Vec<(Span, String)>)> {
    let collect = d.msg.starts_with("the method `Iterator.collect` would put views in `[dyn]str`");
    let partition = d.msg.starts_with("the method `Iterator.partition` would put views in `[dyn]str`");
    if !(collect || partition) || !a.in_main(d.span.lo) {
        return None;
    }
    let f = a.src.file(d.span.lo);
    let lo = (d.span.lo as usize).checked_sub(f.base)?;
    let hi = (d.span.hi as usize).checked_sub(f.base)?;
    let call = f.text.get(lo..hi)?;
    // The method's arguments: the last `(...)` of the call.
    if !call.ends_with(')') {
        return None;
    }
    let mut depth = 0i32;
    let mut open = None;
    for (i, c) in call.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    open = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let head = call[..open?].trim_end();
    // `collect`, `collect.<..>` or `partition`, after its `.`.
    let (name_at, turbofish) = if partition {
        (head.strip_suffix("partition").map(str::len)?, None)
    } else if let Some(h) = head.strip_suffix("collect") {
        (h.len(), None)
    } else {
        let k = head.rfind("collect.<")?;
        (k, Some(&head[k + "collect.<".len()..]))
    };
    let dot = call[..name_at].trim_end().strip_suffix('.').map(str::len)?;
    let at = (f.base + lo + dot) as u32;
    let mut edits = vec![(Span { lo: at, hi: at }, ".map(|s| format(s))".to_string())];
    // `[dyn]String` for each `[dyn]str` of the file's text in lo..hi.
    let retype = |lo: usize, hi: usize, edits: &mut Vec<(Span, String)>| {
        let text = &f.text[lo..hi];
        let mut from = 0;
        while let Some(k) = text[from..].find("[dyn]str") {
            let s = from + k;
            let end = s + "[dyn]str".len();
            // (The type ends there: not `[dyn]str_x`.)
            if !text[end..].starts_with(|c: char| c.is_alphanumeric() || c == '_') {
                edits.push((Span { lo: (f.base + lo + s) as u32, hi: (f.base + lo + end) as u32 }, "[dyn]String".to_string()));
            }
            from = end;
        }
    };
    // The `let` or `var` annotation just before the call, on its line: its
    // text's range in the file.
    let annotation = (|| {
        let line_start = f.text[..lo].rfind('\n').map_or(0, |i| i + 1);
        let before = &f.text[line_start..lo];
        let body = before.trim_end().strip_suffix('=')?;
        // (The last `let` or `var` before the call: not another statement's
        // on the line, the built review's NIT 6.)
        let ind = [before.rfind("let "), before.rfind("var ")].into_iter().flatten().max()?;
        if !before[..ind].trim_end().is_empty() && !before[..ind].trim_end().ends_with(';') && !before[..ind].trim_end().ends_with('{') {
            return None;
        }
        let after_kw = &before[ind + 4..];
        let colon = after_kw.find(':')?;
        let raw_lo = line_start + ind + 4 + colon + 1;
        let raw_hi = line_start + body.len();
        let raw = f.text.get(raw_lo..raw_hi)?;
        let lead = raw.len() - raw.trim_start().len();
        Some((raw_lo + lead, raw_lo + lead + raw.trim().len()))
    })();
    match (collect, turbofish, annotation) {
        // `collect.<[dyn]str>()`.
        (true, Some(tf), _) => {
            if tf.trim_end().strip_suffix('>')?.trim() != "[dyn]str" {
                return None;
            }
            let tf_lo = lo + name_at + "collect.<".len();
            retype(tf_lo, tf_lo + tf.len(), &mut edits);
        }
        // `let x: [dyn]str = ...collect()`.
        (true, None, Some((a_lo, a_hi))) if &f.text[a_lo..a_hi] == "[dyn]str" => retype(a_lo, a_hi, &mut edits),
        (true, _, _) => return None,
        // `partition`: its target follows the items; a written one too.
        (false, _, Some((a_lo, a_hi))) => retype(a_lo, a_hi, &mut edits),
        (false, _, None) => {}
    }
    Some(("collect `String`s (`.map(|s| format(s))`)".to_string(), edits))
}

/// QF2 (LD459): `(*w).len` for main's "type *const str has no field
/// `len`" where the receiver `w` is a view of a view whose target has the
/// field (a struct's field, a tuple's element, `len` of a `str`, a slice
/// or a `[dyn]`). The edits, unchecked.
fn deref_twice(a: &Analysis, d: &crate::diag::Diag) -> Option<(String, Vec<(Span, String)>)> {
    let rest = d.msg.strip_prefix("type *")?;
    let (_, field) = rest.split_once(" has no field `")?;
    let field = field.strip_suffix('`')?;
    if !a.in_main(d.span.lo) {
        return None;
    }
    // The receiver: the smallest expression ending at the `.` before the
    // field's name.
    let f = a.src.file(d.span.lo);
    let lo = (d.span.lo as usize).checked_sub(f.base)?;
    let dot = f.text[..lo].trim_end().strip_suffix('.').map(|s| (f.base + s.trim_end().len()) as u32)?;
    let (rsp, rty) = a.index.exprs.iter().filter(|(sp, _)| sp.hi == dot && sp.lo < dot).min_by_key(|(sp, _)| sp.hi - sp.lo)?;
    let Type::Ptr(inner, View::Const | View::Mut) = rty else { return None };
    let Type::Ptr(x, View::Const | View::Mut) = &**inner else { return None };
    let has = match &**x {
        Type::Struct(id) => a.index.structs.get(*id).is_some_and(|s| s.fields.iter().any(|(n, _)| n == field)),
        Type::Str | Type::String | Type::Slice(..) | Type::Dyn(_) => field == "len",
        _ => false,
    };
    if !has {
        return None;
    }
    let recv = text_of(a, *rsp)?.to_string();
    Some((format!("read through both views: `(*{recv}).{field}`"), vec![(Span { lo: rsp.lo, hi: rsp.lo }, "(*".to_string()), (Span { lo: rsp.hi, hi: rsp.hi }, ")".to_string())]))
}

/// Milestone LT2x (plan §38.36, LD569): a free function's declaration by
/// its name, and a lifetime name none of its own takes.
fn lt2x_fn<'x>(a: &'x Analysis, name: &str) -> Option<(&'x ast::FnDecl, String)> {
    let fd = a.module.items.iter().find_map(|it| match it {
        ast::Item::Fn(f) if crate::names::shown_msg(&f.name.name) == name && f.generics.is_empty() && f.method.is_none() => Some(f),
        _ => None,
    })?;
    if !a.in_main(fd.name.span.lo) {
        return None;
    }
    let used: Vec<&str> = fd.lifetimes.iter().map(|l| l.name.name.as_str()).collect();
    let lt = (b'a'..=b'z').map(|c| (c as char).to_string()).find(|n| !used.contains(&n.as_str()))?;
    Some((fd, lt))
}

/// The edit that declares lifetime `lt` on `fd`.
fn lt2x_declare(fd: &ast::FnDecl, lt: &str) -> (Span, String) {
    match (fd.lifetimes.first(), fd.generics.first()) {
        (Some(l), _) => (Span { lo: l.name.span.lo, hi: l.name.span.lo }, format!("'{lt}, ")),
        (None, Some(g)) => (Span { lo: g.span.lo, hi: g.span.lo }, format!("'{lt}, ")),
        (None, None) => (Span { lo: fd.name.span.hi, hi: fd.name.span.hi }, format!("<'{lt}>")),
    }
}

/// The edit that writes `+ 'lt` on the `box dyn Tr` written `te` (its
/// bound unwritten, or `'_`); None for another type.
fn lt2x_bound(a: &Analysis, te: &ast::TypeExpr, lt: &str) -> Option<(Span, String)> {
    let ast::TypeExprKind::Box(inner) = &te.kind else { return None };
    let ast::TypeExprKind::Object(_) = &inner.kind else { return None };
    match inner.lts.first() {
        None => Some((Span { lo: inner.span.hi, hi: inner.span.hi }, format!(" + '{lt}"))),
        Some(l) if l.name == "_" => {
            let t = text_of(a, l.span)?;
            Some((l.span, if t.starts_with('\'') { format!("'{lt}") } else { lt.to_string() }))
        }
        _ => None,
    }
}

/// QF1/QF3 (LD569): "write `+ 'a` on `keep`'s parameter `b`" on X7's
/// message for a holder given to a `box dyn Tr` (or `+ '_`) parameter of
/// the program's own function.
fn holder_param(a: &Analysis, d: &crate::diag::Diag) -> Option<(String, Vec<(Span, String)>)> {
    let rest = d.msg.split_once(" may hold views, and it is given to `")?.1;
    let (fname, rest) = rest.split_once("`'s parameter `")?;
    let (pname, rest) = rest.split_once('`')?;
    if !rest.starts_with(", which is `box dyn") {
        return None;
    }
    let (fd, lt) = lt2x_fn(a, fname)?;
    let p = fd.params.iter().find(|p| p.name.name == pname)?;
    let bound = lt2x_bound(a, &p.ty, &lt)?;
    Some((format!("write `+ '{lt}` on `{fname}`'s parameter `{pname}`"), vec![bound, lt2x_declare(fd, &lt)]))
}

/// QF2 (LD569): "return `box dyn Tr + 'a`" on YD30's error at a function
/// whose result is a `box dyn Tr` (or `+ '_`) and whose one parameter with
/// an unwritten lifetime gives it.
fn holder_result(a: &Analysis, d: &crate::diag::Diag) -> Option<(String, Vec<(Span, String)>)> {
    if !(d.msg.starts_with("a `box dyn ") && d.msg.ends_with(": it is or holds a view")) {
        return None;
    }
    let fd = a.module.items.iter().find_map(|it| match it {
        ast::Item::Fn(f) if f.body.span.lo <= d.span.lo && d.span.hi <= f.body.span.hi => Some(f),
        _ => None,
    })?;
    let (fd, lt) = lt2x_fn(a, &crate::names::shown_msg(&fd.name.name))?;
    let bound = lt2x_bound(a, fd.ret.as_ref()?, &lt)?;
    let cands: Vec<Vec<(Span, String)>> = fd
        .params
        .iter()
        .map(|p| super::lifetimes::positions(a, &p.ty, false).iter().filter(|x| x.written.is_none()).map(|x| x.edit(&lt)).collect::<Vec<_>>())
        .filter(|e| !e.is_empty())
        .collect();
    let [one] = &cands[..] else { return None };
    let mut edits = one.clone();
    edits.push(bound);
    edits.push(lt2x_declare(fd, &lt));
    Some((format!("return `box dyn .. + '{lt}`, with `'{lt}` on the parameter it holds views of"), edits))
}

/// The quick fixes of LT3b for diagnostic `d`, each offered only when the
/// program with its edits checks with no error but those it had, less `d`
/// (the review's MAJOR 1).
pub(super) fn fixes(a: &Analysis, d: &crate::diag::Diag, target: Target) -> Vec<(String, Vec<(Span, String)>)> {
    // (And LT2x's QF1–QF3, milestone LT2x, LD569.)
    [collect_strings(a, d), deref_twice(a, d), holder_param(a, d), holder_result(a, d)].into_iter().flatten().filter(|(_, edits)| super::rename::fix_checks(a, edits, d, target)).collect()
}
