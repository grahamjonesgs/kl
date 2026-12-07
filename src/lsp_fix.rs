//! Quick fixes (milestone L): `textDocument/codeAction` of kind
//! `quickfix`.
//!
//! Most fixes come with the diagnostics: the checker attaches a `Fix`
//! (diag.rs) where the change is a precise text edit (wrap a call in
//! `unsafe { }`, `let` to `var`, `Option.Some(x)` to `Some(x)`, `shared`
//! added or removed, a misspelled name, `m.x` for a module's item, an
//! unneeded `unsafe` or `export` removed). Two need what only the language
//! server knows, the files: `use m;` for a module that isn't used yet
//! (one of klc's libraries or a file next to this one), and `pub` added to
//! another module's item. A fix is offered for each diagnostic shown on the
//! document whose range meets the request's, wherever it was found (the
//! document's own analysis or its program's), and its edits may change
//! other files (never klc's library).

use super::*;

/// A fix as the server offers it: a title and edits (in the analysis's
/// position space).
struct Offer {
    title: String,
    edits: Vec<(Span, String)>,
}

/// Is an LSP position (line, character) before another?
fn before(x: (f64, f64), y: (f64, f64)) -> bool {
    x.0 < y.0 || (x.0 == y.0 && x.1 < y.1)
}

fn line_char(j: &Json) -> (f64, f64) {
    (j.get("line").num().unwrap_or(0.0), j.get("character").num().unwrap_or(0.0))
}

/// The module whose text holds position `pos`, and its text and base.
fn file_of(a: &Analysis, pos: u32) -> (usize, &crate::diag::File) {
    (a.module.mods.at(pos), a.src.file(pos))
}

/// Where `use m;` goes in file `k`: just after its last `use`'s `;`, else
/// above its first item (and the item's doc comment) when that line holds
/// only the item, else at the first token (never inside a comment); the
/// text to insert.
fn use_insertion(a: &Analysis, k: usize, m: &str) -> Option<(Span, String)> {
    let md = a.module.mods.list.get(k)?;
    let f = a.src.files.get(k)?;
    if let Some(last) = md.uses.iter().map(|(_, _, sp)| sp.hi).max() {
        return Some((Span { lo: last, hi: last }, format!("\nuse {m};")));
    }
    let mut d = crate::diag::Diags::default();
    let toks = crate::lexer::lex(&f.text, 0, &mut d);
    let first = toks.first().map_or(0, |t| t.span.lo as usize);
    let mut line = f.text[..first].rfind('\n').map_or(0, |i| i + 1);
    if !f.text[line..first].trim().is_empty() {
        // A comment ends on the first item's line: at the token.
        let at = (f.base + first) as u32;
        return Some((Span { lo: at, hi: at }, format!("use {m};\n\n")));
    }
    // Above the first item's doc comment.
    while line > 0 {
        let prev = f.text[..line - 1].rfind('\n').map_or(0, |i| i + 1);
        let l = &f.text[prev..line];
        if !l.trim_start().starts_with("///") || l.contains("/*") || l.contains("*/") {
            break;
        }
        line = prev;
    }
    let at = (f.base + line) as u32;
    Some((Span { lo: at, hi: at }, format!("use {m};\n\n")))
}

/// Does `m` name a local, parameter or item of file `k` (so `m.x` there
/// isn't a module's item, and `use m;` would clash)?
fn names_something(a: &Analysis, k: usize, m: &str) -> bool {
    let mods = &a.module.mods;
    let own = if k == 0 { m.to_string() } else { format!("{}.{m}", mods.list[k].name) };
    a.index.locals.iter().any(|l| l.name == m && mods.at(l.decl.lo) == k)
        || mods.keys.contains(&own)
        || mods.list.get(k).is_some_and(|md| md.imports.contains_key(m))
        || mods.devices.contains(m)
}

/// Can a program in `dir` `use` a module `m`: one of klc's libraries, or
/// `m.kl` there?
fn module_exists(dir: Option<&Path>, m: &str) -> bool {
    driver::LIBRARY_NAMES.contains(&m) || dir.is_some_and(|d| d.join(format!("{m}.kl")).is_file())
}

