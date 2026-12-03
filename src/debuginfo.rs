//! Debug information (`klc build -g`): the DWARF metadata of the IR.
//!
//! lower.rs asks for the nodes it needs (a subprogram per function, a
//! location per statement and expression, a variable per local) and this
//! module numbers them and writes them out at the end of the module.
//!
//! How Kl's types appear to a debugger (DWARF, so lldb and gdb read them
//! as C types):
//! - integers and bool are base types named as in Kl (`i32`, `u8`, `bool`);
//! - pointers (`*T`, `*const T`, `box T`, `*raw T`) and function values are
//!   typedefs, named as in Kl, of a plain pointer;
//! - `str`, `[]T` and `box []T` are structs `{ ptr, len }`, and `[dyn]T`
//!   and String structs `{ ptr, len, cap }`, named as in Kl;
//! - structs and fixed arrays are what they are;
//! - a C-like enum is an enumeration type;
//! - a tagged union is a struct `{ tag, payload }`: the tag an enumeration
//!   of the variants' names, the payload a union with one struct per
//!   variant that carries values, its members `_0`, `_1`, ...
//!
//! editors/vscode/lldb/kl_lldb.py adds lldb formatters for the sequences
//! (their elements and text) and the tagged unions (the active variant).

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::diag::Source;
use crate::hir::Program;
use crate::types::{size_align, Type, TypeDisplay};

pub struct Di {
    /// The metadata nodes, `!N = ...` lines.
    nodes: String,
    next: usize,
    cu: usize,
    /// The directory the compilation ran in (DIFile's directory).
    dir: String,
    /// DIFile of each source file, by its base position.
    files: HashMap<usize, usize>,
    /// The type nodes made so far, by Kl type.
    types: HashMap<String, usize>,
    /// DILocations made so far, by line, column and scope.
    locs: HashMap<(usize, usize, usize), usize>,
    /// The global variables' DIGlobalVariableExpressions.
    globals: Vec<usize>,
}

/// A metadata string: printable ASCII as is, the rest escaped.
fn mstr(s: &str) -> String {
    let mut out = String::from("\"");
    for &b in s.as_bytes() {
        if (0x20..0x7f).contains(&b) && b != b'"' && b != b'\\' {
            out.push(b as char);
        } else {
            let _ = write!(out, "\\{b:02X}");
        }
    }
    out.push('"');
    out
}

impl Di {
    pub fn new(dir: &str) -> Di {
        // !0 is the compile unit, written by `finish`.
        Di { nodes: String::new(), next: 1, cu: 0, dir: dir.to_string(), files: HashMap::new(), types: HashMap::new(), locs: HashMap::new(), globals: Vec::new() }
    }

    fn reserve(&mut self) -> usize {
        self.next += 1;
        self.next - 1
    }

    fn define(&mut self, id: usize, text: &str) {
        let _ = writeln!(self.nodes, "!{id} = {text}");
    }

    fn node(&mut self, text: &str) -> usize {
        let id = self.reserve();
        self.define(id, text);
        id
    }

    /// The DIFile of the file holding position `pos`.
    pub fn file(&mut self, src: &Source, pos: u32) -> usize {
        let f = src.file(pos);
        if let Some(&id) = self.files.get(&f.base) {
            return id;
        }
        let text = format!("!DIFile(filename: {}, directory: {})", mstr(&f.path), mstr(&self.dir));
        let id = self.node(&text);
        self.files.insert(f.base, id);
        id
    }

    /// A DILocation.
    pub fn loc(&mut self, line: usize, col: usize, scope: usize) -> usize {
        if let Some(&id) = self.locs.get(&(line, col, scope)) {
            return id;
        }
        let id = self.node(&format!("!DILocation(line: {line}, column: {col}, scope: !{scope})"));
        self.locs.insert((line, col, scope), id);
        id
    }

