//! Lowering of the typed tree (hir.rs) to LLVM IR text.
//!
//! Conventions of the generated code:
//! - Every local lives in an `alloca` in the entry block; LLVM's mem2reg/SROA
//!   turn them into registers. The same goes for the temporaries that hold
//!   `if` results and `&&`/`||`, so the generator never needs phi nodes.
//! - Scalars (integers, bool as `i1`) are SSA values. Aggregates (structs,
//!   arrays, and slices/str as `{ ptr, i64 }`) are always handled by address
//!   and copied with `llvm.memcpy`, so the IR never has first-class aggregate
//!   values, which keeps it simple for every back end.
//! - Kl functions are `internal` and named `kl.<name>`. An aggregate argument
//!   is passed as a pointer to a copy the caller made; an aggregate result is
//!   written through a hidden first pointer parameter. Scalars are passed by
//!   value. Only `main` (a wrapper) follows the C ABI, and the C interop
//!   below.
//! - C interop (milestone F): a call of an `extern fn` is a call of its
//!   plain C symbol (`declare`d once) with the target's C calling
//!   convention (src/cabi.rs: extension attributes, structs as register
//!   parts through a 16-byte temporary, `byval` or a pointer to a copy,
//!   `sret`); an `export fn` is lowered as any Kl function, plus a C
//!   function `@NAME` that converts C's arguments and calls it. These are
//!   the only target-dependent parts of the IR besides the triple, the
//!   data layout and register accesses.
//! - A function value is a plain pointer to its `@kl.<name>`, and an
//!   indirect call passes arguments exactly as a direct call does. Calling a
//!   null function value panics.
//! - A C-like enum is its tag, an integer. A tagged union is
//!   `%enum.<name> = type { tag, [k x iA] }`: the tag and a payload area as
//!   big and as aligned as the largest variant's values, which are laid out
//!   there as the literal struct `{ T1, T2, ... }`.
//! - Calls into the C runtime pass only `i64` and `ptr`, so no sign/zero
//!   extension attributes are needed on any target.
//! - Integer arithmetic wraps (no `nsw`/`nuw`). Division by zero panics;
//!   `MIN / -1` wraps to MIN; shift amounts are masked to the bit width.
//! - A device register access is one 64-bit access of the whole register:
//!   a `volatile` i64 load or store at its address on bare metal, else a
//!   call of the runtime's `kl_mmio_read` / `kl_mmio_write` (the Linux
//!   driver or the mock). Fields are masked and shifted around it. A
//!   `shadowed` register's copy is the global `@kl.shadow.DEV.REG`.
//! - A top-level variable is the internal global `@kl.g.NAME` (a constant
//!   for `let`). Every access to a `shared` one is volatile: loads and
//!   stores of its elements, and a volatile memcpy for a whole array.
//! - Interrupts (K5, bare metal): each handler's body is the function
//!   `@kl_irq_body_N` (N the source), entered from a trampoline in module
//!   asm, `kl_irq_entry_N`, that saves every general register, turns
//!   interrupts off (`di`), calls the body, restores the registers and
//!   returns with `iret` (which restores the PC, the flags, INT_MASK and the
//!   interrupt-enable bit). `main` stores each trampoline's address in
//!   INT_VECn before the program starts. Hosted, the `every` body is
//!   `@kl_every_body`, which the runtime runs from SIGALRM; several are
//!   `@kl_every_body.K`, which the runtime's dispatcher runs (milestone Q2).
//! - Checked builds (`klc --checked`, `checked`): every access through a
//!   pointer, slice, `[dyn]`, String or str view calls `@kl.rt.check(addr,
//!   size, sp, loc)` first, where `sp` is the function's stack pointer
//!   (`%kl.sp`, read once at entry); `@kl.rt.check` skips addresses that are
//!   neither on the heap nor in a dead stack frame and asks the runtime's
//!   `kl_check_slow` about the rest. `free` is `kl_free_at(p, loc)`, the
//!   comparison functions take a `loc` too, Kl functions are `noinline`
//!   so that a returned frame really is dead, and an aggregate parameter is
//!   copied into the callee's frame (so `&param` dies with the call). Without `checked` the IR is
//!   exactly what it was before checked builds existed.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::ast::{BinOp, UnOp};
use crate::debuginfo::Di;
use crate::device::RegId;
use crate::diag::{Source, Span};
use crate::hir::{self, ExprKind as H, Func, Program, Stmt};
use crate::target::{Mmio, Target};
use crate::types::{IntTy, Type};

mod cdata;
mod float;
mod dyn_;
mod print;
mod traits;
use print::PrintKind;

/// The C symbol of an `extern fn` or `export fn` (names.rs `c_symbol`).
fn c_symbol(name: &str) -> &str {
    crate::names::c_symbol(name)
}

/// The LLVM type of a tagged union: `%enum.NAME`, quoted when the name
/// has characters an LLVM identifier can't (an instantiation of a
/// built-in generic enum, `%"enum.Option<i64>"`, milestone O).
fn enum_ty_name(name: &str) -> String {
    if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') {
        format!("%enum.{name}")
    } else {
        format!("%\"enum.{}\"", escape_name(name))
    }
}

/// The LLVM type of a struct: `%struct.NAME`, or for a tuple (milestone
/// Q) `%"tuple.(i64, str)"`.
fn struct_ty_name(s: &crate::types::StructDef) -> String {
    struct_ty_named(s, &s.name)
}

/// `struct_ty_name` with the name `name`.
fn struct_ty_named(s: &crate::types::StructDef, name: &str) -> String {
    if s.tuple {
        format!("%\"tuple.{}\"", escape_name(name))
    } else if s.generic.is_some() || s.inst.is_some() || name.contains('#') || name.contains('{') {
        // `Range<i64>` (milestone Q2), `Stack<i64>` (milestone U).
        format!("%\"struct.{}\"", escape_name(name))
    } else if s.union {
        // A union (milestone Q2), as clang names one.
        format!("%union.{name}")
    } else {
        format!("%struct.{name}")
    }
}

/// The LLVM names of the structs and tagged unions, each unique (the
/// verification of I-b's tools fixes, MAJOR 1, as IB-T1 for functions).
/// A type's name is its instance name as users see it, so a program's own
/// `iter.Enumerate` and lib/iter.kl's `$iter.Enumerate` as arguments
/// (`$iter.Take<iter.Enumerate<Range<i64>>>` of either, `Option<..>`, a
/// tuple), or a program's own num.kl's `TryFromIntError` beside klc's,
/// gave two types one name. Only a name two laid-out types share
/// changes, each of those types taking its `Form::Linkage` name: those
/// whose name keeps one of klc's internal modules (`$iter.`, `$num.`), so
/// that the program's own type keeps the plain name when it is the only
/// one without (if every one has one, all but the first take it); and,
/// when two or more have none (fix CC: two instances of a closure made in
/// a template over another template's closure, whose shown names omit the
/// inner closure's type arguments), every one of the group, so that no
/// name is ambiguous or depends on the order the types were made. A
/// backstop numbers anything still shared (`#2`). Every program without
/// such a pair keeps its IR.
fn type_names(prog: &Program) -> (Vec<String>, Vec<String>) {
    let d = prog.defs();
    let mut structs: Vec<String> = prog.structs.iter().map(struct_ty_name).collect();
    let mut enums: Vec<String> = prog.enums.iter().map(|e| enum_ty_name(&e.name)).collect();
    // (Is it an enum, its id) by name, of the types laid out.
    let mut by: HashMap<String, Vec<(bool, usize)>> = HashMap::new();
    for (id, n) in structs.iter().enumerate() {
        if !crate::types::has_param(&Type::Struct(id), &d) {
            by.entry(n.clone()).or_default().push((false, id));
        }
    }
    for (id, n) in enums.iter().enumerate() {
        if prog.enums[id].tagged && !crate::types::has_param(&Type::Tagged(id), &d) {
            by.entry(n.clone()).or_default().push((true, id));
        }
    }
    let mut shared: Vec<Vec<(bool, usize)>> = by.into_values().filter(|v| v.len() > 1).collect();
    if shared.is_empty() {
        return (structs, enums);
    }
    shared.sort();
    let exact = |&(e, id): &(bool, usize)| {
        if e {
            let n = crate::types::type_name(&Type::Tagged(id), d, crate::types::Form::Linkage);
            (n.contains('$'), enum_ty_name(&n))
        } else {
            let n = crate::types::type_name(&Type::Struct(id), d, crate::types::Form::Linkage);
            (n.contains('$'), struct_ty_named(&prog.structs[id], &n))
        }
    };
    let mut taken: std::collections::HashSet<String> = structs.iter().chain(enums.iter()).cloned().collect();
    for group in &shared {
        let internal: Vec<bool> = group.iter().map(|x| exact(x).0).collect();
        // The one that keeps the name: the only one without an internal
        // module's name, or the first when every one has one; none when
        // two or more have none (fix CC).
        let plain = internal.iter().filter(|&&b| !b).count();
        let keep = match plain {
            0 => Some(0),
            1 => internal.iter().position(|&b| !b),
            _ => None,
        };
        for (k, x) in group.iter().enumerate() {
            if Some(k) == keep {
                continue;
            }
            let mut n = exact(x).1;
            // The backstop: `%"struct.X#2"`.
            let mut i = 2;
            let base = n.strip_suffix('"').map(str::to_string);
            while taken.contains(&n) {
                n = match &base {
                    Some(b) => format!("{b}#{i}\""),
                    None => format!("{n}#{i}"),
                };
                i += 1;
            }
            taken.insert(n.clone());
            if x.0 { enums[x.1] = n } else { structs[x.1] = n }
        }
    }
    (structs, enums)
}

/// The LLVM type of a struct passed in registers: the part's type, or a
/// literal struct of the two.
fn direct_ty(parts: &[(String, u64)]) -> String {
    match parts {
        [(t, _)] => t.clone(),
        _ => format!("{{ {} }}", parts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(", ")),
    }
}

/// Load a struct's parts (`direct_ty`) from memory at `tmp` (at least 16
/// bytes, 8-aligned) into one value.
fn load_direct(g: &mut Gen, parts: &[(String, u64)], tmp: &str) -> String {
    if let [(t, _)] = parts {
        return g.val(format!("load {t}, ptr {tmp}"));
    }
    let ty = direct_ty(parts);
    let mut v = "poison".to_string();
    for (j, (t, off)) in parts.iter().enumerate() {
        let at = g.val(format!("getelementptr i8, ptr {tmp}, i64 {off}"));
        let x = g.val(format!("load {t}, ptr {at}"));
        v = g.val(format!("insertvalue {ty} {v}, {t} {x}, {j}"));
    }
    v
}

/// Lower a checked program to IR. With `debug` (the directory the
/// compilation runs in), the IR carries debug information (`klc -g`);
/// without it, it is exactly what it was before debug information existed.
/// A function's symbol: `kl.NAME` for the program's own, and for a
/// module's (named `module.name`) `"kl.module::name"`, quoted: `kl.g.`,
/// `kl.rt.` and the other prefixes klc uses can't be mistaken for a
/// module's name then.
///
/// A method (milestone R), keyed `Type::f` or `m.Type::f`, is named as
/// users write it after the module: `"kl.m::Type.f"`, and `"kl::Type.f"`
/// (an empty module) for the program's own, which can't be mistaken for
/// klc's `kl.g.` and other prefixes either.
pub(crate) fn func_symbol(name: &str) -> String {
    if let Some((ty, f)) = name.split_once("::") {
        return match ty.split_once('.') {
            Some((m, t)) => format!("\"kl.{m}::{t}.{f}\""),
            None => format!("\"kl::{ty}.{f}\""),
        };
    }
    match name.split_once('.') {
        Some((m, n)) => format!("\"kl.{m}::{n}\""),
        None => format!("kl.{name}"),
    }
}

/// The symbol of function `f`: an instance's (milestone U, made from its
/// template and arguments, never parsed back), or `func_symbol` of its key.
fn func_sym(f: &Func) -> String {
    match &f.sym {
        Some((s, _)) => s.clone(),
        None => func_symbol(&f.name),
    }
}

/// With `test`, the test program of `klc test` (milestone P): its tests are
/// lowered, and the C entry runs the one the runtime's `kl_test_index`
/// names instead of `main`.
pub fn lower(prog: &Program, src: &Source, target: Target, mmio: Mmio, checked: bool, debug: Option<&str>, test: bool) -> Result<String, String> {
    let mut m = Module {
        di: debug.map(Di::new),
        prog,
        src,
        mmio,
        checked,
        strings: HashMap::new(),
        globals: String::new(),
        locs: HashMap::new(),
        str_values: HashMap::new(),
        eq_fns: HashMap::new(),
        memcmp_sizes: Default::default(),
        eq_todo: Vec::new(),
        clone_fns: HashMap::new(),
        clone_todo: Vec::new(),
        drop_todo: Vec::new(),
        print_fns: HashMap::new(),
        print_todo: Vec::new(),
        sinks: Vec::new(),
        helpers: String::new(),
        target,
        decls: Vec::new(),
        ll: crate::types::LlLayouts::new(&prog.defs()),
        powi_done: false,
        struct_names: Vec::new(),
        enum_names: Vec::new(),
        vt_used: Vec::new(),
        vt_todo: Vec::new(),
        shims_done: Vec::new(),
        bugs: Vec::new(),
    };
    (m.struct_names, m.enum_names) = type_names(prog);
    for r in prog.regs.iter().filter(|r| r.shadowed) {
        let _ = writeln!(m.globals, "@kl.shadow.{} = internal global i64 0, align 8", r.full_name);
    }
    // C's globals (milestone Q2), each declared once (several modules may
    // declare one), as clang declares an `extern` variable: no debug
    // information (C's describes it).
    let mut c_globals: Vec<&str> = Vec::new();
    for gl in &prog.globals {
        if gl.extern_ {
            let sym = c_symbol(&gl.name);
            if !c_globals.contains(&sym) {
                c_globals.push(sym);
                let (_, a) = crate::types::size_align(&gl.ty, &prog.defs());
                let _ = writeln!(m.globals, "@{sym} = external global {}, align {a}", m.llty(&gl.ty));
            }
            continue;
        }
        let ll = m.llty(&gl.ty);
        let v = m.const_val(&gl.init);
        let kind = if gl.mutable { "global" } else { "constant" };
        let dbg = match m.di.as_mut() {
            Some(di) => format!(", !dbg !{}", di.global_var(prog, src, gl.span.lo, &gl.name, &format!("kl.g.{}", gl.name), &gl.ty)),
            None => String::new(),
        };
        // Milestone H: `#[link_section]`, and the alignment of an
        // `#[repr(align(N))]` type or `#[align(N)]`.
        let section = gl.section.as_ref().map_or(String::new(), |s| format!(", section \"{s}\""));
        let al = {
            let d = prog.defs();
            let (_, a) = crate::types::size_align(&gl.ty, &d);
            let want = a.max(gl.align.unwrap_or(1));
            if want > m.ll.align(&gl.ty, &d) || gl.align.is_some() { format!(", align {want}") } else { String::new() }
        };
        let _ = writeln!(m.globals, "{} = internal {kind} {ll} {v}{section}{al}{dbg}", global_sym(&gl.name));
    }
    let baremetal = target == Target::KlausscpuNone;
    // What the build reaches (mono.rs, milestone U).
    let keep = &prog.reached;
    let mut funcs = String::new();
    // C functions (`extern fn`), each declared once, and the C wrappers of
    // `export fn`s (milestone F).
    let mut declared: Vec<String> = Vec::new();
    let mut exports = String::new();
    for (id, f) in prog.funcs.iter().enumerate() {
        if !keep[id] {
            continue;
        }
        // Monomorphization reaches instances, never templates (milestone U).
        assert!(f.tparams.is_empty(), "the generic function `{}` reached lowering", f.name);
        // `()` reaches an instance only as a local, a result or an
        // `Option`/`Result` payload (milestone J, plan §30.5.9).
        debug_assert!(f.params.iter().all(|&l| f.locals[l].ty != Type::Unit), "a parameter of type () reached lowering in `{}`", f.name);
        if f.is_intrinsic() {
            continue; // each call is lowered in place (milestone H)
        }
        if f.is_extern() {
            let sym = c_symbol(&f.name);
            if !declared.iter().any(|d| d == sym) {
                declared.push(sym.to_string());
                let (ret, mut params) = m.c_decl_parts(f);
                if f.variadic {
                    params.push("...".into()); // milestone Q2
                }
                let _ = writeln!(funcs, "declare {ret} @{sym}({}) #0\n", params.join(", "));
            }
            continue;
        }
        if matches!(f.abi, crate::ast::FnAbi::Export(_)) {
            exports.push_str(&m.export_wrapper(f));
        }
        let handler = prog.handlers.iter().find(|h| h.func == id);
        let mut fl = FnLower::new(&mut m, f);
        if let Some(h) = handler {
            fl.handler = Some((handler_body_name(prog, h, baremetal), h.ack));
        }
        fl.function();
        funcs.push_str(&fl.finish());
    }
    // The comparison functions the code above (and they themselves) use.
    while let Some((kind, name)) = m.eq_todo.pop() {
        m.eq_helper(kind, &name);
    }
    // The copying functions of `clone` (and those they use).
    while let Some((t, name)) = m.clone_todo.pop() {
        m.clone_helper(&t, &name);
    }
    // The printing functions (milestone P), and those they use; the drop
    // functions (milestone W), which may compare, clone or print.
    loop {
        if let Some((kind, name)) = m.print_todo.pop() {
            m.print_helper(kind, &name);
        } else if let Some((t, name)) = m.drop_todo.pop() {
            m.drop_helper(&t, &name);
        } else if let Some((kind, name)) = m.eq_todo.pop() {
            m.eq_helper(kind, &name);
        } else if let Some((t, name)) = m.clone_todo.pop() {
            m.clone_helper(&t, &name);
        } else if let Some(id) = m.vt_todo.pop() {
            m.vtable_def(id);
        } else {
            break;
        }
    }

    let mut out = String::new();
    let _ = writeln!(out, "; generated by klc from {}", src.main_path());
    let _ = writeln!(out, "source_filename = \"{}\"", escape_name(src.main_path()));
    let _ = writeln!(out, "target datalayout = \"{}\"", target.datalayout());
    let _ = writeln!(out, "target triple = \"{}\"\n", target.triple());
    // The type definitions: (name, definition, made for f64 only).
    let mut types: Vec<(String, String, bool)> = Vec::new();
    let d = prog.defs();
    for (id, s) in prog.structs.iter().enumerate() {
        // Templates and abstract instances are never laid out (milestone U).
        if crate::types::has_param(&Type::Struct(id), &d) {
            continue;
        }
        debug_assert!(s.fields.iter().all(|(_, t)| *t != Type::Unit && !matches!(t, Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, _) | Type::Ptr(e, _) if **e == Type::Unit)), "a field or element of type () reached lowering in `{}`", s.name);
        let name = m.struct_names[id].clone();
        // (A type of the prelude's, milestone W, only when used.)
        // (A closure's, milestone J, only when used.)
        let lazy = (s.tuple && crate::types::has_f64(&Type::Struct(id), &d)) || s.name.contains('$') || s.name.starts_with("{closure");
        types.push((name.clone(), format!("{name} = type {}", m.struct_body(id)), lazy));
    }
    // (In the order a program without milestone J's library regions
    // would make them: `Enums::order_key`.)
    let mut order: Vec<usize> = (0..prog.enums.len()).collect();
    order.sort_by_key(|&id| prog.enums.order_key(id));
    for (id, e) in order.into_iter().map(|id| (id, &prog.enums[id])).filter(|(id, e)| e.tagged && !crate::types::has_param(&Type::Tagged(*id), &d)) {
        let (size, align) = e.payload_layout(&d);
        let name = m.enum_names[id].clone();
        let lazy = crate::types::has_f64(&Type::Tagged(id), &d) || e.name.contains('$') || prog.enums.j_lazy(id);
        if m.ll.enums[id] {
            // Explicit (milestone H): the tag, padding to the payload, the
            // payload's bytes, the tail.
            let (_, (off, total)) = m.enum_explicit_layout(id);
            let tag = e.tag.bits() as u128 / 8;
            types.push((name.clone(), format!("{name} = type <{{ i{}, [{} x i8], [{} x i8], [{} x i8] }}>", e.tag.bits(), off - tag, size, total - off - size), lazy));
        } else {
            types.push((name.clone(), format!("{name} = type {{ i{}, [{} x i{}] }}", e.tag.bits(), size / align, align * 8), lazy));
        }
    }
    // Milestone N: a tuple, `Option` or `Result` holding an f64 that only
    // a library function the program doesn't reach uses (`text.parse_float`'s
    // `Result<f64, text.ParseError>`) is left out, so that the IR of a
    // program using no f64 stays what it was.
    let mut keep: Vec<bool> = types.iter().map(|(_, _, lazy)| !lazy).collect();
    loop {
        let mut changed = false;
        for i in 0..types.len() {
            if keep[i] {
                continue;
            }
            let used = |t: &str| t.contains(&types[i].0);
            if used(&funcs) || used(&m.helpers) || used(&m.globals) || types.iter().zip(&keep).any(|((_, def, _), k)| *k && used(def)) {
                keep[i] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for ((_, def, _), k) in types.iter().zip(&keep) {
        if *k {
            let _ = writeln!(out, "{def}");
        }
    }
    let _ = writeln!(out, "{}", RUNTIME_DECLS);
    // Milestone S: main gives the `os` library argc and argv.
    if prog.os {
        m.decls.push("declare void @kl_os_init(i64, ptr) #0");
    }
    // A libm function an f64 method calls that the program declares as an
    // `extern fn` too (with the same type, check/float.rs) is declared
    // once, as the `extern fn` (milestone N's review).
    m.decls.retain(|d| !declared.iter().any(|s| crate::cabi::F64_LIBM.contains(&s.as_str()) && d.starts_with(&format!("declare double @{s}("))));
    if !m.decls.is_empty() {
        let _ = writeln!(out, "{}\n", m.decls.join("\n"));
    }
    if checked {
        let _ = writeln!(out, "{}", CHECKED_DECLS);
    }
    out.push_str(&m.globals);
    out.push('\n');
    if baremetal && !prog.handlers.is_empty() {
        // (Several `every` handlers share source 0, milestone Q.)
        let mut sources: Vec<u32> = Vec::new();
        for h in &prog.handlers {
            if !sources.contains(&h.source) {
                sources.push(h.source);
            }
        }
        for &s in &sources {
            out.push_str(&trampoline(s));
            let _ = writeln!(out, "declare void @kl_irq_entry_{s}()");
        }
        // The bodies are called only from the module asm.
        let used: Vec<String> = sources.iter().map(|s| format!("ptr @kl_irq_body_{s}")).collect();
        let _ = writeln!(out, "@llvm.used = appending global [{} x ptr] [{}], section \"llvm.metadata\"\n", used.len(), used.join(", "));
    }
    out.push_str(&funcs);
    out.push_str(&every_dispatcher(prog, baremetal, m.di.as_mut().map(|di| (di, src))));
    out.push_str(&exports);
    out.push_str(&m.helpers);
    if checked {
        out.push_str(CHECK_FN);
    }

    // A library for C (milestone Q2, `klc build --lib`): no C `main`; a
    // constructor sets the runtime up when the C program starts.
    if prog.c_library {
        out.push_str(LIB_INIT);
        out.push_str("attributes #0 = { nounwind }\nattributes #1 = { noreturn nounwind }\n");
        if checked {
            out.push_str("attributes #2 = { noinline nounwind }\n");
        }
        if let Some(di) = m.di.take() {
            out.push_str(&di.finish(src));
        }
        return m.finished(out);
    }

    // The C entry point: calls Kl's main and returns its exit code.
    let main = &prog.funcs[prog.main];
    let mut entry = String::from("  call void @kl_rt_init()\n");
    if prog.os {
        entry.push_str("  %argc64 = sext i32 %argc to i64\n  call void @kl_os_init(i64 %argc64, ptr %argv)\n");
    }
    let params = if prog.os { "i32 signext %argc, ptr %argv" } else { "" };
    entry.push_str(&start_handlers(prog, baremetal));
    if test {
        // The test the runtime names (KLC_TEST, or a line on the UART on
        // bare metal); every test returns nothing (a `Result` one through
        // its wrapper).
        let _ = writeln!(out, "declare i64 @kl_test_index() #0\ndeclare void @kl_test_none(i64) #1\ndeclare void @kl_test_passed() #0\n");
        entry.push_str("  %test = call i64 @kl_test_index()\n");
        let run: Vec<(usize, &hir::Test)> = prog.tests.iter().enumerate().filter(|(_, t)| !t.library).collect();
        let cases: Vec<String> = run.iter().map(|(k, _)| format!("i64 {k}, label %test.{k}")).collect();
        let _ = writeln!(entry, "  switch i64 %test, label %test.none [ {} ]", cases.join(" "));
        for (k, t) in run {
            let _ = writeln!(entry, "test.{k}:\n  call void @{}()\n  br label %test.done", func_sym(&prog.funcs[t.run]));
        }
        entry.push_str("test.none:\n  call void @kl_test_none(i64 %test)\n  unreachable\ntest.done:\n  call void @kl_test_passed()\n");
    } else if main.ret == Type::Unit {
        let _ = writeln!(entry, "  call void @{}()", func_sym(main));
    } else {
        // `main`, or `main$` for a main returning a Result (milestone S).
        let _ = writeln!(entry, "  %r = call i32 @{}()", func_sym(main));
    }
    let unit = test || main.ret == Type::Unit;
    let r = if unit { "0" } else { "%r" };
    if target == Target::KlausscpuNone {
        // crt0 halts when main returns, without running exit's handlers
        // (the leak report), so exit explicitly.
        if !unit {
            entry.push_str("  %r64 = sext i32 %r to i64\n");
        }
        let r64 = if unit { "0" } else { "%r64" };
        let _ = write!(entry, "  call void @kl_rt_exit(i64 {r64})\n  unreachable\n");
    } else {
        let _ = writeln!(entry, "  ret i32 {r}");
    }
    match m.di.as_mut() {
        None => {
            let _ = write!(out, "define signext i32 @main({params}) #0 {{\nentry:\n{entry}}}\n\n");
        }
        Some(di) => {
            // An artificial subprogram at Kl's `main`, so that its code
            // keeps its lines when it is inlined here (-O1 and up).
            let sp = di.subprogram(prog, src, main.span.lo, "main", "main", &[], &Type::Int(IntTy::I32), false, true);
            let (_, line, col) = src.locate(main.span.lo);
            let loc = di.loc(line, col, sp);
            let _ = write!(out, "define signext i32 @main({params}) #0 !dbg !{sp} {{\nentry:\n");
            for l in entry.lines() {
                if l.ends_with(':') {
                    let _ = writeln!(out, "{l}"); // a label (the test program's)
                } else {
                    let _ = writeln!(out, "{l}, !dbg !{loc}");
                }
            }
            out.push_str("}\n\n");
        }
    }
    out.push_str("attributes #0 = { nounwind }\nattributes #1 = { noreturn nounwind }\n");
    if checked {
        out.push_str("attributes #2 = { noinline nounwind }\n");
    }
    if let Some(di) = m.di.take() {
        out.push_str(&di.finish(src));
    }
    m.finished(out)
}

impl Module<'_> {
    /// The module's text, or klc's own errors found while lowering it.
    fn finished(&mut self, out: String) -> Result<String, String> {
        if self.bugs.is_empty() {
            return Ok(out);
        }
        self.bugs.dedup();
        Err(self.bugs.iter().map(|b| format!("error: internal error in klc: {b} (please report this)\n")).collect())
    }
}

/// A library's start-up (milestone Q2): `kl.lib.init` runs before the C
/// program's `main` (LLVM's `@llvm.global_ctors`, an ELF `.init_array`
/// entry, which glibc and musl run) and does what Kl's `main` does first,
/// `kl_rt_init`: the checked build's stack bounds, the leak report at exit,
/// the mock's registers. What `print` buffers is C's `stdout`, flushed by
/// C's `exit`.
const LIB_INIT: &str = "define internal void @kl.lib.init() #0 {
entry:
  call void @kl_rt_init()
  ret void
}

@llvm.global_ctors = appending global [1 x { i32, ptr, ptr }] [{ i32, ptr, ptr } { i32 65535, ptr @kl.lib.init, ptr null }]

";

/// A top-level variable's symbol, `@kl.g.NAME`; quoted for an inherent
/// constant's key, `@"kl.g.Fixed::ONE"` (milestone I).
fn global_sym(name: &str) -> String {
    if name.contains("::") { format!("@\"kl.g.{name}\"") } else { format!("@kl.g.{name}") }
}

/// The address of a top-level variable: `@kl.g.NAME`, or a C global's
/// symbol `@NAME` (milestone Q2).
fn global_addr(gl: &hir::Global) -> String {
    if gl.extern_ { format!("@{}", c_symbol(&gl.name)) } else { global_sym(&gl.name) }
}

/// The checked build's runtime (runtime/klrt.c, KL_CHECKED).
const CHECKED_DECLS: &str = "declare void @kl_check_slow(ptr, i64, ptr, ptr) #0
declare void @kl_free_at(ptr, ptr) #0
declare ptr @llvm.stacksave.p0()
@kl_heap_lo = external global i64
@kl_heap_hi = external global i64
@kl_stack_lo = external global i64
@kl_check_cache = external global [4096 x { i64, i64 }]
";

/// `@kl.rt.check(addr, size, sp, loc)`: the fast path of a checked access.
/// Only an address on the heap (between the lowest and highest heap
/// addresses ever allocated) or in a dead stack frame (between the lowest
/// the stack can reach and the caller's stack pointer) needs the runtime,
/// and on the heap not when the runtime's cache of live blocks (by 64-byte
/// granule) has the block.
const CHECK_FN: &str = "define internal void @kl.rt.check(ptr %a, i64 %n, ptr %sp, ptr %loc) #0 {
entry:
  %ai = ptrtoint ptr %a to i64
  %lo = load i64, ptr @kl_heap_lo
  %hi = load i64, ptr @kl_heap_hi
  %off = sub i64 %ai, %lo
  %span = sub i64 %hi, %lo
  %heap = icmp ult i64 %off, %span
  br i1 %heap, label %cache, label %stack
cache:
  %gran = lshr i64 %ai, 6
  %slot = and i64 %gran, 4095
  %cs = getelementptr inbounds [4096 x { i64, i64 }], ptr @kl_check_cache, i64 0, i64 %slot, i32 0
  %start = load i64, ptr %cs
  %ce = getelementptr inbounds [4096 x { i64, i64 }], ptr @kl_check_cache, i64 0, i64 %slot, i32 1
  %end = load i64, ptr %ce
  %from = icmp uge i64 %ai, %start
  %before = icmp ult i64 %ai, %end
  %room = sub i64 %end, %ai
  %fits = icmp ule i64 %n, %room
  %in = and i1 %from, %before
  %hit = and i1 %in, %fits
  br i1 %hit, label %ok, label %slow
stack:
  %slo = load i64, ptr @kl_stack_lo
  %spi = ptrtoint ptr %sp to i64
  %above = icmp uge i64 %ai, %slo
  %below = icmp ult i64 %ai, %spi
  %dead = and i1 %above, %below
  br i1 %dead, label %slow, label %ok
slow:
  call void @kl_check_slow(ptr %a, i64 %n, ptr %sp, ptr %loc)
  br label %ok
ok:
  ret void
}

";

/// `[dyn]T` and String: `{ data, len, cap }` (runtime/klrt.c `struct kl_dyn`).
const DYN_TY: &str = "{ ptr, i64, i64 }";

/// The C runtime (runtime/klrt.c). A panic location is a pointer to a
/// `{ file ptr, file len, line, col }` constant.
const RUNTIME_DECLS: &str = "
declare void @kl_print_str(ptr, i64) #0
declare void @kl_print_i64(i64) #0
declare void @kl_print_u64(i64) #0
declare void @kl_print_bool(i64) #0
declare void @kl_panic(ptr, i64, ptr) #1
declare void @kl_panic_bounds(i64, i64, i64, ptr) #1
declare void @kl_panic_slice(i64, i64, i64, i64, ptr) #1
declare void @kl_panic_null(ptr) #1
declare void @kl_panic_call_null(ptr) #1
declare void @kl_panic_tag(i64, i64, ptr, i64, ptr) #1
declare void @kl_rt_init() #0
declare void @kl_rt_exit(i64) #1
declare i64 @kl_mmio_read(i64, ptr, i64, ptr) #0
declare void @kl_mmio_write(i64, i64, ptr, i64, ptr) #0
declare i64 @kl_mmio_wait(i64, i64, i64, i64, i64, i64, ptr, ptr, i64, ptr) #0
declare ptr @kl_alloc(i64, i64, ptr) #0
declare void @kl_free(ptr) #0
declare void @kl_dyn_reserve(ptr, i64, i64, ptr) #0
declare void @kl_string_append_parts(ptr, ptr, i64, ptr) #0
declare i64 @kl_irq_disable() #0
declare void @kl_irq_restore(i64) #0
declare void @kl_irq_wait(i64) #0
declare void @kl_every_start(i64, ptr) #0
declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)
declare i32 @memcmp(ptr, ptr, i64)
";

