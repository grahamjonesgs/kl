//! Name resolution of the top level: struct and function declarations.
//!
//! This pass runs before any function body is checked, so items may be used
//! before they are declared. It resolves type expressions, rejects
//! duplicate names and structs that contain themselves, and records each
//! function's signature. Local names are resolved by the checker (check.rs).

use std::collections::HashMap;

use crate::ast::{self, Item, TypeExpr, TypeExprKind};
use crate::diag::{Diag, Diags, Span};
use crate::hir::FuncId;
use crate::types::{IntTy, StructDef, StructId, Type, TypeDisplay};

/// Names the language reserves for built-in functions.
pub const BUILTIN_FUNCS: &[&str] = &["print", "alloc", "free", "append", "panic"];

pub struct FnSig {
    pub params: Vec<Type>,
    pub ret: Type,
    pub span: Span,
}

pub struct Globals {
    pub structs: Vec<StructDef>,
    pub struct_ids: HashMap<String, StructId>,
    /// Where each struct is declared (for messages).
    pub struct_spans: Vec<Span>,
    pub funcs: Vec<FnSig>,
    pub func_ids: HashMap<String, FuncId>,
    pub main: Option<FuncId>,
    /// Items that failed to parse (ast::Module::broken).
    pub broken: Vec<String>,
}

impl Globals {
    pub fn show<'a>(&'a self, ty: &'a Type) -> TypeDisplay<'a> {
        TypeDisplay { ty, structs: &self.structs }
    }

    /// Resolve a written type. Unknown names are reported and become
    /// `Type::Error`.
    pub fn resolve_type(&self, te: &TypeExpr, diags: &mut Diags) -> Type {
        match &te.kind {
            TypeExprKind::Name(n) => {
                if let Some(t) = IntTy::from_name(n) {
                    return Type::Int(t);
                }
                match n.as_str() {
                    "bool" => Type::Bool,
                    "str" => Type::Str,
                    "String" => Type::String,
                    _ => match self.struct_ids.get(n) {
                        Some(&id) => Type::Struct(id),
                        None if self.broken.contains(n) => Type::Error,
                        None => {
                            diags.error(te.span, format!("unknown type `{n}`"));
                            Type::Error
                        }
                    },
                }
            }
            TypeExprKind::Array(n, elem) => Type::Array(Box::new(self.resolve_type(elem, diags)), *n),
            TypeExprKind::Slice(elem) => Type::Slice(Box::new(self.resolve_type(elem, diags))),
            TypeExprKind::Ptr(elem) => Type::Ptr(Box::new(self.resolve_type(elem, diags))),
            TypeExprKind::Dyn(elem) => Type::Dyn(Box::new(self.resolve_type(elem, diags))),
        }
    }
}

fn is_builtin_type(n: &str) -> bool {
    IntTy::from_name(n).is_some() || matches!(n, "bool" | "str" | "String")
}

