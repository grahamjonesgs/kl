//! Printing any value (milestone P): `print`, `os.eprint`, `format`, the
//! panics of `assert_eq` and friends, and `append` to a String.
//!
//! Integers, bools, strings and C-like enums at the top of a `print` or
//! `os.eprint` are lowered as before P (`kl_print_*`, `kl_eprint_*`), so
//! the IR of a program that prints nothing else is unchanged. Every other
//! value is printed by a function generated for its type, only when some
//! code prints a value of that type (like `==`'s comparison functions):
//!
//! - `void @kl.print.N(ptr %v, ptr %k)`: the value of type T at `%v`;
//! - `void @kl.print.N(ptr %d, i64 %n, ptr %k)`: `[a, b, c]`, the `%n`
//!   elements of type T at `%d` (arrays, slices, `[dyn]`);
//! - in a checked build both take a last `ptr %loc` too, for the checks of
//!   what they read through pointers and views.
//!
//! `%k` is a sink, the runtime's `struct kl_sink { fd, String *s, loc }`:
//! the bytes go to file descriptor `fd` (the UART on bare metal) with the
//! runtime's `out`, which never allocates (so printing stays allowed in
//! handlers), or are appended to the String `s` (`format`). The runtime's
//! `kl_put_*` functions write integers, bools, bytes, quoted strings and
//! addresses to a sink.
//!
//! The format: a struct `Point { x: 1, y: 2 }` (the type's name without
//! its module), a tagged union's variant `Shape.Circle(3)` or
//! `Shape.Empty` (`Some(3)`, `None`, `Ok(())`, `Err(e)` for `Option` and
//! `Result`, written bare as in the source), a C-like enum's variant by its
//! name alone (`Red`, as before P), sequences `[1, 2, 3]`, `()`, pointers
//! and boxes as what they point to (`null` when null), raw pointers as
//! their address (`0x1f00`), raw slices as `0x1f00 (len 3)`, function
//! values as `<fn(i64) -> i64>` (or `null`). Strings inside other values
//! are quoted with escapes (`"a\"b\n"`); at the top they print as they are.

use super::*;
use crate::types::View;

/// The runtime functions that write to a sink, declared when used.
/// `kl_put_errno` (hosted only: an os.Error's message), declared when used.
const ERRNO_DECL: &str = "declare void @kl_put_errno(ptr, i64, i64) #0";

pub(super) const PUT_DECLS: [&str; 6] = [
    "declare void @kl_put_str(ptr, ptr, i64) #0",
    "declare void @kl_put_quoted(ptr, ptr, i64) #0",
    "declare void @kl_put_i64(ptr, i64) #0",
    "declare void @kl_put_u64(ptr, i64) #0",
    "declare void @kl_put_bool(ptr, i64) #0",
    "declare void @kl_put_hex(ptr, i64) #0",
];

/// Around a call of the program's own `fmt` (milestone W's review, tools
/// R2): the runtime then knows that a panic inside it is a nested one.
const FMT_DECLS: [&str; 2] = ["declare void @kl_fmt_enter() #0", "declare void @kl_fmt_leave() #0"];

/// `kl_put_f64(sink, bits, inside)` (milestone N): an f64 as Rust's `{}`
/// prints it, or with `inside` as its `{:?}` (inside another value).
pub(super) const PUT_F64_DECL: &str = "declare void @kl_put_f64(ptr, i64, i64) #0";

/// The start and end of a panic that prints values (`H::Print` to
/// `PrintTo::Panic`).
pub(super) const PANIC_DECLS: [&str; 2] = ["declare void @kl_panic_begin(ptr) #0", "declare void @kl_panic_end() #1"];

/// The LLVM type of a sink (runtime/klrt.c `struct kl_sink`).
pub(super) const SINK_TY: &str = "{ i64, ptr, ptr }";

/// A generated printing function.
#[derive(Clone, Debug)]
pub(super) enum PrintKind {
    /// `(ptr %v, ptr %k)`: the value of this type at `%v`, as inside
    /// another value (strings quoted).
    Val(Type),
    /// `(ptr %v, ptr %k)`: a pointer or box at the top of a `print`, whose
    /// target (at the end of a chain of them) is a str or String: printed
    /// as it is, unquoted; or (milestone W's review, core m-1) a type with
    /// the program's own `Display`: printed by it, as Rust prints `&x`.
    Top(Type),
    /// `(ptr %d, i64 %n, ptr %k)`: `[...]` of `%n` elements of this type.
    Seq(Type),
}

/// Is `t` a pointer (or box) that leads to a str or String, which a
/// `print` at the top prints unquoted?
pub(super) fn top_sensitive(t: &Type) -> bool {
    match t {
        Type::Str | Type::String | Type::DynPtr(..) => true,
        Type::Ptr(x, View::Mut | View::Const | View::Own) => top_sensitive(x),
        _ => false,
    }
}

/// A type as the printing functions tell types apart: `const` makes no
/// difference (`*const T` prints as `*T` does), but a raw pointer or slice
/// prints its address where a view or box prints what it points to, so
/// `Raw` stays apart (`Type::erase_const` would make it `Mut`: milestone
/// P's review, B1); and a function value prints its type, so a function
/// type is kept exactly as written.
fn print_key(t: &Type) -> Type {
    match t {
        Type::Ptr(x, v) => Type::Ptr(Box::new(print_key(x)), if *v == View::Const { View::Mut } else { *v }),
        Type::Slice(x, v) => Type::Slice(Box::new(print_key(x)), if *v == View::Const { View::Mut } else { *v }),
        Type::Array(x, n) => Type::Array(Box::new(print_key(x)), *n),
        Type::Dyn(x) => Type::Dyn(Box::new(print_key(x))),
        t => t.clone(),
    }
}