/// After a call of an `extern fn ... -> !` (milestone S's review).
const TRAP_DECL: &str = "declare void @llvm.trap() #1";

// The runtime's functions behind lib/cpu.kl's intrinsics (milestone H),
// declared only when used.
const CPU_MFSR_DECL: &str = "declare i64 @kl_cpu_mfsr(i64, ptr, i64) #0";
const CPU_MTSR_DECL: &str = "declare void @kl_cpu_mtsr(i64, i64, ptr, i64) #0";
const CPU_WAIT_DECL: &str = "declare void @kl_cpu_wait() #0";
const CPU_DELAY_DECL: &str = "declare void @kl_cpu_delay(i64) #0";
const CPU_DCBZ_DECL: &str = "declare void @kl_cpu_dcbz(i64) #0";
const CPU_CACHE_DECL: &str = "declare void @kl_cpu_cache(i64, i64, i64) #0";
const CPU_TLB_DECL: &str = "declare void @kl_cpu_tlb(i64) #0";

// The heap for types aligned beyond 8 (milestone Q2), declared when used.
const ALLOC_ALIGNED_DECL: &str = "declare ptr @kl_alloc_aligned(i64, i64, i64, ptr) #0";
const DYN_RESERVE_ALIGNED_DECL: &str = "declare void @kl_dyn_reserve_aligned(ptr, i64, i64, i64, ptr) #0";
const CPU_SYSCALL_DECL: &str = "declare i64 @kl_cpu_syscall(i64, i64, i64, i64, i64, i64, i64) #0";

/// `os.eprint`'s runtime functions (milestone S), declared when used.
const EPRINT_DECLS: [&str; 4] = [
    "declare void @kl_eprint_str(ptr, i64) #0",
    "declare void @kl_eprint_i64(i64) #0",
    "declare void @kl_eprint_u64(i64) #0",
    "declare void @kl_eprint_bool(i64) #0",
];

/// The function a handler's body becomes: called from the trampoline
/// `kl_irq_entry_N` on bare metal, by the runtime's signal handler hosted.
fn handler_body_name(prog: &Program, h: &hir::Handler, baremetal: bool) -> String {
    let base = if baremetal { format!("kl_irq_body_{}", h.source) } else { "kl_every_body".to_string() };
    // Several `every` handlers (milestone Q): each body is `BASE.K` (K from
    // 1, in declaration order), and BASE is the dispatcher that runs them.
    let everies: Vec<usize> = prog.handlers.iter().filter(|x| matches!(x.kind, hir::HandlerKind::Every(_))).map(|x| x.func).collect();
    match everies.iter().position(|&f| f == h.func) {
        Some(k) if everies.len() > 1 => format!("{base}.{}", k + 1),
        _ => base,
    }
}

/// With several `every` handlers on bare metal (milestone Q), the function
/// the timer interrupt runs, `@kl_irq_body_0`, every
/// `hir::Program::every_ms` (the gcd of the periods): a counter per handler
/// counts its ticks, and each handler whose period is up runs, one after
/// another in declaration order, with interrupts off, so no handler
/// interrupts another. Hosted (milestone Q2) the runtime dispatches
/// instead, from a one-shot timer for the next due handler
/// (klrt.c `kl_every_start_several`): here, its tables, the periods and
/// the bodies in declaration order and room for their deadlines. Empty
/// with one handler or none.
fn every_dispatcher(prog: &Program, baremetal: bool, di: Option<(&mut Di, &Source)>) -> String {
    let periods = prog.every_periods();
    if periods.len() < 2 {
        return String::new();
    }
    if !baremetal {
        let n = periods.len();
        let ms: Vec<String> = periods.iter().map(|p| format!("i64 {p}")).collect();
        let bodies: Vec<String> = (1..=n).map(|k| format!("ptr @kl_every_body.{k}")).collect();
        let mut out = String::new();
        let _ = writeln!(out, "@kl.every.ms = private unnamed_addr constant [{n} x i64] [{}]", ms.join(", "));
        let _ = writeln!(out, "@kl.every.bodies = private unnamed_addr constant [{n} x ptr] [{}]", bodies.join(", "));
        let _ = writeln!(out, "@kl.every.next = internal global [{n} x i64] zeroinitializer");
        let _ = writeln!(out, "declare void @kl_every_start_several(i64, ptr, ptr, ptr) #0\n");
        return out;
    }
    let tick = prog.every_ms().unwrap_or(1).max(1);
    let base = "kl_irq_body_0";
    let mut out = String::new();
    for k in 1..=periods.len() {
        let _ = writeln!(out, "@kl.every.ticks.{k} = internal global i64 0");
    }
    // With -g, an artificial subprogram (at the first `every`) and each
    // call at its handler: the bodies LLVM inlines here (-O1 and up) keep
    // their lines, so a breakpoint in one is hit.
    let mut sp = String::new();
    let mut call_dbg: Vec<String> = vec![String::new(); periods.len()];
    if let Some((di, src)) = di {
        let pos: Vec<u32> = prog.handlers.iter().filter(|h| matches!(h.kind, hir::HandlerKind::Every(_))).map(|h| prog.funcs[h.func].span.lo).collect();
        let id = di.subprogram(prog, src, pos[0], base, base, &[], &Type::Unit, false, true);
        sp = format!(" !dbg !{id}");
        for (k, &p) in pos.iter().enumerate() {
            let (_, line, col) = src.locate(p);
            call_dbg[k] = format!(", !dbg !{}", di.loc(line, col, id));
        }
    }
    let _ = writeln!(out, "\ndefine void @{base}() #0{sp} {{\nentry:");
    for (i, ms) in periods.iter().enumerate() {
        let k = i + 1;
        let _ = writeln!(out, "  %c{k} = load i64, ptr @kl.every.ticks.{k}");
        let _ = writeln!(out, "  %n{k} = add i64 %c{k}, 1");
        let _ = writeln!(out, "  %due{k} = icmp eq i64 %n{k}, {}", ms / tick);
        let _ = writeln!(out, "  %s{k} = select i1 %due{k}, i64 0, i64 %n{k}");
        let _ = writeln!(out, "  store i64 %s{k}, ptr @kl.every.ticks.{k}");
        let _ = writeln!(out, "  br i1 %due{k}, label %run{k}, label %next{k}");
        let _ = writeln!(out, "run{k}:\n  call void @{base}.{k}(){}\n  br label %next{k}", call_dbg[i]);
        let _ = writeln!(out, "next{k}:");
    }
    let _ = writeln!(out, "  ret void\n}}\n");
    out
}

/// The entry of interrupt source `n` (module asm): INT_VECn points here.
///
/// The hardware has pushed one doubleword (the resume PC, the flags Z/S/C/V,
/// INT_MASK and the DI bit; CPU_ARCHITECTURE.md §13.1) and cleared
/// INT_MASK[n]; it saves no register. So this saves all sixteen general
/// registers (the body follows the C ABI, which would preserve R4-R7 and
/// R15 itself; saving them too costs ten instructions and leaves nothing
/// to the body). SP is the interrupted code's and stays balanced; the code
/// klc's back end generates keeps nothing below SP, so the pushes clobber
/// nothing. The hardware leaves interrupts enabled, so another unmasked
/// source can still come before the `di` (after the first push): it nests,
/// runs to its `iret` (which restores everything it saved) and is harmless.
/// From the `di` on, nothing nests; `iret` restores the enable bit from the
/// frame, so the interrupted code runs enabled again.
/// The body is a normal function; SP is 8-aligned at the call (the frame
/// and every push are 8 bytes).
fn trampoline(n: u32) -> String {
    let mut lines = vec![
        "\t.text".to_string(),
        "\t.p2align 3".to_string(),
        format!("\t.globl kl_irq_entry_{n}"),
        format!("\t.type kl_irq_entry_{n}, @function"),
        format!("kl_irq_entry_{n}:"),
        "\tpush r0".to_string(),
        "\tdi r0".to_string(),
    ];
    lines.extend((1..16).map(|r| format!("\tpush r{r}")));
    lines.push(format!("\tcall kl_irq_body_{n}"));
    lines.extend((0..16).rev().map(|r| format!("\tpop r{r}")));
    lines.push("\tiret".to_string());
    lines.push(format!("\t.size kl_irq_entry_{n}, .-kl_irq_entry_{n}"));
    lines.iter().map(|l| format!("module asm \"{l}\"\n")).collect()
}

/// Start-up code in `main`, before Kl's main: on bare metal, store each
/// trampoline's address in its INT_VECn (the program unmasks its sources
/// itself), and for `every` set TIMER_PERIOD and unmask the timer; hosted,
/// start `every`'s signal timer.
fn start_handlers(prog: &Program, baremetal: bool) -> String {
    use crate::target::{CYCLES_PER_MS, INT_MASK, INT_VEC0, TIMER_PERIOD};
    let mut out = String::new();
    let mmio = |a: u64| format!("ptr inttoptr (i64 {} to ptr)", const_int(64, a));
    if !baremetal {
        let periods = prog.every_periods();
        if periods.len() > 1 {
            // Several (milestone Q2): the runtime's dispatcher and its
            // one-shot timer (every_dispatcher's tables).
            let n = periods.len();
            let _ = writeln!(out, "  call void @kl_every_start_several(i64 {n}, ptr @kl.every.ms, ptr @kl.every.bodies, ptr @kl.every.next)");
        } else if let Some(ms) = prog.every_ms() {
            let _ = writeln!(out, "  call void @kl_every_start(i64 {ms}, ptr @kl_every_body)");
        }
        return out;
    }
    if let Some(ms) = prog.every_ms() {
        // Writing TIMER_PERIOD restarts the count.
        let _ = writeln!(out, "  store volatile i64 {}, {}, align 8", ms * CYCLES_PER_MS, mmio(TIMER_PERIOD));
    }
    let mut done: Vec<u32> = Vec::new();
    for h in &prog.handlers {
        let n = h.source;
        // (Several `every` handlers share source 0, milestone Q.)
        if done.contains(&n) {
            continue;
        }
        done.push(n);
        let _ = writeln!(out, "  %vec{n} = ptrtoint ptr @kl_irq_entry_{n} to i64");
        let _ = writeln!(out, "  store volatile i64 %vec{n}, {}, align 8", mmio(INT_VEC0 + 8 * n as u64));
    }
    if prog.every_ms().is_some() {
        let _ = writeln!(out, "  %mask = load volatile i64, {}, align 8", mmio(INT_MASK));
        let _ = writeln!(out, "  %mask1 = or i64 %mask, 1");
        let _ = writeln!(out, "  store volatile i64 %mask1, {}, align 8", mmio(INT_MASK));
    }
    out
}

/// Module-wide state: constants shared by all functions.
struct Module<'a> {
    prog: &'a Program,
    src: &'a Source,
    mmio: Mmio,
    /// A checked build (`klc --checked`).
    checked: bool,
    /// Byte-string constants already emitted, to their global's name.
    strings: HashMap<Vec<u8>, String>,
    globals: String,
    /// Panic locations (file, line, col) already emitted.
    locs: HashMap<(usize, usize, usize), String>,
    /// `str` constants already emitted.
    str_values: HashMap<Vec<u8>, String>,
    /// The comparison functions asked for (`eq_fn`), by kind and type.
    eq_fns: HashMap<String, String>,
    /// `memcmp_size` of each struct (milestone U: nested instances).
    memcmp_sizes: std::cell::RefCell<HashMap<usize, Option<u128>>>,
    /// Those not generated yet.
    eq_todo: Vec<(EqKind, String)>,
    /// The copying functions of `clone` asked for, by type.
    clone_fns: HashMap<String, String>,
    /// Those not generated yet.
    clone_todo: Vec<(Type, String)>,
    /// The drop functions not generated yet (milestone W).
    drop_todo: Vec<(Type, String)>,
    /// The printing functions asked for (milestone P), by kind and type.
    print_fns: HashMap<String, String>,
    /// Those not generated yet.
    print_todo: Vec<(PrintKind, String)>,
    /// The constant sinks emitted (`@kl.sink.FD`).
    sinks: Vec<u32>,
    /// The generated comparison, copying and printing functions.
    helpers: String,
    /// Debug information (`-g`).
    di: Option<Di>,
    /// For C's calling convention (milestone F).
    target: Target,
    /// Runtime functions declared only when used (milestone S's
    /// `os.eprint`), so that the IR of other programs doesn't change.
    decls: Vec<&'static str>,
    /// How each struct and tagged union is written (milestone H).
    ll: crate::types::LlLayouts,
    /// `@kl.f64.powi` is in `helpers` (milestone N).
    powi_done: bool,
    /// Each struct's and tagged union's LLVM name (`type_names`).
    struct_names: Vec<String>,
    enum_names: Vec<String>,
    /// The vtables used (milestone Y), those not emitted yet, and the
    /// shims generated.
    vt_used: Vec<usize>,
    vt_todo: Vec<usize>,
    shims_done: Vec<String>,
    /// klc's own errors found while lowering (a vtable's slot called or
    /// printed through but left empty, the built review's core MAJOR 1):
    /// the build stops with them, never a call of a null slot.
    bugs: Vec<String>,
}

/// A generated comparison function (`a == b` on values that aren't
/// scalars).
#[derive(Clone, Debug)]
enum EqKind {
    /// `i1 (ptr a, ptr b)`: two structs or tagged unions of this type, in
    /// memory.
    Rec(Type),
    /// `i1 (ptr a, i64 na, ptr b, i64 nb)`: two sequences of elements of
    /// this type (arrays, slices, `[dyn]`, str and String's bytes).
    Seq(Type),
    /// `i32 (ptr a, i64 na, ptr b, i64 nb)`: -1, 0 or 1 as two sequences
    /// of integers of this type compare in lexicographic order (milestone
    /// Q, `<` on strings).
    Ord(Type),
    /// `i32 (ptr a, ptr b)`: -1, 0, 1 or 2 (unordered) as two structs or
    /// tagged unions with a derived order compare (milestone W); with the
    /// flag, the total order (`Ord`'s `cmp`: -1, 0 or 1), which compares
    /// each part with its `cmp` (milestone W's review, core M-3).
    Cmp(Type, bool),
}

/// Straight-line IR for a generated function: numbered values.
struct Gen {
    body: String,
    tmp: usize,
}

impl Gen {
    fn val(&mut self, instr: impl AsRef<str>) -> String {
        self.tmp += 1;
        let t = format!("%v{}", self.tmp);
        let _ = writeln!(self.body, "  {t} = {}", instr.as_ref());
        t
    }

    fn emit(&mut self, instr: impl AsRef<str>) {
        let _ = writeln!(self.body, "  {}", instr.as_ref());
    }

    fn label(&mut self, what: &str) -> String {
        self.tmp += 1;
        format!("{what}.{}", self.tmp)
    }

    fn start(&mut self, label: &str) {
        let _ = writeln!(self.body, "{label}:");
    }
}

impl Module<'_> {
    /// Declare a function made up at run time of klc (an LLVM intrinsic of
    /// a type, milestone N), once.
    fn need_decl_owned(&mut self, d: String) {
        if !self.decls.iter().any(|x| *x == d) {
            self.decls.push(Box::leak(d.into_boxed_str()));
        }
    }
}