pub fn collect(module: &ast::Module, diags: &mut Diags) -> Globals {
    let mut g = Globals {
        structs: Vec::new(),
        struct_ids: HashMap::new(),
        struct_spans: Vec::new(),
        funcs: Vec::new(),
        func_ids: HashMap::new(),
        main: None,
        broken: module.broken.clone(),
    };

    // 1. Struct names, so field types and signatures can refer to any struct.
    let mut struct_decls = Vec::new();
    for item in &module.items {
        if let Item::Struct(s) = item {
            let n = &s.name.name;
            if is_builtin_type(n) {
                diags.error(s.name.span, format!("`{n}` is a built-in type and can't be redefined"));
                continue;
            }
            if let Some(&prev) = g.struct_ids.get(n) {
                diags.push(
                    Diag::error(s.name.span, format!("struct `{n}` is defined twice"))
                        .note(Some(g.struct_spans[prev]), "first defined here"),
                );
                continue;
            }
            g.struct_ids.insert(n.clone(), g.structs.len());
            g.structs.push(StructDef { name: n.clone(), fields: Vec::new() });
            g.struct_spans.push(s.name.span);
            struct_decls.push(s);
        }
    }

    // 2. Field types.
    for (id, s) in struct_decls.iter().enumerate() {
        let mut fields: Vec<(String, Type)> = Vec::new();
        for f in &s.fields {
            if fields.iter().any(|(n, _)| *n == f.name.name) {
                diags.error(f.name.span, format!("field `{}` is declared twice", f.name.name));
                continue;
            }
            let ty = g.resolve_type(&f.ty, diags);
            fields.push((f.name.name.clone(), ty));
        }
        g.structs[id].fields = fields;
    }

    // 3. A struct may not contain itself by value (its size would be
    //    infinite). Replace the offending field type with Error.
    for id in 0..g.structs.len() {
        let mut path = Vec::new();
        if contains_struct(&g.structs, id, id, &mut path) {
            let name = g.structs[id].name.clone();
            diags.push(
                Diag::error(g.struct_spans[id], format!("struct `{name}` contains itself, so its size would be infinite"))
                    .note(None, "a struct can't hold itself by value (pointers come in K2)"),
            );
            let bad: Vec<usize> = (0..g.structs[id].fields.len())
                .filter(|&i| type_contains(&g.structs, &g.structs[id].fields[i].1, id, &mut Vec::new()))
                .collect();
            for i in bad {
                g.structs[id].fields[i].1 = Type::Error;
            }
        }
    }

    // A struct can't be larger than any value may be.
    for id in 0..g.structs.len() {
        let (size, _) = crate::types::size_align(&Type::Struct(id), &g.structs);
        if size > crate::types::MAX_SIZE {
            let name = g.structs[id].name.clone();
            diags.error(g.struct_spans[id], format!("struct `{name}` is too large ({size} bytes; the limit is 1 TiB)"));
            g.structs[id].fields.iter_mut().for_each(|f| f.1 = Type::Error);
        }
    }

    // 4. Function signatures.
    for item in &module.items {
        if let Item::Fn(f) = item {
            let n = &f.name.name;
            if BUILTIN_FUNCS.contains(&n.as_str()) {
                diags.error(f.name.span, format!("`{n}` is a built-in function and can't be redefined"));
                continue;
            }
            if let Some(&prev) = g.func_ids.get(n) {
                diags.push(
                    Diag::error(f.name.span, format!("function `{n}` is defined twice"))
                        .note(Some(g.funcs[prev].span), "first defined here"),
                );
                continue;
            }
            let params = f.params.iter().map(|p| g.resolve_type(&p.ty, diags)).collect();
            let ret = match &f.ret {
                Some(t) => g.resolve_type(t, diags),
                None => Type::Unit,
            };
            g.func_ids.insert(n.clone(), g.funcs.len());
            g.funcs.push(FnSig { params, ret, span: f.name.span });
        }
    }

    // 5. `main`: no parameters, returning nothing or i32 (the exit code).
    match g.func_ids.get("main") {
        // After a syntax error `main` may just have failed to parse.
        None if diags.has_errors() => {}
        None => diags.error(Span::new(0, 0), "the program has no `main` function"),
        Some(&id) => {
            let sig = &g.funcs[id];
            if !sig.params.is_empty() {
                diags.error(sig.span, "`main` takes no parameters");
            }
            if !matches!(sig.ret, Type::Unit | Type::Int(IntTy::I32) | Type::Error) {
                diags.error(
                    sig.span,
                    format!("`main` must return nothing or i32, not {}", g.show(&sig.ret)),
                );
            }
            g.main = Some(id);
        }
    }
    g
}

/// Does struct `id` contain struct `target` by value, at any depth?
fn contains_struct(structs: &[StructDef], id: StructId, target: StructId, path: &mut Vec<StructId>) -> bool {
    if path.contains(&id) {
        return false; // a cycle not through `target`; reported for its own members
    }
    path.push(id);
    let found = structs[id].fields.iter().any(|(_, t)| type_contains(structs, t, target, path));
    path.pop();
    found
}

fn type_contains(structs: &[StructDef], t: &Type, target: StructId, path: &mut Vec<StructId>) -> bool {
    match t {
        Type::Struct(s) => *s == target || contains_struct(structs, *s, target, path),
        Type::Array(e, _) => type_contains(structs, e, target, path),
        // Slices, pointers and growable arrays hold a pointer, so `[]Self`,
        // `*Self` and `[dyn]Self` are fine.
        _ => false,
    }
}