/// The name users see of a struct or enum: without its module.
fn short(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(_, n)| n)
}

impl Module<'_> {
    /// The index of the `errno` field if `t` is klc's `os.Error` (an
    /// os.Error prints as its message: milestone P's review, m3).
    pub(super) fn os_error(&self, t: &Type) -> Option<usize> {
        let Type::Struct(id) = t else { return None };
        let def = &self.prog.structs[*id];
        if !self.prog.os || def.name != "os.Error" {
            return None;
        }
        def.fields.iter().position(|(n, _)| n == "errno")
    }

    /// Declare `kl_put_errno`.
    pub(super) fn need_errno(&mut self) {
        self.need_put();
        if !self.decls.contains(&ERRNO_DECL) {
            self.decls.push(ERRNO_DECL);
        }
    }

    /// Declare `kl_put_f64` (milestone N) and the sink functions.
    pub(super) fn need_put_f64(&mut self) {
        self.need_put();
        if !self.decls.contains(&PUT_F64_DECL) {
            self.decls.push(PUT_F64_DECL);
        }
    }

    /// Declare the runtime's sink functions.
    pub(super) fn need_put(&mut self) {
        for d in PUT_DECLS {
            if !self.decls.contains(&d) {
                self.decls.push(d);
            }
        }
    }

    /// Is `t` a pointer (or box) that leads, through a chain of them, to a
    /// type with the program's own `Display`, which a `print` at the top
    /// uses (milestone W's review, core m-1)?
    pub(super) fn top_display(&self, t: &Type) -> bool {
        match t {
            Type::Ptr(x, View::Mut | View::Const | View::Own) => self.user_fn(crate::types::TraitId::Display, "fmt", x).is_some() || self.top_display(x),
            _ => false,
        }
    }

    /// A call of the program's own `fmt` (`call`), between the runtime's
    /// `kl_fmt_enter` and `kl_fmt_leave` (milestone W's review, tools R2).
    pub(super) fn fmt_call(&mut self, call: String) -> [String; 3] {
        for d in FMT_DECLS {
            if !self.decls.contains(&d) {
                self.decls.push(d);
            }
        }
        ["call void @kl_fmt_enter()".into(), call, "call void @kl_fmt_leave()".into()]
    }

    /// The constant sink for standard output (1) or error (2).
    pub(super) fn sink(&mut self, fd: u32) -> String {
        let name = format!("@kl.sink.{fd}");
        if !self.sinks.contains(&fd) {
            self.sinks.push(fd);
            let _ = writeln!(self.globals, "{name} = private unnamed_addr constant {SINK_TY} {{ i64 {fd}, ptr null, ptr null }}");
        }
        name
    }

    /// The printing function of `kind`, generated later.
    pub(super) fn print_fn(&mut self, kind: PrintKind) -> String {
        self.need_put();
        let key = match &kind {
            PrintKind::Val(t) => format!("Val({:?})", print_key(t)),
            PrintKind::Top(t) => format!("Top({:?})", print_key(t)),
            PrintKind::Seq(t) => format!("Seq({:?})", print_key(t)),
        };
        if let Some(n) = self.print_fns.get(&key) {
            return n.clone();
        }
        let name = format!("@kl.print.{}", self.print_fns.len());
        self.print_fns.insert(key, name.clone());
        self.print_todo.push((kind, name.clone()));
        name
    }

    /// Write the constant text `s` to the sink.
    fn put_lit(&mut self, g: &mut Gen, s: &str) {
        let p = self.bytes(s.as_bytes());
        g.emit(format!("call void @kl_put_str(ptr %k, ptr {p}, i64 {})", s.len()));
    }

    /// A checked build: check `n` bytes at `p` (read through a pointer or a
    /// view) in a generated function.
    fn gen_check(&mut self, g: &mut Gen, p: &str, n: &str) {
        if self.checked {
            g.emit(format!("call void @kl.rt.check(ptr {p}, i64 {n}, ptr %sp, ptr %loc)"));
        }
    }

    /// The size of a `t` in a generated function.
    fn gen_size(&mut self, g: &mut Gen, t: &Type) -> String {
        let ll = self.llty(t);
        let end = g.val(format!("getelementptr {ll}, ptr null, i64 1"));
        g.val(format!("ptrtoint ptr {end} to i64"))
    }

    /// Print the trait object of type `t` at `pv` (milestone Y, plan
    /// §36.7.3): `null` for a null one; else its `Display` (at the top) or
    /// `Debug` (inside) through its vtable when its trait has it among its
    /// supertraits, or `<dyn Tr>`.
    fn print_dyn(&mut self, g: &mut Gen, t: &Type, pv: &str, inside: bool) {
        let Type::DynPtr(dt, _) = t else { unreachable!() };
        let vp = g.val(format!("getelementptr inbounds {{ ptr, ptr }}, ptr {pv}, i32 0, i32 1"));
        let vt = g.val(format!("load ptr, ptr {vp}"));
        let null = g.val(format!("icmp eq ptr {vt}, null"));
        let n = g.tmp;
        g.tmp += 1;
        let (lnull, lsome, ldone) = (format!("dyn.null.{n}"), format!("dyn.some.{n}"), format!("dyn.done.{n}"));
        g.emit(format!("br i1 {null}, label %{lnull}, label %{lsome}"));
        g.start(&lnull);
        self.put_lit(g, "null");
        g.emit(format!("br label %{ldone}"));
        g.start(&lsome);
        match self.dyn_fmt_slot(dt, inside) {
            Some(slot) => {
                self.slot_filled(dt, slot);
                let dp = g.val(format!("getelementptr inbounds {{ ptr, ptr }}, ptr {pv}, i32 0, i32 0"));
                let data = g.val(format!("load ptr, ptr {dp}"));
                let fp = g.val(format!("getelementptr inbounds ptr, ptr {vt}, i64 {}", 3 + slot));
                let f = g.val(format!("load ptr, ptr {fp}"));
                for c in self.fmt_call(format!("call void {f}(ptr {data}, ptr %k)")) {
                    g.emit(c);
                }
            }
            None => {
                let shown = format!("<{}>", crate::types::type_name(&Type::Erased(dt.clone()), self.prog.defs(), crate::types::Form::Shown));
                self.put_lit(g, &shown);
            }
        }
        g.emit(format!("br label %{ldone}"));
        g.start(&ldone);
    }

    /// The slot of dyn type `dt`'s vtables that prints its value (plan
    /// §36.7.3): `Debug.fmt` inside another value; at the top `Display.fmt`,
    /// else `Debug.fmt`. None: printed `<dyn Tr>`.
    pub(super) fn dyn_fmt_slot(&self, dt: &crate::types::DynTrait, inside: bool) -> Option<usize> {
        use crate::types::TraitId;
        let d = self.prog.defs();
        let slots = crate::dynobj::slots(dt, &d);
        let find = |t: TraitId| slots.iter().position(|s| s.inst.trait_ == t);
        if inside { find(TraitId::Debug) } else { find(TraitId::Display).or_else(|| find(TraitId::Debug)) }
    }

    /// Print the value of type `t` at `pv` to the sink `%k`, as inside
    /// another value.
    fn gen_put(&mut self, g: &mut Gen, t: &Type, pv: &str) {
        let lp = if self.checked { ", ptr %loc" } else { "" };
        // The program's own `Debug` (milestone W): its `fmt` writes it.
        if let Some(f) = self.user_fn(crate::types::TraitId::Debug, "fmt", t) {
            for c in self.fmt_call(format!("call void {f}(ptr {pv}, ptr %k)")) {
                g.emit(c);
            }
            return;
        }
        match t {
            Type::Unit => self.put_lit(g, "()"),
            Type::Never | Type::Error => {}
            Type::Param(_) => unreachable!("a type parameter is printed"),
            Type::Erased(_) => unreachable!("an erased type is printed"),
            // A trait object (milestone Y): printed by `print_dyn`.
            Type::DynPtr(..) => self.print_dyn(g, t, pv, true),
            Type::Formatter => unreachable!("a `Formatter` is printed"),
            Type::Int(i) => {
                let x = g.val(format!("load i{}, ptr {pv}", i.bits()));
                let x = if i.bits() < 64 { g.val(format!("{} i{} {x} to i64", if i.signed() { "sext" } else { "zext" }, i.bits())) } else { x };
                let f = if i.signed() { "i64" } else { "u64" };
                g.emit(format!("call void @kl_put_{f}(ptr %k, i64 {x})"));
            }
            Type::Bool => {
                let x = g.val(format!("load i1, ptr {pv}"));
                let x = g.val(format!("zext i1 {x} to i64"));
                g.emit(format!("call void @kl_put_bool(ptr %k, i64 {x})"));
            }
            Type::F64 => {
                self.need_put_f64();
                let x = g.val(format!("load i64, ptr {pv}"));
                g.emit(format!("call void @kl_put_f64(ptr %k, i64 {x}, i64 1)"));
            }
            Type::Enum(id) => {
                let bits = self.prog.enums[*id].tag.bits();
                let tag = g.val(format!("load i{bits}, ptr {pv}"));
                let (p, l) = self.gen_enum_name(g, *id, &tag);
                g.emit(format!("call void @kl_put_str(ptr %k, ptr {p}, i64 {l})"));
            }
            Type::Str | Type::String => {
                let hty = if t.is_growable() { DYN_TY } else { "{ ptr, i64 }" };
                let dp = g.val(format!("getelementptr inbounds {hty}, ptr {pv}, i32 0, i32 0"));
                let d = g.val(format!("load ptr, ptr {dp}"));
                let np = g.val(format!("getelementptr inbounds {hty}, ptr {pv}, i32 0, i32 1"));
                let n = g.val(format!("load i64, ptr {np}"));
                self.gen_check(g, &d, &n);
                g.emit(format!("call void @kl_put_quoted(ptr %k, ptr {d}, i64 {n})"));
            }
            Type::Ptr(_, View::Raw) => {
                let p = g.val(format!("load ptr, ptr {pv}"));
                let a = g.val(format!("ptrtoint ptr {p} to i64"));
                g.emit(format!("call void @kl_put_hex(ptr %k, i64 {a})"));
            }
            Type::Slice(_, View::Raw) => {
                let dp = g.val(format!("getelementptr inbounds {{ ptr, i64 }}, ptr {pv}, i32 0, i32 0"));
                let d = g.val(format!("load ptr, ptr {dp}"));
                let np = g.val(format!("getelementptr inbounds {{ ptr, i64 }}, ptr {pv}, i32 0, i32 1"));
                let n = g.val(format!("load i64, ptr {np}"));
                let a = g.val(format!("ptrtoint ptr {d} to i64"));
                g.emit(format!("call void @kl_put_hex(ptr %k, i64 {a})"));
                self.put_lit(g, " (len ");
                g.emit(format!("call void @kl_put_i64(ptr %k, i64 {n})"));
                self.put_lit(g, ")");
            }
            Type::Fn(..) => {
                let shown = format!("<{}>", crate::types::TypeDisplay { ty: t, defs: self.prog.defs() });
                let p = g.val(format!("load ptr, ptr {pv}"));
                let isnull = g.val(format!("icmp eq ptr {p}, null"));
                let (np, sp) = (self.bytes(b"null"), self.bytes(shown.as_bytes()));
                let s = g.val(format!("select i1 {isnull}, ptr {np}, ptr {sp}"));
                let l = g.val(format!("select i1 {isnull}, i64 4, i64 {}", shown.len()));
                g.emit(format!("call void @kl_put_str(ptr %k, ptr {s}, i64 {l})"));
            }
            Type::Ptr(target, _) => {
                // A view or box: what it points to.
                let p = g.val(format!("load ptr, ptr {pv}"));
                let isnull = g.val(format!("icmp eq ptr {p}, null"));
                let (null, some, done) = (g.label("ptr.null"), g.label("ptr.some"), g.label("ptr.done"));
                g.emit(format!("br i1 {isnull}, label %{null}, label %{some}"));
                g.start(&null);
                self.put_lit(g, "null");
                g.emit(format!("br label %{done}"));
                g.start(&some);
                if self.checked && **target != Type::Unit {
                    let n = self.gen_size(g, target);
                    self.gen_check(g, &p, &n);
                }
                self.gen_put(g, target, &p);
                g.emit(format!("br label %{done}"));
                g.start(&done);
            }
            Type::Array(e, n) => {
                let f = self.print_fn(PrintKind::Seq((**e).clone()));
                g.emit(format!("call void {f}(ptr {pv}, i64 {n}, ptr %k{lp})"));
            }
            Type::Slice(e, _) | Type::Dyn(e) => {
                let hty = if t.is_growable() { DYN_TY } else { "{ ptr, i64 }" };
                let dp = g.val(format!("getelementptr inbounds {hty}, ptr {pv}, i32 0, i32 0"));
                let d = g.val(format!("load ptr, ptr {dp}"));
                let np = g.val(format!("getelementptr inbounds {hty}, ptr {pv}, i32 0, i32 1"));
                let n = g.val(format!("load i64, ptr {np}"));
                let f = self.print_fn(PrintKind::Seq((**e).clone()));
                g.emit(format!("call void {f}(ptr {d}, i64 {n}, ptr %k{lp})"));
            }
            Type::Struct(_) if self.os_error(t).is_some() => {
                // Inside a value: `os.Error("No such file or directory")`.
                let fi = self.os_error(t).unwrap();
                self.need_errno();
                let st = self.llty(t);
                let fi = self.field_idx_of(t, fi);
                let fp = g.val(format!("getelementptr inbounds {st}, ptr {pv}, i32 0, i32 {fi}"));
                let code = g.val(format!("load i64, ptr {fp}"));
                g.emit(format!("call void @kl_put_errno(ptr %k, i64 {code}, i64 1)"));
            }
            Type::Struct(_) | Type::Tagged(_) => {
                let f = self.print_fn(PrintKind::Val(t.clone()));
                g.emit(format!("call void {f}(ptr {pv}, ptr %k{lp})"));
            }
        }
    }

    /// The name of C-like enum `id`'s variant with tag `tag` in a generated
    /// function (FnLower::enum_name's chain of selects).
    fn gen_enum_name(&mut self, g: &mut Gen, id: usize, tag: &str) -> (String, String) {
        let e = &self.prog.enums[id];
        let bits = e.tag.bits();
        let names: Vec<(String, u64)> = e.variants.iter().map(|v| (v.name.clone(), v.value as i64 as u64)).collect();
        let invalid = format!("<invalid {}>", crate::modules::shown_key(&e.name));
        let mut p = self.bytes(invalid.as_bytes());
        let mut l = invalid.len().to_string();
        for (name, value) in names {
            let c = g.val(format!("icmp eq i{bits} {tag}, {}", const_int(bits, value)));
            let np = self.bytes(name.as_bytes());
            p = g.val(format!("select i1 {c}, ptr {np}, ptr {p}"));
            l = g.val(format!("select i1 {c}, i64 {}, i64 {l}", name.len()));
        }
        (p, l)
    }

    /// Generate the printing function `name` of `kind`.
    pub(super) fn print_helper(&mut self, kind: PrintKind, name: &str) {
        let mut g = Gen { body: String::new(), tmp: 0 };
        let lp = if self.checked { ", ptr %loc" } else { "" };
        let header = match &kind {
            PrintKind::Val(_) | PrintKind::Top(_) => format!("define internal void {name}(ptr %v, ptr %k{lp}) #0 {{\nentry:\n"),
            PrintKind::Seq(_) => format!("define internal void {name}(ptr %d, i64 %n, ptr %k{lp}) #0 {{\nentry:\n"),
        };
        if matches!(kind, PrintKind::Seq(_)) {
            g.emit("%i = alloca i64");
        }
        if self.checked {
            g.emit("%sp = call ptr @llvm.stacksave.p0()");
        }
        match &kind {
            // A tuple (milestone Q): `(1, "a")`, `(1,)`.
            PrintKind::Val(t @ Type::Struct(id)) if self.prog.structs[*id].tuple => {
                let st = self.llty(t);
                let fields: Vec<Type> = self.prog.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect();
                for (i, ft) in fields.iter().enumerate() {
                    self.put_lit(&mut g, if i == 0 { "(" } else { ", " });
                    let fi = self.field_idx_of(t, i);
                    let fp = g.val(format!("getelementptr inbounds {st}, ptr %v, i32 0, i32 {fi}"));
                    self.gen_put(&mut g, ft, &fp);
                }
                self.put_lit(&mut g, if fields.len() == 1 { ",)" } else { ")" });
            }
            // A range (milestone Q2), as Rust's `Debug`: `0..10`, `0..=10`.
            PrintKind::Val(t @ Type::Struct(id)) if self.prog.structs[*id].generic.is_some() => {
                let st = self.llty(t);
                let (b, ft) = self.prog.structs[*id].generic.clone().unwrap();
                for i in 0..2 {
                    if i == 1 {
                        self.put_lit(&mut g, if b.inclusive() { "..=" } else { ".." });
                    }
                    let fi = self.field_idx_of(t, i);
                    let fp = g.val(format!("getelementptr inbounds {st}, ptr %v, i32 0, i32 {fi}"));
                    self.gen_put(&mut g, &ft, &fp);
                }
            }
            // A union (milestone Q2): which field it holds is unknown, so
            // none is printed, as Rust's hand-written `Debug`s of unions do.
            PrintKind::Val(Type::Struct(id)) if self.prog.structs[*id].union => {
                let sname = short(&self.prog.structs[*id].name).to_string();
                self.put_lit(&mut g, &format!("{sname} {{ .. }}"));
            }
            PrintKind::Val(t @ Type::Struct(id)) => {
                let st = self.llty(t);
                let def = &self.prog.structs[*id];
                // An instance prints as its template (milestone U, D16).
                let sname = short(&self.prog.structs[def.inst.as_ref().map_or(*id, |(t, _)| *t)].name).to_string();
                let fields: Vec<(String, Type)> = def.fields.clone();
                if fields.is_empty() {
                    self.put_lit(&mut g, &format!("{sname} {{}}"));
                }
                for (i, (fname, ft)) in fields.iter().enumerate() {
                    let pre = if i == 0 { format!("{sname} {{ {fname}: ") } else { format!(", {fname}: ") };
                    self.put_lit(&mut g, &pre);
                    // A bitfield (milestone Q2): its value, in a temporary.
                    if let Some(acc) = self.bit_access(t, i, false) {
                        let x = super::cdata::bit_read(&acc, "%v", false, &mut |s| g.val(s));
                        let ll = self.llty(ft);
                        let tmp = g.val(format!("alloca {ll}"));
                        g.emit(format!("store {ll} {x}, ptr {tmp}"));
                        self.gen_put(&mut g, ft, &tmp);
                        continue;
                    }
                    let fi = self.field_idx_of(t, i);
                    let fp = g.val(format!("getelementptr inbounds {st}, ptr %v, i32 0, i32 {fi}"));
                    let [fp] = self.aligned_copies(&mut g, *id, ft, [fp]);
                    self.gen_put(&mut g, ft, &fp);
                }
                if !fields.is_empty() {
                    self.put_lit(&mut g, " }");
                }
            }
            PrintKind::Val(t @ Type::Tagged(id)) => {
                let ell = self.llty(t);
                let e = &self.prog.enums[*id];
                let bits = e.tag.bits();
                let builtin = e.generic.is_some();
                let ename = short(&self.prog.enums[e.inst.as_ref().map_or(*id, |(t, _)| *t)].name).to_string();
                let invalid = format!("<invalid {}>", crate::modules::shown_key(&e.name));
                let variants: Vec<(u64, String, Vec<Type>)> = e.variants.iter().map(|v| (v.value as i64 as u64, v.name.clone(), v.fields.clone())).collect();
                let tp = g.val(format!("getelementptr inbounds {ell}, ptr %v, i32 0, i32 0"));
                let tag = g.val(format!("load i{bits}, ptr {tp}"));
                let pi = self.payload_idx(*id);
                let pp = g.val(format!("getelementptr inbounds {ell}, ptr %v, i32 0, i32 {pi}"));
                let cases: Vec<String> = (0..variants.len()).map(|k| format!("i{bits} {}, label %variant.{k}", const_int(bits, variants[k].0))).collect();
                g.emit(format!("switch i{bits} {tag}, label %invalid [ {} ]", cases.join(" ")));
                for (k, (_, vname, fields)) in variants.iter().enumerate() {
                    g.start(&format!("variant.{k}"));
                    let shown = if builtin { vname.clone() } else { format!("{ename}.{vname}") };
                    if fields.is_empty() {
                        self.put_lit(&mut g, &shown);
                    } else {
                        let vty = self.payload_ty_of(fields);
                        for (i, ft) in fields.iter().enumerate() {
                            let pre = if i == 0 { format!("{shown}(") } else { ", ".to_string() };
                            self.put_lit(&mut g, &pre);
                            let fi = self.payload_field_idx(fields, i);
                            let fp = g.val(format!("getelementptr inbounds {vty}, ptr {pp}, i32 0, i32 {fi}"));
                            self.gen_put(&mut g, ft, &fp);
                        }
                        self.put_lit(&mut g, ")");
                    }
                    g.emit("br label %done");
                }
                g.start("invalid");
                self.put_lit(&mut g, &invalid);
                g.emit("br label %done");
                g.start("done");
            }
            PrintKind::Val(t) => self.gen_put(&mut g, t, "%v"),
            // A trait object at the top (milestone Y): its `Display`.
            PrintKind::Top(t @ Type::DynPtr(..)) => self.print_dyn(&mut g, t, "%v", false),
            PrintKind::Top(t) => {
                let Type::Ptr(target, _) = t else { unreachable!("a top-level print function is a pointer's") };
                let p = g.val("load ptr, ptr %v");
                let isnull = g.val(format!("icmp eq ptr {p}, null"));
                g.emit("br i1 {isnull}, label %null, label %some".replace("{isnull}", &isnull));
                g.start("null");
                self.put_lit(&mut g, "null");
                g.emit("br label %done");
                g.start("some");
                let n = self.gen_size(&mut g, target);
                self.gen_check(&mut g, &p, &n);
                match &**target {
                    inner if let Some(f) = self.user_fn(crate::types::TraitId::Display, "fmt", inner) => {
                        for c in self.fmt_call(format!("call void {f}(ptr {p}, ptr %k)")) {
                            g.emit(c);
                        }
                    }
                    Type::Str | Type::String => {
                        let hty = if target.is_growable() { DYN_TY } else { "{ ptr, i64 }" };
                        let dp = g.val(format!("getelementptr inbounds {hty}, ptr {p}, i32 0, i32 0"));
                        let d = g.val(format!("load ptr, ptr {dp}"));
                        let np = g.val(format!("getelementptr inbounds {hty}, ptr {p}, i32 0, i32 1"));
                        let n = g.val(format!("load i64, ptr {np}"));
                        self.gen_check(&mut g, &d, &n);
                        g.emit(format!("call void @kl_put_str(ptr %k, ptr {d}, i64 {n})"));
                    }
                    inner => {
                        let f = self.print_fn(PrintKind::Top(inner.clone()));
                        g.emit(format!("call void {f}(ptr {p}, ptr %k{lp})"));
                    }
                }
                g.emit("br label %done");
                g.start("done");
            }
            PrintKind::Seq(e) => {
                let ell = self.llty(e);
                // The elements checked before anything is written.
                let empty = g.val("icmp eq i64 %n, 0");
                g.emit(format!("br i1 {empty}, label %none, label %elems"));
                g.start("none");
                self.put_lit(&mut g, "[]");
                g.emit("ret void");
                g.start("elems");
                if self.checked {
                    let size = self.gen_size(&mut g, e);
                    let bytes = g.val(format!("mul i64 %n, {size}"));
                    self.gen_check(&mut g, "%d", &bytes);
                }
                self.put_lit(&mut g, "[");
                self.gen_put(&mut g, e, "%d");
                g.emit("store i64 1, ptr %i");
                g.emit("br label %loop");
                g.start("loop");
                let i = g.val("load i64, ptr %i");
                let more = g.val(format!("icmp ult i64 {i}, %n"));
                g.emit(format!("br i1 {more}, label %next, label %end"));
                g.start("next");
                self.put_lit(&mut g, ", ");
                let ep = g.val(format!("getelementptr inbounds {ell}, ptr %d, i64 {i}"));
                self.gen_put(&mut g, e, &ep);
                let i2 = g.val(format!("add i64 {i}, 1"));
                g.emit(format!("store i64 {i2}, ptr %i"));
                g.emit("br label %loop");
                g.start("end");
                self.put_lit(&mut g, "]");
            }
        }
        g.emit("ret void");
        let _ = write!(self.helpers, "{header}{}}}\n\n", g.body);
    }
}