impl Module<'_> {
    /// How the target's C compiler passes a C function's parameters and
    /// result (cabi.rs).
    fn c_sig(&self, f: &Func) -> crate::cabi::Sig {
        let params: Vec<Type> = f.params.iter().map(|&p| f.locals[p].ty.clone()).collect();
        crate::cabi::classify(self.target, &params, &f.ret, &self.prog.defs())
    }

    /// The result and the parameters (types and attributes) of a C
    /// function's declaration or definition, as clang writes them.
    fn c_decl_parts(&self, f: &Func) -> (String, Vec<String>) {
        use crate::cabi::{Pass, Ret};
        let sig = self.c_sig(f);
        let mut params = Vec::new();
        let ret = match &sig.ret {
            Ret::Void => "void".to_string(),
            Ret::Scalar(ll, attr) => if attr.is_empty() { ll.clone() } else { format!("{attr} {ll}") },
            Ret::Direct(parts) => direct_ty(parts),
            Ret::Sret => {
                let (_, align) = crate::types::size_align(&f.ret, &self.prog.defs());
                params.push(format!("ptr sret({}) align {align}", self.llty(&f.ret)));
                "void".to_string()
            }
        };
        for (k, pass) in sig.params.iter().enumerate() {
            match pass {
                Pass::Scalar(ll, attr) => params.push(if attr.is_empty() { ll.clone() } else { format!("{ll} {attr}") }),
                Pass::Direct(parts) => params.extend(parts.iter().map(|(t, _)| t.clone())),
                Pass::Indirect(Some(align)) => params.push(format!("ptr byval({}) align {align}", self.llty(&f.locals[f.params[k]].ty))),
                Pass::Indirect(None) => params.push("ptr".to_string()),
            }
        }
        (ret, params)
    }

    /// The C function that an `export fn` is to C: `@NAME`, with C's
    /// calling convention, calling the Kl function (`@kl.NAME`, which Kl
    /// code calls directly).
    fn export_wrapper(&mut self, f: &Func) -> String {
        use crate::cabi::{Pass, Ret};
        let sig = self.c_sig(f);
        let (ret_ll, decl) = self.c_decl_parts(f);
        let sym = c_symbol(&f.name);
        let mut g = Gen { body: String::new(), tmp: 0 };
        let mut header: Vec<String> = Vec::new();
        let mut kl_args: Vec<String> = Vec::new();
        let mut d = decl.into_iter();
        // The Kl function's hidden result pointer.
        let kl_ret = if f.ret.is_aggregate() {
            match &sig.ret {
                Ret::Sret => {
                    header.push(format!("{} %sret", d.next().unwrap()));
                    Some("%sret".to_string())
                }
                _ => Some(g.val("alloca [2 x i64], align 8")),
            }
        } else {
            None
        };
        for (k, pass) in sig.params.iter().enumerate() {
            let ty = &f.locals[f.params[k]].ty;
            match pass {
                Pass::Scalar(..) => {
                    let n = format!("%p{k}");
                    header.push(format!("{} {n}", d.next().unwrap()));
                    kl_args.push(format!("{} {n}", self.llty(ty)));
                }
                Pass::Direct(parts) => {
                    // The parts into memory: the Kl function takes the
                    // struct by address (its own copy).
                    let tmp = g.val("alloca [2 x i64], align 8");
                    for (j, (pt, off)) in parts.iter().enumerate() {
                        let n = format!("%p{k}.{j}");
                        header.push(format!("{} {n}", d.next().unwrap()));
                        let at = g.val(format!("getelementptr i8, ptr {tmp}, i64 {off}"));
                        g.emit(format!("store {pt} {n}, ptr {at}"));
                    }
                    kl_args.push(format!("ptr {tmp}"));
                }
                Pass::Indirect(_) => {
                    // The callee's own copy (x86_64 byval), or one the
                    // caller made for it (KlaussCPU).
                    let n = format!("%p{k}");
                    header.push(format!("{} {n}", d.next().unwrap()));
                    kl_args.push(format!("ptr {n}"));
                }
            }
        }
        let callee = format!("@{}", func_sym(f));
        let mut ops: Vec<String> = Vec::new();
        if let Some(r) = &kl_ret {
            ops.push(format!("ptr {r}"));
        }
        ops.extend(kl_args);
        let ops = ops.join(", ");
        match (&sig.ret, &kl_ret) {
            (Ret::Void, _) => {
                g.emit(format!("call void {callee}({ops})"));
                g.emit("ret void");
            }
            (Ret::Scalar(ll, _), _) => {
                let r = g.val(format!("call {ll} {callee}({ops})"));
                g.emit(format!("ret {ll} {r}"));
            }
            (Ret::Sret, _) => {
                g.emit(format!("call void {callee}({ops})"));
                g.emit("ret void");
            }
            (Ret::Direct(parts), Some(tmp)) => {
                g.emit(format!("call void {callee}({ops})"));
                let tmp = tmp.clone();
                let v = load_direct(&mut g, parts, &tmp);
                g.emit(format!("ret {ret_ll} {v}"));
            }
            (Ret::Direct(_), None) => unreachable!("a struct result is an aggregate"),
        }
        let body = g.body;
        let dbg = match self.di.as_mut() {
            None => None,
            Some(di) => {
                // An artificial subprogram, so that the Kl function keeps
                // its lines when it is inlined here (as `main`).
                let params: Vec<Type> = f.params.iter().map(|&p| f.locals[p].ty.clone()).collect();
                let sp = di.subprogram(self.prog, self.src, f.span.lo, sym, sym, &params, &f.ret, false, true);
                let (_, line, col) = self.src.locate(f.span.lo);
                Some((sp, di.loc(line, col, sp)))
            }
        };
        let mut out = String::new();
        let (sp, body) = match dbg {
            None => (String::new(), body),
            Some((sp, loc)) => (format!(" !dbg !{sp}"), body.lines().map(|l| format!("{l}, !dbg !{loc}\n")).collect()),
        };
        let _ = write!(out, "define {ret_ll} @{sym}({}) #0{sp} {{\nentry:\n{body}}}\n\n", header.join(", "));
        out
    }

    /// The body of struct `id`'s LLVM type: `{ T1, T2 }` as always, `<{
    /// T1, T2 }>` for a packed one, and for an explicit one (milestone H,
    /// types.rs `LlLayouts`) `<{ T1, [k x i8], T2, ... }>` with every
    /// padding byte written.
    fn struct_body(&self, id: usize) -> String {
        let s = &self.prog.structs[id];
        let fields: Vec<String> = s.fields.iter().map(|(_, t)| self.llty(t)).collect();
        if s.packed == Some(1) {
            return format!("<{{ {} }}>", fields.join(", "));
        }
        if self.ll.structs[id].is_none() {
            return format!("{{ {} }}", fields.join(", "));
        }
        let d = self.prog.defs();
        let (elems, _) = crate::types::struct_elems(s, &d);
        // A struct with bitfields (milestone Q2): its ordinary fields only.
        let fields: Vec<String> = fields.into_iter().enumerate().filter(|(i, _)| s.bit_width(*i).is_none()).map(|(_, f)| f).collect();
        format!("<{{ {} }}>", self.explicit_parts(&elems, &fields))
    }

    /// The element list of an explicit record: each gap as `[k x i8]`, each
    /// field its type.
    fn explicit_parts(&self, elems: &[Option<u128>], fields: &[String]) -> String {
        let mut f = fields.iter();
        let parts: Vec<String> = elems.iter().map(|e| match e {
            Some(k) => format!("[{k} x i8]"),
            None => f.next().cloned().unwrap_or_default(),
        }).collect();
        parts.join(", ")
    }

    /// The LLVM element index of field `i` of struct `sid` (`i` itself
    /// unless the struct is explicit, milestone H).
    fn field_idx(&self, sid: usize, i: usize) -> usize {
        self.ll.structs[sid].as_ref().map_or(i, |m| m[i])
    }

    /// The field index in a struct type `t` (`Type::Struct`).
    fn field_idx_of(&self, t: &Type, i: usize) -> usize {
        match t {
            Type::Struct(sid) => self.field_idx(*sid, i),
            _ => i,
        }
    }

    /// The element index of a tagged union's payload: 1, or 2 in an
    /// explicit one (after the padding, milestone H).
    fn payload_idx(&self, eid: usize) -> u32 {
        if self.ll.enums[eid] { 2 } else { 1 }
    }

    /// An explicit tagged union's elements: (unused, (payload offset,
    /// size)).
    fn enum_explicit_layout(&self, eid: usize) -> ((), (u128, u128)) {
        let d = self.prog.defs();
        let e = &self.prog.enums[eid];
        let tag = e.tag.bits() as u128 / 8;
        let (_, palign) = e.payload_layout(&d);
        let off = tag.div_ceil(palign) * palign;
        let (size, _) = crate::types::size_align(&e.ty(eid), &d);
        ((), (off, size))
    }

    /// The element index of value `i` in a variant's payload of these
    /// values (`payload_ty_of`).
    fn payload_field_idx(&self, fields: &[Type], i: usize) -> usize {
        let d = self.prog.defs();
        if !crate::types::payload_explicit(fields, &d) {
            return i;
        }
        let offsets = crate::types::record_offsets(fields.iter(), &d);
        let (size, _) = crate::types::record_layout(fields.iter(), &d);
        crate::types::explicit_elems(fields.iter(), &offsets, size, &d).1[i]
    }

    /// `, align N` for an alloca or global of type `t` whose alignment
    /// LLVM wouldn't give it (an `#[repr(align(N))]` type, milestone H),
    /// else nothing.
    fn align_suffix(&self, t: &Type) -> String {
        let d = self.prog.defs();
        let (_, a) = crate::types::size_align(t, &d);
        if a > self.ll.align(t, &d) { format!(", align {a}") } else { String::new() }
    }

    fn llty(&self, t: &Type) -> String {
        match t {
            Type::Param(p) => unreachable!("a type parameter reached lowering: {:?}", self.prog.params.get(*p).map(|x| (&x.name, x.span))),
            // Never a value (milestone W): only behind a pointer.
            Type::Formatter => "i8".into(),
            Type::Int(i) => format!("i{}", i.bits()),
            Type::F64 => "double".into(),
            Type::Bool => "i1".into(),
            Type::Str | Type::Slice(..) => "{ ptr, i64 }".into(),
            // A trait object (milestone Y): the data's address, the vtable's.
            Type::DynPtr(..) => "{ ptr, ptr }".into(),
            Type::Erased(_) => unreachable!("an erased type is never a value"),
            Type::Dyn(_) | Type::String => DYN_TY.into(),
            Type::Ptr(..) | Type::Fn(..) => "ptr".into(),
            Type::Enum(id) => format!("i{}", self.prog.enums[*id].tag.bits()),
            Type::Tagged(id) => self.enum_names[*id].clone(),
            Type::Array(e, n) => format!("[{} x {}]", n, self.llty(e)),
            Type::Struct(id) => self.struct_names[*id].clone(),
            Type::Unit | Type::Never => "void".into(),
            Type::Error => unreachable!("type errors stop compilation before lowering"),
        }
    }

    /// The LLVM constant (without its type) of a folded global initial
    /// value (check.rs `fold_const`).
    fn const_val(&mut self, e: &hir::Expr) -> String {
        match &e.kind {
            H::Int(v) => const_int(e.ty.int().map_or(64, IntTy::bits), *v),
            H::Float(b) => const_f64(*b),
            H::Bool(b) => b.to_string(),
            H::Null if e.ty.is_aggregate() => "zeroinitializer".into(),
            H::Null => "null".into(),
            H::EmptyGrowable => "zeroinitializer".into(),
            H::FuncRef(id, _) => format!("@{}", func_sym(&self.prog.funcs[*id])),
            // An address as a raw pointer (milestone H).
            H::Cast(x) => format!("inttoptr (i64 {} to ptr)", self.const_val(x)),
            H::Str(bytes) => {
                let data = self.bytes(bytes);
                format!("{{ ptr {data}, i64 {} }}", bytes.len())
            }
            // A tagged union's variant without values (milestone O): its
            // tag and a zeroed payload.
            H::Variant(id, vi, _) if self.prog.enums[*id].tagged => {
                let en = &self.prog.enums[*id];
                let tag = en.variants[*vi].value as i64 as u64;
                if tag == 0 {
                    return "zeroinitializer".into();
                }
                let (size, align) = en.payload_layout(&self.prog.defs());
                if self.ll.enums[*id] {
                    let (_, (off, total)) = self.enum_explicit_layout(*id);
                    let tb = en.tag.bits() as u128 / 8;
                    return format!(
                        "<{{ i{} {}, [{} x i8] zeroinitializer, [{size} x i8] zeroinitializer, [{} x i8] zeroinitializer }}>",
                        en.tag.bits(),
                        const_int(en.tag.bits(), tag),
                        off - tb,
                        total - off - size
                    );
                }
                format!("{{ i{} {}, [{} x i{}] zeroinitializer }}", en.tag.bits(), const_int(en.tag.bits(), tag), size / align, align * 8)
            }
            H::Variant(id, vi, _) => {
                let en = &self.prog.enums[*id];
                const_int(en.tag.bits(), en.variants[*vi].value as i64 as u64)
            }
            H::ArrayLit(xs) if xs.is_empty() => "zeroinitializer".into(),
            H::ArrayLit(xs) => {
                let parts: Vec<String> = xs.iter().map(|x| format!("{} {}", self.llty(&x.ty), self.const_val(x))).collect();
                format!("[{}]", parts.join(", "))
            }
            H::ArrayRepeat(x, n) => {
                let v = self.const_val(x);
                if *n == 0 || matches!(v.as_str(), "0" | "false" | "null" | "zeroinitializer") {
                    return "zeroinitializer".into();
                }
                // Written out in one string (the same text as joining `n`
                // copies): a vector of `n` strings for `[1; 2^28]` asked
                // for 6 GB and aborted klc (KF1's built review).
                let part = format!("{} {v}", self.llty(&x.ty));
                let mut out = String::with_capacity((part.len() + 2).saturating_mul(*n as usize).saturating_add(2).min(1 << 30));
                out.push('[');
                for i in 0..*n {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&part);
                }
                out.push(']');
                out
            }
            H::StructLit(fields) => {
                let mut fs: Vec<&(usize, hir::Expr)> = fields.iter().collect();
                fs.sort_by_key(|(i, _)| *i);
                let parts: Vec<String> = fs.iter().map(|(_, x)| format!("{} {}", self.llty(&x.ty), self.const_val(x))).collect();
                let Type::Struct(sid) = e.ty else { return format!("{{ {} }}", parts.join(", ")) };
                // A union or a struct with bitfields (milestone Q2).
                if self.prog.structs[sid].c_laid() {
                    return self.c_laid_const(sid, fields);
                }
                // Milestone H: a packed struct's constant is packed too, and
                // an explicit one's has its padding written (zeroes).
                if self.prog.structs[sid].packed == Some(1) {
                    return format!("<{{ {} }}>", parts.join(", "));
                }
                if self.ll.structs[sid].is_some() {
                    let d = self.prog.defs();
                    let def = &self.prog.structs[sid];
                    let offsets = crate::types::field_offsets(def, &d);
                    let (elems, _) = crate::types::explicit_elems(def.fields.iter().map(|(_, t)| t), &offsets, crate::types::struct_layout(def, &d).0, &d);
                    let zeros: Vec<String> = elems.iter().filter_map(|e| e.map(|k| format!("[{k} x i8] zeroinitializer"))).collect();
                    let mut z = zeros.into_iter();
                    let mut p = parts.into_iter();
                    let all: Vec<String> = elems.iter().map(|e| if e.is_some() { z.next().unwrap() } else { p.next().unwrap() }).collect();
                    return format!("<{{ {} }}>", all.join(", "));
                }
                format!("{{ {} }}", parts.join(", "))
            }
            _ => unreachable!("global initial values are folded constants"),
        }
    }

    /// The size in bytes of a value of type `t` when its bytes are all
    /// there is to compare: integers, C-like enums, pointers and function
    /// values (by address), and arrays and structs of them without
    /// padding. None for the rest: bools (an `i1` in memory may have any
    /// upper bits), padding, the contents behind slices and strings, and a
    /// tagged union's unused payload bytes.
    fn memcmp_size(&self, t: &Type) -> Option<u128> {
        // The program's `eq` runs (milestone W): no shortcut.
        if self.has_user_eq(t) {
            return None;
        }
        let d = self.prog.defs();
        match t {
            Type::Int(_) | Type::Enum(_) | Type::Ptr(..) | Type::Fn(..) => Some(crate::types::size_align(t, &d).0),
            // (Checked: a type only written behind a pointer or slice was
            // never refused for its size, and `[2^60][2^60][2^60]u8`
            // overflowed here, a debug klc's panic, KF1. None compares
            // element by element.)
            Type::Array(e, n) => self.memcmp_size(e).and_then(|s| s.checked_mul(*n as u128)).filter(|&p| p <= crate::types::MAX_SIZE),
            // A union or bitfield struct (milestone Q2) isn't all bytes.
            Type::Struct(id) if self.prog.structs[*id].c_laid() => None,
            // (Each struct once: nested instances, the review's m5.)
            Type::Struct(id) => {
                if let Some(&v) = self.memcmp_sizes.borrow().get(id) {
                    return v;
                }
                let fields = &self.prog.structs[*id].fields;
                let v = fields.iter().map(|(_, f)| self.memcmp_size(f)).sum::<Option<u128>>().and_then(|sum| (sum == crate::types::size_align(t, &d).0).then_some(sum));
                self.memcmp_sizes.borrow_mut().insert(*id, v);
                v
            }
            _ => None,
        }
    }

    /// The comparison function of `kind`, generated later.
    fn eq_fn(&mut self, kind: EqKind) -> String {
        // `const` makes no difference to the code.
        let key = match &kind {
            EqKind::Rec(t) => format!("Rec({:?})", t.erase_const()),
            EqKind::Seq(t) => format!("Seq({:?})", t.erase_const()),
            EqKind::Ord(t) => format!("Ord({:?})", t.erase_const()),
            EqKind::Cmp(t, false) => format!("Cmp({:?})", t.erase_const()),
            EqKind::Cmp(t, true) => format!("Cmp({:?}, total)", t.erase_const()),
        };
        if let Some(n) = self.eq_fns.get(&key) {
            return n.clone();
        }
        let what = if matches!(kind, EqKind::Ord(_)) { "ord" } else { "eq" };
        let name = format!("@kl.{what}.{}", self.eq_fns.len());
        self.eq_fns.insert(key, name.clone());
        self.eq_todo.push((kind, name.clone()));
        name
    }

    /// An i1 that is true when the values of type `t` at `pa` and `pb` are
    /// equal. In a checked build the comparison functions also take `loc`,
    /// the location of the `==` for a panic.
    fn gen_cmp(&mut self, g: &mut Gen, t: &Type, pa: &str, pb: &str, loc: &str) -> String {
        let lp = if self.checked { format!(", ptr {loc}") } else { String::new() };
        let seq = |ty: &Type| match ty {
            Type::Str | Type::Slice(..) => Some("{ ptr, i64 }"),
            Type::Dyn(_) | Type::String => Some(DYN_TY),
            _ => None,
        };
        // The program's own `eq` (milestone W).
        if let Some(f) = self.user_fn(crate::types::TraitId::PartialEq, "eq", t) {
            return g.val(format!("call i1 {f}(ptr {pa}, ptr {pb})"));
        }
        match t {
            // `Ok(())` (milestone S): one value, always equal.
            Type::Unit => "true".into(),
            Type::Int(_) | Type::Bool | Type::Enum(_) | Type::Ptr(..) | Type::Fn(..) => {
                let ll = self.llty(t);
                let a = g.val(format!("load {ll}, ptr {pa}"));
                let b = g.val(format!("load {ll}, ptr {pb}"));
                g.val(format!("icmp eq {ll} {a}, {b}"))
            }
            // Trait objects (milestone Y, YD14): their data addresses.
            Type::DynPtr(..) => {
                let a = g.val(format!("load ptr, ptr {pa}"));
                let b = g.val(format!("load ptr, ptr {pb}"));
                g.val(format!("icmp eq ptr {a}, {b}"))
            }
            // IEEE (milestone N): a struct holding a NaN isn't equal to
            // itself, and 0.0 equals -0.0, so never memcmp.
            Type::F64 => {
                let a = g.val(format!("load double, ptr {pa}"));
                let b = g.val(format!("load double, ptr {pb}"));
                g.val(format!("fcmp oeq double {a}, {b}"))
            }
            _ if self.memcmp_size(t).is_some() => {
                let size = self.memcmp_size(t).unwrap();
                if size == 0 {
                    return "true".into();
                }
                let r = g.val(format!("call i32 @memcmp(ptr {pa}, ptr {pb}, i64 {size})"));
                g.val(format!("icmp eq i32 {r}, 0"))
            }
            Type::Struct(_) | Type::Tagged(_) => {
                let f = self.eq_fn(EqKind::Rec(t.clone()));
                g.val(format!("call i1 {f}(ptr {pa}, ptr {pb}{lp})"))
            }
            Type::Array(e, n) => {
                let f = self.eq_fn(EqKind::Seq((**e).clone()));
                g.val(format!("call i1 {f}(ptr {pa}, i64 {n}, ptr {pb}, i64 {n}{lp})"))
            }
            _ => {
                let hty = seq(t).expect("a comparable type");
                let hdr = |p: &str, g: &mut Gen| {
                    let dp = g.val(format!("getelementptr inbounds {hty}, ptr {p}, i32 0, i32 0"));
                    let d = g.val(format!("load ptr, ptr {dp}"));
                    let lp = g.val(format!("getelementptr inbounds {hty}, ptr {p}, i32 0, i32 1"));
                    let l = g.val(format!("load i64, ptr {lp}"));
                    (d, l)
                };
                let (da, la) = hdr(pa, g);
                let (db, lb) = hdr(pb, g);
                let f = self.eq_fn(EqKind::Seq(t.elem().unwrap()));
                g.val(format!("call i1 {f}(ptr {da}, i64 {la}, ptr {db}, i64 {lb}{lp})"))
            }
        }
    }

    /// The field pointers `ps` of a field of type `ft` of struct `sid` in a
    /// generated function: unchanged, or for a field of a packed struct
    /// that may be misaligned, aligned copies of the fields (milestone H).
    fn aligned_copies<const N: usize>(&mut self, g: &mut Gen, sid: usize, ft: &Type, ps: [String; N]) -> [String; N] {
        let d = self.prog.defs();
        let (size, align) = crate::types::size_align(ft, &d);
        if self.prog.structs[sid].packed.is_none_or(|n| align <= n) {
            return ps;
        }
        let ll = self.llty(ft);
        ps.map(|p| {
            let t = g.val(format!("alloca {ll}"));
            g.emit(format!("call void @llvm.memcpy.p0.p0.i64(ptr {t}, ptr {p}, i64 {size}, i1 false)"));
            t
        })
    }

    /// Generate the comparison function `name` of `kind`.
    fn eq_helper(&mut self, kind: EqKind, name: &str) {
        if let EqKind::Ord(e) = &kind {
            return self.ord_helper(e, name);
        }
        if let EqKind::Cmp(t, total) = &kind {
            return self.cmp_helper(t, *total, name);
        }
        let mut g = Gen { body: String::new(), tmp: 0 };
        let lp = if self.checked { ", ptr %loc" } else { "" };
        let header = match &kind {
            EqKind::Rec(_) => format!("define internal i1 {name}(ptr %a, ptr %b{lp}) #0 {{\nentry:\n"),
            EqKind::Seq(_) => format!("define internal i1 {name}(ptr %a, i64 %na, ptr %b, i64 %nb{lp}) #0 {{\nentry:\n"),
            EqKind::Ord(_) | EqKind::Cmp(..) => unreachable!("ord_helper"),
        };
        match &kind {
            EqKind::Rec(t @ Type::Struct(id)) => {
                // Field by field, in order, stopping at the first that differs.
                let st = self.llty(t);
                let fields: Vec<Type> = self.prog.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect();
                // A packed struct's fields may be misaligned (milestone H):
                // each is compared through aligned copies, made first.
                // (Other structs keep the code they always had.)
                let packed = self.prog.structs[*id].packed.is_some();
                let mut at = Vec::new();
                for (i, ft) in fields.iter().enumerate().filter(|_| packed) {
                    let fi = self.field_idx_of(t, i);
                    let pa = g.val(format!("getelementptr inbounds {st}, ptr %a, i32 0, i32 {fi}"));
                    let pb = g.val(format!("getelementptr inbounds {st}, ptr %b, i32 0, i32 {fi}"));
                    at.push(self.aligned_copies(&mut g, *id, ft, [pa, pb]));
                }
                for (i, ft) in fields.iter().enumerate() {
                    // A bitfield (milestone Q2): its values.
                    if let Some(acc) = self.bit_access(t, i, false) {
                        let a = cdata::bit_read(&acc, "%a", false, &mut |x| g.val(x));
                        let b = cdata::bit_read(&acc, "%b", false, &mut |x| g.val(x));
                        let ll = self.llty(ft);
                        let c = g.val(format!("icmp eq {ll} {a}, {b}"));
                        let next = g.label("field");
                        g.emit(format!("br i1 {c}, label %{next}, label %no"));
                        g.start(&next);
                        continue;
                    }
                    let [pa, pb] = if packed {
                        at[i].clone()
                    } else {
                        let fi = self.field_idx_of(t, i);
                        let pa = g.val(format!("getelementptr inbounds {st}, ptr %a, i32 0, i32 {fi}"));
                        let pb = g.val(format!("getelementptr inbounds {st}, ptr %b, i32 0, i32 {fi}"));
                        [pa, pb]
                    };
                    let c = self.gen_cmp(&mut g, ft, &pa, &pb, "%loc");
                    let next = g.label("field");
                    g.emit(format!("br i1 {c}, label %{next}, label %no"));
                    g.start(&next);
                }
                g.emit("ret i1 true");
            }
            EqKind::Rec(t @ Type::Tagged(id)) => {
                // The same variant, and its values equal. A tag that is no
                // variant's (zeroed memory) has no values: equal.
                let ell = self.llty(t);
                let bits = self.prog.enums[*id].tag.bits();
                let tpa = g.val(format!("getelementptr inbounds {ell}, ptr %a, i32 0, i32 0"));
                let ta = g.val(format!("load i{bits}, ptr {tpa}"));
                let tpb = g.val(format!("getelementptr inbounds {ell}, ptr %b, i32 0, i32 0"));
                let tb = g.val(format!("load i{bits}, ptr {tpb}"));
                let same = g.val(format!("icmp eq i{bits} {ta}, {tb}"));
                g.emit(format!("br i1 {same}, label %tag.same, label %no"));
                g.start("tag.same");
                let pi = self.payload_idx(*id);
                let pa = g.val(format!("getelementptr inbounds {ell}, ptr %a, i32 0, i32 {pi}"));
                let pb = g.val(format!("getelementptr inbounds {ell}, ptr %b, i32 0, i32 {pi}"));
                let variants: Vec<(u64, Vec<Type>)> =
                    self.prog.enums[*id].variants.iter().map(|v| (v.value as i64 as u64, v.fields.clone())).filter(|(_, f)| !f.is_empty()).collect();
                let cases: Vec<String> = (0..variants.len()).map(|k| format!("i{bits} {}, label %variant.{k}", const_int(bits, variants[k].0))).collect();
                g.emit(format!("switch i{bits} {ta}, label %yes [ {} ]", cases.join(" ")));
                for (k, (_, fields)) in variants.iter().enumerate() {
                    g.start(&format!("variant.{k}"));
                    let vty = self.payload_ty_of(fields);
                    for (i, ft) in fields.iter().enumerate() {
                        let fi = self.payload_field_idx(fields, i);
                        let fa = g.val(format!("getelementptr inbounds {vty}, ptr {pa}, i32 0, i32 {fi}"));
                        let fb = g.val(format!("getelementptr inbounds {vty}, ptr {pb}, i32 0, i32 {fi}"));
                        let c = self.gen_cmp(&mut g, ft, &fa, &fb, "%loc");
                        let next = g.label("value");
                        g.emit(format!("br i1 {c}, label %{next}, label %no"));
                        g.start(&next);
                    }
                    g.emit("br label %yes");
                }
                g.start("yes");
                g.emit("ret i1 true");
            }
            EqKind::Seq(e) => {
                // Equal lengths, then the elements: one memcmp when their
                // bytes are all there is, else one by one.
                let ell = self.llty(e);
                let same = g.val("icmp eq i64 %na, %nb");
                g.emit(format!("br i1 {same}, label %len.same, label %no"));
                g.start("len.same");
                // Empty (the pointers may be null, which memcmp mustn't
                // get), or the very same elements. Not for elements
                // holding an f64 (milestone N's review): a NaN isn't equal
                // to itself, so `a == a` compares them.
                let empty = g.val("icmp eq i64 %na, 0");
                let d = self.prog.defs();
                if crate::types::compares_f64(e, &d) || self.has_user_eq(e) {
                    g.emit(format!("br i1 {empty}, label %yes, label %elems"));
                } else {
                    let alias = g.val("icmp eq ptr %a, %b");
                    let trivial = g.val(format!("or i1 {empty}, {alias}"));
                    g.emit(format!("br i1 {trivial}, label %yes, label %elems"));
                }
                g.start("elems");
                if self.checked {
                    // Both sequences are read whole (they have the same
                    // length here): check them first.
                    let sp = g.val("call ptr @llvm.stacksave.p0()");
                    let end = g.val(format!("getelementptr {ell}, ptr null, i64 1"));
                    let size = g.val(format!("ptrtoint ptr {end} to i64"));
                    let n = g.val(format!("mul i64 %na, {size}"));
                    g.emit(format!("call void @kl.rt.check(ptr %a, i64 {n}, ptr {sp}, ptr %loc)"));
                    g.emit(format!("call void @kl.rt.check(ptr %b, i64 {n}, ptr {sp}, ptr %loc)"));
                }
                if self.memcmp_size(e).is_some() {
                    let end = g.val(format!("getelementptr {ell}, ptr null, i64 1"));
                    let size = g.val(format!("ptrtoint ptr {end} to i64"));
                    let n = g.val(format!("mul i64 %na, {size}"));
                    let r = g.val(format!("call i32 @memcmp(ptr %a, ptr %b, i64 {n})"));
                    let eq = g.val(format!("icmp eq i32 {r}, 0"));
                    g.emit(format!("ret i1 {eq}"));
                } else {
                    g.emit("br label %loop");
                    g.start("loop");
                    g.emit("%i = phi i64 [ 0, %elems ], [ %i.next, %next ]");
                    let pa = g.val(format!("getelementptr inbounds {ell}, ptr %a, i64 %i"));
                    let pb = g.val(format!("getelementptr inbounds {ell}, ptr %b, i64 %i"));
                    let c = self.gen_cmp(&mut g, e, &pa, &pb, "%loc");
                    g.emit(format!("br i1 {c}, label %next, label %no"));
                    g.start("next");
                    g.emit("%i.next = add i64 %i, 1");
                    let done = g.val("icmp eq i64 %i.next, %na");
                    g.emit(format!("br i1 {done}, label %yes, label %loop"));
                }
                g.start("yes");
                g.emit("ret i1 true");
            }
            EqKind::Rec(t) => unreachable!("no comparison function for {t:?}"),
            EqKind::Ord(_) | EqKind::Cmp(..) => unreachable!("ord_helper"),
        }
        g.start("no");
        g.emit("ret i1 false");
        let _ = write!(self.helpers, "{header}{}}}\n\n", g.body);
    }

    /// Generate the ordering function `name` for sequences of integers of
    /// type `e` (`EqKind::Ord`): the first element that differs decides
    /// (bytes unsigned, as memcmp), else the shorter is the smaller.
    fn ord_helper(&mut self, e: &Type, name: &str) {
        let mut g = Gen { body: String::new(), tmp: 0 };
        let lp = if self.checked { ", ptr %loc" } else { "" };
        let header = format!("define internal i32 {name}(ptr %a, i64 %na, ptr %b, i64 %nb{lp}) #0 {{\nentry:\n");
        let ell = self.llty(e);
        let it = e.int().expect("integer elements");
        let shorter = g.val("icmp ult i64 %na, %nb");
        g.emit(format!("%n = select i1 {shorter}, i64 %na, i64 %nb"));
        // Nothing to compare (the pointers may be null, which memcmp
        // mustn't get).
        let none = g.val("icmp eq i64 %n, 0");
        g.emit(format!("br i1 {none}, label %len, label %elems"));
        g.start("elems");
        if self.checked {
            // Both are read up to the shorter length: check them first.
            let sp = g.val("call ptr @llvm.stacksave.p0()");
            let end = g.val(format!("getelementptr {ell}, ptr null, i64 1"));
            let size = g.val(format!("ptrtoint ptr {end} to i64"));
            let n = g.val(format!("mul i64 %n, {size}"));
            g.emit(format!("call void @kl.rt.check(ptr %a, i64 {n}, ptr {sp}, ptr %loc)"));
            g.emit(format!("call void @kl.rt.check(ptr %b, i64 {n}, ptr {sp}, ptr %loc)"));
        }
        if it == IntTy::U8 {
            let r = g.val("call i32 @memcmp(ptr %a, ptr %b, i64 %n)");
            let same = g.val(format!("icmp eq i32 {r}, 0"));
            g.emit(format!("br i1 {same}, label %len, label %diff"));
            g.start("diff");
            let neg = g.val(format!("icmp slt i32 {r}, 0"));
            let v = g.val(format!("select i1 {neg}, i32 -1, i32 1"));
            g.emit(format!("ret i32 {v}"));
        } else {
            g.emit("br label %loop");
            g.start("loop");
            g.emit("%i = phi i64 [ 0, %elems ], [ %i.next, %next ]");
            let pa = g.val(format!("getelementptr inbounds {ell}, ptr %a, i64 %i"));
            let pb = g.val(format!("getelementptr inbounds {ell}, ptr %b, i64 %i"));
            g.emit(format!("%x = load {ell}, ptr {pa}"));
            g.emit(format!("%y = load {ell}, ptr {pb}"));
            let same = g.val(format!("icmp eq {ell} %x, %y"));
            g.emit(format!("br i1 {same}, label %next, label %diff"));
            g.start("diff");
            let less = g.val(format!("icmp {} {ell} %x, %y", if it.signed() { "slt" } else { "ult" }));
            let v = g.val(format!("select i1 {less}, i32 -1, i32 1"));
            g.emit(format!("ret i32 {v}"));
            g.start("next");
            g.emit("%i.next = add i64 %i, 1");
            let done = g.val("icmp eq i64 %i.next, %n");
            g.emit(format!("br i1 {done}, label %len, label %loop"));
        }
        g.start("len");
        let lt = g.val("icmp ult i64 %na, %nb");
        let gt = g.val("icmp ugt i64 %na, %nb");
        let one = g.val(format!("select i1 {gt}, i32 1, i32 0"));
        let v = g.val(format!("select i1 {lt}, i32 -1, i32 {one}"));
        g.emit(format!("ret i32 {v}"));
        let _ = write!(self.helpers, "{header}{}}}\n\n", g.body);
    }

    /// The function that makes the value of type `t` at its first argument
    /// a deep copy: given a bitwise copy of a value, it replaces each owner
    /// in it (box, box [], [dyn], String) with a copy of what it owns.
    /// `void (ptr p, ptr loc)`.
    fn clone_fn(&mut self, t: &Type) -> String {
        let key = format!("{:?}", t.erase_const());
        if let Some(n) = self.clone_fns.get(&key) {
            return n.clone();
        }
        let name = format!("@kl.clone.{}", self.clone_fns.len());
        self.clone_fns.insert(key, name.clone());
        self.clone_todo.push((t.clone(), name.clone()));
        name
    }

    /// A call of the heap for `n` elements of type `e`, each `size` bytes
    /// (zeroed): `kl_alloc`, or for a type aligned beyond 8 (milestone
    /// Q2) `kl_alloc_aligned`, declared then.
    fn heap_alloc(&mut self, g: &mut Gen, e: &Type, n: &str, size: &str, loc: &str) -> String {
        let (_, a) = crate::types::size_align(e, &self.prog.defs());
        if a <= 8 {
            return g.val(format!("call ptr @kl_alloc(i64 {n}, i64 {size}, ptr {loc})"));
        }
        if !self.decls.contains(&ALLOC_ALIGNED_DECL) {
            self.decls.push(ALLOC_ALIGNED_DECL);
        }
        g.val(format!("call ptr @kl_alloc_aligned(i64 {n}, i64 {size}, i64 {a}, ptr {loc})"))
    }

    /// Generate the copying function `name` for type `t` (`clone_fn`).
    fn clone_helper(&mut self, t: &Type, name: &str) {
        let mut g = Gen { body: String::new(), tmp: 0 };
        // The program's own `clone` (milestone W): it makes the copy from
        // the bitwise one at `%p`, which then holds the result.
        if let Some(f) = self.user_fn(crate::types::TraitId::Clone, "clone", t) {
            let ll = self.llty(t);
            if t.is_aggregate() {
                g.emit(format!("%r = alloca {ll}"));
                g.emit(format!("call void {f}(ptr %r, ptr %p)"));
                let end = g.val(format!("getelementptr {ll}, ptr null, i64 1"));
                let size = g.val(format!("ptrtoint ptr {end} to i64"));
                g.emit(format!("call void @llvm.memcpy.p0.p0.i64(ptr %p, ptr %r, i64 {size}, i1 false)"));
            } else {
                let v = g.val(format!("call {ll} {f}(ptr %p)"));
                g.emit(format!("store {ll} {v}, ptr %p"));
            }
            let _ = write!(self.helpers, "define internal void {name}(ptr %p, ptr %loc) #0 {{\nentry:\n{}  ret void\n}}\n\n", g.body);
            return;
        }
        // A type with a `Drop` is `Clone` only by its own `impl` (the
        // review's M-1): the checker refused copying its bytes.
        if crate::types::has_drop(t, &self.prog.defs()) {
            unreachable!("klc bug: a byte copy of {}, which has a `Drop` and no recorded `clone`", crate::types::type_name(t, self.prog.defs(), crate::types::Form::Shown));
        }
        let defs = self.prog.defs();
        let owns = |t: &Type| crate::types::owns(t, &defs);
        let size_of = |g: &mut Gen, ll: &str| {
            let end = g.val(format!("getelementptr {ll}, ptr null, i64 1"));
            g.val(format!("ptrtoint ptr {end} to i64"))
        };
        let checked = self.checked;
        let check = |g: &mut Gen, p: &str, n: &str| {
            if checked {
                let sp = g.val("call ptr @llvm.stacksave.p0()");
                g.emit(format!("call void @kl.rt.check(ptr {p}, i64 {n}, ptr {sp}, ptr %loc)"));
            }
        };
        match t {
            Type::Ptr(e, _) => {
                let ell = self.llty(e);
                let src = g.val("load ptr, ptr %p");
                let null = g.val(format!("icmp eq ptr {src}, null"));
                g.emit(format!("br i1 {null}, label %done, label %copy"));
                g.start("copy");
                let size = size_of(&mut g, &ell);
                check(&mut g, &src, &size);
                let q = self.heap_alloc(&mut g, e, "1", &size, "%loc");
                g.emit(format!("call void @llvm.memcpy.p0.p0.i64(ptr {q}, ptr {src}, i64 {size}, i1 false)"));
                if owns(e) {
                    let f = self.clone_fn(e);
                    g.emit(format!("call void {f}(ptr {q}, ptr %loc)"));
                }
                g.emit(format!("store ptr {q}, ptr %p"));
                g.emit("br label %done");
            }
            Type::Slice(..) | Type::Dyn(_) | Type::String => {
                let hty = if t.is_growable() { DYN_TY } else { "{ ptr, i64 }" };
                let e = t.elem().unwrap();
                let ell = self.llty(&e);
                let dp = g.val(format!("getelementptr inbounds {hty}, ptr %p, i32 0, i32 0"));
                let src = g.val(format!("load ptr, ptr {dp}"));
                let lp = g.val(format!("getelementptr inbounds {hty}, ptr %p, i32 0, i32 1"));
                let n = g.val(format!("load i64, ptr {lp}"));
                let null = g.val(format!("icmp eq ptr {src}, null"));
                g.emit(format!("br i1 {null}, label %done, label %copy"));
                g.start("copy");
                let size = size_of(&mut g, &ell);
                let bytes = g.val(format!("mul i64 {n}, {size}"));
                check(&mut g, &src, &bytes);
                let q = self.heap_alloc(&mut g, &e, &n, &size, "%loc");
                g.emit(format!("call void @llvm.memcpy.p0.p0.i64(ptr {q}, ptr {src}, i64 {bytes}, i1 false)"));
                g.emit(format!("store ptr {q}, ptr {dp}"));
                if t.is_growable() {
                    let cp = g.val(format!("getelementptr inbounds {hty}, ptr %p, i32 0, i32 2"));
                    g.emit(format!("store i64 {n}, ptr {cp}"));
                }
                if owns(&e) {
                    let f = self.clone_fn(&e);
                    let empty = g.val(format!("icmp eq i64 {n}, 0"));
                    g.emit(format!("br i1 {empty}, label %done, label %loop"));
                    g.start("loop");
                    g.emit("%i = phi i64 [ 0, %copy ], [ %i.next, %loop ]");
                    let ep = g.val(format!("getelementptr inbounds {ell}, ptr {q}, i64 %i"));
                    g.emit(format!("call void {f}(ptr {ep}, ptr %loc)"));
                    g.emit("%i.next = add i64 %i, 1");
                    let end = g.val(format!("icmp eq i64 %i.next, {n}"));
                    g.emit(format!("br i1 {end}, label %done, label %loop"));
                } else {
                    g.emit("br label %done");
                }
            }
            Type::Array(e, n) => {
                let ell = self.llty(e);
                let f = self.clone_fn(e);
                g.emit("br label %loop");
                g.start("loop");
                g.emit("%i = phi i64 [ 0, %entry ], [ %i.next, %loop ]");
                let ep = g.val(format!("getelementptr inbounds {ell}, ptr %p, i64 %i"));
                g.emit(format!("call void {f}(ptr {ep}, ptr %loc)"));
                g.emit("%i.next = add i64 %i, 1");
                let end = g.val(format!("icmp eq i64 %i.next, {n}"));
                g.emit(format!("br i1 {end}, label %done, label %loop"));
            }
            Type::Struct(id) => {
                let st = self.llty(t);
                let fields: Vec<Type> = self.prog.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect();
                for (i, ft) in fields.iter().enumerate().filter(|(_, ft)| owns(ft)) {
                    let fi = self.field_idx_of(t, i);
                    let fp = g.val(format!("getelementptr inbounds {st}, ptr %p, i32 0, i32 {fi}"));
                    let f = self.clone_fn(ft);
                    g.emit(format!("call void {f}(ptr {fp}, ptr %loc)"));
                }
                g.emit("br label %done");
            }
            Type::Tagged(id) => {
                let ell = self.llty(t);
                let bits = self.prog.enums[*id].tag.bits();
                let tp = g.val(format!("getelementptr inbounds {ell}, ptr %p, i32 0, i32 0"));
                let tag = g.val(format!("load i{bits}, ptr {tp}"));
                let pi = self.payload_idx(*id);
                let pp = g.val(format!("getelementptr inbounds {ell}, ptr %p, i32 0, i32 {pi}"));
                let variants: Vec<(u64, Vec<Type>)> =
                    self.prog.enums[*id].variants.iter().map(|v| (v.value as i64 as u64, v.fields.clone())).filter(|(_, f)| f.iter().any(owns)).collect();
                let cases: Vec<String> = (0..variants.len()).map(|k| format!("i{bits} {}, label %variant.{k}", const_int(bits, variants[k].0))).collect();
                g.emit(format!("switch i{bits} {tag}, label %done [ {} ]", cases.join(" ")));
                for (k, (_, fields)) in variants.iter().enumerate() {
                    g.start(&format!("variant.{k}"));
                    let vty = self.payload_ty_of(fields);
                    for (i, ft) in fields.iter().enumerate().filter(|(_, ft)| owns(ft)) {
                        let fi = self.payload_field_idx(fields, i);
                        let fp = g.val(format!("getelementptr inbounds {vty}, ptr {pp}, i32 0, i32 {fi}"));
                        let f = self.clone_fn(ft);
                        g.emit(format!("call void {f}(ptr {fp}, ptr %loc)"));
                    }
                    g.emit("br label %done");
                }
            }
            _ => g.emit("br label %done"),
        }
        g.start("done");
        g.emit("ret void");
        let _ = write!(self.helpers, "define internal void {name}(ptr %p, ptr %loc) #0 {{\nentry:\n{}}}\n\n", g.body);
    }

    /// The LLVM type of a variant's values in the payload area.
    fn payload_ty_of(&self, fields: &[Type]) -> String {
        // `Ok(())` (milestone S): `()` takes no room.
        let fs: Vec<String> = fields.iter().map(|t| if *t == Type::Unit { "{}".to_string() } else { self.llty(t) }).collect();
        let d = self.prog.defs();
        if crate::types::payload_explicit(fields, &d) {
            let offsets = crate::types::record_offsets(fields.iter(), &d);
            let (size, _) = crate::types::record_layout(fields.iter(), &d);
            let (elems, _) = crate::types::explicit_elems(fields.iter(), &offsets, size, &d);
            return format!("<{{ {} }}>", self.explicit_parts(&elems, &fs));
        }
        format!("{{ {} }}", fs.join(", "))
    }

    /// A private constant holding `bytes`; returns its name.
    fn bytes(&mut self, bytes: &[u8]) -> String {
        if let Some(name) = self.strings.get(bytes) {
            return name.clone();
        }
        let name = format!("@.str.{}", self.strings.len());
        let _ = writeln!(
            self.globals,
            "{} = private unnamed_addr constant [{} x i8] c\"{}\", align 1",
            name,
            bytes.len(),
            escape_bytes(bytes)
        );
        self.strings.insert(bytes.to_vec(), name.clone());
        name
    }

    /// A `str` value for a literal: a constant `{ ptr, i64 }` in rodata.
    fn str_value(&mut self, bytes: &[u8]) -> String {
        if let Some(name) = self.str_values.get(bytes) {
            return name.clone();
        }
        let data = self.bytes(bytes);
        let name = format!("@.strv.{}", self.str_values.len());
        self.str_values.insert(bytes.to_vec(), name.clone());
        let _ = writeln!(
            self.globals,
            "{} = private unnamed_addr constant {{ ptr, i64 }} {{ ptr {}, i64 {} }}",
            name,
            data,
            bytes.len()
        );
        name
    }

    /// The panic location constant for a span.
    fn loc(&mut self, span: Span) -> String {
        let (file, line, col) = self.src.locate(span.lo);
        let key = (file.base, line, col);
        if let Some(n) = self.locs.get(&key) {
            return n.clone();
        }
        let path = file.path.clone();
        let file = self.bytes(path.as_bytes());
        let name = format!("@.loc.{}", self.locs.len());
        let _ = writeln!(
            self.globals,
            "{} = private unnamed_addr constant {{ ptr, i64, i64, i64 }} {{ ptr {}, i64 {}, i64 {}, i64 {} }}",
            name,
            file,
            path.len(),
            line,
            col
        );
        self.locs.insert(key, name.clone());
        name
    }
}

/// An integer constant of `bits` bits whose bit pattern (in 64 bits) is
/// `v`, printed sign-extended from its width, which LLVM accepts for every
/// type (`i8 -1`, not `i8 255`).
/// An f64 constant in LLVM's exact form, its bits in hex (milestone N).
fn const_f64(bits: u64) -> String {
    format!("0x{bits:016X}")
}

fn const_int(bits: u32, v: u64) -> String {
    let shift = 64 - bits;
    (((v << shift) as i64) >> shift).to_string()
}

fn escape_bytes(bytes: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        if (0x20..0x7f).contains(&b) && b != b'"' && b != b'\\' {
            s.push(b as char);
        } else {
            let _ = write!(s, "\\{b:02X}");
        }
    }
    s
}

fn escape_name(s: &str) -> String {
    escape_bytes(s.as_bytes())
}