    /// A function's DISubprogram: `name` as written, `linkage` its symbol,
    /// `local` for an internal one, `artificial` for code klc made (C's
    /// `main`, which calls Kl's).
    #[allow(clippy::too_many_arguments)]
    pub fn subprogram(&mut self, prog: &Program, src: &Source, pos: u32, name: &str, linkage: &str, params: &[Type], ret: &Type, local: bool, artificial: bool) -> usize {
        let file = self.file(src, pos);
        let (_, line, _) = src.locate(pos);
        let mut types = vec![if matches!(ret, Type::Unit | Type::Never) { "null".to_string() } else { self.ty(prog, ret) }];
        types.extend(params.iter().map(|p| self.ty(prog, p)));
        let st = self.node(&format!("!DISubroutineType(types: !{{{}}})", types.join(", ")));
        let sp_flags = if local { "DISPFlagLocalToUnit | DISPFlagDefinition" } else { "DISPFlagDefinition" };
        let flags = if artificial { "DIFlagPrototyped | DIFlagArtificial" } else { "DIFlagPrototyped" };
        // A module's function (`display.text`) has no linkage name, so that
        // debuggers show it by its name rather than by its symbol
        // (`kl.display::text`).
        let linkage = if name.contains('.') || linkage.is_empty() { String::new() } else { format!("linkageName: {}, ", mstr(linkage)) };
        self.node(&format!(
            "distinct !DISubprogram(name: {}, {linkage}scope: !{file}, file: !{file}, line: {line}, type: !{st}, scopeLine: {line}, flags: {flags}, spFlags: {sp_flags}, unit: !{})",
            mstr(name),
            self.cu
        ))
    }

    /// The DISubprogram of a function klc makes for a type, named `name`
    /// (milestone W's review, T20: `drop<Holder>`, so that a backtrace
    /// through it shows what it is): internal, artificial, at line 0 of the
    /// program's file. No linkage name (its symbol, `kl.drop.1`), which
    /// lldb would show instead.
    pub fn helper(&mut self, src: &Source, name: &str) -> usize {
        let file = self.file(src, 0);
        let st = self.node("!DISubroutineType(types: !{null})");
        self.node(&format!(
            "distinct !DISubprogram(name: {}, scope: !{file}, file: !{file}, line: 0, type: !{st}, scopeLine: 0, flags: DIFlagPrototyped | DIFlagArtificial, spFlags: DISPFlagLocalToUnit | DISPFlagDefinition, unit: !{})",
            mstr(name),
            self.cu
        ))
    }

    /// A lexical block inside `scope`, starting at `pos`.
    pub fn lexical_block(&mut self, src: &Source, scope: usize, pos: u32) -> usize {
        let file = self.file(src, pos);
        let (_, line, col) = src.locate(pos);
        self.node(&format!("distinct !DILexicalBlock(scope: !{scope}, file: !{file}, line: {line}, column: {col})"))
    }

    /// A local variable (`arg`: the parameter's 1-based position).
    #[allow(clippy::too_many_arguments)]
    pub fn local_var(&mut self, prog: &Program, src: &Source, scope: usize, pos: u32, name: &str, ty: &Type, arg: Option<usize>) -> usize {
        let file = self.file(src, pos);
        let (_, line, _) = src.locate(pos);
        let t = self.ty(prog, ty);
        let arg = arg.map_or(String::new(), |a| format!("arg: {a}, "));
        self.node(&format!("!DILocalVariable(name: {}, {arg}scope: !{scope}, file: !{file}, line: {line}, type: {t})", mstr(name)))
    }

    /// A top-level variable, `@linkage`; returns the node to attach.
    pub fn global_var(&mut self, prog: &Program, src: &Source, pos: u32, name: &str, linkage: &str, ty: &Type) -> usize {
        let file = self.file(src, pos);
        let (_, line, _) = src.locate(pos);
        let t = self.ty(prog, ty);
        let var = self.node(&format!(
            "distinct !DIGlobalVariable(name: {}, linkageName: {}, scope: !{}, file: !{file}, line: {line}, type: {t}, isLocal: true, isDefinition: true)",
            mstr(name),
            mstr(linkage),
            self.cu
        ));
        let gve = self.node(&format!("!DIGlobalVariableExpression(var: !{var}, expr: !DIExpression())"));
        self.globals.push(gve);
        gve
    }