impl<'a> FnLower<'a, '_> {
    /// The sink of `print` (1) or `os.eprint` and panics (2), or None for
    /// `format`, whose sink is the caller's.
    fn sink_of(&mut self, to: hir::PrintTo) -> String {
        match to {
            hir::PrintTo::Out => self.m.sink(1),
            _ => self.m.sink(2),
        }
    }

    /// `H::Print`: the values in order, each evaluated and then printed.
    pub(super) fn print_values(&mut self, args: &'a [hir::Expr], to: hir::PrintTo, span: Span) -> Val {
        let eprint = matches!(to, hir::PrintTo::Err | hir::PrintTo::Panic(_));
        if eprint {
            for d in EPRINT_DECLS {
                if !self.m.decls.contains(&d) {
                    self.m.decls.push(d);
                }
            }
        }
        match to {
            hir::PrintTo::Format => {
                // Every value first, then the String: a value that returns
                // early (`?`) or panics leaves no String behind (milestone
                // P's review, m1).
                let Some(vals) = self.eval_all(args) else { return Val::None };
                let (hdr, sink) = self.string_sink(span);
                for (a, v) in args.iter().zip(vals) {
                    self.put_val(a, v, &sink, false);
                }
                Val::M(hdr)
            }
            hir::PrintTo::Panic(quoted) => {
                for d in PANIC_DECLS {
                    if !self.m.decls.contains(&d) {
                        self.m.decls.push(d);
                    }
                }
                // The values (an `expect`'s message) before the head, so
                // that what they print comes first (the review's n3).
                let Some(vals) = self.eval_all(args) else { return Val::None };
                let loc = self.m.loc(span);
                self.emit(format!("call void @kl_panic_begin(ptr {loc})"));
                for (k, (a, v)) in args.iter().zip(vals).enumerate() {
                    if k < 64 && quoted >> k & 1 == 1 {
                        self.m.need_put();
                        let sink = self.m.sink(2);
                        self.put_val(a, v, &sink, true);
                    } else {
                        self.print_val(a, v, to);
                    }
                }
                self.panic_call("call void @kl_panic_end()".into());
                Val::None
            }
            // `f.write(...)` and `f.write_debug(...)` (milestone W): the
            // sink is the first value.
            hir::PrintTo::Formatter(debug) => {
                self.m.need_put();
                let sink = self.expr(&args[0]).s();
                for a in &args[1..] {
                    let v = self.expr(a);
                    if self.terminated {
                        return Val::None;
                    }
                    self.put_val(a, v, &sink, debug);
                }
                Val::None
            }
            _ => {
                for a in args {
                    self.print(a, to);
                }
                Val::None
            }
        }
    }

    /// A value whose type has the program's own `Display` (at the top) or
    /// `Debug` (milestone W): its `fmt` called with the sink. False if it
    /// has neither.
    fn print_user(&mut self, a: &'a hir::Expr, v: &Val, sink: &str, quoted: bool) -> bool {
        use crate::types::TraitId;
        let f = if quoted { None } else { self.m.user_fn(TraitId::Display, "fmt", &a.ty) };
        let Some(f) = f.or_else(|| self.m.user_fn(TraitId::Debug, "fmt", &a.ty)) else { return false };
        self.m.need_put();
        let addr = self.in_memory(&a.ty, v.clone());
        for c in self.m.fmt_call(format!("call void {f}(ptr {addr}, ptr {sink})")) {
            self.emit(c);
        }
        true
    }

    /// Evaluate the values in order, each aggregate copied (a later value
    /// may change what an earlier one is); None if one never completes.
    fn eval_all(&mut self, args: &'a [hir::Expr]) -> Option<Vec<Val>> {
        let mut vals = Vec::new();
        for a in args {
            let v = match self.expr(a) {
                Val::M(src) => {
                    let tmp = self.alloca(&a.ty, "pv");
                    self.copy(&a.ty, &tmp, &src);
                    Val::M(tmp)
                }
                v => v,
            };
            if self.terminated {
                return None;
            }
            vals.push(v);
        }
        Some(vals)
    }

    /// The address of value `v` of type `t` in memory (a scalar is stored
    /// in a temporary).
    fn in_memory(&mut self, t: &Type, v: Val) -> String {
        match v {
            Val::M(a) => a,
            v => {
                let tmp = self.alloca(t, "pv");
                self.store(t, v, &tmp);
                tmp
            }
        }
    }

    /// Print a value that the scalar runtime functions don't: through its
    /// type's generated function, to `sink`.
    fn print_generated(&mut self, a: &'a hir::Expr, v: Val, sink: &str, quoted: bool) {
        let addr = self.in_memory(&a.ty, v);
        // An os.Error at the top (of a `print`, or of a panic's values) is
        // its message.
        if let Some(fi) = self.m.os_error(&a.ty) {
            self.m.need_errno();
            let st = self.llty(&a.ty);
            let fi = self.m.field_idx_of(&a.ty, fi);
            let fp = self.val(format!("getelementptr inbounds {st}, ptr {addr}, i32 0, i32 {fi}"));
            let code = self.val(format!("load i64, ptr {fp}"));
            self.emit(format!("call void @kl_put_errno(ptr {sink}, i64 {code}, i64 0)"));
            return;
        }
        let kind = if !quoted && (top_sensitive(&a.ty) || self.m.top_display(&a.ty)) { PrintKind::Top(a.ty.clone()) } else { PrintKind::Val(a.ty.clone()) };
        let f = self.m.print_fn(kind);
        let lp = if self.m.checked { format!(", ptr {}", self.m.loc(a.span)) } else { String::new() };
        self.emit(format!("call void {f}(ptr {addr}, ptr {sink}{lp})"));
    }

    /// One value of `format` (or, `quoted`, of a panic as inside another
    /// value), already evaluated to `v`: written to `sink`.
    fn put_val(&mut self, a: &'a hir::Expr, v: Val, sink: &str, quoted: bool) {
        if self.print_user(a, &v, sink, quoted) {
            return;
        }
        match &a.ty {
            Type::Str | Type::String => {
                let (p, l) = self.ptr_len(&a.ty, v);
                self.check(&p, &l, a.span);
                let f = if quoted { "kl_put_quoted" } else { "kl_put_str" };
                self.emit(format!("call void @{f}(ptr {sink}, ptr {p}, i64 {l})"));
            }
            Type::Bool => {
                let x = self.val(format!("zext i1 {} to i64", v.s()));
                self.emit(format!("call void @kl_put_bool(ptr {sink}, i64 {x})"));
            }
            Type::F64 => {
                self.m.need_put_f64();
                let x = self.val(format!("bitcast double {} to i64", v.s()));
                self.emit(format!("call void @kl_put_f64(ptr {sink}, i64 {x}, i64 {})", quoted as u8));
            }
            Type::Int(t) => {
                let x = self.widen_i64(v.s(), &a.ty);
                let f = if t.signed() { "i64" } else { "u64" };
                self.emit(format!("call void @kl_put_{f}(ptr {sink}, i64 {x})"));
            }
            Type::Enum(id) => {
                let tag = v.s();
                let (p, l) = self.enum_name(*id, &tag);
                self.emit(format!("call void @kl_put_str(ptr {sink}, ptr {p}, i64 {l})"));
            }
            Type::Unit => {
                let p = self.m.bytes(b"()");
                self.emit(format!("call void @kl_put_str(ptr {sink}, ptr {p}, i64 2)"));
            }
            Type::Never | Type::Error => {}
            _ => self.print_generated(a, v, sink, quoted),
        }
    }

    /// One value of `print`, of `os.eprint` (milestone S) or of a panic's
    /// message (milestone P).
    pub(super) fn print(&mut self, a: &'a hir::Expr, to: hir::PrintTo) {
        let v = self.expr(a);
        self.print_val(a, v, to);
    }

    /// `print` of `a`'s value `v`, already evaluated.
    fn print_val(&mut self, a: &'a hir::Expr, v: Val, to: hir::PrintTo) {
        if !self.terminated && (self.m.user_fn(crate::types::TraitId::Display, "fmt", &a.ty).is_some() || self.m.user_fn(crate::types::TraitId::Debug, "fmt", &a.ty).is_some()) {
            let sink = self.sink_of(to);
            if self.print_user(a, &v, &sink, false) {
                return;
            }
        }
        let err = to != hir::PrintTo::Out;
        let pre = if err { "kl_eprint" } else { "kl_print" };
        match &a.ty {
            Type::Str | Type::String => {
                let (p, l) = self.ptr_len(&a.ty, v);
                self.check(&p, &l, a.span);
                self.emit(format!("call void @{pre}_str(ptr {p}, i64 {l})"));
            }
            Type::Bool => {
                let x = self.val(format!("zext i1 {} to i64", v.s()));
                self.emit(format!("call void @{pre}_bool(i64 {x})"));
            }
            // Milestone N: through a sink (stdout's or stderr's constant
            // one), so only `kl_put_f64` is new.
            Type::F64 => {
                self.m.need_put_f64();
                let sink = self.sink_of(to);
                let x = self.val(format!("bitcast double {} to i64", v.s()));
                self.emit(format!("call void @kl_put_f64(ptr {sink}, i64 {x}, i64 0)"));
            }
            Type::Int(t) => {
                let x = self.widen_i64(v.s(), &a.ty);
                let f = if t.signed() { "i64" } else { "u64" };
                self.emit(format!("call void @{pre}_{f}(i64 {x})"));
            }
            Type::Enum(id) => {
                let tag = v.s();
                let (p, l) = self.enum_name(*id, &tag);
                self.emit(format!("call void @{pre}_str(ptr {p}, i64 {l})"));
            }
            Type::Unit => {
                if !self.terminated {
                    let p = self.m.bytes(b"()");
                    self.emit(format!("call void @{pre}_str(ptr {p}, i64 2)"));
                }
            }
            Type::Never | Type::Error => {} // unreachable code
            _ => {
                if self.terminated {
                    return;
                }
                let sink = self.sink_of(to);
                self.print_generated(a, v, &sink, false);
            }
        }
    }

    /// A new String, empty, and a sink that appends to it (`format`, and
    /// `append` of a value the runtime's parts don't format): the String's
    /// address and the sink's.
    pub(super) fn string_sink(&mut self, span: Span) -> (String, String) {
        self.m.need_put();
        let hdr = self.alloca(&Type::String, "fmt");
        for (i, init) in ["ptr null", "i64 0", "i64 0"].iter().enumerate() {
            let fp = self.val(format!("getelementptr inbounds {DYN_TY}, ptr {hdr}, i32 0, i32 {i}"));
            self.emit(format!("store {init}, ptr {fp}"));
        }
        let sink = self.alloca_ll(SINK_TY, "sink");
        let loc = self.m.loc(span);
        for (i, init) in ["i64 0".to_string(), format!("ptr {hdr}"), format!("ptr {loc}")].iter().enumerate() {
            let fp = self.val(format!("getelementptr inbounds {SINK_TY}, ptr {sink}, i32 0, i32 {i}"));
            self.emit(format!("store {init}, ptr {fp}"));
        }
        (hdr, sink)
    }

    /// `append` to a String of a value the runtime's parts don't format
    /// (milestone P): formatted into a temporary String (freed after the
    /// append by `free_temp`); its bytes as the part.
    pub(super) fn format_temp(&mut self, a: &'a hir::Expr, v: Val, span: Span) -> (String, String, String) {
        let (hdr, sink) = self.string_sink(span);
        self.put_val(a, v, &sink, false);
        let p = self.header_field(&Type::String, &hdr, 0);
        let l = self.header_field(&Type::String, &hdr, 1);
        (hdr, p, l)
    }
}