/// Replace the value name `from` (`%v1`) in `s` by `to`, but not where it
/// is the start of a longer name (`%v12`).
fn replace_name(s: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(from) {
        let after = &rest[i + from.len()..];
        out.push_str(&rest[..i]);
        if after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '.' || c == '_') {
            out.push_str(from);
        } else {
            out.push_str(to);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Does evaluating `e` leave every variable as it was (no calls, no
/// assignments)? Then an operand evaluated before it needn't be copied.
fn pure(e: &hir::Expr) -> bool {
    match &e.kind {
        H::Int(_) | H::Float(_) | H::Bool(_) | H::Str(_) | H::Local(_) | H::Global(_) | H::Null | H::FuncRef(..) | H::EmptyGrowable => true,
        H::Field(x, _) | H::Len(x) | H::Cap(x) | H::Unary(_, x) | H::Cast(x) | H::Retype(x) => pure(x),
        H::Index(a, b) | H::Binary(_, a, b) => pure(a) && pure(b),
        H::ArrayLit(xs) => xs.iter().all(pure),
        H::StructLit(fs) => fs.iter().all(|(_, x)| pure(x)),
        _ => false,
    }
}

/// Is `e` a place, whose value in the generated code is its storage?
fn is_place(e: &hir::Expr) -> bool {
    matches!(crate::borrow::strip(e).kind, H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_))
}

/// The value of an expression in the generated code.
#[derive(Clone, Debug)]
enum Val {
    /// An SSA operand of a scalar type (`%t3`, `42`, `true`).
    S(String),
    /// The address of an aggregate. It may be the variable itself, so a
    /// consumer that keeps the value copies it right away.
    M(String),
    /// No value: unit, or the code after it is unreachable.
    None,
}

impl Val {
    fn s(self) -> String {
        match self {
            Val::S(s) => s,
            // Only reachable after diverging code: any operand will do.
            Val::None => "poison".into(),
            Val::M(_) => panic!("aggregate used as a scalar"),
        }
    }

    fn m(self) -> String {
        match self {
            Val::M(s) => s,
            Val::None => "poison".into(),
            Val::S(_) => panic!("scalar used as an aggregate"),
        }
    }
}

/// What runs at a scope's exits (milestone A, plan §27.8): a deferred
/// statement, or an automatic drop of the value at `addr` (a local's slot,
/// a temporary's memory) by its plan for the exit taken, or a matched
/// temporary's remainder.
#[derive(Clone)]
enum LItem<'a> {
    Defer(&'a Stmt),
    /// `live`: in a checked build, for a type with a `Drop`, the slot of
    /// the local's live flag ("true" for a temporary), tested with the
    /// value's zero test before the drop (AD31).
    Drop { plans: &'a hir::DropPlans, ty: Type, addr: String, span: Span, what: String, live: Option<String> },
    Rest { plan: &'a hir::Plan, ty: Type, addr: String, span: Span },
}

/// A scope's items, in the order they were met: a block's (its deferred
/// statements and its locals), an arm's, the parameters', or a temporary
/// scope's (`temp`).
struct LFrame<'a> {
    items: Vec<LItem<'a>>,
    temp: bool,
}

struct LoopLabels {
    continue_to: String,
    break_to: String,
    /// A reachable `break` jumps to `break_to`.
    broke: bool,
    /// `frames.len()` outside the loop: `break` and `continue` run the
    /// deferred statements and drops of the scopes above it.
    defer_depth: usize,
    /// A `loop` with a value: the slot the `break`s store it in.
    result: Option<(String, Type)>,
}

struct FnLower<'a, 'm> {
    m: &'a mut Module<'m>,
    f: &'a Func,
    /// Allocas, emitted at the top of the entry block.
    allocas: String,
    body: String,
    tmp: usize,
    /// The current block already ends in a terminator.
    terminated: bool,
    /// Address of each local.
    slots: Vec<String>,
    /// Addresses (values) that may be misaligned: fields in packed structs
    /// and their parts (milestone H). Their loads and stores say `align 1`
    /// and an aggregate read from one is copied to an aligned temporary.
    under: std::collections::HashSet<String>,
    /// Set while the base of a field or element access is evaluated: an
    /// aggregate base keeps its address (`expr`, milestone H).
    keep_addr: bool,
    /// The hidden result pointer when the function returns an aggregate.
    ret_ptr: Option<String>,
    loops: Vec<LoopLabels>,
    /// What runs at each scope's exits (deferred statements, milestone
    /// A's drops), innermost last.
    frames: Vec<LFrame<'a>>,
    /// The parts a `match` arm's bindings take (`BindMode::Take`, milestone
    /// A), zeroed once the arm is chosen.
    taken: Vec<(String, Type)>,
    /// The matched place's address, when an arm takes the whole scalar
    /// value (milestone A).
    scrut_addr: Option<String>,
    /// The local matched, when the scrutinee is one (milestone A): a
    /// binding taking all of it clears its live flag (AD31, the core
    /// review's N1).
    scrut_local: Option<usize>,
    /// An arm's binding takes the whole matched value (`taken`).
    taken_whole: bool,
    /// In a checked build, each automatically dropped local of a type with
    /// a `Drop`: its live flag's slot (AD31).
    live: std::collections::HashMap<usize, String>,
    /// Lowering a handler's body: its function's name, and the
    /// acknowledge to write first.
    handler: Option<(String, Option<(RegId, u64)>)>,
    /// Debug info (`-g`): the function's subprogram and the lexical
    /// blocks inside it, innermost last (empty without `-g`).
    scopes: Vec<usize>,
    /// The current location, `!N` (empty without `-g`): every instruction
    /// emitted gets it.
    dbg: String,
    /// The locals whose variables have been declared to the debugger.
    declared: Vec<bool>,
    /// The names of the locals declared so far: a `let` of one of them
    /// again starts a lexical block, so the debugger shows the new one.
    names_seen: std::collections::HashSet<String>,
    /// Lowering a `wait until`'s condition: its reads of C globals are
    /// volatile (H::WaitPoll, milestone Q2's review).
    c_volatile: bool,
}

impl<'a, 'm> FnLower<'a, 'm> {
    fn new(m: &'a mut Module<'m>, f: &'a Func) -> Self {
        FnLower {
            m,
            f,
            allocas: String::new(),
            body: String::new(),
            tmp: 0,
            terminated: false,
            slots: Vec::new(),
            under: std::collections::HashSet::new(),
            keep_addr: false,
            ret_ptr: None,
            loops: Vec::new(),
            frames: Vec::new(),
            taken: Vec::new(),
            scrut_addr: None,
            scrut_local: None,
            taken_whole: false,
            live: std::collections::HashMap::new(),
            handler: None,
            scopes: Vec::new(),
            dbg: String::new(),
            declared: vec![false; f.locals.len()],
            names_seen: std::collections::HashSet::new(),
            c_volatile: false,
        }
    }

    // ---- emission helpers ----------------------------------------------

    fn tmp(&mut self) -> String {
        self.tmp += 1;
        format!("%t{}", self.tmp)
    }

    /// Labels share the counter with values, so a label never has the same
    /// name as a local's slot (`%dead.7` the label vs a variable `dead`).
    fn new_label(&mut self, what: &str) -> String {
        self.tmp += 1;
        format!("{}.{}", what, self.tmp)
    }

    /// Emit one instruction. Code after a terminator goes into a fresh,
    /// unreachable block (LLVM requires every instruction to be in a block).
    fn emit(&mut self, s: impl AsRef<str>) {
        if self.terminated {
            let l = self.new_label("dead");
            let _ = writeln!(self.body, "{l}:");
            self.terminated = false;
        }
        if self.dbg.is_empty() {
            let _ = writeln!(self.body, "  {}", s.as_ref());
        } else {
            let _ = writeln!(self.body, "  {}, !dbg {}", s.as_ref(), self.dbg);
        }
    }

    // ---- debug info (-g) -----------------------------------------------

    /// The current location becomes `span`'s start (with `-g`). A span in
    /// another file than the function's (a library's) is ignored.
    fn set_loc(&mut self, span: Span) {
        let Some(&scope) = self.scopes.last() else { return };
        let src = self.m.src;
        if src.file(span.lo).base != src.file(self.f.span.lo).base {
            return;
        }
        let (_, line, col) = src.locate(span.lo);
        let id = self.m.di.as_mut().unwrap().loc(line, col, scope);
        self.dbg = format!("!{id}");
    }

    /// Open a lexical block at `span` (with `-g`).
    fn push_scope(&mut self, span: Span) {
        let Some(&parent) = self.scopes.last() else { return };
        let src = self.m.src;
        if src.file(span.lo).base != src.file(self.f.span.lo).base {
            return;
        }
        let id = self.m.di.as_mut().unwrap().lexical_block(src, parent, span.lo);
        self.scopes.push(id);
    }

    /// Tell the debugger where local `id` lives (with `-g`), once.
    fn declare_var(&mut self, id: usize) {
        if self.scopes.is_empty() || self.declared[id] || self.slots[id].is_empty() {
            return;
        }
        // A local klc made that the program can't name (a method call's
        // temporary receiver, `self$`): no variable for the debugger.
        if self.f.locals[id].name.contains('$') {
            return;
        }
        self.declared[id] = true;
        let f: &'a Func = self.f;
        let local = &f.locals[id];
        let arg = f.params.iter().position(|&p| p == id).map(|k| k + 1);
        let scope = if arg.is_some() { self.scopes[0] } else { *self.scopes.last().unwrap() };
        let (prog, src) = (self.m.prog, self.m.src);
        let di = self.m.di.as_mut().unwrap();
        let var = di.local_var(prog, src, scope, local.span.lo, &local.name, &local.ty, arg);
        let (_, line, col) = src.locate(local.span.lo);
        let loc = di.loc(line, col, scope);
        let mut slot = self.slots[id].clone();
        let mut expr = "!DIExpression()";
        if arg.is_some() && local.ty.is_aggregate() && !self.m.checked {
            // The caller's copy, through the pointer argument: kept in a
            // slot of its own (the register holding it is reused).
            let p = self.alloca_ll("ptr", &format!("{}.addr", local.name));
            self.emit(format!("store ptr {slot}, ptr {p}"));
            slot = p;
            expr = "!DIExpression(DW_OP_deref)";
        }
        let rec = format!("#dbg_declare(ptr {slot}, !{var}, {expr}, !{loc})");
        let saved = std::mem::take(&mut self.dbg);
        self.emit(rec);
        self.dbg = saved;
        // A closure's body (milestone J, plan §30.7): each capture is a
        // variable of the body too, found through the receiver (one more
        // deref for a viewed one), so the debugger shows `n`, not `self.n`.
        if arg == Some(1) && local.name == "self" && f.name.contains("{closure#") {
            self.declare_captures(id, &slot, expr, scope, loc);
        }
    }

    /// The captures of the closure whose body this is, as variables
    /// located through its receiver `self` (local `id`, at `slot` with the
    /// expression `expr`).
    fn declare_captures(&mut self, id: usize, slot: &str, expr: &str, scope: usize, loc: usize) {
        let (prog, src) = (self.m.prog, self.m.src);
        let d = prog.defs();
        let rt = &self.f.locals[id].ty;
        let (ct, by_ptr) = match rt {
            Type::Ptr(c, _) => ((**c).clone(), true),
            t => (t.clone(), false),
        };
        let Type::Struct(sid) = ct else { return };
        let Some((c, _)) = crate::types::closure_of(sid, &d) else { return };
        let offs = crate::types::field_offsets(&prog.structs[sid], &d);
        // The receiver's address: `expr`'s, then through the pointer.
        let mut base: Vec<String> = expr.trim_start_matches("!DIExpression(").trim_end_matches(')').split(", ").filter(|x| !x.is_empty()).map(String::from).collect();
        if by_ptr {
            base.push("DW_OP_deref".into());
        }
        for (k, cap) in c.captures.iter().enumerate() {
            let Some((_, ft)) = prog.structs[sid].fields.get(k) else { continue };
            let (ty, view) = match cap.mode {
                crate::types::CaptureMode::View(_) => match ft {
                    Type::Ptr(t, _) => ((**t).clone(), true),
                    t => (t.clone(), false),
                },
                _ => (ft.clone(), false),
            };
            let mut ops = base.clone();
            if offs[k] > 0 {
                ops.push(format!("DW_OP_plus_uconst, {}", offs[k]));
            }
            if view {
                ops.push("DW_OP_deref".into());
            }
            let di = self.m.di.as_mut().unwrap();
            let var = di.local_var(prog, src, scope, cap.decl.lo, &cap.name, &ty, None);
            let rec = format!("#dbg_declare(ptr {slot}, !{var}, !DIExpression({}), !{loc})", ops.join(", "));
            let saved = std::mem::take(&mut self.dbg);
            self.emit(rec);
            self.dbg = saved;
        }
    }

    /// `%t = <instr>`; returns `%t`.
    fn val(&mut self, instr: impl AsRef<str>) -> String {
        let t = self.tmp();
        self.emit(format!("{} = {}", t, instr.as_ref()));
        t
    }

    fn terminate(&mut self, s: impl AsRef<str>) {
        self.emit(s);
        self.terminated = true;
    }

    /// Branch to `label` unless the block has ended; says whether it did.
    fn br(&mut self, label: &str) -> bool {
        if self.terminated {
            return false;
        }
        self.terminate(format!("br label %{label}"));
        true
    }

    fn cond_br(&mut self, cond: &str, then: &str, els: &str) {
        self.terminate(format!("br i1 {cond}, label %{then}, label %{els}"));
    }

    /// Start block `label`, falling through into it from the current block.
    fn start(&mut self, label: &str) {
        self.br(label);
        let _ = writeln!(self.body, "{label}:");
        self.terminated = false;
    }

    fn alloca(&mut self, ty: &Type, hint: &str) -> String {
        let llty = self.m.llty(ty);
        // An `#[repr(align(N))]` type's alignment (milestone H).
        let al = self.m.align_suffix(ty);
        self.alloca_ll(&format!("{llty}{al}"), hint)
    }

    fn alloca_ll(&mut self, llty: &str, hint: &str) -> String {
        self.tmp += 1;
        let name = format!("%{}.{}", hint, self.tmp);
        let _ = writeln!(self.allocas, "  {name} = alloca {llty}");
        name
    }

    fn llty(&self, t: &Type) -> String {
        self.m.llty(t)
    }

    /// The address of field `i` of the struct (or tuple) of type `t` at
    /// `base`. Milestone H: the index is the LLVM element's (explicit
    /// layouts), and a field that may be misaligned (in a packed struct,
    /// or inside one) is remembered (`under`), so that its loads and stores
    /// say `align 1`.
    fn field_ptr(&mut self, t: &Type, base: &str, i: usize) -> String {
        let st = self.llty(t);
        let fi = self.m.field_idx_of(t, i);
        let p = self.val(format!("getelementptr inbounds {st}, ptr {base}, i32 0, i32 {fi}"));
        if let Type::Struct(sid) = t {
            let packed = self.m.prog.structs[*sid].packed;
            let ft = &self.m.prog.structs[*sid].fields[i].1;
            let (_, fa) = crate::types::size_align(ft, &self.m.prog.defs());
            if fa > 1 && (packed.is_some_and(|n| fa > n) || self.under.contains(base)) {
                self.under.insert(p.clone());
            }
        }
        p
    }

    /// Copy an aggregate of type `t` from `src` to `dst`.
    fn copy(&mut self, t: &Type, dst: &str, src: &str) {
        self.copy_v(t, dst, src, false);
    }

    /// Copy an aggregate; a volatile memcpy when `volatile` (a `shared`
    /// array).
    fn copy_v(&mut self, t: &Type, dst: &str, src: &str, volatile: bool) {
        assert!(*t != Type::Formatter, "internal error: a `Formatter` is copied: it is no value (the checker refuses this)");
        if volatile {
            return self.copy_elems(t, dst, src);
        }
        let llty = self.llty(t);
        // The size, computed by LLVM from the data layout ("sizeof" idiom).
        let end = self.val(format!("getelementptr {llty}, ptr null, i64 1"));
        let size = self.val(format!("ptrtoint ptr {end} to i64"));
        self.emit(format!("call void @llvm.memcpy.p0.p0.i64(ptr {dst}, ptr {src}, i64 {size}, i1 {volatile})"));
    }

    /// Copy a `shared` value (a scalar, or nested fixed arrays of them)
    /// element by element, each a volatile load and store of the element's
    /// own type. Not a volatile memcpy: LLVM promises nothing about the
    /// width of its accesses, and the library's memcpy copies bytes, so an
    /// element could be read or written half old, half new.
    fn copy_elems(&mut self, t: &Type, dst: &str, src: &str) {
        let Type::Array(e, n) = t else {
            let ll = self.llty(t);
            let v = self.val(format!("load volatile {ll}, ptr {src}"));
            self.emit(format!("store volatile {ll} {v}, ptr {dst}"));
            return;
        };
        let ell = self.llty(e);
        let ctr = self.alloca_ll("i64", "vidx");
        self.emit(format!("store i64 0, ptr {ctr}"));
        let (head, body, end) = (self.new_label("vcopy.cond"), self.new_label("vcopy.body"), self.new_label("vcopy.end"));
        self.start(&head);
        let i = self.val(format!("load i64, ptr {ctr}"));
        let c = self.val(format!("icmp ult i64 {i}, {n}"));
        self.cond_br(&c, &body, &end);
        self.start(&body);
        let sp = self.val(format!("getelementptr inbounds {ell}, ptr {src}, i64 {i}"));
        let dp = self.val(format!("getelementptr inbounds {ell}, ptr {dst}, i64 {i}"));
        self.copy_elems(e, &dp, &sp);
        let i2 = self.val(format!("add i64 {i}, 1"));
        self.emit(format!("store i64 {i2}, ptr {ctr}"));
        self.br(&head);
        self.start(&end);
    }

    /// Store value `v` of type `t` at `dst`.
    fn store(&mut self, t: &Type, v: Val, dst: &str) {
        self.store_v(t, v, dst, false);
    }

    /// Store value `v` of type `t` at `dst`, volatile when `volatile`.
    fn store_v(&mut self, t: &Type, v: Val, dst: &str, volatile: bool) {
        assert!(*t != Type::Formatter, "internal error: a `Formatter` is stored: it is no value (the checker refuses this)");
        match v {
            Val::None => {}
            Val::S(s) => {
                let ll = self.llty(t);
                let vol = if volatile { "volatile " } else { "" };
                let al = self.align_of_addr(dst);
                self.emit(format!("store {vol}{ll} {s}, ptr {dst}{al}"));
            }
            Val::M(src) => self.copy_v(t, dst, &src, volatile),
        }
    }

    /// Read a value of type `t` stored at `addr`.
    fn load(&mut self, t: &Type, addr: String) -> Val {
        self.load_v(t, addr, false)
    }

    /// Read a value of type `t` at `addr`. A volatile aggregate is copied
    /// (volatile) into a temporary right away.
    fn load_v(&mut self, t: &Type, addr: String, volatile: bool) -> Val {
        assert!(*t != Type::Formatter, "internal error: a `Formatter` is read: it is no value (the checker refuses this)");
        if *t == Type::Unit {
            return Val::None; // `()` (milestone S) is nothing in memory
        }
        match (t.is_aggregate(), volatile) {
            // Milestone H: a misaligned aggregate (in a packed struct) is
            // read through an aligned copy.
            (true, false) if self.under.contains(&addr) => {
                let tmp = self.alloca(t, "unal");
                self.copy(t, &tmp, &addr);
                Val::M(tmp)
            }
            (true, false) => Val::M(addr),
            (true, true) => {
                let tmp = self.alloca(t, "sh");
                self.copy_v(t, &tmp, &addr, true);
                Val::M(tmp)
            }
            (false, v) => {
                let ll = self.llty(t);
                let vol = if v { "volatile " } else { "" };
                let al = self.align_of_addr(&addr);
                Val::S(self.val(format!("load {vol}{ll}, ptr {addr}{al}")))
            }
        }
    }

    /// Is the place `e` (part of) a `shared` variable, so that its loads
    /// and stores are volatile?
    fn shared_place(&self, e: &hir::Expr) -> bool {
        match &e.kind {
            H::Global(id) => {
                let gl = &self.m.prog.globals[*id];
                gl.shared || (self.c_volatile && gl.extern_)
            }
            H::Index(b, _) | H::Field(b, _) if matches!(b.ty, Type::Array(..) | Type::Struct(_)) => self.shared_place(b),
            _ => false,
        }
    }

    /// Widen an integer index or bound to i64 (sign- or zero-extending).
    fn widen_i64(&mut self, v: String, t: &Type) -> String {
        match t {
            Type::Int(i) if i.bits() < 64 => {
                let ext = if i.signed() { "sext" } else { "zext" };
                self.val(format!("{ext} i{} {v} to i64", i.bits()))
            }
            _ => v,
        }
    }

    /// The size in bytes of a `t` (LLVM's "sizeof" idiom, folded).
    fn size_of(&mut self, t: &Type) -> String {
        let llty = self.llty(t);
        let end = self.val(format!("getelementptr {llty}, ptr null, i64 1"));
        self.val(format!("ptrtoint ptr {end} to i64"))
    }

    /// A checked build: check an access of `size` bytes at `addr` (reached
    /// through a pointer or a view) before it happens.
    fn check(&mut self, addr: &str, size: &str, span: Span) {
        if !self.m.checked || self.terminated {
            return;
        }
        let loc = self.m.loc(span);
        self.emit(format!("call void @kl.rt.check(ptr {addr}, i64 {size}, ptr %kl.sp, ptr {loc})"));
    }

    /// `check` of a whole value of type `t` at `addr`.
    fn check_ty(&mut self, addr: &str, t: &Type, span: Span) {
        if !self.m.checked || self.terminated {
            return;
        }
        let size = self.size_of(t);
        self.check(addr, &size, span);
    }

    /// A checked build: before reading the header of a slice, str, `[dyn]`
    /// or String (`v`, the value of `base`) after other code has run since
    /// `base` was evaluated, check the header itself, unless it is a
    /// variable's (a header reached through a pointer may have been freed
    /// by that code).
    fn check_header(&mut self, base: &hir::Expr, v: &Val) {
        if !self.m.checked || matches!(base.ty, Type::Array(..)) || matches!(base.kind, H::Local(_) | H::Global(_)) {
            return;
        }
        if let Val::M(addr) = v {
            let addr = addr.clone();
            let t = base.ty.clone();
            self.check_ty(&addr, &t, base.span);
        }
    }

    /// Call the runtime's panic and end the block.
    fn panic_call(&mut self, call: String) {
        self.emit(call);
        self.terminate("unreachable");
    }

    // ---- functions -----------------------------------------------------

    fn function(&mut self) {
        let f = self.f;
        if self.m.di.is_some() {
            // The subprogram; the code before the body is at the name.
            let (prog, src) = (self.m.prog, self.m.src);
            let (name, linkage, local) = match &self.handler {
                Some((n, _)) => (f.name.clone(), n.clone(), false),
                // An instance (milestone U): its name in the symbol form,
                // without a linkage name (as a module's function).
                None if f.sym.is_some() => (f.sym.as_ref().unwrap().1.clone(), String::new(), true),
                None => (crate::names::shown(&f.name), func_sym(f).trim_matches('"').to_string(), true),
            };
            let params: Vec<Type> = f.params.iter().map(|&p| f.locals[p].ty.clone()).collect();
            let sp = self.m.di.as_mut().unwrap().subprogram(prog, src, f.span.lo, &name, &linkage, &params, &f.ret, local, false);
            self.scopes.push(sp);
            self.set_loc(f.span);
        }
        let mut params = Vec::new();
        if f.ret.is_aggregate() {
            params.push("ptr %ret".to_string());
            self.ret_ptr = Some("%ret".into());
        }
        // The code storing the parameters carries no location (with `-g`;
        // clang's way, milestone X, T21): LLVM's `prologue_end`, where a
        // breakpoint on the function's name stops, is the first located
        // instruction, so it lands after the parameters are stored, and
        // the debugger reads them there.
        let entry_loc = std::mem::take(&mut self.dbg);
        if self.m.checked {
            // The stack pointer, below every slot of this function: an
            // address under it is in a frame that has returned.
            self.emit("%kl.sp = call ptr @llvm.stacksave.p0()");
        }
        // Slots for every local. Aggregate parameters use the caller's copy.
        for (i, local) in f.locals.iter().enumerate() {
            let pos = f.params.iter().position(|&p| p == i);
            match pos {
                Some(_) if local.ty.is_aggregate() && self.m.checked => {
                    // A checked build copies it into this frame, so that a
                    // pointer to it (`&s`, a slice of an array parameter)
                    // dies with the call: the caller's copy is in a frame
                    // that lives on.
                    let name = format!("%{}.arg", local.name);
                    params.push(format!("ptr {name}"));
                    let slot = self.alloca(&local.ty, &local.name);
                    self.copy(&local.ty, &slot, &name);
                    self.slots.push(slot);
                }
                Some(_) if local.ty.is_aggregate() => {
                    let name = format!("%{}.arg", local.name);
                    params.push(format!("ptr {name}"));
                    self.slots.push(name);
                }
                Some(_) => {
                    let ll = self.llty(&local.ty);
                    let name = format!("%{}.arg", local.name);
                    params.push(format!("{ll} {name}"));
                    let slot = self.alloca(&local.ty, &local.name);
                    self.emit(format!("store {ll} {name}, ptr {slot}"));
                    self.slots.push(slot);
                }
                None => {
                    // A Never local (`let x = return;`) is only used in
                    // unreachable code, which isn't generated; a `()` one
                    // (milestone S) holds nothing.
                    let slot = if matches!(local.ty, Type::Error | Type::Never | Type::Unit) {
                        String::new()
                    } else {
                        self.alloca(&local.ty, &local.name)
                    };
                    self.slots.push(slot);
                }
            }
        }
        for &p in &f.params {
            self.declare_var(p);
        }
        self.dbg = entry_loc;
        let ret_ll = if f.ret.is_aggregate() { "void".into() } else { self.llty(&f.ret) };
        let attrs = if self.m.checked { "#2" } else { "#0" };
        let attrs = match self.scopes.first() {
            Some(sp) => format!("{attrs} !dbg !{sp}"),
            None => attrs.to_string(),
        };
        let header = match &self.handler {
            // Not internal: called from module asm or the runtime.
            Some((name, _)) => format!("define void @{name}() {attrs} {{\n"),
            None => format!("define internal {} @{}({}) {attrs} {{\n", ret_ll, func_sym(f), params.join(", ")),
        };
        if let Some((_, Some((reg, value)))) = self.handler.clone() {
            // A level-triggered source's acknowledge, before the body: an
            // event during the body raises the interrupt again.
            // A whole write, which keeps a shadowed register's copy.
            let span = f.body.tail.as_ref().map_or(Span::new(0, 0), |t| t.span);
            let acc = hir::RegAccess { reg, field: None, ty: Type::Int(IntTy::U64) };
            self.reg_store(&acc, &const_int(64, value), None, span);
        }

        // The parameters that own are dropped at every exit, after the
        // body's locals (milestone A).
        self.frames.push(LFrame { items: Vec::new(), temp: false });
        for sd in &f.param_drops {
            self.set_live(sd.local, true);
            self.scope_drop(sd, f.end);
        }
        let v = self.block(&f.body);
        if !self.terminated {
            // Falling off the end: at the closing brace.
            self.set_loc(f.end);
            self.ret(&f.body.ty, v, None);
        }
        self.allocas.insert_str(0, &header);
        self.allocas.insert_str(header.len(), "entry:\n");
    }

    /// Return `v` from the function, at the exit `exit` (None: the body's
    /// end), after the deferred statements and drops of every scope.
    fn ret(&mut self, ty: &Type, v: Val, exit: Option<hir::ExitId>) {
        if self.terminated {
            return; // dead code, e.g. `return return 1`
        }
        if *ty == Type::Never {
            self.terminate("unreachable");
            return;
        }
        // The value is computed (and an aggregate stored) before the
        // deferred statements run.
        let scalar = match (&self.ret_ptr, v) {
            (Some(p), v) => {
                let p = p.clone();
                let t = self.f.ret.clone();
                self.store(&t, v, &p);
                None
            }
            (None, Val::S(s)) => Some(s),
            (None, _) => None,
        };
        self.run_defers(0, exit);
        if self.terminated {
            return; // a deferred statement panicked
        }
        match scalar {
            _ if self.ret_ptr.is_some() || self.f.ret == Type::Unit => self.terminate("ret void"),
            Some(s) => {
                let ll = self.llty(&self.f.ret);
                self.terminate(format!("ret {ll} {s}"));
            }
            None => self.terminate("unreachable"),
        }
    }

    fn finish(self) -> String {
        format!("{}{}}}\n\n", self.allocas, self.body)
    }

    // ---- statements and blocks -----------------------------------------

    fn block(&mut self, b: &'a hir::Block) -> Val {
        let depth = self.scopes.len();
        if depth > 0 && !std::ptr::eq(b, &self.f.body) {
            // With -g, a lexical block from its first statement.
            let first = b.stmts.iter().find_map(|s| match s {
                Stmt::Let(id, _) => Some(self.f.locals[*id].span),
                Stmt::Assign(p, _, _) | Stmt::CompoundAssign(_, p, _) => Some(p.span),
                Stmt::Expr(e) => Some(e.span),
                Stmt::Defer(_) => None,
            });
            if let Some(span) = first.or(b.tail.as_ref().map(|t| t.span)) {
                self.push_scope(span);
            }
        }
        let v = self.block_inner(b);
        self.scopes.truncate(depth);
        v
    }

    fn block_inner(&mut self, b: &'a hir::Block) -> Val {
        self.frames.push(LFrame { items: Vec::new(), temp: false });
        let k = self.frames.len() - 1;
        for (i, s) in b.stmts.iter().enumerate() {
            if self.terminated {
                // A statement never completed: the rest is unreachable.
                break;
            }
            self.stmt(s);
            // The locals that own are dropped where the block ends
            // (milestone A): on its list from their `let`.
            // A `let` of the empty value (hoist.rs's hidden temporaries,
            // which a branch may fill) isn't live until it gets a value (an
            // assignment sets the flag: the third verification's N3).
            let empty = matches!(s, Stmt::Let(_, x) if matches!(crate::borrow::strip(x).kind, H::Null | H::EmptyGrowable));
            for (_, sd) in b.drops.iter().filter(|(at, _)| *at == i) {
                self.set_live(sd.local, !empty);
                self.scope_drop(sd, b.end);
            }
        }
        // The last expression is a temporary scope (milestone A).
        self.frames.push(LFrame { items: Vec::new(), temp: true });
        let mut v = match &b.tail {
            Some(t) if !self.terminated => self.expr(t),
            _ => Val::None,
        };
        if !self.terminated && (self.has_code(k, None) || self.has_code(k + 1, None)) {
            // The block's value is taken before the deferred statements
            // and the drops run (they might free what it points to).
            if let Val::M(src) = &v {
                let tmp = self.alloca(&b.ty, "blk");
                self.copy(&b.ty, &tmp, &src.clone());
                v = Val::M(tmp);
            }
        }
        let end = if b.end == Span::default() { b.tail.as_ref().map(|t| t.span) } else { Some(b.end) };
        self.pop_frame(end);
        self.pop_frame(end);
        v
    }

    /// A local's automatic drop (milestone A) goes on its scope's list: a
    /// method's temporary receiver on the temporary scope around its
    /// hidden block (plan §27.3.5).
    fn scope_drop(&mut self, sd: &'a hir::ScopeDrop, end: Span) {
        let ty = self.f.locals[sd.local].ty.clone();
        let addr = self.slots[sd.local].clone();
        if addr.is_empty() || !crate::types::owns(&ty, &self.m.prog.defs()) {
            return;
        }
        let span = if end == Span::default() { self.f.locals[sd.local].span } else { end };
        let top = self.frames.len() - 1;
        let at = if sd.temp { self.frames[..top].iter().rposition(|f| f.temp).unwrap_or(top) } else { top };
        let name = &self.f.locals[sd.local].name;
        let what = if name == "lent$" {
            "a temporary".to_string()
        } else if sd.temp {
            "a method's temporary receiver".to_string()
        } else {
            format!("`{name}`")
        };
        let live = self.live_flag(sd.local);
        self.frames[at].items.push(LItem::Drop { plans: &sd.plans, ty, addr, span, what, live });
    }

    /// The live flag of local `id` (AD31), made on first use: in a checked
    /// build, for a local of a type with a `Drop` that is dropped
    /// automatically.
    fn live_flag(&mut self, id: usize) -> Option<String> {
        if !self.m.checked || !crate::types::has_drop(&self.f.locals[id].ty, &self.m.prog.defs()) {
            return None;
        }
        if let Some(s) = self.live.get(&id) {
            return Some(s.clone());
        }
        let s = self.alloca_ll("i1", "live");
        self.live.insert(id, s.clone());
        Some(s)
    }

    /// The local `id` gets a value (`on`), or gives its up (AD31).
    fn set_live(&mut self, id: usize, on: bool) {
        if self.terminated {
            return;
        }
        if let Some(s) = self.live_flag(id) {
            self.emit(format!("store i1 {on}, ptr {s}"));
        }
    }

    /// The live flag (AD31) of the local `p` points to (`&x`), if it has
    /// one.
    fn live_of_ref(&self, p: &hir::Expr) -> Option<String> {
        let H::AddrOf(x) = &crate::borrow::strip(p).kind else { return None };
        let H::Local(id) = crate::borrow::strip(x).kind else { return None };
        self.live.get(&id).cloned()
    }

    /// The value of local `x` is moved out, taken or forgotten (AD31).
    fn clear_live(&mut self, x: &hir::Expr) {
        if let H::Local(id) = crate::borrow::strip(x).kind
            && self.live.contains_key(&id)
        {
            self.set_live(id, false);
        }
    }

    /// Before an automatic drop in a checked build (AD31): a live value of
    /// a type with a `Drop` that is all zero is reported (W's rule skips
    /// its `drop`).
    fn zero_report(&mut self, live: &str, ty: &Type, addr: &str, span: Span, what: &str) {
        // `#[allow(all_zero_drop)]`: an all-zero value is meant not live.
        let allowed = match ty {
            Type::Struct(id) => self.m.prog.structs[*id].allow_zero,
            Type::Tagged(id) | Type::Enum(id) => self.m.prog.enums[*id].allow_zero,
            _ => false,
        };
        if allowed {
            return;
        }
        let mut g = Gen { body: String::new(), tmp: 0 };
        let z = self.m.gen_zero_pub(&mut g, ty, addr);
        // (Only a test without branches is spliced in: an array of a
        // struct's would need a loop, and is left untested.)
        if g.body.lines().any(|l| l.trim_end().ends_with(':')) {
            return;
        }
        let z = self.splice(g, z);
        let l = if live == "true" { "true".to_string() } else { self.val(format!("load i1, ptr {live}")) };
        let both = self.val(format!("and i1 {l}, {z}"));
        let (yes, no) = (self.new_label("zero.live"), self.new_label("zero.ok"));
        self.cond_br(&both, &yes, &no);
        self.start(&yes);
        let shown = crate::types::type_name(ty, self.m.prog.defs(), crate::types::Form::Shown);
        let msg = self.m.bytes(format!("a live `{shown}` is all zero (dropping {what})\0").as_bytes());
        let loc = self.m.loc(span);
        self.emit(format!("call void @kl_zero_drop(ptr {loc}, ptr {msg})"));
        self.need_decl("declare void @kl_zero_drop(ptr, ptr)");
        self.br(&no);
        self.start(&no);
    }

    /// Does frame `k` have code at exit `x` (its own end: None)?
    fn has_code(&self, k: usize, x: Option<hir::ExitId>) -> bool {
        self.frames[k].items.iter().any(|it| match it {
            LItem::Defer(_) => true,
            LItem::Drop { plans, .. } => !plans.at(x).is_none(),
            LItem::Rest { .. } => true,
        })
    }

    /// The innermost frame ends where it is (its own end, at `span` for the
    /// debugger): its items run, last first.
    fn pop_frame(&mut self, span: Option<Span>) {
        let k = self.frames.len() - 1;
        if self.frames[k].items.iter().any(|it| !matches!(it, LItem::Defer(_)))
            && let Some(span) = span
        {
            let saved = self.dbg.clone();
            self.set_loc(span);
            self.run_defers_at(k, None);
            self.dbg = saved;
        } else {
            self.run_defers_at(k, None);
        }
        self.frames.pop();
    }

    /// Run the deferred statements of the scopes from `depth` up, innermost
    /// first (for `return`, `break` and `continue`; the scopes stay, since
    /// code after the jump in the same block is lowered as well).
    fn run_defers(&mut self, depth: usize, exit: Option<hir::ExitId>) {
        self.run_defers_at(depth, exit);
    }

    /// The items (deferred statements, milestone A's drops by their plan
    /// for `exit`) of the frames from `depth` up, innermost first, each
    /// frame's last first.
    fn run_defers_at(&mut self, depth: usize, exit: Option<hir::ExitId>) {
        let list: Vec<LItem<'a>> = self.frames[depth..].iter().rev().flat_map(|f| f.items.iter().rev()).cloned().collect();
        self.run_items(list, exit);
    }

    /// Run these items (`run_defers_at`) for the exit `exit`.
    fn run_items(&mut self, list: Vec<LItem<'a>>, exit: Option<hir::ExitId>) {
        for it in list {
            if self.terminated {
                break;
            }
            match it {
                LItem::Defer(s) => self.stmt(s),
                LItem::Drop { plans, ty, addr, span, what, live } => {
                    let plan = plans.at(exit);
                    if let Some(l) = live.filter(|_| !plan.is_none() && !self.terminated) {
                        self.zero_report(&l, &ty, &addr, span, &what);
                    }
                    self.dropping(&what, |me| me.drop_plan(plan, &ty, &addr, span))
                }
                LItem::Rest { plan, ty, addr, span } => self.dropping("what a `match` arm leaves of a temporary", |me| me.drop_plan(plan, &ty, &addr, span)),
            }
        }
    }

    fn stmt(&mut self, s: &'a Stmt) {
        // A deferred statement goes on its block's list.
        if let Stmt::Defer(inner) = s {
            let k = self.frames.iter().rposition(|f| !f.temp).unwrap();
            self.frames[k].items.push(LItem::Defer(inner));
            return;
        }
        // A statement is a temporary scope (milestone A).
        self.frames.push(LFrame { items: Vec::new(), temp: true });
        self.stmt_located(s);
        let span = match s {
            Stmt::Let(id, _) => Some(self.f.locals[*id].span),
            Stmt::Assign(p, _, _) | Stmt::CompoundAssign(_, p, _) => Some(p.span),
            Stmt::Expr(e) => Some(e.span),
            Stmt::Defer(_) => None,
        };
        self.pop_frame(span);
    }

    fn stmt_located(&mut self, s: &'a Stmt) {
        if self.scopes.is_empty() {
            return self.stmt_inner(s);
        }
        // With -g: a statement's instructions are at its start (a `let`'s
        // at its name).
        let saved = self.dbg.clone();
        let span = match s {
            Stmt::Let(id, _) => Some(self.f.locals[*id].span),
            Stmt::Assign(p, _, _) | Stmt::CompoundAssign(_, p, _) => Some(p.span),
            Stmt::Expr(e) => Some(e.span),
            Stmt::Defer(_) => None,
        };
        if let Some(span) = span {
            self.set_loc(span);
        }
        self.stmt_inner(s);
        self.dbg = saved;
    }

    fn stmt_inner(&mut self, s: &'a Stmt) {
        match s {
            Stmt::Let(id, e) => {
                let v = self.expr(e);
                if self.terminated {
                    return;
                }
                if !self.scopes.is_empty() {
                    // `let x = ...` again: the new `x` gets a lexical block
                    // from here (after its value, which may use the old one).
                    let local = &self.f.locals[*id];
                    if !self.names_seen.insert(local.name.clone()) {
                        self.push_scope(local.span);
                        self.set_loc(local.span);
                    }
                    self.declare_var(*id);
                }
                let slot = self.slots[*id].clone();
                let t = self.f.locals[*id].ty.clone();
                self.store(&t, v, &slot);
            }
            Stmt::Assign(place, e, plan) => {
                // As in Rust, the value is evaluated before the place. An
                // aggregate value may still be a variable's storage, which
                // evaluating the place could change: take a copy first
                // unless the place is a plain variable.
                let mut v = self.expr(e);
                if let (Val::M(src), false) = (&v, matches!(place.kind, H::Local(_))) {
                    let tmp = self.alloca(&e.ty, "val");
                    self.copy(&e.ty, &tmp, &src.clone());
                    v = Val::M(tmp);
                }
                if self.terminated {
                    return;
                }
                // A bitfield (milestone Q2): masked into its bytes.
                if let H::Field(base, i) = &place.kind
                    && self.m.bit_access(&base.ty, *i, false).is_some()
                {
                    let b = self.base_addr(base);
                    if self.terminated {
                        return;
                    }
                    let vol = self.shared_place(place);
                    self.bit_store(&base.ty, &b, *i, &v.s(), vol);
                    return;
                }
                let addr = self.place(place);
                if self.terminated {
                    return;
                }
                let vol = self.shared_place(place);
                // The old value is dropped after the new one is stored
                // (milestone A, AD4): taken out first.
                if !plan.is_none() && crate::types::owns(&place.ty, &self.m.prog.defs()) {
                    let old = self.alloca(&place.ty, "old");
                    if place.ty.is_aggregate() {
                        self.copy_v(&place.ty, &old, &addr, vol);
                    } else {
                        let o = self.load_v(&place.ty, addr.clone(), vol);
                        self.store(&place.ty, o, &old);
                    }
                    self.store_v(&place.ty, v, &addr, vol);
                    if let H::Local(id) = place.kind {
                        self.set_live(id, true);
                    }
                    self.drop_plan(plan, &place.ty, &old, place.span);
                    return;
                }
                self.store_v(&place.ty, v, &addr, vol);
                if let H::Local(id) = place.kind {
                    self.set_live(id, true);
                }
            }
            Stmt::CompoundAssign(op, place, e) => {
                let rhs = self.expr(e).s();
                if self.terminated {
                    return;
                }
                // A bitfield (milestone Q2): read, changed, written back.
                if let H::Field(base, i) = &place.kind
                    && self.m.bit_access(&base.ty, *i, false).is_some()
                {
                    let b = self.base_addr(base);
                    if self.terminated {
                        return;
                    }
                    let vol = self.shared_place(place);
                    let cur = self.bit_load(&base.ty, &b, *i, vol).s();
                    let r = self.arith(*op, &place.ty, cur, rhs, &e.ty, place.span);
                    self.bit_store(&base.ty, &b, *i, &r, vol);
                    return;
                }
                let addr = self.place(place);
                if self.terminated {
                    return;
                }
                let ll = self.llty(&place.ty);
                let vol = if self.shared_place(place) { "volatile " } else { "" };
                let al = self.align_of_addr(&addr);
                let cur = self.val(format!("load {vol}{ll}, ptr {addr}{al}"));
                // A division by zero is reported at the statement.
                let r = self.arith(*op, &place.ty, cur, rhs, &e.ty, place.span);
                self.emit(format!("store {vol}{ll} {r}, ptr {addr}{al}"));
            }
            Stmt::Defer(_) => unreachable!("`stmt` keeps deferred statements"),
            Stmt::Expr(e) => {
                self.expr(e);
            }
        }
    }

    // ---- places ----------------------------------------------------------

    /// The address of an assignable expression (local, field, element).
    fn place(&mut self, e: &'a hir::Expr) -> String {
        if e.ty == Type::Never {
            self.diverging(e);
            return "poison".into();
        }
        match &e.kind {
            H::Local(id) => self.slots[*id].clone(),
            H::Global(id) => global_addr(&self.m.prog.globals[*id]),
            H::Field(base, i) => {
                let b = self.base_addr(base);
                self.field_ptr(&base.ty, &b, *i)
            }
            H::Index(base, idx) => self.elem_addr(base, idx, e.span),
            H::Deref(p) => {
                let a = self.expr(p).s();
                self.null_check(&a, e.span);
                self.check_ty(&a, &e.ty, e.span);
                a
            }
            _ => unreachable!("the checker only allows places here"),
        }
    }

    /// Data pointer and length of an array, slice or str value.
    fn ptr_len(&mut self, t: &Type, v: Val) -> (String, String) {
        let addr = v.m();
        match t {
            Type::Array(_, n) => (addr, n.to_string()),
            _ => {
                let p = self.header_field(t, &addr, 0);
                let l = self.header_field(t, &addr, 1);
                (p, l)
            }
        }
    }

    /// Load field `i` (0 data, 1 len, 2 cap) of the slice, str, `[dyn]T` or
    /// String header at `addr`.
    fn header_field(&mut self, t: &Type, addr: &str, i: u32) -> String {
        let hty = if t.is_growable() { DYN_TY } else { "{ ptr, i64 }" };
        let fp = self.val(format!("getelementptr inbounds {hty}, ptr {addr}, i32 0, i32 {i}"));
        let fty = if i == 0 { "ptr" } else { "i64" };
        self.val(format!("load {fty}, ptr {fp}"))
    }

    /// Panic if pointer `p` is null.
    fn null_check(&mut self, p: &str, span: Span) {
        let isnull = self.val(format!("icmp eq ptr {p}, null"));
        let (ok, bad) = (self.new_label("ptr.ok"), self.new_label("ptr.null"));
        self.cond_br(&isnull, &bad, &ok);
        self.start(&bad);
        let loc = self.m.loc(span);
        self.panic_call(format!("call void @kl_panic_null(ptr {loc})"));
        self.start(&ok);
    }

    /// The address of an aggregate operand of a field or element access:
    /// a shared variable's own storage (its value would be a copy), else
    /// the operand's value, which for a variable is its storage.
    fn base_addr(&mut self, base: &'a hir::Expr) -> String {
        if self.shared_place(base) {
            self.place(base)
        } else {
            // A field or element of it is reached through this address: an
            // aggregate that may be misaligned isn't copied (`keep_addr`).
            self.keep_addr = true;
            let a = self.expr(base).m();
            self.keep_addr = false;
            a
        }
    }

    /// `, align 1` for a load or store at an address that may be
    /// misaligned (`under`, milestone H), else nothing.
    fn align_of_addr(&self, addr: &str) -> &'static str {
        if self.under.contains(addr) { ", align 1" } else { "" }
    }

    /// Address of `base[idx]`, after the bounds check.
    fn elem_addr(&mut self, base: &'a hir::Expr, idx: &'a hir::Expr, span: Span) -> String {
        let bv = if self.shared_place(base) && matches!(base.ty, Type::Array(..)) {
            Val::M(self.place(base))
        } else {
            self.keep_addr = matches!(base.ty, Type::Array(..));
            let v = self.expr(base);
            self.keep_addr = false;
            v
        };
        let base_under = matches!(&bv, Val::M(a) if self.under.contains(a)) && matches!(base.ty, Type::Array(..));
        // Base first: a slice's, str's, [dyn]'s or String's header is read
        // before an index that runs code (which may give the base a new
        // value); the borrow checker holds the base meanwhile. (A pure
        // index runs no code: the order doesn't matter.)
        let early = (!pure(idx) && !matches!(base.ty, Type::Array(..))).then(|| self.ptr_len(&base.ty, bv.clone()));
        let i = self.expr(idx).s();
        let i = self.widen_i64(i, &idx.ty);
        let (data, len) = match early {
            Some(dl) => dl,
            None => self.ptr_len(&base.ty, bv),
        };
        let ok = self.val(format!("icmp ult i64 {i}, {len}"));
        let (good, bad) = (self.new_label("idx.ok"), self.new_label("idx.oob"));
        self.cond_br(&ok, &good, &bad);
        self.start(&bad);
        let loc = self.m.loc(span);
        let signed = matches!(idx.ty, Type::Int(t) if t.signed()) as i32;
        self.panic_call(format!("call void @kl_panic_bounds(i64 {i}, i64 {len}, i64 {signed}, ptr {loc})"));
        self.start(&good);
        let et = self.llty(&base.ty.elem().unwrap());
        let p = self.val(format!("getelementptr inbounds {et}, ptr {data}, i64 {i}"));
        // An element of a misaligned array (in a packed struct, milestone
        // H) may be misaligned too.
        if base_under && crate::types::size_align(&base.ty.elem().unwrap(), &self.m.prog.defs()).1 > 1 {
            self.under.insert(p.clone());
        }
        // An array's own storage is a variable's, or was checked when the
        // pointer to it was followed; a view's elements are checked here.
        if !matches!(base.ty, Type::Array(..)) {
            let elem = base.ty.elem().unwrap();
            self.check_ty(&p, &elem, span);
        }
        p
    }

    // ---- expressions ---------------------------------------------------

    fn expr(&mut self, e: &'a hir::Expr) -> Val {
        // The base of a field or element access (`keep_addr`): an
        // aggregate field or element is its address, never a copy, even
        // where it may be misaligned (milestone H). The same instructions
        // as `expr_inner` makes for one, without the copy.
        let keep = std::mem::take(&mut self.keep_addr);
        let direct = keep && matches!(e.kind, H::Field(..) | H::Index(..)) && e.ty.is_aggregate() && !self.shared_place(e);
        if self.scopes.is_empty() {
            return if direct { Val::M(self.place(e)) } else { self.expr_inner(e) };
        }
        // With -g: the expression's instructions are at its start.
        let saved = self.dbg.clone();
        self.set_loc(e.span);
        let v = if direct { Val::M(self.place(e)) } else { self.expr_inner(e) };
        self.dbg = saved;
        v
    }

    /// Is `e` a call of a function that never returns (`-> !`, milestone
    /// S), rather than an expression whose operand diverges?
    fn never_returns(&self, e: &hir::Expr) -> bool {
        match &e.kind {
            H::Call(id, _, _, _) => self.m.prog.funcs[*id].ret == Type::Never,
            H::CallIndirect(f, _) => matches!(&f.ty, Type::Fn(_, r) if **r == Type::Never),
            _ => false,
        }
    }

    /// `for` over a range or a sequence.
    fn for_loop(&mut self, e: &'a hir::Expr) -> Val {
        match &e.kind {
            H::ForRange(id, lo, hi, inclusive, body) => {
                let t = lo.ty.clone();
                let ll = self.llty(&t);
                let a = self.expr(lo).s();
                let b = self.expr(hi).s();
                let slot = self.slots[*id].clone();
                self.declare_var(*id);
                self.emit(format!("store {ll} {a}, ptr {slot}"));
                let (head, bodyl, step, end) = (
                    self.new_label("for.cond"),
                    self.new_label("for.body"),
                    self.new_label("for.step"),
                    self.new_label("for.end"),
                );
                let signed = t.int().is_some_and(IntTy::signed);
                if *inclusive {
                    // `a..=b`: nothing if a > b; else the body, then stop
                    // after `i == b`, so that b may be the type's largest
                    // value (`i + 1` would wrap).
                    let le = if signed { "sle" } else { "ule" };
                    let c = self.val(format!("icmp {le} {ll} {a}, {b}"));
                    self.cond_br(&c, &bodyl, &end);
                } else {
                    self.start(&head);
                    let i = self.val(format!("load {ll}, ptr {slot}"));
                    let lt = if signed { "slt" } else { "ult" };
                    let c = self.val(format!("icmp {lt} {ll} {i}, {b}"));
                    self.cond_br(&c, &bodyl, &end);
                }
                self.start(&bodyl);
                self.loops.push(LoopLabels { continue_to: step.clone(), break_to: end.clone(), broke: false, defer_depth: self.frames.len(), result: None });
                self.block(body);
                self.loops.pop();
                self.start(&step);
                // The loop variable is immutable in the body, so it is also
                // the counter. `i < hi` held, so `i + 1` can't overflow.
                let i = self.val(format!("load {ll}, ptr {slot}"));
                if *inclusive {
                    let last = self.val(format!("icmp eq {ll} {i}, {b}"));
                    let next = self.new_label("for.next");
                    self.cond_br(&last, &end, &next);
                    self.start(&next);
                    let n = self.val(format!("add {ll} {i}, 1"));
                    self.emit(format!("store {ll} {n}, ptr {slot}"));
                    self.br(&bodyl);
                } else {
                    let n = self.val(format!("add {ll} {i}, 1"));
                    self.emit(format!("store {ll} {n}, ptr {slot}"));
                    self.br(&head);
                }
                self.start(&end);
                Val::None
            }
            H::ForEach(id, seq, body) => {
                let mut sv = self.expr(seq);
                if let (Type::Array(..), Val::M(src)) = (&seq.ty, &sv) {
                    // `for x in a` iterates over a copy of the array, so the
                    // body may change `a` without affecting the loop.
                    let tmp = self.alloca(&seq.ty, "seq");
                    self.copy(&seq.ty, &tmp, &src.clone());
                    sv = Val::M(tmp);
                }
                // A [dyn]T or String may grow (and move) in the body: its
                // data pointer is read again for every element, through the
                // handle, while the length is the one at the start.
                let growable = seq.ty.is_growable();
                let hdr = if growable { Some(sv.clone().m()) } else { None };
                let (data, len) = self.ptr_len(&seq.ty, sv);
                let et = seq.ty.elem().unwrap();
                let ell = self.llty(&et);
                let ctr = self.alloca_ll("i64", "idx");
                self.emit(format!("store i64 0, ptr {ctr}"));
                let (head, bodyl, step, end) = (
                    self.new_label("each.cond"),
                    self.new_label("each.body"),
                    self.new_label("each.step"),
                    self.new_label("each.end"),
                );
                self.start(&head);
                let i = self.val(format!("load i64, ptr {ctr}"));
                let c = self.val(format!("icmp ult i64 {i}, {len}"));
                self.cond_br(&c, &bodyl, &end);
                self.start(&bodyl);
                let data = match &hdr {
                    Some(h) => {
                        // The body ran since the handle was last read.
                        self.check_header(seq, &Val::M(h.clone()));
                        if self.m.checked {
                            // A checked build: the element must still be
                            // there (the loop's length is the start's).
                            let now = self.header_field(&seq.ty, h, 1);
                            let ok = self.val(format!("icmp ult i64 {i}, {now}"));
                            let (good, bad) = (self.new_label("each.ok"), self.new_label("each.gone"));
                            self.cond_br(&ok, &good, &bad);
                            self.start(&bad);
                            let loc = self.m.loc(seq.span);
                            self.panic_call(format!("call void @kl_panic_bounds(i64 {i}, i64 {now}, i64 0, ptr {loc})"));
                            self.start(&good);
                        }
                        self.header_field(&seq.ty, h, 0)
                    }
                    None => data,
                };
                let p = self.val(format!("getelementptr inbounds {ell}, ptr {data}, i64 {i}"));
                if !matches!(seq.ty, Type::Array(..)) {
                    self.check_ty(&p, &et, seq.span);
                }
                let v = self.load(&et, p);
                let slot = self.slots[*id].clone();
                self.declare_var(*id);
                self.store(&et, v, &slot);
                self.loops.push(LoopLabels { continue_to: step.clone(), break_to: end.clone(), broke: false, defer_depth: self.frames.len(), result: None });
                self.block(body);
                self.loops.pop();
                self.start(&step);
                let i = self.val(format!("load i64, ptr {ctr}"));
                let n = self.val(format!("add i64 {i}, 1"));
                self.emit(format!("store i64 {n}, ptr {ctr}"));
                self.br(&head);
                self.start(&end);
                Val::None
            }
            // `for x in e` over a view of an array, `[dyn]T` or `box []T`
            // (milestone V-b, plan §37.10.1): `x` is the address of each
            // element; a `[dyn]`'s or `box []`'s header is read again each
            // step, through the view.
            H::ForEachRef(id, seq, body, _) => {
                let Type::Ptr(inner, _) = &seq.ty else { unreachable!("ForEachRef over a view") };
                let inner = (**inner).clone();
                let p = self.expr(seq).s();
                let fixed = matches!(inner, Type::Array(..));
                let (data0, len0) = if fixed { self.ptr_len(&inner, Val::M(p.clone())) } else { (String::new(), String::new()) };
                let et = inner.elem().unwrap();
                let ell = self.llty(&et);
                let ctr = self.alloca_ll("i64", "idx");
                self.emit(format!("store i64 0, ptr {ctr}"));
                let (head, bodyl, step, end) = (self.new_label("each.cond"), self.new_label("each.body"), self.new_label("each.step"), self.new_label("each.end"));
                self.start(&head);
                let i = self.val(format!("load i64, ptr {ctr}"));
                let len = if fixed {
                    len0
                } else {
                    self.check_ty(&p, &inner, seq.span);
                    self.header_field(&inner, &p, 1)
                };
                let c = self.val(format!("icmp ult i64 {i}, {len}"));
                self.cond_br(&c, &bodyl, &end);
                self.start(&bodyl);
                let data = if fixed { data0 } else { self.header_field(&inner, &p, 0) };
                let x = self.val(format!("getelementptr inbounds {ell}, ptr {data}, i64 {i}"));
                if !fixed {
                    self.check_ty(&x, &et, seq.span);
                }
                let slot = self.slots[*id].clone();
                self.declare_var(*id);
                self.emit(format!("store ptr {x}, ptr {slot}"));
                self.loops.push(LoopLabels { continue_to: step.clone(), break_to: end.clone(), broke: false, defer_depth: self.frames.len(), result: None });
                self.block(body);
                self.loops.pop();
                self.start(&step);
                let i = self.val(format!("load i64, ptr {ctr}"));
                let n = self.val(format!("add i64 {i}, 1"));
                self.emit(format!("store i64 {n}, ptr {ctr}"));
                self.br(&head);
                self.start(&end);
                Val::None
            }
            _ => unreachable!("for_loop of a `for`"),
        }
    }

    fn expr_inner(&mut self, e: &'a hir::Expr) -> Val {
        if e.ty == Type::Never && self.never_returns(e) {
            // A call of a `-> !` function (milestone S): made, then
            // nothing after it runs.
            match &e.kind {
                H::Call(id, _, args, _) if self.m.prog.funcs[*id].is_extern() => {
                    self.c_call(*id, args, &e.ty);
                    // C's word that it never returns isn't checked: one
                    // that does stops here, not in whatever follows.
                    if !self.terminated {
                        if !self.m.decls.contains(&TRAP_DECL) {
                            self.m.decls.push(TRAP_DECL);
                        }
                        self.emit("call void @llvm.trap()");
                    }
                    Val::None
                }
                H::Call(id, _, args, _) => {
                    let name = format!("@{}", func_sym(&self.m.prog.funcs[*id]));
                    self.call(false, &name, args, &e.ty, e.span)
                }
                H::CallIndirect(f, args) => {
                    let fp = self.expr(f).s();
                    if self.terminated {
                        return Val::None;
                    }
                    self.call(true, &fp, args, &e.ty, e.span)
                }
                _ => unreachable!(),
            };
            if !self.terminated {
                self.terminate("unreachable");
            }
            return Val::None;
        }
        if e.ty == Type::Never
            && !matches!(
                e.kind,
                H::If(..)
                    | H::Match(..)
                    | H::Loop(_)
                    | H::Block(_)
                    | H::Return(..)
                    | H::Break(..)
                    | H::Continue(..)
                    | H::Local(_)
                    | H::Panic(_)
                    | H::Print(_, hir::PrintTo::Panic(_))
            )
        {
            // An operand never completes (the checker's `operands_diverge`).
            return self.diverging(e);
        }
        match &e.kind {
            // Trait objects (milestone Y).
            H::BoxNew(x) => self.box_new(x, &e.ty, e.span),
            H::Unsize(x) => self.unsize(x, &e.ty),
            H::DynCall(_, slot, args, _) => self.dyn_call(*slot, args, &e.ty, e.span),
            H::Int(v) => Val::S(const_int(e.ty.int().map_or(64, IntTy::bits), *v)),
            H::LayoutOf(op, t, k) => unreachable!("monomorphization makes `{}` of {t:?} ({k:?}) a constant", op.name()),
            H::AssocConst(t, ts, k) => unreachable!("monomorphization makes the constant {k} of {t:?} for {ts:?} its value"),
            H::Float(b) => Val::S(const_f64(*b)),
            H::Bool(b) => Val::S(b.to_string()),
            H::Str(bytes) => Val::M(self.m.str_value(bytes)),
            H::Local(_) if e.ty == Type::Never => Val::None,
            H::Local(id) => {
                let slot = self.slots[*id].clone();
                self.load(&e.ty, slot)
            }
            H::Global(id) => {
                let gl = &self.m.prog.globals[*id];
                let (addr, vol) = (global_addr(gl), gl.shared || (self.c_volatile && gl.extern_));
                self.load_v(&e.ty, addr, vol)
            }
            H::IrqDisable => Val::S(self.val("call i64 @kl_irq_disable()")),
            H::IrqRestore(x) => {
                let t = self.expr(x).s();
                self.emit(format!("call void @kl_irq_restore(i64 {t})"));
                Val::None
            }
            H::WaitShared(cond) => {
                // Test with interrupts off; if the condition is false, sleep
                // until an interrupt is pending (it wakes the CPU but isn't
                // taken while they're off), then turn them on so it is
                // taken, and test again. An interrupt between the test and
                // the sleep can't be missed.
                let (head, sleep, done) = (self.new_label("wait.test"), self.new_label("wait.sleep"), self.new_label("wait.done"));
                self.start(&head);
                let tok = self.val("call i64 @kl_irq_disable()");
                self.c_volatile = true;
                self.frames.push(LFrame { items: Vec::new(), temp: true });
                let c = self.expr(cond).s();
                self.pop_frame(Some(cond.span));
                self.c_volatile = false;
                self.cond_br(&c, &done, &sleep);
                self.start(&sleep);
                self.emit(format!("call void @kl_irq_wait(i64 {tok})"));
                self.emit(format!("call void @kl_irq_restore(i64 {tok})"));
                self.br(&head);
                self.start(&done);
                self.emit(format!("call void @kl_irq_restore(i64 {tok})"));
                Val::None
            }
            H::StructLit(fields) => {
                let tmp = self.alloca(&e.ty, "lit");
                // A union or bitfield struct (milestone Q2) starts zeroed:
                // the bytes no field it is given covers are defined.
                let c_laid = matches!(e.ty, Type::Struct(id) if self.m.prog.structs[id].c_laid());
                if c_laid {
                    self.zero(&e.ty, &tmp);
                }
                for (i, fe) in fields {
                    let v = self.expr(fe);
                    if c_laid && self.m.bit_access(&e.ty, *i, false).is_some() {
                        self.bit_store(&e.ty, &tmp, *i, &v.s(), false);
                        continue;
                    }
                    let fp = self.field_ptr(&e.ty, &tmp, *i);
                    self.store(&fe.ty, v, &fp);
                }
                Val::M(tmp)
            }
            H::ArrayLit(elems) => {
                let tmp = self.alloca(&e.ty, "arr");
                let et = e.ty.elem().unwrap();
                let ell = self.llty(&et);
                for (i, el) in elems.iter().enumerate() {
                    let v = self.expr(el);
                    let p = self.val(format!("getelementptr inbounds {ell}, ptr {tmp}, i64 {i}"));
                    self.store(&et, v, &p);
                }
                Val::M(tmp)
            }
            H::ArrayRepeat(x, n) => self.array_repeat(x, *n, &e.ty),
            H::Unary(op, x) => {
                let v = self.expr(x).s();
                let ll = self.llty(&e.ty);
                Val::S(match (op, &e.ty) {
                    // `-x` flips the sign bit (`-0.0`, `-NaN`), as Rust.
                    (UnOp::Neg, Type::F64) => self.val(format!("fneg double {v}")),
                    (UnOp::Neg, _) => self.val(format!("sub {ll} 0, {v}")),
                    (UnOp::Not, Type::Bool) => self.val(format!("xor i1 {v}, true")),
                    (UnOp::Not, _) => self.val(format!("xor {ll} {v}, -1")),
                })
            }
            H::Binary(op, l, r) => self.binary(*op, l, r, e),
            H::FloatOp(op, args) => self.float_op(*op, args, e.span),
            // An address and a raw pointer (milestone H).
            H::Cast(x) if matches!(x.ty, Type::Ptr(..)) => {
                let v = self.expr(x).s();
                Val::S(self.val(format!("ptrtoint ptr {v} to i64")))
            }
            H::Cast(x) if matches!(e.ty, Type::Ptr(..)) => {
                let v = self.expr(x).s();
                Val::S(self.val(format!("inttoptr i64 {v} to ptr")))
            }
            H::Cast(x) => {
                let v = self.expr(x).s();
                let from = match &x.ty {
                    Type::Enum(id) => Type::Int(self.m.prog.enums[*id].tag),
                    t => t.clone(),
                };
                Val::S(self.cast(v, &from, &e.ty))
            }
            H::Call(id, _, args, _) if self.m.prog.funcs[*id].is_extern() => self.c_call(*id, args, &e.ty),
            H::Call(id, _, args, _) if self.m.prog.funcs[*id].is_intrinsic() => self.intrinsic(*id, args),
            H::Call(id, targs, args, _) => {
                // Monomorphization leaves no type arguments (milestone U).
                assert!(targs.is_empty(), "a generic call reached lowering");
                let name = format!("@{}", func_sym(&self.m.prog.funcs[*id]));
                self.call(false, &name, args, &e.ty, e.span)
            }
            H::FuncRef(id, targs) => {
                assert!(targs.is_empty(), "a generic function value reached lowering");
                Val::S(format!("@{}", func_sym(&self.m.prog.funcs[*id])))
            }
            H::CallIndirect(f, args) => {
                let fp = self.expr(f).s();
                self.call(true, &fp, args, &e.ty, e.span)
            }
            H::Variant(id, vi, vals) => self.variant(*id, *vi, vals, &e.ty),
            H::Match(scrut, arms) => self.match_expr(scrut, arms, &e.ty, e.span),
            H::Print(args, to) => self.print_values(args, *to, e.span),
            H::RegRead(acc) => {
                let base = self.mmio_load(acc.reg, e.span);
                Val::S(self.reg_value(acc, &base, false))
            }
            H::RegWrite(acc, v) => {
                let x = self.expr(v);
                if self.terminated {
                    return Val::None;
                }
                let x = self.as_i64(&x.s(), &acc.ty);
                let tok = self.shadow_lock(acc.reg);
                let base = acc.field.map(|_| self.reg_base(acc.reg, e.span));
                self.reg_store(acc, &x, base, e.span);
                self.shadow_unlock(tok);
                Val::None
            }
            H::RegWait(w) => self.reg_wait(w, &e.ty, e.span),
            H::RegCompound(op, acc, v) => {
                let rhs = self.expr(v);
                if self.terminated {
                    return Val::None;
                }
                let rhs = rhs.s();
                let tok = self.shadow_lock(acc.reg);
                let base = self.reg_base(acc.reg, e.span);
                let shadow = self.m.prog.regs[acc.reg].shadowed;
                let cur = self.reg_value(acc, &base, shadow);
                let r = self.arith(*op, &acc.ty, cur, rhs, &v.ty, e.span);
                let r = self.as_i64(&r, &acc.ty);
                self.reg_store(acc, &r, Some(base), e.span);
                self.shadow_unlock(tok);
                Val::None
            }
            H::Field(base, i) => {
                let b = self.base_addr(base);
                let vol = self.shared_place(e);
                // A bitfield (milestone Q2): its bits, from the bytes holding them.
                if self.m.bit_access(&base.ty, *i, false).is_some() {
                    return self.bit_load(&base.ty, &b, *i, vol);
                }
                let p = self.field_ptr(&base.ty, &b, *i);
                self.load_v(&e.ty, p, vol)
            }
            H::Index(base, idx) => {
                let p = self.elem_addr(base, idx, e.span);
                let vol = self.shared_place(e);
                self.load_v(&e.ty, p, vol)
            }
            H::Slice(base, lo, hi, inclusive) => self.slice(base, lo.as_deref(), hi.as_deref(), *inclusive, e),
            H::Len(base) if matches!((&base.kind, &base.ty), (H::Global(_), Type::Array(..))) => {
                let Type::Array(_, n) = base.ty else { unreachable!() };
                Val::S(n.to_string())
            }
            H::Len(base) => {
                let v = self.expr(base);
                let (_, len) = self.ptr_len(&base.ty, v);
                Val::S(len)
            }
            H::If(cond, then, els) => self.if_expr(cond, then, els.as_deref(), &e.ty),
            H::WaitPoll(cond) => {
                // `while !cond {}`, the C globals in cond read volatile.
                let (head, end) = (self.new_label("wait.poll"), self.new_label("wait.done"));
                self.start(&head);
                self.c_volatile = true;
                self.frames.push(LFrame { items: Vec::new(), temp: true });
                let c = self.expr(cond).s();
                self.pop_frame(Some(cond.span));
                self.c_volatile = false;
                self.cond_br(&c, &end, &head);
                self.start(&end);
                Val::None
            }
            H::While(cond, body) => {
                let (head, bodyl, end) = (self.new_label("while.cond"), self.new_label("while.body"), self.new_label("while.end"));
                self.start(&head);
                self.frames.push(LFrame { items: Vec::new(), temp: true });
                let c = self.expr(cond).s();
                self.pop_frame(Some(cond.span));
                self.cond_br(&c, &bodyl, &end);
                self.start(&bodyl);
                self.loops.push(LoopLabels { continue_to: head.clone(), break_to: end.clone(), broke: false, defer_depth: self.frames.len(), result: None });
                self.block(body);
                self.loops.pop();
                self.br(&head);
                self.start(&end);
                Val::None
            }
            H::Loop(body) => {
                let (head, end) = (self.new_label("loop.body"), self.new_label("loop.end"));
                // A `loop` with a value: its `break`s store it here.
                let result = if matches!(e.ty, Type::Unit | Type::Never) { None } else { Some((self.alloca(&e.ty, "loopv"), e.ty.clone())) };
                self.start(&head);
                self.loops.push(LoopLabels { continue_to: head.clone(), break_to: end.clone(), broke: false, defer_depth: self.frames.len(), result: result.clone() });
                self.block(body);
                let broke = self.loops.pop().unwrap().broke;
                self.br(&head);
                if !broke {
                    // Nothing jumps to `end`, so don't open it.
                    return Val::None;
                }
                self.start(&end);
                match result {
                    Some((slot, t)) => self.load(&t, slot),
                    None => Val::None,
                }
            }
            H::ForRange(..) | H::ForEach(..) | H::ForEachRef(..) if !self.scopes.is_empty() => {
                // With -g, the loop variable lives in a lexical block of
                // the loop's own.
                let depth = self.scopes.len();
                self.push_scope(e.span);
                self.set_loc(e.span);
                let v = self.for_loop(e);
                self.scopes.truncate(depth);
                v
            }
            H::ForRange(..) | H::ForEach(..) | H::ForEachRef(..) => self.for_loop(e),
            H::Block(b) => {
                // `{ xs }` (also `unsafe { xs }`) is a value: when its tail
                // is a place, the code would otherwise hand on that place's
                // storage, which later code (a `for` re-reading a handle,
                // an `append` reading a String's bytes) could see change.
                // The borrow checker takes it for a fresh temporary: make
                // it one. (With deferred statements `block` copies it.)
                let v = self.block(b);
                match (&v, b.tail.as_deref()) {
                    // (A `shared` variable's value is already a volatile copy.)
                    (Val::M(src), Some(t)) if !self.terminated && is_place(t) && !self.shared_place(t) && !b.stmts.iter().any(|s| matches!(s, Stmt::Defer(_))) => {
                        let tmp = self.alloca(&b.ty, "blkv");
                        self.copy(&b.ty, &tmp, &src.clone());
                        Val::M(tmp)
                    }
                    _ => v,
                }
            }
            H::Return(v, x) => {
                let val = match v {
                    Some(x) => self.expr(x),
                    None => Val::None,
                };
                let rt = self.f.ret.clone();
                self.ret(&rt, val, Some(*x));
                Val::None
            }
            // A `box []T` or `[]raw T` with no elements: { null, 0 }.
            H::Null if e.ty.is_aggregate() => {
                let tmp = self.alloca(&e.ty, "null");
                let ll = self.llty(&e.ty);
                self.emit(format!("store {ll} zeroinitializer, ptr {tmp}"));
                Val::M(tmp)
            }
            // (A hidden local's empty value, hoist.rs, may be of a type
            // parameter's instance that isn't a pointer: its zero, the
            // verification's NG1.)
            H::Null => Val::S(
                match &e.ty {
                    Type::Int(_) | Type::Enum(_) => "0",
                    Type::Bool => "false",
                    Type::F64 => "0.0",
                    _ => "null",
                }
                .into(),
            ),
            H::Retype(x) => self.expr(x),
            H::Take(p) => {
                if let H::AddrOf(x) = &crate::borrow::strip(p).kind {
                    self.clear_live(x);
                }
                let a = self.expr(p).s();
                if self.terminated {
                    return Val::None;
                }
                assert!(e.ty != Type::Formatter, "internal error: a `Formatter` is taken: it is no value (the checker refuses this)");
                self.null_check(&a, e.span);
                self.check_ty(&a, &e.ty, e.span);
                let v = match self.load(&e.ty, a.clone()) {
                    Val::M(src) => {
                        let tmp = self.alloca(&e.ty, "taken");
                        self.copy(&e.ty, &tmp, &src);
                        Val::M(tmp)
                    }
                    v => v,
                };
                let ll = self.llty(&e.ty);
                self.emit(format!("store {ll} zeroinitializer, ptr {a}"));
                v
            }
            H::Atomic(op, p, args, ord) => self.atomic(*op, p, args, *ord, &e.ty, e.span),
            H::Swap(a, b) => {
                let pa = self.expr(a).s();
                let pb = self.expr(b).s();
                if self.terminated {
                    return Val::None;
                }
                let Type::Ptr(t, _) = &a.ty else { unreachable!("swap takes pointers") };
                let t = (**t).clone();
                self.null_check(&pa, a.span);
                self.null_check(&pb, b.span);
                self.check_ty(&pa, &t, a.span);
                self.check_ty(&pb, &t, b.span);
                let tmp = self.alloca(&t, "swap");
                self.copy(&t, &tmp, &pa);
                self.copy(&t, &pa, &pb);
                self.copy(&t, &pb, &tmp);
                // The locals' live flags go with their values (AD31, the
                // core review's N1); a local swapped with another place
                // may now hold an empty value: not reported.
                match (self.live_of_ref(a), self.live_of_ref(b)) {
                    (Some(fa), Some(fb)) => {
                        let la = self.val(format!("load i1, ptr {fa}"));
                        let lb = self.val(format!("load i1, ptr {fb}"));
                        self.emit(format!("store i1 {lb}, ptr {fa}"));
                        self.emit(format!("store i1 {la}, ptr {fb}"));
                    }
                    (Some(f), None) | (None, Some(f)) => self.emit(format!("store i1 false, ptr {f}")),
                    (None, None) => {}
                }
                Val::None
            }
            H::Clone(x) => {
                let v = self.expr(x);
                if self.terminated {
                    return Val::None;
                }
                let t = e.ty.clone();
                if !crate::types::owns(&t, &self.m.prog.defs()) {
                    return v;
                }
                let tmp = self.alloca(&t, "clone");
                self.store(&t, v, &tmp);
                let f = self.m.clone_fn(&t);
                let loc = self.m.loc(e.span);
                self.emit(format!("call void {f}(ptr {tmp}, ptr {loc})"));
                self.load(&t, tmp)
            }
            H::AddrOf(x) => Val::S(self.place(x)),
            H::Deref(p) => {
                let a = self.expr(p).s();
                self.null_check(&a, e.span);
                self.check_ty(&a, &e.ty, e.span);
                self.load(&e.ty, a)
            }
            H::Alloc(n) => self.alloc(n.as_deref(), &e.ty, e.span),
            // `drop` of what owns nothing and has no `Drop` (milestone W):
            // the value, evaluated, is all.
            H::Drop(x) if !crate::types::owns(&x.ty, &self.m.prog.defs()) => {
                self.expr(x);
                Val::None
            }
            H::Drop(x) => self.drop_value(x, e.span),
            // `forget(x)` (milestone A): the move is all.
            H::Forget(x) => {
                self.expr(x);
                self.clear_live(x);
                Val::None
            }
            H::Temp(x, plans) => self.temp_value(x, plans, e.span),
            H::MoveOut(x) => self.move_out(x),
            H::Free(x) => {
                let v = self.expr(x);
                let p = match &x.ty {
                    Type::Ptr(..) => v.s(),
                    t => {
                        let a = v.m();
                        self.header_field(t, &a, 0)
                    }
                };
                if self.m.checked {
                    let loc = self.m.loc(e.span);
                    self.emit(format!("call void @kl_free_at(ptr {p}, ptr {loc})"));
                } else {
                    self.emit(format!("call void @kl_free(ptr {p})"));
                }
                Val::None
            }
            H::Cap(x) => {
                let a = self.expr(x).m();
                Val::S(self.header_field(&x.ty, &a, 2))
            }
            H::Append(p, vals) => {
                self.append(p, vals, e.span);
                Val::None
            }
            H::Reserve(p, n) => {
                self.reserve(p, n, e.span);
                Val::None
            }
            H::Panic(msg) => {
                let v = self.expr(msg);
                if self.terminated {
                    return Val::None;
                }
                let (p, l) = self.ptr_len(&msg.ty, v);
                self.check(&p, &l, msg.span);
                let loc = self.m.loc(e.span);
                self.panic_call(format!("call void @kl_panic(ptr {p}, i64 {l}, ptr {loc})"));
                Val::None
            }
            H::EmptyGrowable => {
                let tmp = self.alloca(&e.ty, "dyn");
                for (i, init) in ["ptr null", "i64 0", "i64 0"].iter().enumerate() {
                    let fp = self.val(format!("getelementptr inbounds {DYN_TY}, ptr {tmp}, i32 0, i32 {i}"));
                    self.emit(format!("store {init}, ptr {fp}"));
                }
                Val::M(tmp)
            }
            H::Break(depth, value, xid) => {
                let k = self.loops.len() - 1 - depth;
                // The value is computed (and stored) before the deferred
                // statements of the scopes being left run, as for `return`.
                if let Some(x) = value {
                    let v = self.expr(x);
                    if self.terminated {
                        return Val::None;
                    }
                    if let Some((slot, t)) = self.loops[k].result.clone() {
                        self.store(&t, v, &slot);
                    }
                }
                let l = self.loops[k].break_to.clone();
                self.run_defers(self.loops[k].defer_depth, Some(*xid));
                if self.br(&l) {
                    self.loops[k].broke = true;
                }
                Val::None
            }
            H::Continue(depth, xid) => {
                let k = self.loops.len() - 1 - depth;
                let l = self.loops[k].continue_to.clone();
                self.run_defers(self.loops[k].defer_depth, Some(*xid));
                self.br(&l);
                Val::None
            }
            H::Equal(ne, l, r) => self.equal(*ne, l, r, e.span),
            H::Order(op, l, r) if l.ty.elem().is_none() || matches!(l.ty, Type::Struct(_) | Type::Tagged(_)) => self.order_user(*op, l, r, e.span),
            H::Order(op, l, r) => self.order(*op, l, r, e.span),
            H::Cmp(total, l, r) => self.cmp_values(*total, l, r, &e.ty, e.span),
        }
    }

    // ---- device registers ------------------------------------------------

    /// The register's name as a byte constant (pointer, length), for the
    /// runtime's messages.
    fn reg_name_const(&mut self, r: RegId) -> (String, usize) {
        let name = self.m.prog.regs[r].full_name.clone();
        (self.m.bytes(name.as_bytes()), name.len())
    }

    /// Declare a runtime function this program calls (once).
    fn need_decl(&mut self, d: &'static str) {
        if !self.m.decls.contains(&d) {
            self.m.decls.push(d);
        }
    }

    /// A call of one of lib/cpu.kl's intrinsics (milestone H). On
    /// KlaussCPU an instruction in inline assembly (MFSR, MTSR, WAIT,
    /// DELAYR, DCBZ, TLBWI, TLBR, TLBP, TLBINV), side-effecting and a
    /// compiler barrier for memory; SYSCALL a runtime function;
    /// the cache operations a runtime function writing the cache
    /// controller's registers (bare metal; the checker refuses them under
    /// Linux). On the PC the mock's functions, which log what they do.
    /// `fence` is LLVM's `fence seq_cst` everywhere.
    fn intrinsic(&mut self, id: usize, args: &'a [hir::Expr]) -> Val {
        let key = self.m.prog.funcs[id].name.clone();
        let name = key.rsplit('.').next().unwrap_or(&key).to_string();
        let mock = self.m.target == Target::X86_64Linux;
        // The system register: a constant variant of `cpu.Sr`.
        let sr = |me: &Self| match &args[0].kind {
            H::Variant(eid, vi, _) => {
                let v = &me.m.prog.enums[*eid].variants[*vi];
                (v.value as u64, format!("Sr.{}", v.name))
            }
            _ => unreachable!("the checker requires a constant system register"),
        };
        let vals: Vec<String> = args.iter().map(|a| self.expr(a).s()).collect();
        if self.terminated {
            return Val::None;
        }
        let cache_op = |n: &str| match n {
            "dcache_flush" => Some(0),
            "dcache_invalidate" => Some(1),
            "icache_invalidate" => Some(2),
            "dcache_clean_range" => Some(3),
            "dcache_invalidate_range" => Some(4),
            "icache_invalidate_range" => Some(5),
            _ => None,
        };
        // lib/atomic.kl's fences (milestone Q2), a constant ordering.
        if key == "atomic.fence" || key == "atomic.compiler_fence" {
            let H::Variant(eid, vi, _) = &args[0].kind else { unreachable!("the checker requires a constant ordering") };
            let o = hir::AtomicOrder::from_name(&self.m.prog.enums[*eid].variants[*vi].name).expect("an atomic.Ordering");
            let scope = if key == "atomic.compiler_fence" { "syncscope(\"singlethread\") " } else { "" };
            self.emit(format!("fence {scope}{}", o.llvm()));
            return Val::None;
        }
        if let Some(op) = cache_op(&name) {
            self.need_decl(CPU_CACHE_DECL);
            let (a, l) = if vals.len() == 2 { (vals[0].clone(), vals[1].clone()) } else { ("0".into(), "0".into()) };
            self.emit(format!("call void @kl_cpu_cache(i64 {op}, i64 {a}, i64 {l})"));
            return Val::None;
        }
        match name.as_str() {
            "fence" => {
                self.emit("fence seq_cst");
                Val::None
            }
            "mfsr" | "cycle" => {
                let (n, shown) = if name == "cycle" { (8, "Sr.CYCLE".to_string()) } else { sr(self) };
                if mock {
                    self.need_decl(CPU_MFSR_DECL);
                    let np = self.m.bytes(shown.as_bytes());
                    Val::S(self.val(format!("call i64 @kl_cpu_mfsr(i64 {n}, ptr {np}, i64 {})", shown.len())))
                } else {
                    Val::S(self.val(format!("call i64 asm sideeffect \"mfsr $0, $1\", \"=r,i,~{{memory}}\"(i64 {n})")))
                }
            }
            "mtsr" => {
                let (n, shown) = sr(self);
                let v = &vals[1];
                if mock {
                    self.need_decl(CPU_MTSR_DECL);
                    let np = self.m.bytes(shown.as_bytes());
                    self.emit(format!("call void @kl_cpu_mtsr(i64 {n}, i64 {v}, ptr {np}, i64 {})", shown.len()));
                } else {
                    self.emit(format!("call void asm sideeffect \"mtsr $0, $1\", \"i,r,~{{memory}}\"(i64 {n}, i64 {v})"));
                }
                Val::None
            }
            "wait" => {
                if mock {
                    self.need_decl(CPU_WAIT_DECL);
                    self.emit("call void @kl_cpu_wait()");
                } else {
                    self.emit("call void asm sideeffect \"wait\", \"~{memory}\"()");
                }
                Val::None
            }
            "delay" => {
                let v = &vals[0];
                if mock {
                    self.need_decl(CPU_DELAY_DECL);
                    self.emit(format!("call void @kl_cpu_delay(i64 {v})"));
                } else {
                    self.emit(format!("call void asm sideeffect \"delayr $0\", \"r,~{{memory}}\"(i64 {v})"));
                }
                Val::None
            }
            "dcbz" => {
                let v = &vals[0];
                if mock {
                    self.need_decl(CPU_DCBZ_DECL);
                    self.emit(format!("call void @kl_cpu_dcbz(i64 {v})"));
                } else {
                    self.emit(format!("call void asm sideeffect \"dcbz $0\", \"r,~{{memory}}\"(i64 {v})"));
                }
                Val::None
            }
            // Milestone Q2: the TLB's instructions, and SYSCALL (a runtime
            // function on every target that has it: it writes Kl's
            // buffered standard output out first; the checker refuses it
            // on bare metal).
            "tlbwi" | "tlbr" | "tlbp" | "tlbinv" => {
                if mock {
                    let op = ["tlbwi", "tlbr", "tlbp", "tlbinv"].iter().position(|n| *n == name).unwrap();
                    self.need_decl(CPU_TLB_DECL);
                    self.emit(format!("call void @kl_cpu_tlb(i64 {op})"));
                } else {
                    self.emit(format!("call void asm sideeffect \"{name}\", \"~{{memory}}\"()"));
                }
                Val::None
            }
            "syscall" => {
                self.need_decl(CPU_SYSCALL_DECL);
                let a: Vec<String> = vals.iter().map(|v| format!("i64 {v}")).collect();
                Val::S(self.val(format!("call i64 @kl_cpu_syscall({})", a.join(", "))))
            }
            other => unreachable!("no intrinsic `{other}` in lib/cpu.kl"),
        }
    }

    /// Read the whole register: one 64-bit access.
    fn mmio_load(&mut self, r: RegId, span: Span) -> String {
        let addr = const_int(64, self.m.prog.regs[r].addr);
        match self.m.mmio {
            Mmio::Direct => {
                let p = self.val(format!("inttoptr i64 {addr} to ptr"));
                self.val(format!("load volatile i64, ptr {p}, align 8"))
            }
            Mmio::Linux | Mmio::Mock => {
                let (np, nl) = self.reg_name_const(r);
                let loc = self.m.loc(span);
                self.val(format!("call i64 @kl_mmio_read(i64 {addr}, ptr {np}, i64 {nl}, ptr {loc})"))
            }
        }
    }

    /// Write the whole register: one 64-bit access.
    fn mmio_store(&mut self, r: RegId, v: &str, span: Span) {
        let addr = const_int(64, self.m.prog.regs[r].addr);
        match self.m.mmio {
            Mmio::Direct => {
                let p = self.val(format!("inttoptr i64 {addr} to ptr"));
                self.emit(format!("store volatile i64 {v}, ptr {p}, align 8"));
            }
            Mmio::Linux | Mmio::Mock => {
                let (np, nl) = self.reg_name_const(r);
                let loc = self.m.loc(span);
                self.emit(format!("call void @kl_mmio_write(i64 {addr}, i64 {v}, ptr {np}, i64 {nl}, ptr {loc})"));
            }
        }
    }

    /// `wait change`: the runtime's `kl_mmio_wait(addr, mask, old, timeout,
    /// timeout_signed, scale, &value, name, len, loc)` waits until
    /// `(register & mask) != (old & mask)` (1, with the register in
    /// `value`) or the timeout passes (0). `scale` is the timeout's unit
    /// in ms, 0 for no timeout. On every target, so that the Linux driver's
    /// wait, the mock's and the bare-metal polling loop are in one place.
    fn reg_wait(&mut self, w: &'a hir::RegWait, ty: &Type, span: Span) -> Val {
        let acc = &w.acc;
        let def = &self.m.prog.regs[acc.reg];
        let addr = const_int(64, def.addr);
        let (lo, width) = acc.field.unwrap_or((0, def.read.map_or(64, |s| s.width)));
        let fmask = if width >= 64 { u64::MAX } else { (1u64 << width) - 1 };
        let mask = const_int(64, fmask << lo);
        let old = match &w.old {
            Some(o) => {
                let v = self.expr(o).s();
                let v = self.as_i64(&v, &acc.ty);
                let v = self.val(format!("and i64 {v}, {}", const_int(64, fmask)));
                if lo > 0 { self.val(format!("shl i64 {v}, {lo}")) } else { v }
            }
            None => self.mmio_load(acc.reg, span),
        };
        let (t, signed, scale) = match &w.within {
            Some((t, scale, _)) => {
                let v = self.expr(t).s();
                let signed = t.ty.int().is_some_and(IntTy::signed);
                (self.widen_i64(v, &t.ty), signed as u8, *scale)
            }
            None => ("0".to_string(), 0, 0),
        };
        let slot = self.alloca_ll("i64", "waitv");
        let (np, nl) = self.reg_name_const(acc.reg);
        let loc = self.m.loc(span);
        let changed = self.val(format!(
            "call i64 @kl_mmio_wait(i64 {addr}, i64 {mask}, i64 {old}, i64 {t}, i64 {signed}, i64 {scale}, ptr {slot}, ptr {np}, i64 {nl}, ptr {loc})"
        ));
        let Some((_, _, els)) = &w.within else {
            let raw = self.val(format!("load i64, ptr {slot}"));
            return Val::S(self.reg_value(acc, &raw, false));
        };
        let has_value = !matches!(ty, Type::Unit | Type::Never);
        let res = if has_value { Some(self.alloca(ty, "waitr")) } else { None };
        let c = self.val(format!("icmp ne i64 {changed}, 0"));
        let (yes, no, end) = (self.new_label("wait.changed"), self.new_label("wait.timeout"), self.new_label("wait.end"));
        self.cond_br(&c, &yes, &no);
        self.start(&yes);
        if let Some(r) = &res {
            let raw = self.val(format!("load i64, ptr {slot}"));
            let v = self.reg_value(acc, &raw, false);
            self.store(ty, Val::S(v), r);
        }
        self.br(&end);
        self.start(&no);
        let v = self.block(els);
        if let Some(r) = res.as_ref().filter(|_| !self.terminated) {
            self.store(ty, v, r);
        }
        self.start(&end);
        match res {
            Some(r) => self.load(ty, r),
            None => Val::None,
        }
    }

    /// A write to a `shadowed` register in a program with handlers runs
    /// with interrupts off: from reading the copy to writing the register,
    /// so that a handler's write to the same register can't come between
    /// (and be lost, or leave the copy and the register different).
    /// Returns the `kl_irq_disable` token, if any.
    fn shadow_lock(&mut self, r: RegId) -> Option<String> {
        if !self.m.prog.regs[r].shadowed || self.m.prog.handlers.is_empty() {
            return None;
        }
        Some(self.val("call i64 @kl_irq_disable()"))
    }

    fn shadow_unlock(&mut self, tok: Option<String>) {
        if let Some(t) = tok.filter(|_| !self.terminated) {
            self.emit(format!("call void @kl_irq_restore(i64 {t})"));
        }
    }

    /// What a field write or `op=` starts from: the shadow copy, or the
    /// register read.
    fn reg_base(&mut self, r: RegId, span: Span) -> String {
        let def = &self.m.prog.regs[r];
        if def.shadowed {
            let g = format!("@kl.shadow.{}", def.full_name);
            self.val(format!("load i64, ptr {g}, align 8"))
        } else {
            self.mmio_load(r, span)
        }
    }

    /// The value of `acc` (of type `acc.ty`) in the raw register value
    /// `base`: the field's bits, or the register's bits within its read
    /// width (its write width when `base` is the shadow copy).
    fn reg_value(&mut self, acc: &hir::RegAccess, base: &str, from_shadow: bool) -> String {
        let def = &self.m.prog.regs[acc.reg];
        let (lo, width) = match acc.field {
            Some(f) => f,
            None => (0, if from_shadow { def.write } else { def.read }.map_or(64, |s| s.width)),
        };
        let mut v = base.to_string();
        if lo > 0 {
            v = self.val(format!("lshr i64 {v}, {lo}"));
        }
        if width < 64 {
            v = self.val(format!("and i64 {v}, {}", const_int(64, (1u64 << width) - 1)));
        }
        match &acc.ty {
            Type::Bool => self.val(format!("icmp ne i64 {v}, 0")),
            t => {
                let bits = self.int_bits(t);
                if bits < 64 { self.val(format!("trunc i64 {v} to i{bits}")) } else { v }
            }
        }
    }

    /// Bits of an integer or C-like enum type.
    fn int_bits(&self, t: &Type) -> u32 {
        match t {
            Type::Int(i) => i.bits(),
            Type::Enum(id) => self.m.prog.enums[*id].tag.bits(),
            _ => 64,
        }
    }

    /// A bool, integer or C-like enum value as the i64 of its bits.
    fn as_i64(&mut self, v: &str, t: &Type) -> String {
        match t {
            Type::Bool => self.val(format!("zext i1 {v} to i64")),
            t => {
                let bits = self.int_bits(t);
                if bits < 64 { self.val(format!("zext i{bits} {v} to i64")) } else { v.to_string() }
            }
        }
    }

    /// Write `x` (the i64 bits of the value) to `acc`. A field goes into
    /// `base` (from reg_base); the whole register value is then masked to
    /// the register's write width, kept in the shadow if there is one, and
    /// written.
    fn reg_store(&mut self, acc: &hir::RegAccess, x: &str, base: Option<String>, span: Span) {
        let def = &self.m.prog.regs[acc.reg];
        let (shadowed, wwidth, name) = (def.shadowed, def.write.map_or(64, |s| s.width), def.full_name.clone());
        let mut v = match acc.field {
            None => x.to_string(),
            Some((lo, width)) => {
                let m = if width >= 64 { u64::MAX } else { (1u64 << width) - 1 };
                let keep = self.val(format!("and i64 {}, {}", base.unwrap(), const_int(64, !(m << lo))));
                let f = self.val(format!("and i64 {x}, {}", const_int(64, m)));
                let f = if lo > 0 { self.val(format!("shl i64 {f}, {lo}")) } else { f };
                self.val(format!("or i64 {keep}, {f}"))
            }
        };
        if wwidth < 64 {
            v = self.val(format!("and i64 {v}, {}", const_int(64, (1u64 << wwidth) - 1)));
        }
        if shadowed {
            self.emit(format!("store i64 {v}, ptr @kl.shadow.{name}, align 8"));
        }
        self.mmio_store(acc.reg, &v, span);
    }

    /// `alloc(T)` (`ty` is `*T`) or `alloc([]T, n)`: zeroed heap memory.
    fn alloc(&mut self, n: Option<&'a hir::Expr>, ty: &Type, span: Span) -> Val {
        let (elem, count) = match (ty, n) {
            (Type::Slice(t, _), Some(n)) => {
                let v = self.expr(n).s();
                let mut count = self.widen_i64(v, &n.ty);
                if n.ty.int().is_some_and(|t| !t.signed()) {
                    // A u64 above i64's range is a huge length, not a
                    // negative one: make it one the runtime can't satisfy.
                    let neg = self.val(format!("icmp slt i64 {count}, 0"));
                    count = self.val(format!("select i1 {neg}, i64 9223372036854775807, i64 {count}"));
                }
                ((**t).clone(), count)
            }
            (Type::Ptr(t, _), _) => ((**t).clone(), "1".to_string()),
            _ => unreachable!("alloc's type is checked"),
        };
        let ell = self.llty(&elem);
        let end = self.val(format!("getelementptr {ell}, ptr null, i64 1"));
        let size = self.val(format!("ptrtoint ptr {end} to i64"));
        let loc = self.m.loc(span);
        let (_, a) = crate::types::size_align(&elem, &self.m.prog.defs());
        let p = if a > 8 {
            // Milestone Q2: a type aligned beyond the C heap's 8 bytes.
            self.need_decl(ALLOC_ALIGNED_DECL);
            self.val(format!("call ptr @kl_alloc_aligned(i64 {count}, i64 {size}, i64 {a}, ptr {loc})"))
        } else {
            self.val(format!("call ptr @kl_alloc(i64 {count}, i64 {size}, ptr {loc})"))
        };
        if n.is_none() {
            return Val::S(p);
        }
        let tmp = self.alloca(ty, "heap");
        let pp = self.val(format!("getelementptr inbounds {{ ptr, i64 }}, ptr {tmp}, i32 0, i32 0"));
        self.emit(format!("store ptr {p}, ptr {pp}"));
        let lp = self.val(format!("getelementptr inbounds {{ ptr, i64 }}, ptr {tmp}, i32 0, i32 1"));
        self.emit(format!("store i64 {count}, ptr {lp}"));
        Val::M(tmp)
    }

    /// `append(p, vals...)` to the `[dyn]T` or String that `p` points to.
    /// `v.reserve(n)` (milestone E, plan §35.4): `append`'s growth call
    /// with `n` (the runtime does nothing for `n <= 0` or room enough).
    fn reserve(&mut self, p: &'a hir::Expr, n: &'a hir::Expr, span: Span) {
        let hdr = self.expr(p).s();
        let nv = self.expr(n).s();
        if self.terminated {
            return;
        }
        self.null_check(&hdr, p.span);
        if self.m.checked {
            let t = p.ty.clone();
            let Type::Ptr(target, _) = &t else { unreachable!() };
            self.check_ty(&hdr, target, p.span);
        }
        let loc = self.m.loc(span);
        let Type::Ptr(target, _) = &p.ty else { unreachable!() };
        let Type::Dyn(elem) = &**target else { unreachable!("reserve on {:?}", p.ty) };
        let ell = self.llty(elem);
        let end = self.val(format!("getelementptr {ell}, ptr null, i64 1"));
        let size = self.val(format!("ptrtoint ptr {end} to i64"));
        let (_, a) = crate::types::size_align(elem, &self.m.prog.defs());
        if a > 8 {
            self.need_decl(DYN_RESERVE_ALIGNED_DECL);
            self.emit(format!("call void @kl_dyn_reserve_aligned(ptr {hdr}, i64 {nv}, i64 {size}, i64 {a}, ptr {loc})"));
        } else {
            self.emit(format!("call void @kl_dyn_reserve(ptr {hdr}, i64 {nv}, i64 {size}, ptr {loc})"));
        }
    }

    fn append(&mut self, p: &'a hir::Expr, vals: &'a [hir::Expr], span: Span) {
        let hdr = self.expr(p).s();
        // Evaluate every value first. Aggregates are copied, since one may
        // live in the very array that growing is about to move.
        // A String target formats str and String values: a str is taken
        // as (data, len) now; a String's length is taken now and its data
        // at the append (it may be the target itself, which may have grown
        // since). Other aggregates (also str and String elements of a
        // [dyn]) are copied now.
        let to_string = matches!(&p.ty, Type::Ptr(t, _) if **t == Type::String);
        let mut vs = Vec::new();
        let mut snaps: Vec<Option<(String, String)>> = Vec::new();
        for a in vals {
            let v = self.expr(a);
            let mut snap = None;
            let v = match v {
                Val::M(src) if to_string && a.ty == Type::Str => {
                    snap = Some(self.ptr_len(&Type::Str, Val::M(src.clone())));
                    Val::M(src)
                }
                Val::M(src) if to_string && a.ty == Type::String => {
                    let len = self.header_field(&Type::String, &src, 1);
                    snap = Some((String::new(), len));
                    Val::M(src)
                }
                Val::M(src) => {
                    let tmp = self.alloca(&a.ty, "app");
                    self.copy(&a.ty, &tmp, &src);
                    Val::M(tmp)
                }
                v => v,
            };
            vs.push(v);
            snaps.push(snap);
        }
        if self.terminated {
            return;
        }
        self.null_check(&hdr, p.span);
        if self.m.checked {
            let t = p.ty.clone();
            let Type::Ptr(target, _) = &t else { unreachable!() };
            self.check_ty(&hdr, target, p.span);
        }
        let loc = self.m.loc(span);
        let Type::Ptr(target, _) = &p.ty else { unreachable!() };
        match &**target {
            Type::Dyn(elem) => {
                let ell = self.llty(elem);
                let end = self.val(format!("getelementptr {ell}, ptr null, i64 1"));
                let size = self.val(format!("ptrtoint ptr {end} to i64"));
                let (_, a) = crate::types::size_align(elem, &self.m.prog.defs());
                if a > 8 {
                    // Milestone Q2: elements aligned beyond 8.
                    self.need_decl(DYN_RESERVE_ALIGNED_DECL);
                    self.emit(format!("call void @kl_dyn_reserve_aligned(ptr {hdr}, i64 {}, i64 {size}, i64 {a}, ptr {loc})", vs.len()));
                } else {
                    self.emit(format!("call void @kl_dyn_reserve(ptr {hdr}, i64 {}, i64 {size}, ptr {loc})", vs.len()));
                }
                let lp = self.val(format!("getelementptr inbounds {DYN_TY}, ptr {hdr}, i32 0, i32 1"));
                for v in vs {
                    let data = self.header_field(target, &hdr, 0);
                    let len = self.val(format!("load i64, ptr {lp}"));
                    let slot = self.val(format!("getelementptr inbounds {ell}, ptr {data}, i64 {len}"));
                    self.store(elem, v, &slot);
                    let n = self.val(format!("add i64 {len}, 1"));
                    self.emit(format!("store i64 {n}, ptr {lp}"));
                }
            }
            _ => {
                // A String: one runtime call gets every value as a part
                // `{ kind, ptr, n }` (0 bytes, 1 signed, 2 unsigned, 3 bool),
                // so a value that points into the String itself survives
                // the String growing.
                let parts = self.alloca_ll(&format!("[{} x {{ i64, ptr, i64 }}]", vs.len()), "parts");
                // Values the parts don't format (milestone P: any value)
                // are formatted into temporary Strings first, freed after.
                let mut temps = Vec::new();
                for (i, ((a, v), snap)) in vals.iter().zip(vs).zip(snaps).enumerate() {
                    // A C-like enum with its own `Display` or `Debug` is
                    // formatted by it (milestone W's review, core M-4).
                    let user = matches!(a.ty, Type::Enum(_)) && (self.m.user_fn(crate::types::TraitId::Display, "fmt", &a.ty).is_some() || self.m.user_fn(crate::types::TraitId::Debug, "fmt", &a.ty).is_some());
                    let (v, snap) = if (crate::check::printable(&a.ty) || a.ty.is_flexible()) && !user {
                        (v, snap)
                    } else {
                        let (t, p, l) = self.format_temp(a, v, span);
                        temps.push(p.clone());
                        let _ = t;
                        (Val::None, Some((p, l)))
                    };
                    let (kind, p, n) = match (&a.ty, snap) {
                        (Type::Str, Some((sp, sl))) => {
                            self.check(&sp, &sl, a.span);
                            (0, sp, sl)
                        }
                        (Type::String, Some((_, sl))) => {
                            let sp = self.header_field(&Type::String, &v.m(), 0);
                            self.check(&sp, &sl, a.span);
                            (0, sp, sl)
                        }
                        (Type::Bool, _) => (3, "null".into(), self.val(format!("zext i1 {} to i64", v.s()))),
                        (Type::Int(t), _) => (if t.signed() { 1 } else { 2 }, "null".into(), self.widen_i64(v.s(), &a.ty)),
                        (Type::Enum(id), None) => {
                            let (p, l) = self.enum_name(*id, &v.s());
                            (0, p, l)
                        }
                        (_, Some((p, l))) => (0, p, l),
                        _ => continue,
                    };
                    let base = format!("getelementptr inbounds [{} x {{ i64, ptr, i64 }}], ptr {parts}, i64 0, i64 {i}", vals.len());
                    for (f, val) in [("i64", kind.to_string()), ("ptr", p), ("i64", n)].into_iter().enumerate() {
                        let fp = self.val(format!("{base}, i32 {f}"));
                        self.emit(format!("store {} {}, ptr {fp}", val.0, val.1));
                    }
                }
                self.emit(format!(
                    "call void @kl_string_append_parts(ptr {hdr}, ptr {parts}, i64 {}, ptr {loc})",
                    vals.len()
                ));
                for p in temps {
                    if self.m.checked {
                        self.emit(format!("call void @kl_free_at(ptr {p}, ptr {loc})"));
                    } else {
                        self.emit(format!("call void @kl_free(ptr {p})"));
                    }
                }
            }
        }
    }

    /// An expression whose operand never completes: evaluate the operands
    /// in order up to that one; nothing after it is generated.
    fn diverging(&mut self, e: &'a hir::Expr) -> Val {
        let kids: Vec<&'a hir::Expr> = match &e.kind {
            H::Unary(_, x)
            | H::Cast(x)
            | H::Field(x, _)
            | H::Len(x)
            | H::Cap(x)
            | H::ArrayRepeat(x, _)
            | H::AddrOf(x)
            | H::Deref(x)
            | H::Retype(x)
            | H::Take(x)
            | H::Clone(x)
            | H::Free(x)
            | H::Drop(x) => vec![x],
            H::Swap(a, b) => vec![a, b],
            H::Atomic(_, p, args, _) => std::iter::once(&**p).chain(args.iter()).collect(),
            H::Alloc(n) => n.iter().map(|x| &**x).collect(),
            H::RegWrite(_, v) | H::RegCompound(_, _, v) => vec![v],
            H::Append(p, args) => std::iter::once(&**p).chain(args.iter()).collect(),
            H::Reserve(p, n) => vec![&**p, &**n],
            H::Binary(_, l, r) | H::Index(l, r) => vec![l, r],
            H::Call(_, _, args, _) | H::Print(args, _) | H::ArrayLit(args) | H::Variant(_, _, args) | H::FloatOp(_, args) => args.iter().collect(),
            H::CallIndirect(f, args) => std::iter::once(&**f).chain(args.iter()).collect(),
            H::Match(x, _) => vec![x],
            H::StructLit(fields) => fields.iter().map(|(_, x)| x).collect(),
            H::Slice(b, lo, hi, _) => [Some(&**b), lo.as_deref(), hi.as_deref()].into_iter().flatten().collect(),
            H::ForRange(_, lo, hi, _, _) => vec![lo, hi],
            H::Equal(_, l, r) | H::Order(_, l, r) | H::Cmp(_, l, r) => vec![l, r],
            H::ForEach(_, seq, _) | H::ForEachRef(_, seq, _, _) => vec![seq],
            H::RegWait(w) => w.old.iter().chain(w.within.iter().map(|(t, _, _)| t)).collect(),
            _ => vec![],
        };
        for k in kids {
            self.expr(k);
            if self.terminated {
                return Val::None;
            }
        }
        self.terminate("unreachable");
        Val::None
    }

    fn array_repeat(&mut self, x: &'a hir::Expr, n: u64, ty: &Type) -> Val {
        let tmp = self.alloca(ty, "arr");
        let v = self.expr(x);
        // Copy the value now: it may be a variable that the loop below
        // would otherwise read again.
        let v = match v {
            Val::M(src) => {
                let own = self.alloca(&x.ty, "rep");
                self.copy(&x.ty, &own, &src);
                Val::M(own)
            }
            v => v,
        };
        let ell = self.llty(&x.ty);
        let ctr = self.alloca_ll("i64", "idx");
        self.emit(format!("store i64 0, ptr {ctr}"));
        let (head, bodyl, end) = (self.new_label("rep.cond"), self.new_label("rep.body"), self.new_label("rep.end"));
        self.start(&head);
        let i = self.val(format!("load i64, ptr {ctr}"));
        let c = self.val(format!("icmp ult i64 {i}, {n}"));
        self.cond_br(&c, &bodyl, &end);
        self.start(&bodyl);
        let p = self.val(format!("getelementptr inbounds {ell}, ptr {tmp}, i64 {i}"));
        self.store(&x.ty, v, &p);
        let i2 = self.val(format!("add i64 {i}, 1"));
        self.emit(format!("store i64 {i2}, ptr {ctr}"));
        self.br(&head);
        self.start(&end);
        Val::M(tmp)
    }

    fn if_expr(&mut self, cond: &'a hir::Expr, then: &'a hir::Block, els: Option<&'a hir::Expr>, ty: &Type) -> Val {
        let has_value = !matches!(ty, Type::Unit | Type::Never);
        let slot = if has_value { Some(self.alloca(ty, "ifv")) } else { None };
        // The condition is a temporary scope (milestone A).
        self.frames.push(LFrame { items: Vec::new(), temp: true });
        let c = self.expr(cond).s();
        self.pop_frame(Some(cond.span));
        let (tl, el, end) = (self.new_label("if.then"), self.new_label("if.else"), self.new_label("if.end"));
        self.cond_br(&c, &tl, if els.is_some() { &el } else { &end });
        // Is `end` reachable? Always without an else; otherwise only from a
        // branch that completes.
        let mut reach_end = els.is_none();
        self.start(&tl);
        let v = self.block(then);
        if let Some(s) = slot.as_ref().filter(|_| !self.terminated) {
            self.store(ty, v, s);
        }
        reach_end |= self.br(&end);
        if let Some(x) = els {
            self.start(&el);
            // (A temporary scope of its own, as in borrow.rs.)
            self.frames.push(LFrame { items: Vec::new(), temp: true });
            let v = self.expr(x);
            if let Some(s) = slot.as_ref().filter(|_| !self.terminated) {
                self.store(ty, v, s);
            }
            self.pop_frame(Some(x.span));
            reach_end |= self.br(&end);
        }
        if !reach_end {
            return Val::None;
        }
        self.start(&end);
        match slot {
            Some(s) => self.load(ty, s),
            None => Val::None,
        }
    }

    fn binary(&mut self, op: BinOp, l: &'a hir::Expr, r: &'a hir::Expr, e: &'a hir::Expr) -> Val {
        if matches!(op, BinOp::LogAnd | BinOp::LogOr) {
            // Short circuit through a slot (mem2reg makes it a phi).
            let slot = self.alloca(&Type::Bool, "sc");
            let a = self.expr(l).s();
            self.emit(format!("store i1 {a}, ptr {slot}"));
            let (rhs, end) = (self.new_label("sc.rhs"), self.new_label("sc.end"));
            if op == BinOp::LogAnd {
                self.cond_br(&a, &rhs, &end);
            } else {
                self.cond_br(&a, &end, &rhs);
            }
            self.start(&rhs);
            // The right operand is a temporary scope (milestone A).
            self.frames.push(LFrame { items: Vec::new(), temp: true });
            let b = self.expr(r).s();
            self.emit(format!("store i1 {b}, ptr {slot}"));
            self.pop_frame(Some(r.span));
            self.start(&end);
            return Val::S(self.val(format!("load i1, ptr {slot}")));
        }
        let a = self.expr(l).s();
        let b = self.expr(r).s();
        if op.is_comparison() && l.ty == Type::F64 {
            // IEEE: ordered comparisons are false with a NaN; `!=` is true.
            let pred = match op {
                BinOp::Eq => "oeq",
                BinOp::Ne => "une",
                BinOp::Lt => "olt",
                BinOp::Le => "ole",
                BinOp::Gt => "ogt",
                _ => "oge",
            };
            return Val::S(self.val(format!("fcmp {pred} double {a}, {b}")));
        }
        if op.is_comparison() {
            // (A C-like enum's derived order is its value's, milestone W.)
            let signed = l.ty.int().is_some_and(IntTy::signed) || matches!(l.ty, Type::Enum(id) if self.m.prog.enums[id].tag.signed());
            let pred = match (op, signed) {
                (BinOp::Eq, _) => "eq",
                (BinOp::Ne, _) => "ne",
                (BinOp::Lt, true) => "slt",
                (BinOp::Le, true) => "sle",
                (BinOp::Gt, true) => "sgt",
                (BinOp::Ge, true) => "sge",
                (BinOp::Lt, false) => "ult",
                (BinOp::Le, false) => "ule",
                (BinOp::Gt, false) => "ugt",
                (BinOp::Ge, false) => "uge",
                _ => unreachable!(),
            };
            let ll = self.llty(&l.ty);
            return Val::S(self.val(format!("icmp {pred} {ll} {a}, {b}")));
        }
        Val::S(self.arith(op, &e.ty, a, b, &r.ty, e.span))
    }

    /// `a op b` for arithmetic, bitwise and shift operators on type `t`
    /// (`bt` is the type of `b`, which differs from `t` only for shifts).
    fn arith(&mut self, op: BinOp, t: &Type, a: String, b: String, bt: &Type, span: Span) -> String {
        if *t == Type::F64 {
            // IEEE arithmetic, no division check (`1.0 / 0.0` is infinity);
            // `%` is `frem`, C's fmod, as Rust's. No fast-math flags: every
            // target rounds each operation the same way.
            let i = match op {
                BinOp::Add => "fadd",
                BinOp::Sub => "fsub",
                BinOp::Mul => "fmul",
                BinOp::Div => "fdiv",
                BinOp::Rem => "frem",
                _ => unreachable!("not an f64 operator: {op:?}"),
            };
            return self.val(format!("{i} double {a}, {b}"));
        }
        let ll = self.llty(t);
        let signed = t.int().is_some_and(IntTy::signed);
        let simple = match op {
            BinOp::Add => Some("add"),
            BinOp::Sub => Some("sub"),
            BinOp::Mul => Some("mul"),
            BinOp::And => Some("and"),
            BinOp::Or => Some("or"),
            BinOp::Xor => Some("xor"),
            _ => None,
        };
        if let Some(i) = simple {
            return self.val(format!("{i} {ll} {a}, {b}"));
        }
        match op {
            BinOp::Shl | BinOp::Shr => {
                let bits = t.int().unwrap().bits();
                let bb = bt.int().unwrap().bits();
                // Bring the amount to the operand's width, then mask it
                // (`x << n` is `x << (n % bits)`, like Rust's wrapping_shl).
                let n = if bb > bits {
                    self.val(format!("trunc i{bb} {b} to {ll}"))
                } else if bb < bits {
                    self.val(format!("zext i{bb} {b} to {ll}"))
                } else {
                    b
                };
                let n = self.val(format!("and {ll} {n}, {}", bits - 1));
                let i = match (op, signed) {
                    (BinOp::Shl, _) => "shl",
                    (_, true) => "ashr",
                    (_, false) => "lshr",
                };
                self.val(format!("{i} {ll} {a}, {n}"))
            }
            BinOp::Div | BinOp::Rem => {
                let zero = self.val(format!("icmp eq {ll} {b}, 0"));
                let (ok, bad) = (self.new_label("div.ok"), self.new_label("div.zero"));
                self.cond_br(&zero, &bad, &ok);
                self.start(&bad);
                let msg: &[u8] = if op == BinOp::Div {
                    b"attempt to divide by zero"
                } else {
                    b"attempt to calculate the remainder with a divisor of zero"
                };
                let mp = self.m.bytes(msg);
                let loc = self.m.loc(span);
                self.panic_call(format!("call void @kl_panic(ptr {mp}, i64 {}, ptr {loc})", msg.len()));
                self.start(&ok);
                if !signed {
                    let i = if op == BinOp::Div { "udiv" } else { "urem" };
                    return self.val(format!("{i} {ll} {a}, {b}"));
                }
                // MIN / -1 overflows (undefined in LLVM). Divide by 1
                // instead and fix the result up: x / -1 = -x (wrapping),
                // x % -1 = 0.
                let m1 = self.val(format!("icmp eq {ll} {b}, -1"));
                let safe = self.val(format!("select i1 {m1}, {ll} 1, {ll} {b}"));
                if op == BinOp::Div {
                    let q = self.val(format!("sdiv {ll} {a}, {safe}"));
                    let neg = self.val(format!("sub {ll} 0, {a}"));
                    self.val(format!("select i1 {m1}, {ll} {neg}, {ll} {q}"))
                } else {
                    let r = self.val(format!("srem {ll} {a}, {safe}"));
                    self.val(format!("select i1 {m1}, {ll} 0, {ll} {r}"))
                }
            }
            _ => unreachable!("not an arithmetic operator: {op:?}"),
        }
    }

    /// `v as to`, from an integer or bool; between integers and f64
    /// (milestone N).
    fn cast(&mut self, v: String, from: &Type, to: &Type) -> String {
        match (from, to) {
            (Type::F64, Type::F64) => return v,
            // Rounding to nearest (sitofp/uitofp are IEEE conversions).
            (Type::Int(i), Type::F64) => {
                let c = if i.signed() { "sitofp" } else { "uitofp" };
                return self.val(format!("{c} i{} {v} to double", i.bits()));
            }
            // Rust's `as`: toward zero, saturating, NaN to 0. Plain
            // fptosi is poison out of range; the saturating intrinsics are
            // defined everywhere.
            (Type::F64, Type::Int(i)) => {
                let s = if i.signed() { "fptosi" } else { "fptoui" };
                let name = format!("@llvm.{s}.sat.i{}.f64", i.bits());
                self.m.need_decl_owned(format!("declare i{} {name}(double)", i.bits()));
                return self.val(format!("call i{} {name}(double {v})", i.bits()));
            }
            _ => {}
        }
        let (fb, signed) = match from {
            Type::Int(i) => (i.bits(), i.signed()),
            _ => (1, false), // bool
        };
        let tb = match to {
            Type::Int(i) => i.bits(),
            _ => 1,
        };
        if fb == tb {
            v
        } else if fb > tb {
            self.val(format!("trunc i{fb} {v} to i{tb}"))
        } else {
            let ext = if signed { "sext" } else { "zext" };
            self.val(format!("{ext} i{fb} {v} to i{tb}"))
        }
    }

    /// A call of `callee`: `@kl.NAME`, or for an indirect call a function
    /// value, already evaluated. Both kinds use the same convention: an
    /// aggregate result through a hidden first pointer, aggregate arguments
    /// as pointers to private copies, scalars by value.
    fn call(&mut self, indirect: bool, callee: &str, args: &'a [hir::Expr], ret: &Type, span: Span) -> Val {
        let mut ops = Vec::new();
        let result = if ret.is_aggregate() {
            let r = self.alloca(ret, "ret");
            ops.push(format!("ptr {r}"));
            Some(r)
        } else {
            None
        };
        for a in args {
            let v = self.expr(a);
            if a.ty.is_aggregate() {
                // Pass a private copy: the callee owns its parameters.
                let tmp = self.alloca(&a.ty, "arg");
                self.store(&a.ty, v, &tmp);
                ops.push(format!("ptr {tmp}"));
            } else {
                let ll = self.llty(&a.ty);
                ops.push(format!("{ll} {}", v.s()));
            }
        }
        if self.terminated {
            return Val::None; // an argument never completed
        }
        if indirect {
            // Calling a null function value panics, after the arguments.
            let isnull = self.val(format!("icmp eq ptr {callee}, null"));
            let (ok, bad) = (self.new_label("call.ok"), self.new_label("call.null"));
            self.cond_br(&isnull, &bad, &ok);
            self.start(&bad);
            let loc = self.m.loc(span);
            self.panic_call(format!("call void @kl_panic_call_null(ptr {loc})"));
            self.start(&ok);
        }
        let ops = ops.join(", ");
        match result {
            Some(r) => {
                self.emit(format!("call void {callee}({ops})"));
                Val::M(r)
            }
            None if matches!(ret, Type::Unit | Type::Never) => {
                self.emit(format!("call void {callee}({ops})"));
                Val::None
            }
            None => {
                let ll = self.llty(ret);
                Val::S(self.val(format!("call {ll} {callee}({ops})")))
            }
        }
    }

    /// A call of the C function `id` (`extern fn`) with C's calling
    /// convention (cabi.rs): the arguments are evaluated in order, as for
    /// a Kl call, then each is passed as the target's C compiler would.
    fn c_call(&mut self, id: usize, args: &'a [hir::Expr], ret: &Type) -> Val {
        use crate::cabi::{Pass, Ret};
        let f: &Func = &self.m.prog.funcs[id];
        let sig = self.m.c_sig(f);
        let (ret_ll, decl) = self.m.c_decl_parts(f);
        // A variadic function's type, for the call (milestone Q2): `i32
        // (ptr, ...)`, the named parameters' LLVM types without attributes.
        let fn_ty = f.variadic.then(|| {
            let mut ts: Vec<String> = decl.iter().map(|p| if p.starts_with("ptr ") { "ptr".to_string() } else { p.trim_end_matches(" signext").trim_end_matches(" zeroext").to_string() }).collect();
            ts.push("...".into());
            format!("{ret_ll} ({})", ts.join(", "))
        });
        let mut d = decl.into_iter();
        let mut ops = Vec::new();
        let result = match &sig.ret {
            Ret::Sret => {
                let r = self.alloca(ret, "ret");
                ops.push(format!("{} {r}", d.next().unwrap()));
                Some(r)
            }
            _ => None,
        };
        for (a, pass) in args.iter().zip(&sig.params) {
            let v = self.expr(a);
            match pass {
                Pass::Scalar(..) => {
                    let v = v.s();
                    ops.push(format!("{} {v}", d.next().unwrap()));
                }
                Pass::Direct(parts) => {
                    // The struct's bytes, read back as the parts.
                    let tmp = self.alloca_ll("[2 x i64]", "carg");
                    self.store(&a.ty, v, &tmp);
                    for (t, off) in parts {
                        let at = self.val(format!("getelementptr i8, ptr {tmp}, i64 {off}"));
                        let x = self.val(format!("load {t}, ptr {at}"));
                        ops.push(format!("{} {x}", d.next().unwrap()));
                    }
                }
                Pass::Indirect(_) => {
                    // A copy: C may change it (KlaussCPU), or copies it
                    // again (x86_64's byval).
                    let tmp = self.alloca(&a.ty, "carg");
                    self.store(&a.ty, v, &tmp);
                    ops.push(format!("{} {tmp}", d.next().unwrap()));
                }
            }
        }
        // The values after a variadic function's named parameters, each
        // a C scalar of its (promoted) type, as clang passes them.
        for a in &args[sig.params.len().min(args.len())..] {
            let v = self.expr(a).s();
            let ll = crate::cabi::scalar_ll(&a.ty, &self.m.prog.defs());
            let ext = crate::cabi::vararg_ext(self.m.target, &a.ty);
            ops.push(if ext.is_empty() { format!("{ll} {v}") } else { format!("{ll} {ext} {v}") });
        }
        if self.terminated {
            return Val::None; // an argument never completed
        }
        let sym = c_symbol(&f.name);
        let ops = ops.join(", ");
        let callee = match &fn_ty {
            Some(t) => format!("{t} @{sym}"),
            None => format!("{ret_ll} @{sym}"),
        };
        let void_callee = match &fn_ty {
            Some(t) => format!("{t} @{sym}"),
            None => format!("void @{sym}"),
        };
        match &sig.ret {
            Ret::Void => {
                self.emit(format!("call {void_callee}({ops})"));
                Val::None
            }
            Ret::Sret => {
                self.emit(format!("call {void_callee}({ops})"));
                Val::M(result.unwrap())
            }
            Ret::Scalar(..) => Val::S(self.val(format!("call {callee}({ops})"))),
            Ret::Direct(parts) => {
                let r = self.val(format!("call {callee}({ops})"));
                let tmp = self.alloca_ll("[2 x i64]", "cret");
                if let [(t, _)] = &parts[..] {
                    self.emit(format!("store {t} {r}, ptr {tmp}"));
                } else {
                    for (j, (t, off)) in parts.iter().enumerate() {
                        let x = self.val(format!("extractvalue {ret_ll} {r}, {j}"));
                        let at = self.val(format!("getelementptr i8, ptr {tmp}, i64 {off}"));
                        self.emit(format!("store {t} {x}, ptr {at}"));
                    }
                }
                Val::M(tmp)
            }
        }
    }

    /// The tag value of variant `vi` of enum `id`, as an operand.
    fn tag_const(&self, id: usize, vi: usize) -> String {
        let e = &self.m.prog.enums[id];
        const_int(e.tag.bits(), e.variants[vi].value as i64 as u64)
    }

    /// `Enum.Variant(vals)`: the tag of a C-like enum, or a tagged union
    /// in a fresh temporary.
    fn variant(&mut self, id: usize, vi: usize, vals: &'a [hir::Expr], ty: &Type) -> Val {
        let tag = self.tag_const(id, vi);
        if !matches!(ty, Type::Tagged(_)) {
            return Val::S(tag);
        }
        let tmp = self.alloca(ty, "variant");
        let ell = self.llty(ty);
        let pi = self.m.payload_idx(id);
        let payload = self.val(format!("getelementptr inbounds {ell}, ptr {tmp}, i32 0, i32 {pi}"));
        let vty = self.payload_ty(id, vi);
        let ftys = self.m.prog.enums[id].variants[vi].fields.clone();
        for (i, x) in vals.iter().enumerate() {
            let v = self.expr(x);
            if x.ty == Type::Unit {
                continue; // `Ok(())`: nothing to store (milestone S)
            }
            let fi = self.m.payload_field_idx(&ftys, i);
            let fp = self.val(format!("getelementptr inbounds {vty}, ptr {payload}, i32 0, i32 {fi}"));
            self.store(&x.ty, v, &fp);
        }
        let bits = self.m.prog.enums[id].tag.bits();
        let tp = self.val(format!("getelementptr inbounds {ell}, ptr {tmp}, i32 0, i32 0"));
        self.emit(format!("store i{bits} {tag}, ptr {tp}"));
        Val::M(tmp)
    }

    /// An atomic operation (milestone H): LLVM's atomic instructions,
    /// sequentially consistent and volatile, on the integer `p` points to.
    /// x86_64 has them; klausscpu-llvm makes an atomic load or store a
    /// plain one (an in-order core) and every read-modify-write and
    /// compare-and-swap a call of `__sync_*`: musl's under Linux (LR/SC),
    /// klausscpu-runtime's src/atomic.c on bare metal (interrupts off in
    /// supervisor mode), which klc links when the IR has one.
    fn atomic(&mut self, op: hir::AtomicOp, p: &'a hir::Expr, args: &'a [hir::Expr], ord: hir::AtomicOrders, ty: &Type, span: Span) -> Val {
        use hir::AtomicOp as O;
        let Type::Ptr(t, _) = &p.ty else { unreachable!("an atomic operation takes a pointer") };
        // A bool (milestone Q2) is a byte holding 0 or 1, as in memory:
        // widened before the operation, compared with 0 after.
        let boolean = **t == Type::Bool;
        let (ll, al, signed) = match **t {
            Type::Int(it) => (format!("i{}", it.bits()), it.bits() / 8, it.signed()),
            Type::Bool => ("i8".to_string(), 1, false),
            _ => unreachable!("an atomic operation on an integer or a bool"),
        };
        let ptr = self.expr(p).s();
        // Through a pointer the program gave (not a `shared` variable's own
        // address): null-checked, and checked in a checked build.
        if !matches!(p.kind, H::AddrOf(_)) {
            self.null_check(&ptr, span);
            self.check_ty(&ptr, t, span);
        }
        let given: Vec<String> = args.iter().map(|a| self.expr(a).s()).collect();
        if self.terminated {
            return Val::None;
        }
        let vals: Vec<String> = if boolean { given.iter().map(|v| self.val(format!("zext i1 {v} to i8"))).collect() } else { given.clone() };
        let back = |me: &mut Self, v: String| if boolean { me.val(format!("icmp ne i8 {v}, 0")) } else { v };
        // The orderings (milestone Q2): seq_cst unless the program gave one.
        let (o, f) = (ord[0].llvm(), ord[1].llvm());
        let rmw = |name: &str| name.to_string();
        let kind = match op {
            O::Load => {
                let v = self.val(format!("load atomic volatile {ll}, ptr {ptr} {o}, align {al}"));
                return Val::S(back(self, v));
            }
            O::Store => {
                self.emit(format!("store atomic volatile {ll} {}, ptr {ptr} {o}, align {al}", vals[0]));
                return Val::None;
            }
            O::CompareExchange => {
                let r = self.val(format!("cmpxchg volatile ptr {ptr}, {ll} {}, {ll} {} {o} {f}, align {al}", vals[0], vals[1]));
                let old = self.val(format!("extractvalue {{ {ll}, i1 }} {r}, 0"));
                let ok = self.val(format!("extractvalue {{ {ll}, i1 }} {r}, 1"));
                let old = back(self, old);
                let vll = if boolean { "i1".to_string() } else { ll.clone() };
                // `Ok(old)` if it stored, else `Err(old)`: both hold the
                // old value as their one value.
                let Type::Tagged(eid) = ty else { unreachable!("compare_exchange gives a Result") };
                let eid = *eid;
                let vi = |n: &str| self.m.prog.enums[eid].variants.iter().position(|v| v.name == n).unwrap();
                let (vok, verr) = (vi("Ok"), vi("Err"));
                let tmp = self.alloca(ty, "cas");
                let ell = self.llty(ty);
                let pi = self.m.payload_idx(eid);
                let payload = self.val(format!("getelementptr inbounds {ell}, ptr {tmp}, i32 0, i32 {pi}"));
                let vty = self.payload_ty(eid, vok);
                let fi = self.m.payload_field_idx(&self.m.prog.enums[eid].variants[vok].fields.clone(), 0);
                let fp = self.val(format!("getelementptr inbounds {vty}, ptr {payload}, i32 0, i32 {fi}"));
                self.emit(format!("store {vll} {old}, ptr {fp}"));
                let bits = self.m.prog.enums[eid].tag.bits();
                let (tok, terr) = (self.tag_const(eid, vok), self.tag_const(eid, verr));
                let tag = self.val(format!("select i1 {ok}, i{bits} {tok}, i{bits} {terr}"));
                let tp = self.val(format!("getelementptr inbounds {ell}, ptr {tmp}, i32 0, i32 0"));
                self.emit(format!("store i{bits} {tag}, ptr {tp}"));
                return Val::M(tmp);
            }
            // A bool's `fetch_nand` (milestone Q2), as Rust's AtomicBool
            // does it: LLVM's `nand` of a byte would store 0xFE or 0xFF,
            // so `!(old & true)` is an `xor` with 1 and `!(old & false)`
            // a swap of 1.
            O::FetchNand if boolean => {
                let (yes, no, join) = (self.new_label("nand.true"), self.new_label("nand.false"), self.new_label("nand.done"));
                self.cond_br(&given[0], &yes, &no);
                self.start(&yes);
                let a = self.val(format!("atomicrmw volatile xor ptr {ptr}, i8 1 {o}, align 1"));
                self.br(&join);
                self.start(&no);
                let b = self.val(format!("atomicrmw volatile xchg ptr {ptr}, i8 1 {o}, align 1"));
                self.start(&join);
                let r = self.val(format!("phi i8 [ {a}, %{yes} ], [ {b}, %{no} ]"));
                return Val::S(back(self, r));
            }
            O::Swap => rmw("xchg"),
            O::FetchAdd => rmw("add"),
            O::FetchSub => rmw("sub"),
            O::FetchAnd => rmw("and"),
            O::FetchOr => rmw("or"),
            O::FetchXor => rmw("xor"),
            O::FetchNand => rmw("nand"),
            O::FetchMax => rmw(if signed { "max" } else { "umax" }),
            O::FetchMin => rmw(if signed { "min" } else { "umin" }),
        };
        let v = self.val(format!("atomicrmw volatile {kind} ptr {ptr}, {ll} {} {o}, align {al}", vals[0]));
        Val::S(back(self, v))
    }

    /// The LLVM type of variant `vi`'s values in the payload area.
    fn payload_ty(&self, id: usize, vi: usize) -> String {
        self.m.payload_ty_of(&self.m.prog.enums[id].variants[vi].fields)
    }

    /// `a == b` (`a != b` when `ne`) on values that aren't scalars, by
    /// content: two sequences of one element type (arrays, slices,
    /// `[dyn]`, str and String), or two structs or tagged unions of one
    /// type. A `shared` operand was read element by element (volatile) as
    /// any read of it is.
    fn equal(&mut self, ne: bool, l: &'a hir::Expr, r: &'a hir::Expr, span: Span) -> Val {
        // The program's own `eq` or `ne` at the top (milestone W).
        if let Some(v) = self.equal_user(ne, l, r) {
            return v;
        }
        let mut a = self.expr(l);
        // The left value may be a variable's storage, which evaluating the
        // right one could change: take a copy first (of a header only, for
        // slices and strings).
        if let (Val::M(src), false) = (&a, pure(r)) {
            let tmp = self.alloca(&l.ty, "cmp");
            self.copy(&l.ty, &tmp, &src.clone());
            a = Val::M(tmp);
        }
        let b = self.expr(r);
        if self.terminated {
            return Val::None;
        }
        let loc = if self.m.checked { self.m.loc(span) } else { String::new() };
        let lp = if self.m.checked { format!(", ptr {loc}") } else { String::new() };
        let eq = match l.ty.elem().filter(|_| !matches!(l.ty, Type::Struct(_) | Type::Tagged(_))) {
            Some(elem) => {
                let (pa, na) = self.ptr_len(&l.ty, a);
                let (pb, nb) = self.ptr_len(&r.ty, b);
                let f = self.m.eq_fn(EqKind::Seq(elem));
                self.val(format!("call i1 {f}(ptr {pa}, i64 {na}, ptr {pb}, i64 {nb}{lp})"))
            }
            None => {
                let (pa, pb) = (a.m(), b.m());
                let mut g = Gen { body: String::new(), tmp: 0 };
                let c = self.m.gen_cmp(&mut g, &l.ty, &pa, &pb, &loc);
                // Splice the generated code in, renaming its values.
                self.splice(g, c)
            }
        };
        Val::S(if ne { self.val(format!("xor i1 {eq}, true")) } else { eq })
    }

    /// `a < b` (`<=`, `>`, `>=`) on two sequences of integers (milestone
    /// Q), evaluated as `==` is.
    fn order(&mut self, op: BinOp, l: &'a hir::Expr, r: &'a hir::Expr, span: Span) -> Val {
        let mut a = self.expr(l);
        if let (Val::M(src), false) = (&a, pure(r)) {
            let tmp = self.alloca(&l.ty, "cmp");
            self.copy(&l.ty, &tmp, &src.clone());
            a = Val::M(tmp);
        }
        let b = self.expr(r);
        if self.terminated {
            return Val::None;
        }
        let lp = if self.m.checked { format!(", ptr {}", self.m.loc(span)) } else { String::new() };
        let elem = l.ty.elem().expect("a sequence");
        let (pa, na) = self.ptr_len(&l.ty, a);
        let (pb, nb) = self.ptr_len(&r.ty, b);
        let f = self.m.eq_fn(EqKind::Ord(elem));
        let c = self.val(format!("call i32 {f}(ptr {pa}, i64 {na}, ptr {pb}, i64 {nb}{lp})"));
        let pred = match op {
            BinOp::Lt => "slt",
            BinOp::Le => "sle",
            BinOp::Gt => "sgt",
            _ => "sge",
        };
        Val::S(self.val(format!("icmp {pred} i32 {c}, 0")))
    }

    /// Emit straight-line code from a `Gen` here (its `%vN` values renamed
    /// to this function's temporaries); returns the renamed `result`.
    fn splice(&mut self, g: Gen, result: String) -> String {
        let mut map: Vec<(String, String)> = Vec::new();
        for n in (1..=g.tmp).rev() {
            map.push((format!("%v{n}"), self.tmp()));
        }
        let rename = |s: &str| {
            let mut out = s.to_string();
            // Longest names first (`%v12` before `%v1`).
            for (from, to) in &map {
                out = replace_name(&out, from, to);
            }
            out
        };
        for line in g.body.lines() {
            self.emit(rename(line.trim()));
        }
        rename(&result)
    }

    /// `match`: the arms are tested in order, each a chain of compares
    /// (LLVM turns it into a switch).
    fn match_expr(&mut self, scrut: &'a hir::Expr, arms: &'a [hir::Arm], ty: &Type, span: Span) -> Val {
        let has_value = !matches!(ty, Type::Unit | Type::Never);
        let slot = if has_value { Some(self.alloca(ty, "matchv")) } else { None };
        // An arm that takes the whole value from a place, written back
        // (milestone A): the place's address, for a scalar (a box).
        let take_top = arms.iter().flat_map(|a| &a.pats).any(|p| matches!(p, hir::Pat::Bind(_, hir::BindMode::Take) | hir::Pat::At(_, hir::BindMode::Take, _)));
        let (v, scrut_addr) = if take_top && is_place(scrut) && !scrut.ty.is_aggregate() {
            let a = self.place(scrut);
            if self.terminated {
                return Val::None;
            }
            (self.load(&scrut.ty, a.clone()), Some(a))
        } else {
            (self.expr(scrut), None)
        };
        if self.terminated {
            return Val::None;
        }
        let saved_addr = std::mem::replace(&mut self.scrut_addr, scrut_addr);
        let local = match crate::borrow::strip(scrut).kind {
            H::Local(id) => Some(id),
            _ => None,
        };
        let saved_local = std::mem::replace(&mut self.scrut_local, local);
        let r = self.match_value(scrut, arms, ty, span, v, slot);
        self.scrut_addr = saved_addr;
        self.scrut_local = saved_local;
        r
    }

    /// `match_expr`, the matched value evaluated (`v`).
    fn match_value(&mut self, scrut: &'a hir::Expr, arms: &'a [hir::Arm], ty: &Type, span: Span, v: Val, slot: Option<String>) -> Val {
        // The tag is read once, here. Bindings are copied at the start of
        // their arm, before any code of the arm runs; only a guard runs
        // code between the start and a later arm's bindings. So when a
        // guard could change the scrutinee before a later arm binds from
        // it, the arms work on a copy (a big enum is only copied then).
        let binds = arms.iter().flat_map(|a| &a.pats).any(|p| !p.binds().is_empty());
        let guards = arms.iter().any(|a| a.guard.is_some());
        // A place is bound from directly: the borrow checker holds it
        // from the tag's read until an arm has bound its values, so no
        // guard changes it. (A temporary is copied, as before; nothing
        // else can reach it anyway.)
        let v = match v {
            Val::M(src) if binds && guards && !is_place(scrut) => {
                let tmp = self.alloca(&scrut.ty, "scrut");
                self.copy(&scrut.ty, &tmp, &src);
                Val::M(tmp)
            }
            v => v,
        };
        // Nested patterns (milestone Q): each arm tests its way down,
        // branching (a value inside is read only once the parts around it
        // matched). So is every match on a struct, tuple or string, even
        // one with only `_` and names: the flat chain reads a scalar tag.
        let scalar = matches!(scrut.ty, Type::Int(_) | Type::Bool | Type::Enum(_) | Type::Tagged(_));
        if !scalar || !arms.iter().flat_map(|a| &a.pats).all(hir::Pat::flat) {
            return self.match_nested(scrut, arms, ty, span, v, slot);
        }
        let tag = match &scrut.ty {
            Type::Tagged(id) => {
                let ell = self.llty(&scrut.ty);
                let a = v.clone().m();
                let tp = self.val(format!("getelementptr inbounds {ell}, ptr {a}, i32 0, i32 0"));
                let bits = self.m.prog.enums[*id].tag.bits();
                self.val(format!("load i{bits}, ptr {tp}"))
            }
            _ => v.clone().s(),
        };
        let end = self.new_label("match.end");
        let mut reach_end = false;
        let mut exhausted = false;
        for arm in arms {
            let (body, next) = (self.new_label("arm"), self.new_label("arm.next"));
            let always = arm.pats.iter().any(hir::Pat::irrefutable);
            if always {
                self.br(&body);
            } else {
                let mut cond: Option<String> = None;
                for p in &arm.pats {
                    let c = self.pat_test(p, &tag, &scrut.ty);
                    cond = Some(match cond {
                        None => c,
                        Some(prev) => self.val(format!("or i1 {prev}, {c}")),
                    });
                }
                self.cond_br(&cond.unwrap(), &body, &next);
            }
            self.start(&body);
            // With -g, the arm's bindings live in a lexical block of its own.
            let depth = self.scopes.len();
            self.push_scope(arm.body.span);
            self.arm(arm, &v, &scrut.ty, &next, slot.as_ref(), ty, depth);
            reach_end |= self.br(&end);
            if always && arm.guard.is_none() {
                exhausted = true; // later arms are unreachable (and rejected)
                break;
            }
            self.start(&next);
        }
        if !exhausted {
            match &scrut.ty {
                Type::Enum(id) | Type::Tagged(id) => {
                    // Only zeroed memory can hold a tag that is no variant's.
                    let e = &self.m.prog.enums[*id];
                    let (name, signed) = (crate::modules::shown_key(&e.name).into_owned(), e.tag.signed());
                    let wide = self.widen_i64(tag, &Type::Int(e.tag));
                    let np = self.m.bytes(name.as_bytes());
                    let loc = self.m.loc(span);
                    self.panic_call(format!(
                        "call void @kl_panic_tag(i64 {wide}, i64 {}, ptr {np}, i64 {}, ptr {loc})",
                        signed as i32,
                        name.len()
                    ));
                }
                // Exhaustive without a catch-all: both bools were matched.
                _ => self.terminate("unreachable"),
            }
        }
        if !reach_end {
            return Val::None;
        }
        self.start(&end);
        match slot {
            Some(s) => self.load(ty, s),
            None => Val::None,
        }
    }

    /// An arm, once its pattern matched the value `v` (of type `sty`): its
    /// bindings, its guard (a temporary scope; `next` when it fails), then
    /// (milestone A) the parts its bindings take zeroed, its drops listed
    /// (a matched temporary's remainder, its bindings), its body (a
    /// temporary scope), its value stored in `slot`, and its drops run.
    #[allow(clippy::too_many_arguments)]
    fn arm(&mut self, arm: &'a hir::Arm, v: &Val, sty: &Type, next: &str, slot: Option<&String>, ty: &Type, depth: usize) {
        self.taken.clear();
        self.taken_whole = false;
        let scrut_local = self.scrut_local;
        for p in &arm.pats {
            self.bind(p, v, sty);
        }
        let taken = std::mem::take(&mut self.taken);
        let taken_whole = std::mem::take(&mut self.taken_whole);
        if let Some(g) = &arm.guard {
            self.frames.push(LFrame { items: Vec::new(), temp: true });
            let c = self.expr(g);
            if !self.terminated {
                let c = c.s();
                self.pop_frame(Some(g.span));
                let pass = self.new_label("arm.guard");
                self.cond_br(&c, &pass, next);
                self.start(&pass);
            } else {
                self.frames.pop();
            }
        }
        let end = Span { lo: arm.body.span.hi.saturating_sub(1), hi: arm.body.span.hi };
        if !self.terminated {
            for (a, t) in taken {
                self.store_zero(&t, &a);
            }
            // The matched local gave its whole value up (AD31, the core
            // review's N1).
            if let (true, Some(id)) = (taken_whole, scrut_local)
                && self.live.contains_key(&id)
            {
                self.set_live(id, false);
            }
        }
        self.frames.push(LFrame { items: Vec::new(), temp: false });
        if !arm.rest.is_none() && crate::types::owns(sty, &self.m.prog.defs()) {
            let addr = match v {
                Val::M(a) => Some(a.clone()),
                Val::S(s) => {
                    let tmp = self.alloca(sty, "rest");
                    let ll = self.llty(sty);
                    self.emit(format!("store {ll} {s}, ptr {tmp}"));
                    Some(tmp)
                }
                Val::None => None,
            };
            if let Some(addr) = addr {
                let k = self.frames.len() - 1;
                self.frames[k].items.push(LItem::Rest { plan: &arm.rest, ty: sty.clone(), addr, span: end });
            }
        }
        for sd in &arm.drops {
            self.set_live(sd.local, true);
            self.scope_drop(sd, end);
        }
        self.frames.push(LFrame { items: Vec::new(), temp: true });
        let bv = self.expr(&arm.body);
        self.scopes.truncate(depth);
        if let Some(s) = slot.filter(|_| !self.terminated) {
            self.store(ty, bv, s);
        }
        self.pop_frame(Some(end));
        self.pop_frame(Some(end));
    }

    /// An i1 that is true when the (refutable) pattern matches `tag`, the
    /// scrutinee's value or its tag.
    fn pat_test(&mut self, p: &hir::Pat, tag: &str, sty: &Type) -> String {
        match p {
            hir::Pat::Int(v) => {
                let bits = sty.int().unwrap().bits();
                self.val(format!("icmp eq i{bits} {tag}, {}", const_int(bits, *v)))
            }
            hir::Pat::Bool(true) => tag.to_string(),
            hir::Pat::Bool(false) => self.val(format!("xor i1 {tag}, true")),
            hir::Pat::Variant(vi, _) => {
                let id = sty.enum_id().unwrap();
                let bits = self.m.prog.enums[id].tag.bits();
                let c = self.tag_const(id, *vi);
                self.val(format!("icmp eq i{bits} {tag}, {c}"))
            }
            hir::Pat::Wild | hir::Pat::Bind(..) => "true".into(),
            hir::Pat::Struct(_) | hir::Pat::Str(_) | hir::Pat::Or(_) | hir::Pat::Range(..) | hir::Pat::At(..) => unreachable!("nested patterns are lowered by match_nested"),
        }
    }

    /// A `match` with nested patterns (milestone Q). Each arm's
    /// alternatives are tried in turn, each a chain of tests and branches
    /// (`pat_branch`); the bindings, guard and body are as in `match_expr`.
    fn match_nested(&mut self, scrut: &'a hir::Expr, arms: &'a [hir::Arm], ty: &Type, span: Span, v: Val, slot: Option<String>) -> Val {
        let end = self.new_label("match.end");
        let mut reach_end = false;
        let mut exhausted = false;
        for arm in arms {
            let (body, next) = (self.new_label("arm"), self.new_label("arm.next"));
            let always = arm.pats.iter().any(hir::Pat::irrefutable);
            if always {
                self.br(&body);
            } else {
                let n = arm.pats.len();
                for (j, p) in arm.pats.iter().enumerate() {
                    let fail = if j + 1 == n { next.clone() } else { self.new_label("arm.alt") };
                    self.pat_branch(p, &v, &scrut.ty, &fail, span);
                    self.br(&body);
                    if j + 1 < n {
                        self.start(&fail);
                    }
                }
            }
            self.start(&body);
            let depth = self.scopes.len();
            self.push_scope(arm.body.span);
            self.arm(arm, &v, &scrut.ty, &next, slot.as_ref(), ty, depth);
            reach_end |= self.br(&end);
            if always && arm.guard.is_none() {
                exhausted = true;
                break;
            }
            self.start(&next);
        }
        if !exhausted {
            // Only zeroed memory can hold a tag that is no variant's, at
            // the top or inside: a panic, never undefined behaviour.
            match (&scrut.ty, &v) {
                (Type::Enum(id) | Type::Tagged(id), _) => {
                    let tag = match &scrut.ty {
                        Type::Tagged(_) => {
                            let ell = self.llty(&scrut.ty);
                            let a = v.clone().m();
                            let tp = self.val(format!("getelementptr inbounds {ell}, ptr {a}, i32 0, i32 0"));
                            let bits = self.m.prog.enums[*id].tag.bits();
                            self.val(format!("load i{bits}, ptr {tp}"))
                        }
                        _ => v.clone().s(),
                    };
                    let e = &self.m.prog.enums[*id];
                    let (name, signed) = (crate::modules::shown_key(&e.name).into_owned(), e.tag.signed());
                    let wide = self.widen_i64(tag, &Type::Int(e.tag));
                    let np = self.m.bytes(name.as_bytes());
                    let loc = self.m.loc(span);
                    self.panic_call(format!(
                        "call void @kl_panic_tag(i64 {wide}, i64 {}, ptr {np}, i64 {}, ptr {loc})",
                        signed as i32,
                        name.len()
                    ));
                }
                _ => {
                    // An integer's arms cover all its values (milestone Q2's
                    // ranges): never reached, but kept as a safety net (the
                    // review of Q2, N5), with words that fit it.
                    let msg: &[u8] = if scrut.ty.is_int() {
                        b"no arm of the match matches the value"
                    } else {
                        b"no arm of the match matches the value (a variant's tag in zeroed memory)"
                    };
                    let mp = self.m.bytes(msg);
                    let loc = self.m.loc(span);
                    self.panic_call(format!("call void @kl_panic(ptr {mp}, i64 {}, ptr {loc})", msg.len()));
                }
            }
        }
        if !reach_end {
            return Val::None;
        }
        self.start(&end);
        match slot {
            Some(s) => self.load(ty, s),
            None => Val::None,
        }
    }

    /// Test pattern `p` against the value `v` of type `t`: fall through
    /// when it matches, else branch to `fail`. Values inside are read only
    /// when what holds them matched.
    fn pat_branch(&mut self, p: &hir::Pat, v: &Val, t: &Type, fail: &str, span: Span) {
        let test = |me: &mut Self, c: String| {
            let ok = me.new_label("pat.ok");
            me.cond_br(&c, &ok, fail);
            me.start(&ok);
        };
        match p {
            hir::Pat::Wild | hir::Pat::Bind(..) => {}
            // `x @ q` (milestone Q2): q's test.
            hir::Pat::At(_, _, q) => self.pat_branch(q, v, t, fail, span),
            // A range (milestone Q2): a compare at each end that isn't the
            // type's limit.
            hir::Pat::Range(lo, hi) => {
                let it = t.int().unwrap();
                let bits = it.bits();
                let (min, max) = it.range();
                let val = |b: u64| if it.signed() { b as i64 as i128 } else { b as i128 };
                let (sge, sle) = if it.signed() { ("sge", "sle") } else { ("uge", "ule") };
                let x = v.clone().s();
                if val(*lo) != min {
                    let c = self.val(format!("icmp {sge} i{bits} {x}, {}", const_int(bits, *lo)));
                    test(self, c);
                }
                if val(*hi) != max {
                    let c = self.val(format!("icmp {sle} i{bits} {x}, {}", const_int(bits, *hi)));
                    test(self, c);
                }
            }
            // Each alternative in turn; the first that matches goes on.
            hir::Pat::Or(alts) => {
                let ok = self.new_label("pat.or");
                for (j, q) in alts.iter().enumerate() {
                    let next = if j + 1 == alts.len() { fail.to_string() } else { self.new_label("pat.alt") };
                    self.pat_branch(q, v, t, &next, span);
                    self.br(&ok);
                    if j + 1 < alts.len() {
                        self.start(&next);
                    }
                }
                self.start(&ok);
            }
            hir::Pat::Int(c) => {
                let bits = t.int().unwrap().bits();
                let x = v.clone().s();
                let c = self.val(format!("icmp eq i{bits} {x}, {}", const_int(bits, *c)));
                test(self, c);
            }
            hir::Pat::Bool(b) => {
                let x = v.clone().s();
                let c = if *b { x } else { self.val(format!("xor i1 {x}, true")) };
                test(self, c);
            }
            hir::Pat::Str(bytes) => {
                let (pa, na) = self.ptr_len(t, v.clone());
                let pb = self.m.bytes(bytes);
                let lp = if self.m.checked { format!(", ptr {}", self.m.loc(span)) } else { String::new() };
                let f = self.m.eq_fn(EqKind::Seq(Type::Int(IntTy::U8)));
                let c = self.val(format!("call i1 {f}(ptr {pa}, i64 {na}, ptr {pb}, i64 {}{lp})", bytes.len()));
                test(self, c);
            }
            hir::Pat::Variant(vi, ps) => {
                let id = t.enum_id().unwrap();
                let bits = self.m.prog.enums[id].tag.bits();
                let tag = match t {
                    Type::Tagged(_) => {
                        let ell = self.llty(t);
                        let a = v.clone().m();
                        let tp = self.val(format!("getelementptr inbounds {ell}, ptr {a}, i32 0, i32 0"));
                        self.val(format!("load i{bits}, ptr {tp}"))
                    }
                    _ => v.clone().s(),
                };
                let k = self.tag_const(id, *vi);
                let c = self.val(format!("icmp eq i{bits} {tag}, {k}"));
                test(self, c);
                if ps.iter().all(|q| matches!(q, hir::Pat::Wild | hir::Pat::Bind(..))) {
                    return;
                }
                let ell = self.llty(t);
                let a = v.clone().m();
                let pi = self.m.payload_idx(id);
                let payload = self.val(format!("getelementptr inbounds {ell}, ptr {a}, i32 0, i32 {pi}"));
                let vty = self.payload_ty(id, *vi);
                let ftys = self.m.prog.enums[id].variants[*vi].fields.clone();
                for (i, q) in ps.iter().enumerate() {
                    if matches!(q, hir::Pat::Wild | hir::Pat::Bind(..)) {
                        continue;
                    }
                    let fi = self.m.payload_field_idx(&ftys, i);
                    let fp = self.val(format!("getelementptr inbounds {vty}, ptr {payload}, i32 0, i32 {fi}"));
                    let fv = self.load(&ftys[i], fp);
                    self.pat_branch(q, &fv, &ftys[i], fail, span);
                }
            }
            hir::Pat::Struct(ps) => {
                let Type::Struct(sid) = t else { unreachable!("a struct pattern on a struct") };
                let a = v.clone().m();
                let ftys: Vec<Type> = self.m.prog.structs[*sid].fields.iter().map(|(_, f)| f.clone()).collect();
                for (i, q) in ps.iter().enumerate() {
                    if matches!(q, hir::Pat::Wild | hir::Pat::Bind(..)) {
                        continue;
                    }
                    let fp = self.field_ptr(t, &a, i);
                    let fv = self.load(&ftys[i], fp);
                    self.pat_branch(q, &fv, &ftys[i], fail, span);
                }
            }
        }
    }

    /// Copy the values a pattern binds into their locals.
    fn bind(&mut self, p: &hir::Pat, v: &Val, sty: &Type) {
        match p {
            hir::Pat::Bind(id, mode) => {
                let slot = self.slots[*id].clone();
                self.declare_var(*id);
                self.store(sty, v.clone(), &slot);
                if *mode == hir::BindMode::Take {
                    self.take_whole(v, sty);
                }
            }
            // `x @ q` (milestone Q2): the whole value, as a name, then q's.
            hir::Pat::At(id, mode, q) => {
                let addr = if let Val::M(a) = v { Some(a.clone()) } else { None };
                self.bind_whole(*id, *mode, v, addr);
                if *mode == hir::BindMode::Take {
                    self.take_whole(v, sty);
                }
                self.bind(q, v, sty);
            }
            _ => self.bind_parts(p, v, sty),
        }
    }

    /// A binding of the whole matched value whose place gets the empty value
    /// once the arm is chosen (milestone A, `BindMode::Take`): its address,
    /// in memory, or the matched place's (`scrut_addr`).
    fn take_whole(&mut self, v: &Val, t: &Type) {
        let a = match v {
            Val::M(a) => Some(a.clone()),
            _ => self.scrut_addr.clone(),
        };
        if let Some(a) = a.filter(|_| crate::types::owns(t, &self.m.prog.defs())) {
            self.taken.push((a, t.clone()));
            self.taken_whole = true;
        }
    }

    /// Bind local `id` to the whole value `v` of type `t`, at `addr` if it
    /// is in memory (the `x` of `x @ p`, milestone Q2): a copy, or, when
    /// matched through a view, a view of it (as `bind_parts` binds a part:
    /// the address of an aggregate; a str of a String, a slice of a
    /// `[dyn]`, the pointer of a box).
    /// The checker chose how (`mode`, milestone U): lowering never compares
    /// the local's type with the value's.
    fn bind_whole(&mut self, id: hir::LocalId, mode: hir::BindMode, v: &Val, addr: Option<String>) {
        let lt = self.f.locals[id].ty.clone();
        if lt == Type::Unit {
            return;
        }
        let fv = match (mode, addr) {
            (hir::BindMode::Value | hir::BindMode::Take, _) | (_, None) => v.clone(),
            (hir::BindMode::Address, Some(a)) => Val::S(a),
            (hir::BindMode::View, Some(a)) => self.load(&lt, a),
        };
        let slot = self.slots[id].clone();
        self.declare_var(id);
        self.store(&lt, fv, &slot);
    }

    /// Copy the values bound inside the value `v` of type `t` (a variant's
    /// values, a struct's or tuple's fields, at any depth).
    fn bind_parts(&mut self, p: &hir::Pat, v: &Val, t: &Type) {
        // The pointer to part `i`: a variant's value in its payload, or a
        // struct's or tuple's field (`field_ptr`, milestone H).
        let (base, vty, ftys, ps, is_struct) = match (p, t) {
            (hir::Pat::Variant(vi, ps), Type::Tagged(id)) if ps.iter().any(|q| !q.binds().is_empty()) => {
                let ell = self.llty(t);
                let a = v.clone().m();
                let pi = self.m.payload_idx(*id);
                let payload = self.val(format!("getelementptr inbounds {ell}, ptr {a}, i32 0, i32 {pi}"));
                (payload, self.payload_ty(*id, *vi), self.m.prog.enums[*id].variants[*vi].fields.clone(), ps, false)
            }
            (hir::Pat::Struct(ps), Type::Struct(sid)) if ps.iter().any(|q| !q.binds().is_empty()) => {
                let fs = self.m.prog.structs[*sid].fields.iter().map(|(_, f)| f.clone()).collect();
                (v.clone().m(), self.llty(t), fs, ps, true)
            }
            _ => return,
        };
        let part = |me: &mut Self, i: usize| {
            if is_struct {
                me.field_ptr(t, &base, i)
            } else {
                let fi = me.m.payload_field_idx(&ftys, i);
                me.val(format!("getelementptr inbounds {vty}, ptr {base}, i32 0, i32 {fi}"))
            }
        };
        for (i, q) in ps.iter().enumerate() {
            match q {
                // `x @ p` (milestone Q2): x as a name here, then p's names.
                hir::Pat::At(local, mode, inner) => {
                    let fp = part(self, i);
                    let fv = self.load(&ftys[i], fp.clone());
                    self.bind_whole(*local, *mode, &fv, Some(fp.clone()));
                    if *mode == hir::BindMode::Take && crate::types::owns(&ftys[i], &self.m.prog.defs()) {
                        self.taken.push((fp, ftys[i].clone()));
                    }
                    self.bind(inner, &fv, &ftys[i]);
                }
                hir::Pat::Bind(local, mode) => {
                    if self.f.locals[*local].ty == Type::Unit {
                        continue; // `Ok(x)` of a `()` (milestone S)
                    }
                    let fp = part(self, i);
                    let ft = self.f.locals[*local].ty.clone();
                    // As the checker chose (milestone U): a value bound as
                    // a pointer to it (an aggregate holding owners, matched
                    // through a view) is its address; otherwise the
                    // local's type is read there (the value, or the view an
                    // owner lends).
                    let fv = if *mode == hir::BindMode::Address { Val::S(fp.clone()) } else { self.load(&ft, fp.clone()) };
                    let slot = self.slots[*local].clone();
                    self.declare_var(*local);
                    self.store(&ft, fv, &slot);
                    if *mode == hir::BindMode::Take && crate::types::owns(&ft, &self.m.prog.defs()) {
                        self.taken.push((fp, ft));
                    }
                }
                _ if q.binds().is_empty() => {}
                _ => {
                    let fp = part(self, i);
                    let fv = self.load(&ftys[i], fp);
                    self.bind_parts(q, &fv, &ftys[i]);
                }
            }
        }
    }

    /// The name of C-like enum `id`'s variant with tag `tag`, as a str
    /// (pointer, length), chosen by a chain of selects.
    fn enum_name(&mut self, id: usize, tag: &str) -> (String, String) {
        let e = &self.m.prog.enums[id];
        let bits = e.tag.bits();
        let names: Vec<(String, u64)> = e.variants.iter().map(|v| (v.name.clone(), v.value as i64 as u64)).collect();
        let invalid = format!("<invalid {}>", crate::modules::shown_key(&e.name));
        let mut p = self.m.bytes(invalid.as_bytes());
        let mut l = invalid.len().to_string();
        for (name, value) in names {
            let c = self.val(format!("icmp eq i{bits} {tag}, {}", const_int(bits, value)));
            let np = self.m.bytes(name.as_bytes());
            p = self.val(format!("select i1 {c}, ptr {np}, ptr {p}"));
            l = self.val(format!("select i1 {c}, i64 {}, i64 {l}", name.len()));
        }
        (p, l)
    }

    /// A slice bound as i64, or `default` when it is absent.
    /// `p[a..b]` of a raw pointer (milestone F): the raw slice of the
    /// elements from p's a-th to before its b-th. Nothing says how many
    /// elements there are, so only 0 <= a <= b is checked, and that p isn't
    /// null unless the slice is empty.
    fn slice_ptr(&mut self, base: &'a hir::Expr, et: &Type, lo: Option<&'a hir::Expr>, hi: &'a hir::Expr, inclusive: bool, e: &'a hir::Expr) -> Val {
        let p = self.expr(base).s();
        let a = self.bound(lo, "0");
        let j = self.bound(Some(hi), "");
        let b = if inclusive { self.val(format!("add i64 {j}, 1")) } else { j.clone() };
        let c1 = self.val(format!("icmp ule i64 {a}, {b}"));
        let c2 = self.val(format!("icmp sge i64 {b}, 0"));
        let ok = self.val(format!("and i1 {c1}, {c2}"));
        let (good, bad) = (self.new_label("slice.ok"), self.new_label("slice.bad"));
        self.cond_br(&ok, &good, &bad);
        self.start(&bad);
        let loc = self.m.loc(e.span);
        let signed = |x: Option<&'a hir::Expr>| x.is_some_and(|x| x.ty.int().is_some_and(IntTy::signed)) as i32;
        let flags = signed(lo) | signed(Some(hi)) << 1 | (inclusive as i32) << 2;
        self.panic_call(format!("call void @kl_panic_slice(i64 {a}, i64 {j}, i64 {}, i64 {flags}, ptr {loc})", i64::MAX));
        self.start(&good);
        let n = self.val(format!("sub i64 {b}, {a}"));
        let isnull = self.val(format!("icmp eq ptr {p}, null"));
        let some = self.val(format!("icmp ne i64 {n}, 0"));
        let null = self.val(format!("and i1 {isnull}, {some}"));
        let (ok, bad) = (self.new_label("ptr.ok"), self.new_label("ptr.null"));
        self.cond_br(&null, &bad, &ok);
        self.start(&bad);
        self.panic_call(format!("call void @kl_panic_null(ptr {loc})"));
        self.start(&ok);
        let ell = self.llty(et);
        let d = self.val(format!("getelementptr {ell}, ptr {p}, i64 {a}"));
        let tmp = self.alloca(&e.ty, "sl");
        let pp = self.val(format!("getelementptr inbounds {{ ptr, i64 }}, ptr {tmp}, i32 0, i32 0"));
        self.emit(format!("store ptr {d}, ptr {pp}"));
        let lp = self.val(format!("getelementptr inbounds {{ ptr, i64 }}, ptr {tmp}, i32 0, i32 1"));
        self.emit(format!("store i64 {n}, ptr {lp}"));
        Val::M(tmp)
    }

    fn bound(&mut self, x: Option<&'a hir::Expr>, default: &str) -> String {
        match x {
            Some(x) => {
                let v = self.expr(x).s();
                self.widen_i64(v, &x.ty)
            }
            None => default.to_string(),
        }
    }

    fn slice(&mut self, base: &'a hir::Expr, lo: Option<&'a hir::Expr>, hi: Option<&'a hir::Expr>, inclusive: bool, e: &'a hir::Expr) -> Val {
        if let Type::Ptr(et, _) = &base.ty {
            return self.slice_ptr(base, et, lo, hi.expect("checked: a raw pointer's slice has an end"), inclusive, e);
        }
        let bv = self.expr(base);
        // Base first: the header is read before bounds that run code (the
        // borrow checker holds the base while they do).
        let impure = !lo.is_none_or(pure) || !hi.is_none_or(pure);
        let early = (impure && !matches!(base.ty, Type::Array(..))).then(|| self.ptr_len(&base.ty, bv.clone()));
        let a = self.bound(lo, "0");
        let b_given = hi.map(|h| self.bound(Some(h), ""));
        let (data, len) = match early {
            Some(dl) => dl,
            None => self.ptr_len(&base.ty, bv),
        };
        let b_written = b_given.unwrap_or_else(|| len.clone());
        // 0 <= lo <= hi <= len, as unsigned compares (a negative bound
        // becomes huge and fails). For `lo..=j`, hi is j + 1, and the test
        // is j < len (which also keeps j + 1 from overflowing), then
        // lo <= j + 1.
        let (b, c2) = if inclusive {
            let c2 = self.val(format!("icmp ult i64 {b_written}, {len}"));
            (self.val(format!("add i64 {b_written}, 1")), c2)
        } else {
            let c2 = self.val(format!("icmp ule i64 {b_written}, {len}"));
            (b_written.clone(), c2)
        };
        let c1 = self.val(format!("icmp ule i64 {a}, {b}"));
        let ok = self.val(format!("and i1 {c1}, {c2}"));
        let (good, bad) = (self.new_label("slice.ok"), self.new_label("slice.bad"));
        self.cond_br(&ok, &good, &bad);
        self.start(&bad);
        let loc = self.m.loc(e.span);
        // Which bounds are signed, for the message: bit 0 lo, bit 1 hi;
        // bit 2: hi is an inclusive end.
        let signed = |x: Option<&'a hir::Expr>| x.is_some_and(|x| x.ty.int().is_some_and(IntTy::signed)) as i32;
        let flags = signed(lo) | signed(hi) << 1 | (inclusive as i32) << 2;
        self.panic_call(format!("call void @kl_panic_slice(i64 {a}, i64 {b_written}, i64 {len}, i64 {flags}, ptr {loc})"));
        self.start(&good);
        let et = self.llty(&base.ty.elem().unwrap());
        let p = self.val(format!("getelementptr inbounds {et}, ptr {data}, i64 {a}"));
        let n = self.val(format!("sub i64 {b}, {a}"));
        let tmp = self.alloca(&e.ty, "sl");
        let pp = self.val(format!("getelementptr inbounds {{ ptr, i64 }}, ptr {tmp}, i32 0, i32 0"));
        self.emit(format!("store ptr {p}, ptr {pp}"));
        let lp = self.val(format!("getelementptr inbounds {{ ptr, i64 }}, ptr {tmp}, i32 0, i32 1"));
        self.emit(format!("store i64 {n}, ptr {lp}"));
        Val::M(tmp)
    }
}
