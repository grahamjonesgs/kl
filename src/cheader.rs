//! The C header of a library for C (`klc build --lib`, milestone Q2): the
//! prototypes of its `export fn`s, in the C types cabi.rs says they cross
//! as (`int8_t` .. `uint64_t`, `bool`, `double`, pointers, a C-like enum as
//! its tag's integer, structs with their fields in order; a pointer to
//! `u8` is C's `char *`), and the
//! definitions of the structs they use, so that a C program includes it
//! rather than writing the declarations again.

use crate::hir::Program;
use crate::types::{Type, View};
use std::fmt::Write;

/// C's keywords: a Kl name that is one gets a `_` after it in the header
/// (a parameter's or field's name changes nothing in C's calls or layout).
const C_KEYWORDS: &[&str] = &[
    "auto", "break", "case", "char", "const", "continue", "default", "do", "double", "else", "enum", "extern", "float", "for", "goto", "if", "inline",
    "int", "long", "register", "restrict", "return", "short", "signed", "sizeof", "static", "struct", "switch", "typedef", "union", "unsigned", "void",
    "volatile", "while", "bool", "true", "false", "alignas", "alignof", "nullptr", "static_assert", "thread_local", "typeof",
];

fn c_name(n: &str) -> String {
    let n = n.replace('.', "_");
    if C_KEYWORDS.contains(&n.as_str()) { format!("{n}_") } else { n }
}

struct Gen<'a> {
    prog: &'a Program,
    /// The structs defined so far, in order.
    done: Vec<usize>,
    out: String,
}

impl Gen<'_> {
    /// The C type of `t` declaring `decl` (a name, or empty), as C writes a
    /// declarator: `int64_t x`, `const struct P *p`, `int32_t a[4]`,
    /// `int32_t (*p)[4]`.
    fn decl(&mut self, t: &Type, decl: &str) -> String {
        let d = self.prog.defs();
        let join = |base: &str, decl: &str| if decl.is_empty() { base.to_string() } else { format!("{base} {decl}") };
        match t {
            Type::Int(i) => join(&format!("{}int{}_t", if i.signed() { "" } else { "u" }, i.bits()), decl),
            Type::Bool => join("bool", decl),
            Type::F64 => join("double", decl),
            Type::Enum(id) => {
                let tag = d.enums[*id].tag;
                join(&format!("{}int{}_t /* {} */", if tag.signed() { "" } else { "u" }, tag.bits(), d.enums[*id].name), decl)
            }
            Type::Unit | Type::Never => join("void", decl),
            Type::Struct(id) => {
                self.define(*id);
                let word = if d.structs[*id].union { "union" } else { "struct" };
                join(&format!("{word} {}", c_name(&d.structs[*id].name)), decl)
            }
            Type::Array(e, n) => self.decl(e, &format!("{decl}[{n}]")),
            Type::Ptr(e, view) => {
                let inner = if matches!(**e, Type::Array(..)) { format!("(*{decl})") } else { format!("*{decl}") };
                // A raw pointer is opaque to C unless what it points to
                // crosses (milestone F): then it is that type's pointer.
                let opaque = *view == View::Raw && crate::cabi::problem(e, crate::cabi::Pos::Memory, &d).is_some();
                if opaque || **e == Type::Unit {
                    return join("void", &format!("*{decl}"));
                }
                // A pointer to bytes is C's string type, `char *`.
                let t = if **e == Type::Int(crate::types::IntTy::U8) { join("char", &inner) } else { self.decl(e, &inner) };
                if *view == View::Const { format!("const {t}") } else { t }
            }
            // Nothing else crosses (names.rs `c_signature` refused it).
            _ => join("void", decl),
        }
    }

    /// The definition of struct `id`, after those of the structs it holds.
    fn define(&mut self, id: usize) {
        if self.done.contains(&id) {
            return;
        }
        self.done.push(id);
        let s = self.prog.structs[id].clone();
        let (name, fields, packed, align) = (c_name(&s.name), s.fields.clone(), s.packed, s.align);
        // Bitfields (milestone Q2): `T name : N;`, and the unnamed ones
        // (`T : N;`) where they were declared.
        let mut lines: Vec<String> = Vec::new();
        for (k, (f, t)) in fields.iter().enumerate() {
            for (_, pt, w) in s.pads.iter().filter(|p| p.0 == k) {
                lines.push(format!("\t{} : {w};\n", self.decl(pt, "")));
            }
            match s.bit_width(k) {
                Some(w) => lines.push(format!("\t{} : {w};\n", self.decl(t, &c_name(f)))),
                None => lines.push(format!("\t{};\n", self.decl(t, &c_name(f)))),
            }
        }
        for (_, pt, w) in s.pads.iter().filter(|p| p.0 >= fields.len()) {
            lines.push(format!("\t{} : {w};\n", self.decl(pt, "")));
        }
        let mut text = String::new();
        if let Some(n) = packed.filter(|&n| n > 1) {
            let _ = writeln!(text, "#pragma pack(push, {n})");
        }
        let word = if s.union { "union" } else { "struct" };
        let _ = write!(text, "{word} {name} {{\n{}}}", lines.concat());
        if packed == Some(1) {
            text.push_str(" __attribute__((packed))");
        }
        if let Some(a) = align {
            let _ = write!(text, " __attribute__((aligned({a})))");
        }
        text.push_str(";\n");
        if packed.is_some_and(|n| n > 1) {
            text.push_str("#pragma pack(pop)\n");
        }
        text.push('\n');
        self.out.push_str(&text);
    }
}

/// The header of the library made from the program at `path`.
pub fn header(prog: &Program, path: &str) -> String {
    let file = std::path::Path::new(path).file_name().map_or_else(|| path.to_string(), |f| f.to_string_lossy().into_owned());
    let stem = std::path::Path::new(&file).file_stem().map_or_else(|| "kl".to_string(), |s| s.to_string_lossy().into_owned());
    let guard: String = format!("KL_{}_H", stem.to_uppercase()).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let mut g = Gen { prog, done: Vec::new(), out: String::new() };
    let mut protos = String::new();
    for f in prog.funcs.iter().filter(|f| matches!(f.abi, crate::ast::FnAbi::Export(_))) {
        let ps: Vec<String> = f.params.iter().map(|&p| g.decl(&f.locals[p].ty.clone(), &c_name(&f.locals[p].name))).collect();
        let ps = if ps.is_empty() { "void".to_string() } else { ps.join(", ") };
        let head = format!("{}({ps})", crate::names::c_symbol(&f.name));
        let noreturn = if f.ret == Type::Never { "_Noreturn " } else { "" };
        let _ = writeln!(protos, "{noreturn}{};", g.decl(&f.ret.clone(), &head));
    }
    format!(
        "/* {file}'s `export fn`s, for the C program linking its library (made by klc build --lib). */\n#ifndef {guard}\n#define {guard}\n\n#include <stdbool.h>\n#include <stdint.h>\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\n{}{protos}\n#ifdef __cplusplus\n}}\n#endif\n\n#endif\n",
        g.out
    )
}