    /// A vtable's variable (milestone Y, plan §36.6.8, YD43): named by its
    /// symbol, its type a structure `vtable dyn Shape for Sq` with `drop`,
    /// `size`, `align`, a function pointer per slot (`names`), and last
    /// `concrete`, a zero-length array of the concrete type, which reads
    /// no memory and tells the debugger the type behind a trait object.
    pub fn vtable_var(&mut self, prog: &Program, sym: &str, shown: &str, names: &[String], concrete: &Type) -> usize {
        let u8t = self.ty(prog, &Type::Int(crate::types::IntTy::U8));
        let i64t = self.ty(prog, &Type::Int(crate::types::IntTy::I64));
        let fp = self.node(&format!("!DIDerivedType(tag: DW_TAG_pointer_type, baseType: {u8t}, size: 64)"));
        let ct = self.ty(prog, concrete);
        let sub = self.node("!{!DISubrange(count: 0)}");
        let arr = self.node(&format!("!DICompositeType(tag: DW_TAG_array_type, baseType: {ct}, size: 0, elements: !{sub})"));
        let id = self.reserve();
        let mut members = vec![("drop".to_string(), format!("!{fp}"), 8, 8), ("size".to_string(), i64t.clone(), 8, 8), ("align".to_string(), i64t, 8, 8)];
        for n in names {
            members.push((n.clone(), format!("!{fp}"), 8, 8));
        }
        members.push(("concrete".to_string(), format!("!{arr}"), 0, 1));
        let size = 8 * (3 + names.len() as u128);
        self.record(id, "DW_TAG_structure_type", shown, &members, size, 8);
        let var = self.node(&format!("distinct !DIGlobalVariable(name: {}, linkageName: {}, scope: !{}, type: !{id}, isLocal: true, isDefinition: true)", mstr(sym), mstr(sym), self.cu));
        let gve = self.node(&format!("!DIGlobalVariableExpression(var: !{var}, expr: !DIExpression())"));
        self.globals.push(gve);
        gve
    }

    fn member(&mut self, scope: usize, name: &str, ty: &str, size_bits: u128, offset_bits: u128) -> usize {
        self.node(&format!("!DIDerivedType(tag: DW_TAG_member, name: {}, scope: !{scope}, baseType: {ty}, size: {size_bits}, offset: {offset_bits})", mstr(name)))
    }

    /// A struct type `name` with the members (name, type, size, alignment)
    /// laid out in order as LLVM lays out a struct type; `id` reserved.
    fn record(&mut self, id: usize, tag: &str, name: &str, members: &[(String, String, u128, u128)], size: u128, align: u128) {
        let mut ids = Vec::new();
        let mut off = 0u128;
        for (n, t, s, a) in members {
            let a = (*a).max(1);
            off = off.div_ceil(a) * a;
            ids.push(format!("!{}", self.member(id, n, t, s * 8, off * 8)));
            off += s;
        }
        let elements = self.node(&format!("!{{{}}}", ids.join(", ")));
        self.define(id, &format!("!DICompositeType(tag: {tag}, name: {}, size: {}, align: {}, elements: !{elements})", mstr(name), size * 8, align * 8));
    }