/// The fixes of diagnostic `d` of analysis `a`.
fn offers(a: &Analysis, d: &crate::diag::Diag, target: Target) -> Vec<Offer> {
    let mut out: Vec<Offer> = d.fixes.iter().map(|f| Offer { title: f.title.clone(), edits: f.edits.clone() }).collect();
    let (k, f) = file_of(a, d.span.lo);
    let rel = |pos: u32| (pos as usize).saturating_sub(f.base).min(f.text.len());
    let dir_of = |k: usize| -> Option<PathBuf> {
        let p = if k == 0 { PathBuf::from(uri_to_path(&a.uri)) } else { a.module.mods.list.get(k)?.disk.clone()? };
        p.parent().map(Path::to_path_buf)
    };
    // `use m;`: an unknown name `m` before a `.`, or a type `m.T` of a
    // module this file doesn't use.
    let wanted = if let Some(m) = d.msg.strip_prefix("unknown name `").and_then(|r| r.strip_suffix('`')) {
        f.text[rel(d.span.hi)..].trim_start().starts_with('.').then(|| m.to_string())
    } else {
        d.helps.iter().find_map(|h| h.strip_prefix("to use module `").and_then(|r| r.split_once('`')).map(|(m, _)| m.to_string()))
    };
    if let Some(m) = wanted
        && !a.module.mods.list.get(k).is_some_and(|md| md.builtin)
        && a.module.mods.used(k, &m).is_none()
        && !names_something(a, k, &m)
        && module_exists(dir_of(k).as_deref(), &m)
        // Milestone I (plan §28.3.9): `use ops;` only where it reaches klc's
        // library, not the program's own `ops.kl` hiding it.
        && !(matches!(m.as_str(), "ops" | "num" | "iter") && dir_of(k).is_some_and(|d| d.join(format!("{m}.kl")).is_file()))
        && let Some(ins) = use_insertion(a, k, &m)
    {
        out.push(Offer { title: format!("add `use {m};`"), edits: vec![ins] });
    }
    // `pub` on another module's item.
    if d.helps.iter().any(|h| h.starts_with("if other modules should use it, add `pub`"))
        && let Some(decl) = d.notes.iter().find(|(sp, m)| sp.is_some() && m.ends_with("without `pub`")).and_then(|(sp, _)| *sp)
    {
        let (dk, df) = file_of(a, decl.lo);
        let r = (decl.lo as usize).saturating_sub(df.base).min(df.text.len());
        let ls = df.text[..r].rfind('\n').map_or(0, |i| i + 1);
        let start = ls + (df.text[ls..r].len() - df.text[ls..r].trim_start().len());
        let words_ok = df.text[start..r].split_whitespace().all(|w| matches!(w, "fn" | "struct" | "enum" | "let" | "var" | "shared" | "unsafe" | "extern" | "export" | "test"));
        if words_ok && !a.module.mods.list.get(dk).is_some_and(|md| md.builtin) && !shows_private_type(a, decl) {
            let at = (df.base + start) as u32;
            let name = df.text.get(r..(decl.hi as usize).saturating_sub(df.base)).unwrap_or("it");
            out.push(Offer { title: format!("make `{name}` `pub`"), edits: vec![(Span { lo: at, hi: at }, "pub ".to_string())] });
        }
    }
    // "name the lifetime the result lives for" (milestone LT3a, E2's help).
    for (title, edits) in super::lifetimes::name_it_fix(a, d) {
        out.push(Offer { title, edits });
    }
    // "name `t`'s lifetime" (milestone LT1+, T3), offered only when the
    // program then checks.
    for (title, edits) in super::lifetimes::setter_fix(a, d) {
        if super::rename::fix_checks(a, &edits, d, target) {
            out.push(Offer { title, edits });
        }
    }
    // LT2's quick fixes (milestone LT3b): "collect `String`s", `(*w).len`.
    for (title, edits) in super::iter::fixes(a, d, target) {
        out.push(Offer { title, edits });
    }
    out
}

/// Does the item declared at `decl` show a type of its module that isn't
/// `pub` (in a function's parameters or result, a struct's fields, an
/// enum's variants, a variable's type)? Then `pub` alone would be an
/// error (the review's r06): no fix is offered.
fn shows_private_type(a: &Analysis, decl: Span) -> bool {
    let ix = &a.index;
    let mut types: Vec<&Type> = Vec::new();
    if let Some(f) = ix.funcs.iter().find(|f| f.span == decl) {
        types.extend(f.params.iter().map(|(_, t)| t));
        types.push(&f.ret);
    } else if let Some(id) = ix.struct_spans.iter().position(|sp| *sp == decl) {
        types.extend(ix.structs[id].fields.iter().map(|(_, t)| t));
    } else if let Some(id) = ix.enum_spans.iter().position(|sp| *sp == decl) {
        types.extend(ix.enums[id].variants.iter().flat_map(|v| v.fields.iter()));
    } else if let Some(g) = ix.globals.iter().find(|g| g.span == decl) {
        types.extend(g.ty.as_ref());
    }
    let mut named: Vec<String> = Vec::new();
    let mut seen_enums: Vec<usize> = Vec::new();
    fn walk(a: &Analysis, t: &Type, named: &mut Vec<String>, seen: &mut Vec<usize>) {
        match t {
            Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => walk(a, e, named, seen),
            Type::Fn(ps, r) => {
                ps.iter().for_each(|p| walk(a, p, named, seen));
                walk(a, r, named, seen);
            }
            Type::Struct(id) => named.extend(a.index.structs.get(*id).map(|st| st.name.clone())),
            Type::Enum(id) | Type::Tagged(id) => {
                let Some(e) = a.index.enums.get(*id) else { return };
                match &e.generic {
                    // `Option<S>`: its arguments.
                    Some((_, args)) if !seen.contains(id) => {
                        seen.push(*id);
                        args.iter().for_each(|x| walk(a, x, named, seen));
                    }
                    Some(_) => {}
                    None => named.push(e.name.clone()),
                }
            }
            _ => {}
        }
    }
    for t in types {
        walk(a, t, &mut named, &mut seen_enums);
    }
    let m = a.module.mods.at(decl.lo);
    named.iter().any(|k| a.module.mods.items.get(k).is_some_and(|it| it.module == m && !it.public))
}