    /// The type node of a Kl type, as `!N` (or `null` for `()`).
    pub fn ty(&mut self, prog: &Program, t: &Type) -> String {
        if matches!(t, Type::Unit | Type::Never | Type::Error) {
            return "null".into();
        }
        let key = format!("{t:?}");
        if let Some(&id) = self.types.get(&key) {
            return format!("!{id}");
        }
        let d = prog.defs();
        let name = di_name(t, &d);
        let (size, align) = size_align(t, &d);
        // Reserve the node first: a type may refer to itself (a struct
        // holding a `box` of itself).
        let id = self.reserve();
        self.types.insert(key, id);
        match t {
            Type::Param(_) => unreachable!("a type parameter in debug information"),
            // Opaque (milestone W): a structure with no members.
            Type::Formatter => self.define(id, "!DICompositeType(tag: DW_TAG_structure_type, name: \"Formatter\", size: 0, flags: DIFlagFwdDecl)"),
            Type::Int(i) => {
                // A typedef, named as in Kl: debuggers show a base type by
                // its C name (`long`).
                let enc = if i.signed() { "DW_ATE_signed" } else { "DW_ATE_unsigned" };
                let base = self.node(&format!("!DIBasicType(name: {}, size: {}, encoding: {enc})", mstr(i.name()), i.bits()));
                self.define(id, &format!("!DIDerivedType(tag: DW_TAG_typedef, name: {}, baseType: !{base})", mstr(i.name())));
            }
            Type::Bool => self.define(id, "!DIBasicType(name: \"bool\", size: 8, encoding: DW_ATE_boolean)"),
            // Milestone N: C's `double`, named `f64` as the integers are named.
            Type::F64 => {
                let base = self.node("!DIBasicType(name: \"double\", size: 64, encoding: DW_ATE_float)");
                self.define(id, &format!("!DIDerivedType(tag: DW_TAG_typedef, name: \"f64\", baseType: !{base})"));
            }
            Type::Ptr(inner, _) => {
                let b = self.ty(prog, inner);
                let p = self.node(&format!("!DIDerivedType(tag: DW_TAG_pointer_type, baseType: {b}, size: 64)"));
                self.define(id, &format!("!DIDerivedType(tag: DW_TAG_typedef, name: {}, baseType: !{p})", mstr(&name)));
            }
            Type::Fn(ps, r) => {
                let mut types = vec![if matches!(**r, Type::Unit | Type::Never) { "null".to_string() } else { self.ty(prog, r) }];
                types.extend(ps.iter().map(|p| self.ty(prog, p)));
                let st = self.node(&format!("!DISubroutineType(types: !{{{}}})", types.join(", ")));
                let p = self.node(&format!("!DIDerivedType(tag: DW_TAG_pointer_type, baseType: !{st}, size: 64)"));
                self.define(id, &format!("!DIDerivedType(tag: DW_TAG_typedef, name: {}, baseType: !{p})", mstr(&name)));
            }
            Type::Str | Type::Slice(..) | Type::Dyn(_) | Type::String => {
                let elem = t.elem().unwrap();
                let e = self.ty(prog, &elem);
                let p = self.node(&format!("!DIDerivedType(tag: DW_TAG_pointer_type, baseType: {e}, size: 64)"));
                let i64t = self.ty(prog, &crate::types::I64);
                let mut members = vec![("ptr".to_string(), format!("!{p}"), 8, 8), ("len".to_string(), i64t.clone(), 8, 8)];
                if t.is_growable() {
                    members.push(("cap".to_string(), i64t, 8, 8));
                }
                self.record(id, "DW_TAG_structure_type", &name, &members, size, align);
            }
            // A trait object (milestone Y, plan §36.6.8): a structure of
            // the data pointer (to `u8`) and the vtable's.
            Type::DynPtr(..) => {
                let u8t = self.ty(prog, &Type::Int(crate::types::IntTy::U8));
                let p = self.node(&format!("!DIDerivedType(tag: DW_TAG_pointer_type, baseType: {u8t}, size: 64)"));
                let members = vec![("pointer".to_string(), format!("!{p}"), 8, 8), ("vtable".to_string(), format!("!{p}"), 8, 8)];
                self.record(id, "DW_TAG_structure_type", &name, &members, size, align);
            }
            Type::Erased(_) => unreachable!("an erased type in debug information"),
            Type::Array(e, n) => {
                let et = self.ty(prog, e);
                let sub = self.node(&format!("!{{!DISubrange(count: {n})}}"));
                self.define(id, &format!("!DICompositeType(tag: DW_TAG_array_type, baseType: {et}, size: {}, align: {}, elements: !{sub})", size * 8, align * 8));
            }
            // A union or a struct with bitfields (milestone Q2): every
            // member at its own offset (0 in a union), a bitfield's in bits
            // with its width, as clang writes them.
            Type::Struct(sid) if prog.structs[*sid].c_laid() => {
                let def = prog.structs[*sid].clone();
                let (offs, _, _) = crate::types::c_layout(&def, &d);
                let mut ids = Vec::new();
                for (i, (n, ft)) in def.fields.iter().enumerate() {
                    let ty = self.ty(prog, ft);
                    let m = match def.bit_width(i) {
                        Some(w) => {
                            let unit = size_align(ft, &d).0 * 8;
                            let storage = offs[i] / unit * unit;
                            self.node(&format!("!DIDerivedType(tag: DW_TAG_member, name: {}, scope: !{id}, baseType: {ty}, size: {w}, offset: {}, flags: DIFlagBitField, extraData: i64 {storage})", mstr(n), offs[i]))
                        }
                        None => self.member(id, n, &ty, size_align(ft, &d).0 * 8, offs[i]),
                    };
                    ids.push(format!("!{m}"));
                }
                let elements = self.node(&format!("!{{{}}}", ids.join(", ")));
                let tag = if def.union { "DW_TAG_union_type" } else { "DW_TAG_structure_type" };
                self.define(id, &format!("!DICompositeType(tag: {tag}, name: {}, size: {}, align: {}, elements: !{elements})", mstr(&name), size * 8, align * 8));
            }
            Type::Struct(sid) => {
                let fields = prog.structs[*sid].fields.clone();
                // A tuple's elements (milestone Q) are `_0`, `_1`, ..., as a
                // variant's values: names lldb can write (`t._0`).
                let tuple = prog.structs[*sid].tuple;
                // A packed struct's fields follow each other (milestone H),
                // a `packed(N)` one's are at most N-aligned (milestone Q2).
                let packed = prog.structs[*sid].packed;
                let mut members = Vec::new();
                for (n, ft) in &fields {
                    let (s, a) = size_align(ft, &d);
                    let a = packed.map_or(a, |n| a.min(n));
                    let n = if tuple { format!("_{n}") } else { n.clone() };
                    members.push((n, self.ty(prog, ft), s, a));
                }
                self.record(id, "DW_TAG_structure_type", &name, &members, size, align);
            }
            Type::Enum(eid) => {
                let tags = self.enumeration(prog, *eid);
                self.define(id, &format!("!DIDerivedType(tag: DW_TAG_typedef, name: {}, baseType: !{tags})", mstr(&name)));
            }
            Type::Tagged(eid) => {
                let en = prog.enums[*eid].clone();
                let tags = self.enumeration(prog, *eid);
                let tag_bytes = en.tag.bits() as u128 / 8;
                let (psize, palign) = en.payload_layout(&d);
                // One struct per variant with values, at the payload's start.
                let union = self.reserve();
                let mut variants = Vec::new();
                for v in en.variants.iter().filter(|v| !v.fields.is_empty()) {
                    let vs = self.reserve();
                    let mut members = Vec::new();
                    for (k, ft) in v.fields.iter().enumerate() {
                        let (s, a) = size_align(ft, &d);
                        // `Ok(())` (milestone S): a type named `()`, of no
                        // size, so the debugger shows the value.
                        let fty = if *ft == Type::Unit {
                            {
                            let none = self.node("!{}");
                            format!("!{}", self.node(&format!("!DICompositeType(tag: DW_TAG_structure_type, name: \"()\", size: 0, align: 8, elements: !{none})")))
                        }
                        } else {
                            self.ty(prog, ft)
                        };
                        members.push((format!("_{k}"), fty, s, a));
                    }
                    let (s, a) = crate::types::record_layout(v.fields.iter(), &d);
                    self.record(vs, "DW_TAG_structure_type", &format!("{}.{}", en.name, v.name), &members, s, a);
                    variants.push(format!("!{}", self.member(union, &v.name, &format!("!{vs}"), s * 8, 0)));
                }
                let elements = self.node(&format!("!{{{}}}", variants.join(", ")));
                self.define(union, &format!("!DICompositeType(tag: DW_TAG_union_type, name: {}, size: {}, align: {}, elements: !{elements})", mstr(&format!("{}.payload", en.name)), psize * 8, palign * 8));
                let members = [("tag".to_string(), format!("!{tags}"), tag_bytes, tag_bytes), ("payload".to_string(), format!("!{union}"), psize, palign)];
                self.record(id, "DW_TAG_structure_type", &name, &members, size, align);
            }
            Type::Unit | Type::Never | Type::Error => unreachable!(),
        }
        format!("!{id}")
    }

    /// The enumeration type of enum `eid`'s tags: each variant's name and
    /// tag value.
    fn enumeration(&mut self, prog: &Program, eid: usize) -> usize {
        let en = &prog.enums[eid];
        let unsigned = !en.tag.signed();
        let base = self.ty(prog, &Type::Int(en.tag));
        let mut ids = Vec::new();
        for v in &en.variants {
            let value = if unsigned { (v.value as u64).to_string() } else { (v.value as i64).to_string() };
            let u = if unsigned { ", isUnsigned: true" } else { "" };
            ids.push(format!("!{}", self.node(&format!("!DIEnumerator(name: {}, value: {value}{u})", mstr(&v.name)))));
        }
        let elements = self.node(&format!("!{{{}}}", ids.join(", ")));
        let bits = en.tag.bits();
        let name = if en.tagged { format!("{}.tag", en.name) } else { en.name.clone() };
        self.node(&format!("!DICompositeType(tag: DW_TAG_enumeration_type, name: {}, baseType: {base}, size: {bits}, align: {bits}, elements: !{elements})", mstr(&name)))
    }

    /// The module's metadata: the compile unit, the module flags and every
    /// node.
    pub fn finish(mut self, src: &Source) -> String {
        let file = self.file(src, 0);
        let globals = if self.globals.is_empty() {
            String::new()
        } else {
            let g: Vec<String> = self.globals.iter().map(|g| format!("!{g}")).collect();
            let n = self.node(&format!("!{{{}}}", g.join(", ")));
            format!(", globals: !{n}")
        };
        let (f1, f2) = (self.reserve(), self.reserve());
        let mut out = String::new();
        let _ = writeln!(out, "\n!llvm.dbg.cu = !{{!{}}}", self.cu);
        let _ = writeln!(out, "!llvm.module.flags = !{{!{f1}, !{f2}}}");
        let _ = writeln!(
            out,
            "!{} = distinct !DICompileUnit(language: DW_LANG_C99, file: !{file}, producer: \"klc\", isOptimized: false, runtimeVersion: 0, emissionKind: FullDebug{globals}, nameTableKind: None)",
            self.cu
        );
        let _ = writeln!(out, "!{f1} = !{{i32 7, !\"Dwarf Version\", i32 5}}");
        let _ = writeln!(out, "!{f2} = !{{i32 2, !\"Debug Info Version\", i32 3}}");
        out.push_str(&self.nodes);
        out
    }
}

/// A type's DWARF name: as messages show it, but a closure's instance with
/// its type arguments (`{closure@main.kl:2:18}<i64>`, JD44), so that
/// lldb, which merges types of one name, never shows one instance's
/// captures with another's layout (the tools review's MINOR 3).
fn di_name(t: &Type, d: &crate::types::Defs) -> String {
    match t {
        Type::Ptr(x, v) if crate::types::is_closure(x, d) => {
            let w = match v {
                crate::types::View::Const => "*const ",
                crate::types::View::Mut => "*",
                crate::types::View::Raw => "*raw ",
                crate::types::View::Own => "box ",
            };
            format!("{w}{}", di_name(x, d))
        }
        Type::Struct(id) if crate::types::is_closure(t, d) => {
            let shown = TypeDisplay { ty: t, defs: *d }.to_string();
            match &d.structs[*id].inst {
                Some((_, args)) if !args.is_empty() => format!("{shown}<{}>", args.iter().map(|a| di_name(a, d)).collect::<Vec<_>>().join(", ")),
                _ => shown,
            }
        }
        t => TypeDisplay { ty: t, defs: *d }.to_string(),
    }
}