/// An edit of a fix as a TextEdit, with its URI; a deletion of a word
/// takes the blanks after it.
fn text_edit(a: &Analysis, sp: Span, text: &str) -> (String, Json) {
    let f = a.src.file(sp.lo);
    let mut sp = sp;
    if text.is_empty() {
        let rel_hi = (sp.hi as usize).saturating_sub(f.base).min(f.text.len());
        let word = f.text.get((sp.lo as usize).saturating_sub(f.base)..rel_hi).unwrap_or("");
        if !word.is_empty() && word.bytes().all(is_ident) {
            let blanks = f.text[rel_hi..].bytes().take_while(|b| *b == b' ' || *b == b'\t').count();
            sp.hi += blanks as u32;
        }
    }
    (file_uri(a, sp.lo), obj(vec![("range", range(a, sp)), ("newText", s(text))]))
}

/// The quick fixes of analysis `a` for the diagnostics shown on `uri`
/// whose range meets (start, end).
fn actions_in(a: &Analysis, uri: &str, start: (f64, f64), end: (f64, f64), target: Target, out: &mut Vec<Json>) {
    let mut sorted: Vec<&crate::diag::Diag> = a.diags.iter().collect();
    sorted.sort_by_key(|d| d.span.lo);
    for d in sorted {
        let (on, _, dj) = diagnostic(a, d);
        if on != uri {
            continue;
        }
        let r = dj.get("range");
        let (ds, de) = (line_char(r.get("start")), line_char(r.get("end")));
        if before(de, start) || before(end, ds) {
            continue;
        }
        for o in offers(a, d, target) {
            // Never klc's library.
            if o.edits.is_empty() || o.edits.iter().any(|(sp, _)| a.module.mods.list.get(a.module.mods.at(sp.lo)).is_some_and(|m| m.builtin)) {
                continue;
            }
            let mut changes: Vec<(String, Json)> = Vec::new();
            for (sp, t) in &o.edits {
                let (u, e) = text_edit(a, *sp, t);
                match changes.iter_mut().find(|(x, _)| *x == u) {
                    Some((_, Json::Arr(v))) => v.push(e),
                    _ => changes.push((u, Json::Arr(vec![e]))),
                }
            }
            let edit = obj(vec![("changes", Json::Obj(changes))]);
            let action = obj(vec![("title", s(o.title)), ("kind", s("quickfix")), ("diagnostics", Json::Arr(vec![dj.clone()])), ("edit", edit)]);
            if !out.iter().any(|x| x.get("title").str() == action.get("title").str() && x.get("edit").to_string() == action.get("edit").to_string()) {
                out.push(action);
            }
        }
    }
}

impl Server {
    /// `textDocument/codeAction`: the quick fixes of the diagnostics in
    /// the range, from the document's analysis and its program's.
    pub(super) fn code_actions(&mut self, p: &Json) -> Json {
        let uri = p.get("textDocument").get("uri").str().unwrap_or("").to_string();
        let only = p.get("context").get("only");
        if !only.arr().is_empty() && !only.arr().iter().any(|k| k.str().is_some_and(|k| "quickfix".starts_with(k))) {
            return Json::Arr(Vec::new());
        }
        let r = p.get("range");
        let (start, end) = (line_char(r.get("start")), line_char(r.get("end")));
        let mut out = Vec::new();
        let target = self.target;
        let program = self.with_analysis(&uri, |a, u| {
            actions_in(a, u, start, end, target, &mut out);
            a.program.clone()
        });
        if let Some(Some(prog)) = program {
            self.with_analysis(&prog, |a, _| actions_in(a, &uri, start, end, target, &mut out));
        }
        Json::Arr(out)
    }
}
