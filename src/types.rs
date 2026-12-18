//! Kl's semantic types.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntTy {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
}

impl IntTy {
    /// Every integer type (milestone I: the built-in conversions).
    pub const ALL: [IntTy; 8] = [IntTy::I8, IntTy::I16, IntTy::I32, IntTy::I64, IntTy::U8, IntTy::U16, IntTy::U32, IntTy::U64];

    pub fn bits(self) -> u32 {
        match self {
            IntTy::I8 | IntTy::U8 => 8,
            IntTy::I16 | IntTy::U16 => 16,
            IntTy::I32 | IntTy::U32 => 32,
            IntTy::I64 | IntTy::U64 => 64,
        }
    }

    pub fn signed(self) -> bool {
        matches!(self, IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::I64)
    }

    pub fn name(self) -> &'static str {
        match self {
            IntTy::I8 => "i8",
            IntTy::I16 => "i16",
            IntTy::I32 => "i32",
            IntTy::I64 => "i64",
            IntTy::U8 => "u8",
            IntTy::U16 => "u16",
            IntTy::U32 => "u32",
            IntTy::U64 => "u64",
        }
    }

    pub fn from_name(s: &str) -> Option<IntTy> {
        Some(match s {
            "i8" => IntTy::I8,
            "i16" => IntTy::I16,
            "i32" => IntTy::I32,
            "i64" => IntTy::I64,
            "u8" => IntTy::U8,
            "u16" => IntTy::U16,
            "u32" => IntTy::U32,
            "u64" => IntTy::U64,
            _ => return None,
        })
    }

    /// Smallest and largest value, as i128 so both signednesses fit.
    pub fn range(self) -> (i128, i128) {
        let b = self.bits();
        if self.signed() {
            (-(1i128 << (b - 1)), (1i128 << (b - 1)) - 1)
        } else {
            (0, (1i128 << b) - 1)
        }
    }
}

/// What a pointer or slice is: a view that may be written through (`*T`,
/// `[]T`: Mut), a read-only view (`*const T`, `[]const T`: Const), an
/// owner of heap memory (`box T`, `box []T`: Own), or a raw pointer
/// (`*raw T`, `[]raw T`: Raw), which the compiler doesn't track. Only the
/// checker cares; the generated code is the same for all four.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum View {
    Mut,
    Const,
    Own,
    Raw,
}

/// Index into `Program::structs`.
pub type StructId = usize;
/// Index into `Program::enums`.
pub type EnumId = usize;
/// Index into `Defs::params`, the program's type parameters (milestone U).
pub type ParamId = usize;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Int(IntTy),
    /// `f64` (milestone N): an IEEE 754 binary64 number, software floating
    /// point on KlaussCPU (compiler-rt's routines).
    F64,
    Bool,
    /// A read-only byte slice: pointer + length.
    Str,
    /// `[N]T`, a value.
    Array(Box<Type>, u64),
    /// `[]T` or `[]const T`: pointer + length, a view of elements stored
    /// elsewhere; `box []T`, an owned heap slice; `[]raw T`, untracked.
    Slice(Box<Type>, View),
    Struct(StructId),
    /// `*T` or `*const T`: an address, or null (a view); `box T`, an owned
    /// heap object (from `alloc`); `*raw T`, untracked.
    Ptr(Box<Type>, View),
    /// `[dyn]T`: a growable array, a handle `{ data, len, cap }` to heap
    /// elements. Copies of the handle share the elements.
    Dyn(Box<Type>),
    /// The growable string builder: like `[dyn]u8`, with `append` that
    /// formats like `print`.
    String,
    /// `fn(A, B) -> R`: a pointer to a top-level function (no captures),
    /// or null. The result is Unit for `fn(A)`.
    Fn(Vec<Type>, Box<Type>),
    /// An enum whose variants carry no values (C-like): just the tag, an
    /// integer of the enum's tag type.
    Enum(EnumId),
    /// An enum with at least one variant carrying values (a tagged union):
    /// the tag and a payload area big enough for every variant, in memory.
    Tagged(EnumId),
    /// The type of statements and of functions that return nothing.
    Unit,
    /// The type of expressions that never produce a value (`return`,
    /// `break`, `loop` without `break`). Fits wherever any type is expected.
    Never,
    /// Stands in after an error, and matches anything, so one mistake
    /// doesn't cascade into many messages.
    Error,
    /// The prelude's `Formatter` (milestone W, plan §25.5): where printed
    /// text goes (the runtime's `struct kl_sink`). Opaque, never a value:
    /// only behind a `*Formatter`, a parameter of `fmt`.
    Formatter,
    /// A type parameter, `T` in `fn max<T: Ord>(a: T, b: T) -> T`
    /// (milestone U): in a generic item's signature and body, which are
    /// checked once against its bounds; monomorphization replaces it.
    Param(ParamId),
    /// A trait object (milestone Y, plan §36.6.1, YD1): `box dyn Tr`
    /// (`Own`, an owner), `*dyn Tr` (`Mut`) or `*const dyn Tr` (`Const`),
    /// views. A fat pointer: the address of a value of some type that
    /// implements the trait, and the address of that type's vtable.
    DynPtr(Box<DynTrait>, View),
    /// The unknown concrete type behind a trait object (milestone Y,
    /// YD39): a `*dyn`'s one view target and an operand of `reaches`, never
    /// a value's, field's or argument's type.
    Erased(Box<DynTrait>),
}

/// The trait of a trait object (milestone Y, plan §36.5.3): the trait
/// instance with its own associated types' bindings, and the instances of
/// supertraits whose associated types it binds (`dyn FnMut(i64)` binds
/// `FnOnce`'s `Output`), in a canonical order (by trait, then arguments),
/// so that two dyn types are one type exactly when they say the same.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DynTrait {
    pub inst: TraitInst,
    pub supers: Vec<TraitInst>,
}

impl DynTrait {
    /// Every type it names: the arguments and the bindings.
    pub fn types(&self) -> impl Iterator<Item = &Type> {
        std::iter::once(&self.inst).chain(self.supers.iter()).flat_map(|i| i.args.iter().chain(i.bindings.iter().map(|(_, t)| t)))
    }

    /// Each type it names mapped by `f`.
    pub fn map(&self, f: &mut dyn FnMut(&Type) -> Type) -> DynTrait {
        let mut m = |i: &TraitInst| TraitInst { trait_: i.trait_, args: i.args.iter().map(&mut *f).collect(), bindings: i.bindings.iter().map(|(a, t)| (*a, f(t))).collect() };
        let inst = m(&self.inst);
        let supers = self.supers.iter().map(&mut m).collect();
        DynTrait { inst, supers }
    }
}

pub const I64: Type = Type::Int(IntTy::I64);

impl Type {
    pub fn is_int(&self) -> bool {
        matches!(self, Type::Int(_))
    }

    pub fn int(&self) -> Option<IntTy> {
        match self {
            Type::Int(t) => Some(*t),
            _ => None,
        }
    }

    /// Error or Never: anything is acceptable where this was found.
    pub fn is_flexible(&self) -> bool {
        matches!(self, Type::Error | Type::Never)
    }

    /// Stored in memory and handled by address in the generated code
    /// (structs, arrays, slices, str), as opposed to a scalar in a register.
    pub fn is_aggregate(&self) -> bool {
        matches!(
            self,
            Type::Str
                | Type::Array(..)
                | Type::Slice(..)
                | Type::Struct(_)
                | Type::Dyn(_)
                | Type::String
                | Type::Tagged(_)
                | Type::DynPtr(..)
        )
    }

    /// The element type when indexing or iterating.
    pub fn elem(&self) -> Option<Type> {
        match self {
            Type::Array(t, _) | Type::Slice(t, _) | Type::Dyn(t) => Some((**t).clone()),
            Type::Str | Type::String => Some(Type::Int(IntTy::U8)),
            _ => None,
        }
    }

    /// A growable sequence: `[dyn]T` or String (same layout).
    pub fn is_growable(&self) -> bool {
        matches!(self, Type::Dyn(_) | Type::String)
    }

    pub fn contains_error(&self) -> bool {
        match self {
            Type::Error => true,
            Type::Array(t, _) | Type::Slice(t, _) | Type::Ptr(t, _) | Type::Dyn(t) => t.contains_error(),
            Type::Fn(ps, r) => ps.iter().any(Type::contains_error) || r.contains_error(),
            Type::DynPtr(dt, _) | Type::Erased(dt) => dt.types().any(Type::contains_error),
            _ => false,
        }
    }

    /// A read-only view: `*const T` or `[]const T`.
    pub fn is_const_view(&self) -> bool {
        matches!(self, Type::Ptr(_, View::Const) | Type::Slice(_, View::Const) | Type::DynPtr(_, View::Const))
    }

    /// A view: a pointer, slice or str that points into storage owned by
    /// something else (`*T`, `*const T`, `[]T`, `[]const T`, `str`). Views
    /// live only in parameters, local variables and temporaries (str also
    /// in storage, when it is static).
    pub fn is_view(&self) -> bool {
        matches!(self, Type::Ptr(_, View::Mut | View::Const) | Type::Slice(_, View::Mut | View::Const) | Type::Str | Type::DynPtr(_, View::Mut | View::Const))
    }

    /// `box T` or `box []T`; `box dyn Tr` (milestone Y: an owner of a
    /// heap block, whose callers looking through the box test `DynPtr`
    /// first, plan §36.12).
    pub fn is_box(&self) -> bool {
        matches!(self, Type::Ptr(_, View::Own) | Type::Slice(_, View::Own) | Type::DynPtr(_, View::Own))
    }

    /// `*raw T` or `[]raw T`.
    pub fn is_raw(&self) -> bool {
        matches!(self, Type::Ptr(_, View::Raw) | Type::Slice(_, View::Raw))
    }

    /// One of the four types that own heap memory directly: `box T`,
    /// `box []T`, `[dyn]T` and String (what `free` takes).
    pub fn is_owner(&self) -> bool {
        self.is_box() || self.is_growable()
    }

    /// The type with every `const` removed, at every depth: the generated
    /// code doesn't distinguish them.
    pub fn erase_const(&self) -> Type {
        match self {
            Type::Ptr(t, _) => Type::Ptr(Box::new(t.erase_const()), View::Mut),
            Type::Slice(t, _) => Type::Slice(Box::new(t.erase_const()), View::Mut),
            Type::Array(t, n) => Type::Array(Box::new(t.erase_const()), *n),
            Type::Dyn(t) => Type::Dyn(Box::new(t.erase_const())),
            Type::Fn(ps, r) => Type::Fn(ps.iter().map(Type::erase_const).collect(), Box::new(r.erase_const())),
            Type::DynPtr(dt, _) => Type::DynPtr(Box::new(dt.map(&mut |t| t.erase_const())), View::Mut),
            Type::Erased(dt) => Type::Erased(Box::new(dt.map(&mut |t| t.erase_const()))),
            t => t.clone(),
        }
    }

    /// The enum of a C-like enum or a tagged union.
    pub fn enum_id(&self) -> Option<EnumId> {
        match self {
            Type::Enum(id) | Type::Tagged(id) => Some(*id),
            _ => None,
        }
    }
}

/// Does a value of type `t` own heap memory, so that copying it moves it?
/// The owners (`box T`, `box []T`, `[dyn]T`, String), and structs, enums
/// and arrays holding one.
pub fn owns(t: &Type, d: &Defs) -> bool {
    match t {
        t if t.is_owner() => true,
        // A type parameter without `Copy` may own memory (milestone U): it
        // moves, as a String does.
        Type::Param(p) => !d.params.get(*p).is_some_and(|p| p.bounds.has(Bound::Copy)),
        Type::Array(e, _) => owns(e, d),
        // A type with a `Drop` (milestone W, plan §25.6) is move-only, as
        // Rust's: it is never `Copy`, so its `Drop` can't run twice.
        Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if has_drop(t, d) => true,
        // So does an iterator (milestone I-b, plan §28.7.1, ID38): a copy
        // would run on its own. (It owns no memory for it.)
        Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if is_iterator(t, d) => true,
        // (Each struct and enum once, `memo_layout`: nested instances. One
        // already being asked holds itself by value, which the containment
        // check refuses, but names' collection asks before that check cuts
        // it: it counts as owning nothing there, KF9b.)
        Type::Struct(id) => !owns_busy(3, *id) && memo_layout(3, *id, || owns_in(3, *id, || d.structs[*id].fields.iter().any(|(_, f)| owns(f, d)))).0 == 1,
        Type::Tagged(id) => !owns_busy(4, *id) && memo_layout(4, *id, || owns_in(4, *id, || d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| owns(f, d))))).0 == 1,
        _ => false,
    }
}

thread_local! {
    /// The structs (3) and enums (4) whose `owns` is being worked out: a
    /// flag for each id (indexed by `what - 3`; a list scanned at each
    /// `owns` was quadratic in a chain's depth, KF9's review) and the
    /// order they were marked in.
    static OWNS_BUSY: RefCell<([Vec<bool>; 2], Vec<(u8, usize)>)> = const { RefCell::new(([Vec::new(), Vec::new()], Vec::new())) };
}

/// Is `owns` of struct or enum `id` being worked out (`what` 3 or 4)?
fn owns_busy(what: u8, id: usize) -> bool {
    OWNS_BUSY.with(|b| b.borrow().0[(what - 3) as usize].get(id).copied().unwrap_or(false))
}

/// `f` (whether `id` owns memory) with `id` marked as being worked out.
fn owns_in(what: u8, id: usize, f: impl FnOnce() -> bool) -> (u128, u128) {
    /// Unmarks it when `f` ends or unwinds (the language server catches
    /// panics).
    struct Busy;
    impl Drop for Busy {
        fn drop(&mut self) {
            OWNS_BUSY.with(|b| {
                if let Ok(mut b) = b.try_borrow_mut()
                    && let Some((what, id)) = b.1.pop()
                {
                    b.0[(what - 3) as usize][id] = false;
                }
            });
        }
    }
    OWNS_BUSY.with(|b| {
        let mut b = b.borrow_mut();
        let flags = &mut b.0[(what - 3) as usize];
        if flags.len() <= id {
            flags.resize(id + 1, false);
        }
        flags[id] = true;
        b.1.push((what, id));
    });
    let _busy = Busy;
    (f() as u128, 0)
}

/// The program's implementation (written or derived) of trait `tr` for
/// the struct or enum `t` (or its template), if it has one (milestone W):
/// its index in `Traits::impls`. Built-in types have none of the
/// prelude's traits but klc's.
pub fn user_impl_of(t: &Type, tr: TraitId, d: &Defs) -> Option<usize> {
    if d.traits.impls.is_empty() || !matches!(t, Type::Struct(_) | Type::Enum(_) | Type::Tagged(_)) {
        return None;
    }
    let h = head_of(t, d)?;
    if !matches!(h, Head::Struct(_) | Head::Enum(_)) {
        return None;
    }
    d.traits.table.get(&(tr, h)).copied()
}

/// The program's written implementation an operation of the traits `trs`
/// may run on a value of type `t` (milestone W, plan §25.10): one at a
/// part the operation visits (a field, an element, a payload, through an
/// owner or a view); for a part that is a type parameter, any of the
/// program's (generic code is compiled whole). Said as "`impl Display for
/// Point`". (A derive runs klc's code, only its fields' implementations.)
pub fn runs_user(trs: &[TraitId], t: &Type, d: &Defs) -> Option<String> {
    if !d.traits.impls.iter().any(|i| !i.derived && !i.library && trs.contains(&i.trait_)) {
        return None;
    }
    fn go(trs: &[TraitId], t: &Type, d: &Defs, seen: &mut Vec<Type>) -> Option<String> {
        if seen.contains(t) {
            return None;
        }
        match t {
            Type::Param(_) => {
                let i = d.traits.impls.iter().find(|i| !i.derived && !i.library && trs.contains(&i.trait_))?;
                Some(format!("the program's `impl {}`s", d.traits.name(i.trait_)))
            }
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) => {
                for &tr in trs {
                    if let Some(i) = user_impl_of(t, tr, d)
                        && !d.traits.impls[i].derived
                    {
                        let im = &d.traits.impls[i];
                        return Some(format!("`impl {} for {}`", d.traits.name(im.trait_), type_name(&im.ty, *d, Form::Shown)));
                    }
                }
                seen.push(t.clone());
                match t {
                    Type::Struct(id) => d.structs[*id].fields.iter().find_map(|(_, f)| go(trs, f, d, seen)),
                    Type::Tagged(id) => d.enums[*id].variants.iter().find_map(|v| v.fields.iter().find_map(|f| go(trs, f, d, seen))),
                    _ => None,
                }
            }
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, View::Mut | View::Const | View::Own) | Type::Ptr(e, View::Mut | View::Const | View::Own) => go(trs, e, d, seen),
            _ => None,
        }
    }
    go(trs, t, d, &mut Vec::new())
}

/// The functions of the program's implementations that an operation of
/// the traits `trs` on a value of type `t` may run (milestone W, plan
/// §25.11's handler rules; as `runs_user`): each such `impl`'s written
/// methods and its trait's provided bodies; for a type parameter, every
/// `impl` of the traits (the worst case, WD16).
pub fn user_fns(trs: &[TraitId], t: &Type, d: &Defs) -> Vec<usize> {
    let mut out = Vec::new();
    if !d.traits.impls.iter().any(|i| !i.derived && !i.library && trs.contains(&i.trait_)) {
        return out;
    }
    let add = |i: usize, out: &mut Vec<usize>| {
        let im = &d.traits.impls[i];
        out.extend(im.methods.iter().flatten().copied());
        if let Some(td) = d.traits.defs.get(im.trait_.0) {
            out.extend(td.methods.iter().filter(|m| m.provided).map(|m| m.func));
        }
    };
    fn go(trs: &[TraitId], t: &Type, d: &Defs, seen: &mut Vec<Type>, out: &mut Vec<usize>, add: &dyn Fn(usize, &mut Vec<usize>)) {
        if seen.contains(t) {
            return;
        }
        seen.push(t.clone());
        match t {
            Type::Param(_) => {
                for (i, im) in d.traits.impls.iter().enumerate() {
                    if !im.derived && !im.library && trs.contains(&im.trait_) {
                        add(i, out);
                    }
                }
            }
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) => {
                for &tr in trs {
                    if let Some(i) = user_impl_of(t, tr, d)
                        && !d.traits.impls[i].derived
                    {
                        add(i, out);
                    }
                }
                match t {
                    Type::Struct(id) => d.structs[*id].fields.iter().for_each(|(_, f)| go(trs, f, d, seen, out, add)),
                    Type::Tagged(id) => d.enums[*id].variants.iter().for_each(|v| v.fields.iter().for_each(|f| go(trs, f, d, seen, out, add))),
                    _ => {}
                }
            }
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, View::Mut | View::Const | View::Own) | Type::Ptr(e, View::Mut | View::Const | View::Own) => go(trs, e, d, seen, out, add),
            _ => {}
        }
    }
    go(trs, t, d, &mut Vec::new(), &mut out, &add);
    out
}

/// The trait and method a trait method's declaration function `f` is
/// (milestone W).
pub fn trait_method_of(f: usize, d: &Defs) -> Option<(TraitId, usize)> {
    d.traits.defs.iter().enumerate().find_map(|(t, td)| td.methods.iter().position(|m| m.func == f).map(|mi| (TraitId(t), mi)))
}

/// Does the struct or enum `t` have an `impl Iterator` (milestone I-b,
/// ID38): a written one, or lib/iter.kl's for an adapter (for every
/// argument: `iter.Take<I>` moves whatever `I` is)? Ranges don't: their
/// `Iterator` is built in, and they stay `Copy`.
pub fn is_iterator(t: &Type, d: &Defs) -> bool {
    let Some(it) = d.traits.lang.iterator else { return false };
    !d.traits.impls.is_empty() && matches!(t, Type::Struct(_) | Type::Enum(_) | Type::Tagged(_)) && head_of(t, d).is_some_and(|h| matches!(h, Head::Struct(_) | Head::Enum(_)) && (d.traits.table.contains_key(&(it, h)) || d.traits.multi.contains_key(&(it, h))))
}

/// The first part of a value of type `t` held by value (itself, a field,
/// an array's element, a variant's value) that is an iterator (milestone
/// I-b), for the messages.
pub fn iterator_part(t: &Type, d: &Defs) -> Option<Type> {
    if d.traits.lang.iterator.is_none() {
        return None;
    }
    // (Each type that holds none is walked once, KF3: a generic instance's
    // fields may hold the same argument, `W<T> { a: T, b: T }`, so
    // `W<W<...>>` was walked 2^depth times. The walk is by value, which
    // doesn't cycle, and the answer is the first part found in the same
    // order, so skipping a type already found to hold none changes nothing.)
    fn go(t: &Type, d: &Defs, none: &mut HashSet<Type>) -> Option<Type> {
        if none.contains(t) {
            return None;
        }
        let out = match t {
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if is_iterator(t, d) => Some(t.clone()),
            Type::Array(e, _) => go(e, d, none),
            Type::Struct(id) => d.structs[*id].fields.iter().find_map(|(_, f)| go(f, d, none)),
            Type::Tagged(id) => d.enums[*id].variants.iter().find_map(|v| v.fields.iter().find_map(|f| go(f, d, none))),
            _ => None,
        };
        if out.is_none() {
            none.insert(t.clone());
        }
        out
    }
    go(t, d, &mut HashSet::new())
}

/// Why a value of type `t`, which moves only because it is or holds an
/// iterator, can't be copied (milestone I-b): "is an `Iterator`" or "holds
/// a `Fib`, which is an `Iterator`".
pub fn moves_for_iterator(t: &Type, d: &Defs) -> Option<String> {
    let p = iterator_part(t, d)?;
    if p == *t {
        return Some("is an `Iterator`".into());
    }
    Some(format!("holds {}, which is an `Iterator`", crate::names::a_code(&type_name(&p, *d, Form::Shown))))
}

/// Does the struct or enum `t` have a user `Drop` (milestone W)?
pub fn has_drop(t: &Type, d: &Defs) -> bool {
    !d.traits.impls.is_empty() && d.traits.impl_for(TraitId::Drop, t, d).is_some()
}

/// Does a value of type `t` own heap memory: `owns` without the `Drop`s
/// (milestone W)? A type that moves only for a `Drop` owns none: `drop`
/// of it frees nothing (the review's m-4), and messages say it "has a
/// `Drop`" (NIT 5).
pub fn owns_heap(t: &Type, d: &Defs) -> bool {
    // (Each type that owns none is walked once, KF3, as `iterator_part`.)
    fn go(t: &Type, d: &Defs, none: &mut HashSet<Type>) -> bool {
        if none.contains(t) {
            return false;
        }
        let out = match t {
            t if t.is_owner() => true,
            Type::Param(_) => owns(t, d),
            Type::Array(e, _) => go(e, d, none),
            Type::Struct(id) => d.structs[*id].fields.iter().any(|(_, f)| go(f, d, none)),
            Type::Tagged(id) => d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, none))),
            _ => false,
        };
        if !out {
            none.insert(t.clone());
        }
        out
    }
    go(t, d, &mut HashSet::new())
}

/// The first part of a value of type `t` held by value (itself, a field,
/// an array's element, a variant's value) that has the program's `Drop`
/// (milestone W).
pub fn drop_part(t: &Type, d: &Defs) -> Option<Type> {
    if d.traits.impls.is_empty() {
        return None;
    }
    // (Each type that holds none is walked once, KF3, as `iterator_part`.)
    fn go(t: &Type, d: &Defs, none: &mut HashSet<Type>) -> Option<Type> {
        if none.contains(t) {
            return None;
        }
        let out = match t {
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if has_drop(t, d) => Some(t.clone()),
            Type::Array(e, _) => go(e, d, none),
            Type::Struct(id) => d.structs[*id].fields.iter().find_map(|(_, f)| go(f, d, none)),
            Type::Tagged(id) => d.enums[*id].variants.iter().find_map(|v| v.fields.iter().find_map(|f| go(f, d, none))),
            _ => None,
        };
        if out.is_none() {
            none.insert(t.clone());
        }
        out
    }
    go(t, d, &mut HashSet::new())
}

/// Why a value of type `t`, which moves, can't be copied, in words
/// (milestone W, the review's NIT 5): "owns memory", or for a type that
/// moves only for a `Drop`, "has a `Drop`" or "holds a `Tok`, which has a
/// `Drop`". None for a type that owns memory (the words it always had).
pub fn moves_for_drop(t: &Type, d: &Defs) -> Option<String> {
    if owns_heap(t, d) {
        return None;
    }
    let Some(p) = drop_part(t, d) else { return moves_for_iterator(t, d) };
    if p == *t {
        return Some("has a `Drop`".into());
    }
    Some(format!("holds {}, which has a `Drop`", crate::names::a_code(&type_name(&p, *d, Form::Shown))))
}

/// What a value of type `t` views: the target type of each view it is or
/// holds. A view (`*T`, `*const T`, `[]T`, `[]const T`: T; `str`: u8), or
/// an `Option` or `Result` holding views (milestone O), which is a view
/// too. Empty for every other type (views can't be stored elsewhere).
pub fn view_targets(t: &Type, d: &Defs) -> Vec<Type> {
    // (A view struct that holds itself through an owner, `struct List<'a>
    // { s: str, next: Option<box List> }` (milestone LT-S): what the inner
    // one views is what the outer one does, so it adds nothing. A cycle
    // cut, exact, not a limit: the outer call collects every target the
    // inner one would, BLOCKER 3's audit.)
    // (A type whose answer asks nothing further (a view, a `str`, a
    // scalar): answered here, with no memo and no frame, KF3. Only a struct,
    // an enum and an owner walk on.)
    if leaf_walk(t) {
        return view_targets_in(t, d);
    }
    let vs = matches!(t, Type::Struct(_) | Type::Tagged(_)) && view_struct(t, d);
    // (Each type's answer is kept for the rest of the outermost call, KF2:
    // an instance's arm asks `view_like` of each type argument and then
    // walks its fields, which hold the same argument, so an adapter chain
    // (`Filter<Filter<...>, F>`) was walked 2^depth times. An answer found
    // with no view struct on the stack is the type's own, the same wherever
    // none is on it. KF3: so is any other, wherever no view struct its walk
    // entered is on the stack and every one it cut below its own depth is:
    // a walk goes as its first one went until it meets a view struct on the
    // stack, and those it meets are the ones it cut there, which are, and
    // the ones it entered, which aren't. (KF3's review, MAJOR 1 and MINOR
    // 1: a `List` that holds itself, under `W<W<...<List>...>>`, and a
    // cycle of view structs that each hold the next twice.) A generic instance holding a view
    // is a view struct (LT2u's G4), so `W<T> { a: T, b: T }` nested,
    // `W<W<...>>`, was walked 2^depth times with the outer ones on the
    // stack. Dropped when the outermost call returns, as `d` may grow
    // between calls. The view structs are numbered in `ids` so that a set of
    // them is a `Bits`: KF3's checks cost a word per 64 types, not a
    // comparison per type on the stack.)
    let hit = VT.with(|m| {
        let mut m = m.borrow_mut();
        let m = &mut *m;
        let id = if vs { m.ids.get(t).copied() } else { None };
        if let Some(i) = id.filter(|&i| m.on.has(i)) {
            // (The cut: the walk that asked met one.)
            if let Some(top) = m.frames.last_mut() {
                top.cut.set(i);
            }
            return Some(Vec::new());
        }
        let (out, kept) = m.memo.get(t)?;
        let pure = m.stack.is_empty();
        if !match kept {
            Some((e, c)) => !e.meets(&m.on) && c.within(&m.on),
            None => pure,
        } {
            return None;
        }
        // (What the kept walk met, for the walk that asked.)
        if let Some(top) = m.frames.last_mut() {
            match kept {
                Some((e, c)) => {
                    top.entered.or(e);
                    top.cut.or(c);
                }
                None => top.pure_hit = true,
            }
        }
        Some(out.clone())
    });
    if let Some(out) = hit {
        return out;
    }
    /// Closes the call when it returns or unwinds (the language server
    /// catches panics and keeps its thread, as `memo_layout`'s `Depth`):
    /// pops its view struct and its frame, and clears the memo when the
    /// outermost call is over.
    struct Open;
    impl Drop for Open {
        fn drop(&mut self) {
            VT.with(|m| {
                if let Ok(mut m) = m.try_borrow_mut() {
                    if m.frames.pop().is_some_and(|f| f.vs)
                        && let Some(i) = m.stack.pop()
                    {
                        m.on.clear(i);
                    }
                    if m.frames.is_empty() {
                        // (Cleared, keeping their room for the next call.)
                        m.memo.clear();
                        m.ids.clear();
                        m.stack.clear();
                        m.on.0.clear();
                    }
                }
            });
        }
    }
    let pure = VT.with(|m| {
        let mut m = m.borrow_mut();
        let pure = m.stack.is_empty();
        let mut entered = Bits::default();
        if vs {
            let n = m.ids.len() as u32;
            let i = *m.ids.entry(t.clone()).or_insert(n);
            m.stack.push(i);
            m.on.set(i);
            entered.set(i);
        }
        m.frames.push(Frame { entered, cut: Bits::default(), pure_hit: false, vs });
        pure
    });
    let open = Open;
    let out = view_targets_in(t, d);
    VT.with(|m| {
        let mut m = m.borrow_mut();
        // (This call's frame, which `Open` pops; what its walk met goes to
        // the walk that asked, if any.)
        // (Kept with what it entered and what it cut below its depth: those
        // of its cuts it didn't enter itself.)
        let n = m.frames.len();
        let f = &mut m.frames[n - 1];
        let (entered, mut cut, pure_hit) = (std::mem::take(&mut f.entered), std::mem::take(&mut f.cut), f.pure_hit);
        if n > 1 {
            let top = &mut m.frames[n - 2];
            top.entered.or(&entered);
            top.cut.or(&cut);
            top.pure_hit |= pure_hit;
            cut.remove(&entered);
            let entered = (!pure_hit).then_some((entered, cut));
            if entered.is_some() || pure {
                m.memo.insert(t.clone(), (out.clone(), entered));
            }
        }
    });
    drop(open);
    out
}

/// Does `view_targets`' or `view_writes`' answer for `t` ask nothing
/// further (KF3): not a struct, an enum or an owner (`owner_elem`)?
fn leaf_walk(t: &Type) -> bool {
    !matches!(t, Type::Struct(_) | Type::Tagged(_)) && owner_elem(t).is_none()
}

/// A call of `view_targets` open (KF3): the view structs its walk entered,
/// those it cut (met on the stack), whether it used an answer kept only for
/// an empty stack, and whether it is a view struct's.
struct Frame {
    entered: Bits,
    cut: Bits,
    pure_hit: bool,
    vs: bool,
}

/// `view_targets`' walk during its outermost call (KF2, KF3): a frame for
/// each call open; the answers kept, each with the view structs its walk
/// entered and those it cut below its depth, or None (found with no view
/// struct on the stack, where only it holds); the view structs met,
/// numbered; the stack of view structs open, and its set.
#[derive(Default)]
struct ViewTargets {
    frames: Vec<Frame>,
    memo: HashMap<Type, (Vec<Type>, Option<(Bits, Bits)>)>,
    ids: HashMap<Type, u32>,
    stack: Vec<u32>,
    on: Bits,
}

/// A set of small numbers (KF3: `view_targets`' view structs).
#[derive(Default, Clone)]
struct Bits(Vec<u64>);

impl Bits {
    fn set(&mut self, i: u32) {
        let w = i as usize / 64;
        if self.0.len() <= w {
            self.0.resize(w + 1, 0);
        }
        self.0[w] |= 1 << (i % 64);
    }

    fn clear(&mut self, i: u32) {
        if let Some(w) = self.0.get_mut(i as usize / 64) {
            *w &= !(1 << (i % 64));
        }
    }

    fn has(&self, i: u32) -> bool {
        self.0.get(i as usize / 64).is_some_and(|w| w & (1 << (i % 64)) != 0)
    }

    fn meets(&self, o: &Bits) -> bool {
        self.0.iter().zip(&o.0).any(|(a, b)| a & b != 0)
    }

    /// Is each of these in `o`?
    fn within(&self, o: &Bits) -> bool {
        self.0.iter().enumerate().all(|(i, a)| a & !o.0.get(i).copied().unwrap_or(0) == 0)
    }

    /// Takes out those in `o`.
    fn remove(&mut self, o: &Bits) {
        for (a, b) in self.0.iter_mut().zip(&o.0) {
            *a &= !b;
        }
    }

    fn or(&mut self, o: &Bits) {
        if self.0.len() < o.0.len() {
            self.0.resize(o.0.len(), 0);
        }
        for (a, b) in self.0.iter_mut().zip(&o.0) {
            *a |= b;
        }
    }
}

thread_local! {
    static VT: RefCell<ViewTargets> = RefCell::new(ViewTargets::default());
}

/// Is `t` an owner type of LT-S's rule 1 (plan §38.5.11): `[dyn]T`,
/// `[N]T`, `box T` or `box []T`; with its element type.
pub fn owner_elem(t: &Type) -> Option<&Type> {
    match t {
        Type::Array(e, _) | Type::Dyn(e) | Type::Ptr(e, View::Own) | Type::Slice(e, View::Own) => Some(e),
        _ => None,
    }
}

/// A holder type (milestone LT2x, plan §38.36.1): `box dyn Tr`, `[dyn]str`
/// or `[N]str`, the types whose values may hold views their `Type` can't
/// show (LD26). Main keeps them static (E3, YD3); LT2x lets them hold
/// loans only in an active function, confined to it (borrow.rs, X7).
pub fn holder_type(t: &Type) -> bool {
    match t {
        Type::DynPtr(_, View::Own) => true,
        Type::Dyn(e) | Type::Array(e, _) => **e == Type::Str,
        _ => false,
    }
}

/// A holder type that holds strs (`[dyn]str`, `[N]str`): own.rs judges
/// its strs (LD32, LD587).
pub fn str_holder(t: &Type) -> bool {
    holder_type(t) && !matches!(t, Type::DynPtr(..))
}

/// May a rule 1 owner (milestone LT-S, plan §38.5.11, LD45, LD62) hold
/// elements of type `e` as views: is `e` view-like, not a bare `str`
/// (static storage, E3), and holding no view closure or V-a view instance?
pub fn lts_elem(e: &Type, d: &Defs) -> bool {
    // (An instance of a generic struct or enum is never one: if it is
    // view-like it is a view instance, which `holds_view_instance` below
    // refuses, and if it isn't, `view_like` does. Answered first, before
    // `view_like` and `held_closures` walk its fields: a recursive one,
    // `List<str> { v: str, next: Option<box List<str>> }`, reaches this
    // question again through its own fields (MAJOR 2 of LT2u's fix round 1
    // check), and so does a generic view struct's instance on main.)
    if *e == Type::Str || view_inst_args(e, d).is_some() {
        return false;
    }
    if !view_like(e, d) {
        return false;
    }
    // (A view struct or enum that isn't an instance holds no closure, whose
    // types have no names to write in its fields.)
    if view_struct(e, d) && view_inst_args(e, d).is_none() && !matches!(e, Type::Struct(id) if d.structs[*id].inst.is_some()) && !matches!(e, Type::Tagged(id) | Type::Enum(id) if d.enums[*id].inst.is_some()) {
        return true;
    }
    // (A view struct that holds an owner of views of itself, `struct R<'a>
    // { s: [dyn]*const R }` (KF15): `held_closures` and
    // `holds_view_instance` walk `R`'s fields, ask `view_like` of the owner,
    // and so ask this again, of the same element with the same view structs
    // open, so it asked again for ever and the stack overflowed. Asked again
    // so, the element is taken as one (the greatest fixed point): the walk
    // already open answers for it. With a view struct opened between the
    // two, the inner walk is cut there and ends, as before. If that walk
    // answers `false`, `view_targets` entries memoized inside it under the
    // assumed `true` keep their larger answer (stricter, never laxer); the
    // owner's field is then refused (names.rs, step 2b', KF15's review), so
    // that happens only in a refused program.)
    let open = VT.with(|m| m.borrow().stack.len());
    if LTS_OPEN.with(|o| o.borrow().iter().any(|(t, n)| t == e && *n == open)) {
        return true;
    }
    LTS_OPEN.with(|o| o.borrow_mut().push((e.clone(), open)));
    /// Pops this call's entry when it returns or unwinds (the language
    /// server catches panics and keeps its thread).
    struct Open;
    impl Drop for Open {
        fn drop(&mut self) {
            LTS_OPEN.with(|o| {
                if let Ok(mut o) = o.try_borrow_mut() {
                    o.pop();
                }
            });
        }
    }
    let _open = Open;
    let mut cs = Vec::new();
    held_closures(e, d, &mut cs);
    cs.is_empty() && !holds_view_instance(e, d)
}

thread_local! {
    /// The elements `lts_elem` is deciding, each with the number of view
    /// structs `view_targets` had open when it was asked (KF15).
    static LTS_OPEN: RefCell<Vec<(Type, usize)>> = const { RefCell::new(Vec::new()) };
}

/// Is `t` a rule 1 owner (milestone LT-S, plan §38.5.11): an owner whose
/// elements are views (`[dyn]S`, `[2]S`, `box S`, `[dyn]*[dyn]i64`,
/// `[dyn][dyn]S`)? Never `[dyn]str`, `[N]str` or `box dyn Tr` (LD74).
pub fn lts_owner(t: &Type, d: &Defs) -> bool {
    owner_elem(t).is_some_and(|e| lts_elem(e, d))
}

/// Does a value of type `t` hold what LT-S's swaps, consumes and drops
/// follow (milestone LT-S, plan §38.5.11's audit list, LD65): a view
/// struct or enum, a rule 1 owner, or a tuple, `Option` or `Result`
/// holding one? (`holds_view_struct` keeps V-b1's meaning for V-b1's own
/// sites.)
pub fn holds_held(t: &Type, d: &Defs) -> bool {
    // (Through tuples' elements and `Option`s' and `Result`s' arguments
    // only, which don't cycle: the walk ends at the type's leaves, with no
    // limit, and the answer is exact at any depth, LT2u's BLOCKER 3 and
    // MINOR 9.)
    fn go(t: &Type, d: &Defs) -> bool {
        if view_struct(t, d) || lts_owner(t, d) {
            return true;
        }
        match t {
            Type::Struct(id) if d.structs[*id].tuple => d.structs[*id].fields.iter().any(|(_, f)| go(f, d)),
            Type::Tagged(id) => d.enums[*id].generic.as_ref().is_some_and(|(_, args)| args.iter().any(|a| go(a, d))),
            _ => false,
        }
    }
    go(t, d)
}

/// Is `t` a target of LT-S's held machinery (rule 4, plan §38.5.11): a
/// view struct or enum, or a rule 1 owner?
pub fn held_target(t: &Type, d: &Defs) -> bool {
    view_struct(t, d) || lts_owner(t, d) || (d.f8 && f8_pointee(t, d))
}

/// What an F8 view may view (milestone LT1+, plan §38.35 F8, LD516): a
/// `str`; a tuple, `Option` or `Result` holding views, all read-only (no
/// closure, view instance or trait object); a read-only view of what holds
/// no view.
pub fn f8_pointee(t: &Type, d: &Defs) -> bool {
    match t {
        Type::Str => true,
        Type::Ptr(e, View::Const) | Type::Slice(e, View::Const) => !view_like(e, d) && !matches!(**e, Type::Param(_)),
        Type::Struct(id) if d.structs[*id].tuple => view_like(t, d) && !holds_writable(t, d) && !is_closure(t, d) && !view_instance(t, d) && d.structs[*id].fields.iter().all(|(_, f)| !view_like(f, d) || f8_pointee(f, d)),
        Type::Tagged(id) => match &d.enums[*id].generic {
            Some((crate::types::Builtin::Option | crate::types::Builtin::Result, args)) => view_like(t, d) && !holds_writable(t, d) && args.iter().all(|a| !view_like(a, d) || f8_pointee(a, d)),
            _ => false,
        },
        _ => false,
    }
}

/// An F8 view's type (milestone LT1+): `*T` or `*const T` of an F8 pointee.
pub fn f8_ptr(t: &Type, d: &Defs) -> bool {
    matches!(t, Type::Ptr(e, View::Mut | View::Const) if f8_pointee(e, d))
}

/// Is a value of type `t` an owning view value (milestone LT-S, rule 6):
/// an owning view struct or enum, a rule 1 owner, or a tuple, `Option` or
/// `Result` holding one (where the mixed rule is lifted)?
pub fn owning_view_value(t: &Type, d: &Defs) -> bool {
    // (Structural, as `holds_held`: no limit, exact at any depth.)
    fn go(t: &Type, d: &Defs) -> bool {
        if !owns(t, d) {
            return false;
        }
        if lts_owner(t, d) || view_struct(t, d) {
            return true;
        }
        match t {
            Type::Struct(id) if d.structs[*id].tuple => d.structs[*id].fields.iter().any(|(_, f)| go(f, d)),
            Type::Tagged(id) => d.enums[*id].generic.as_ref().is_some_and(|(_, args)| args.iter().any(|a| go(a, d))),
            _ => false,
        }
    }
    go(t, d)
}

fn view_targets_in(t: &Type, d: &Defs) -> Vec<Type> {
    match t {
        // A rule 1 owner (milestone LT-S, plan §38.5.11): what its
        // elements view.
        _ if owner_elem(t).is_some_and(|e| lts_elem(e, d)) => view_targets(owner_elem(t).unwrap(), d),
        Type::Ptr(e, View::Mut | View::Const) | Type::Slice(e, View::Mut | View::Const) => vec![(**e).clone()],
        // A view struct or enum (milestone V-b, plan §37.3.4): the view
        // targets of its fields (payloads), each once; its `str` fields
        // count, its static struct fields don't.
        Type::Struct(_) | Type::Tagged(_) if view_struct(t, d) => {
            let mut out: Vec<Type> = Vec::new();
            let fields: Vec<&Type> = match t {
                Type::Struct(id) => d.structs[*id].fields.iter().map(|(_, f)| f).collect(),
                Type::Tagged(id) => d.enums[*id].variants.iter().flat_map(|v| v.fields.iter()).collect(),
                _ => unreachable!(),
            };
            for f in fields {
                for x in view_targets(f, d) {
                    if !out.contains(&x) {
                        out.push(x);
                    }
                }
            }
            out
        }
        // A trait object view (milestone Y, YD39): the erased concrete type.
        Type::DynPtr(dt, View::Mut | View::Const) => vec![Type::Erased(dt.clone())],
        Type::Str => vec![Type::Int(IntTy::U8)],
        Type::Tagged(id) if view_inst_args(t, d).is_some_and(|args| args.iter().any(|a| view_like(a, d))) => d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().flat_map(|f| view_targets(f, d))).collect(),
        Type::Tagged(id) => match &d.enums[*id].generic {
            Some((_, args)) => args.iter().flat_map(|a| view_targets(a, d)).collect(),
            None => Vec::new(),
        },
        // A tuple holding views is a view too (milestone Q).
        Type::Struct(id) if d.structs[*id].tuple => d.structs[*id].fields.iter().flat_map(|(_, f)| view_targets(f, d)).collect(),
        // So is a closure holding views (milestone J, plan §30.2): a view
        // closure. (A static `str` it copied isn't a view.)
        Type::Struct(id) if d.structs.get(*id).is_some_and(|s| s.closure.is_some() || s.inst.as_ref().is_some_and(|(tm, _)| d.structs[*tm].closure.is_some())) => {
            let (c, _) = closure_of(*id, d).unwrap();
            d.structs[*id].fields.iter().zip(&c.captures).filter(|(_, cap)| cap.mode != CaptureMode::StaticStr).flat_map(|((_, f), _)| view_targets(f, d)).collect()
        }
        // An instance of a generic struct or enum holding views (milestone
        // V-a, plan §32.3, VA3): by its fields, never by a phantom
        // parameter. (Its fields hold views only where an argument is or
        // holds one: U refuses every other view type argument.)
        Type::Struct(id) if view_inst_args(t, d).is_some_and(|args| args.iter().any(|a| view_like(a, d))) => d.structs[*id].fields.iter().flat_map(|(_, f)| view_targets(f, d)).collect(),
        _ => Vec::new(),
    }
}

/// Is `t` a view struct or view enum (milestone V-b, plan §37.3.2, VB25):
/// a struct or enum marked `<'a>` on its declaration (any instance of a
/// marked generic one)? Its `str` fields may hold any str, its other
/// fields may be views, and it lives where views live.
pub fn view_struct(t: &Type, d: &Defs) -> bool {
    match t {
        Type::Struct(id) => d.structs.is_views(*id),
        Type::Tagged(id) | Type::Enum(id) => d.enums.is_views(*id),
        _ => false,
    }
}

/// Does a value of type `t` hold a view struct or enum (milestone V-b):
/// itself, or a tuple, `Option` or `Result` holding one (by value)?
pub fn holds_view_struct(t: &Type, d: &Defs) -> bool {
    // (Structural, as `holds_held`: no limit, exact at any depth.)
    fn go(t: &Type, d: &Defs) -> bool {
        if view_struct(t, d) {
            return true;
        }
        match t {
            Type::Struct(id) if d.structs[*id].tuple => d.structs[*id].fields.iter().any(|(_, f)| go(f, d)),
            Type::Tagged(id) => d.enums[*id].generic.as_ref().is_some_and(|(_, args)| args.iter().any(|a| go(a, d))),
            _ => false,
        }
    }
    go(t, d)
}

/// The view struct or enum a view of type `t` views (milestone V-b, plan
/// §37.4.2): `*S`/`*const S` of one; None for any other type.
pub fn viewed_struct(t: &Type, d: &Defs) -> Option<Type> {
    match t {
        Type::Ptr(e, View::Mut | View::Const) if view_struct(e, d) => Some((**e).clone()),
        // LT-S's rule 4 targets (plan §38.5.11): a view of a rule 1 owner
        // (`*[dyn]S`, `*const [2]S`, `*box S`), or a slice of view structs
        // or of rule 1 owners (`[]S`, `[]const S`), whose elements are one
        // holder: the type is a `box []` of them.
        Type::Ptr(e, View::Mut | View::Const) if lts_owner(e, d) => Some((**e).clone()),
        Type::Slice(e, View::Mut | View::Const) if view_struct(e, d) || lts_owner(e, d) => Some(Type::Slice(e.clone(), View::Own)),
        // Milestone LT1+ (F8, LD517): a view of an F8 pointee, in a program
        // with F8 forms.
        Type::Ptr(e, View::Mut | View::Const) if d.f8 && f8_pointee(e, d) => Some((**e).clone()),
        _ => None,
    }
}

/// Does a value of type `t` hold a view that writes, so that VB49's
/// read-only retyping would change some part of it (milestone V-b, plan
/// §37.4.2, VB52 as VB59 says): a `*T` of any `T`, a `*dyn Tr` or a `[]T`,
/// at any depth through by-value view struct fields, tuples, `Option`s,
/// `Result`s and payloads; a type parameter counts as writable.
pub fn holds_writable(t: &Type, d: &Defs) -> bool {
    // (Each type is walked once (`seen`): one met again, on its own path (a
    // view struct holding itself) or beside it, adds nothing the first
    // visit didn't find, as that visit either goes on or answered `false`.
    // An exact cut, and the walk ends with no limit, at any depth, LT2u's
    // BLOCKER 3 and MINOR 9.)
    fn go(t: &Type, d: &Defs, seen: &mut HashSet<Type>) -> bool {
        if !seen.insert(t.clone()) {
            return false;
        }
        match t {
            Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut) | Type::DynPtr(_, View::Mut) => true,
            Type::Param(_) => true,
            // A rule 1 owner (milestone LT-S): its elements'; a bare type
            // parameter under an owner isn't (U keeps a template's `[dyn]T`
            // a non-view), nor a `box dyn` (`'static` in LT-S).
            _ if lts_owner(t, d) => go(owner_elem(t).unwrap(), d, seen),
            Type::Struct(id) if d.structs[*id].tuple || view_struct(t, d) => d.structs[*id].fields.iter().any(|(_, f)| go(f, d, seen)),
            Type::Tagged(id) if view_struct(t, d) => d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, seen))),
            Type::Tagged(id) => d.enums[*id].generic.as_ref().is_some_and(|(_, args)| args.iter().any(|a| go(a, d, seen))),
            _ => false,
        }
    }
    go(t, d, &mut HashSet::new())
}

/// Does the drop glue of a value of type `t` reach the program's `impl
/// Drop`, at any depth (milestone V-b, plan §37.3.4, VB33): its own, a
/// field's or payload's, an `Option`'s, an array's element's, a `box`'s
/// or `[dyn]`'s target's? (A `box dyn` or a type parameter: may.)
pub fn drop_runs_code(t: &Type, d: &Defs) -> bool {
    fn go(t: &Type, d: &Defs, seen: &mut Vec<Type>) -> bool {
        // (A type already walked adds nothing: an exact cut, and it ends the
        // walk, so no size limit is needed; BLOCKER 3 of LT2u's fix round 2
        // check took out the old one, 64 types, past which it said no.)
        if seen.contains(t) {
            return false;
        }
        match t {
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if has_drop(t, d) => true,
            Type::DynPtr(_, View::Own) | Type::Param(_) => true,
            Type::Array(e, _) | Type::Dyn(e) | Type::Ptr(e, View::Own) | Type::Slice(e, View::Own) => {
                seen.push(t.clone());
                go(e, d, seen)
            }
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().any(|(_, f)| go(f, d, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, seen)))
            }
            _ => false,
        }
    }
    if d.traits.impls.is_empty() {
        return false;
    }
    go(t, d, &mut Vec::new())
}

/// The type arguments of an instance of a program's (or a library's)
/// generic struct or enum (milestone V-a): not a tuple, a closure, a
/// built-in `Option`/`Result`/`Range`.
fn view_inst_args<'d>(t: &Type, d: &Defs<'d>) -> Option<&'d Vec<Type>> {
    match t {
        Type::Struct(id) => {
            let s = &d.structs[*id];
            let (tm, args) = s.inst.as_ref()?;
            (!s.tuple && s.closure.is_none() && d.structs[*tm].closure.is_none()).then_some(args)
        }
        Type::Tagged(id) => {
            let e = &d.enums[*id];
            e.generic.is_none().then_some(())?;
            e.inst.as_ref().map(|(_, args)| args)
        }
        _ => None,
    }
}

/// Is `t` a view instance (milestone V-a, plan §32.3): an instance of a
/// generic struct or enum whose fields hold views?
pub fn view_instance(t: &Type, d: &Defs) -> bool {
    view_inst_args(t, d).is_some() && view_like(t, d)
}

/// klc's borrowing iterators (milestone LT2): the templates of lib/iter.kl
/// that `xs.iter()`, `xs.iter_mut()` and `s.bytes()` make.
pub const BORROWING_ITERS: [&str; 3] = ["$iter.Iter", "$iter.IterMut", "$iter.Bytes"];

/// The template name of struct type `t`, if it is a struct.
pub fn template_name<'d>(t: &Type, d: &'d Defs) -> Option<&'d str> {
    let Type::Struct(id) = t else { return None };
    let s = d.structs.get(*id)?;
    let tm = s.inst.as_ref().map_or(*id, |(tm, _)| *tm);
    d.structs.get(tm).map(|x| x.name.as_str())
}

/// klc's borrowing iterators in `t` (milestone LT3b, plan §38.34): each
/// instance of `iter.Iter`, `iter.IterMut` or `iter.Bytes` that `t` is or
/// holds through type arguments (adapters, tuples, `Option`s, views), in
/// order, each once.
pub fn borrowing_iters(t: &Type, d: &Defs) -> Vec<Type> {
    let mut out = borrowing_iters_all(t, d);
    let mut seen: Vec<Type> = Vec::new();
    out.retain(|x| {
        let new = !seen.contains(x);
        seen.push(x.clone());
        new
    });
    out
}

/// `borrowing_iters` with repeats (a `zip` of two `iter.Iter<i64>`: two
/// sequences, the built review's NIT 4).
pub fn borrowing_iters_all(t: &Type, d: &Defs) -> Vec<Type> {
    // (Through type arguments, tuples' elements and owners only, which
    // don't cycle: no limit, and the list is exact at any depth, LT2u's
    // BLOCKER 3 and MINOR 9.)
    fn walk(t: &Type, d: &Defs, out: &mut Vec<Type>) {
        match t {
            Type::Struct(id) => {
                if template_name(t, d).is_some_and(|n| BORROWING_ITERS.contains(&n)) {
                    out.push(t.clone());
                    return;
                }
                let Some(s) = d.structs.get(*id) else { return };
                if let Some((_, args)) = s.inst.as_ref() {
                    for a in args {
                        walk(a, d, out);
                    }
                } else if s.tuple {
                    for (_, f) in &s.fields {
                        walk(f, d, out);
                    }
                }
            }
            Type::Tagged(id) | Type::Enum(id) => {
                if let Some((_, args)) = d.enums.get(*id).and_then(|e| e.generic.as_ref()) {
                    for a in args {
                        walk(a, d, out);
                    }
                }
            }
            Type::Ptr(e, _) | Type::Slice(e, _) | Type::Dyn(e) | Type::Array(e, _) => walk(e, d, out),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(t, d, &mut out);
    out
}

/// The element type of a borrowing iterator `iter.Iter<X>` or
/// `iter.IterMut<X>` (None for `iter.Bytes`, or another type).
pub fn borrowing_elem(t: &Type, d: &Defs) -> Option<Type> {
    let Type::Struct(id) = t else { return None };
    if !template_name(t, d).is_some_and(|n| n == "$iter.Iter" || n == "$iter.IterMut") {
        return None;
    }
    d.structs.get(*id)?.inst.as_ref()?.1.first().cloned()
}

/// The help of LT2u's and LD415's refusals (milestone LT3b, plan
/// §38.34.11, LD463): only signatures Kl takes for a function of the
/// refused type `t`. The sequence each borrowing iterator came from,
/// always; `*B` only for `t` a borrowing iterator itself whose element is
/// storable (or `iter.Bytes`); "collect" only for storable elements.
/// `storable`: U's test (check/ops.rs `storable_arg`).
pub fn iter_fn_help(t: &Type, d: &Defs, storable: &dyn Fn(&Type) -> bool) -> Option<String> {
    let its = borrowing_iters_all(t, d);
    let first = its.first()?;
    let shown = |x: &Type| crate::modules::shown_key(&TypeDisplay { ty: x, defs: Defs { structs: d.structs, enums: d.enums, params: d.params, traits: d.traits, f8: d.f8 } }.to_string()).into_owned();
    // The sequence form of one borrowing iterator. (`iter_mut()` over
    // elements that hold views is refused before any of this, but for a
    // view struct's, milestone LT2w's W2, LD660: its indexes then, LT3b's
    // NIT 3.)
    let seq = |b: &Type| -> String {
        match (template_name(b, d), borrowing_elem(b, d)) {
            (Some("$iter.IterMut"), Some(x)) if storable(&x) || crate::check::plainargs::w2_elem(&x, d) => format!("`fn f(xs: []{})`, with `xs.iter_mut()` inside", shown(&x)),
            (Some("$iter.IterMut"), Some(x)) => format!("`fn f(xs: []{})`, looping over its indexes", shown(&x)),
            (_, Some(x)) => format!("`fn f(xs: []const {})`, with `xs.iter()` inside", shown(&x)),
            _ => "`fn f(s: str)`, with `s.bytes()` inside".to_string(),
        }
    };
    let alone = its.len() == 1 && first == t;
    let mut out = if alone && borrowing_elem(first, d).is_none_or(|x| storable(&x)) {
        format!("write the function for the concrete type (`fn f(it: *{})`) or for the sequence ({})", shown(first), seq(first))
    } else if its.len() == 1 {
        format!("write the function for the sequence ({})", seq(first))
    } else {
        // (A `zip` of two: each sequence a parameter, the verification's
        // NIT 4.)
        let all: Vec<String> = its.iter().map(seq).collect();
        format!("write the function for the sequences ({})", all.join("; "))
    };
    if !alone {
        out.push_str(" and apply the adapters inside");
    }
    // (Not where an `iter_mut()` is held, LD660: the writes would be lost.)
    if its.iter().all(|b| template_name(b, d) != Some("$iter.IterMut") && borrowing_elem(b, d).is_some_and(|x| storable(&x))) {
        out.push_str(", or collect the values and pass an owning iterator (`f(xs.into_iter())`)");
    }
    Some(out)
}

/// Is a value of type `t` an owner to moves and drops: it owns, and isn't
/// a view, or is a view instance (milestone V-a, plan §32.8.2, VA8: an
/// iterator adapter owning an `IntoIter` is both, moved, consumed and
/// dropped as an owner, its loans tracked as a view's)?
pub fn owner_value(t: &Type, d: &Defs) -> bool {
    owns(t, d) && (!view_like(t, d) || view_instance(t, d) || view_struct(t, d) || owning_view_value(t, d))
}

/// The view closure types (their template structs) a value of type `t`
/// holds (milestone V-a, plan §32.5, VA26): through tuples, `Option`s and
/// `Result`s, instances' fields and enums' variants, views, and closures'
/// captures.
pub fn held_closures(t: &Type, d: &Defs, out: &mut Vec<StructId>) {
    // (Each type is walked once (`seen`): one met again, on its own path (a
    // view struct holding itself through an owner) or beside it, adds no
    // closure its first visit doesn't list. An exact cut, and the walk ends
    // with no limit, at any depth, LT2u's BLOCKER 3 and MINOR 9.)
    fn go(t: &Type, d: &Defs, out: &mut Vec<StructId>, seen: &mut HashSet<Type>) {
        if !view_like(t, d) || !seen.insert(t.clone()) {
            return;
        }
        match t {
            Type::Ptr(e, _) | Type::Slice(e, _) => go(e, d, out, seen),
            Type::Struct(id) => {
                let s = &d.structs[*id];
                let tm = s.inst.as_ref().map_or(*id, |(tm, _)| *tm);
                if d.structs[tm].closure.is_some() && !out.contains(&tm) {
                    out.push(tm);
                }
                for (_, f) in &s.fields {
                    go(f, d, out, seen);
                }
            }
            Type::Tagged(id) => match &d.enums[*id].generic {
                Some((_, args)) => args.iter().for_each(|a| go(a, d, out, seen)),
                None => d.enums[*id].variants.iter().for_each(|v| v.fields.iter().for_each(|f| go(f, d, out, seen))),
            },
            _ => {}
        }
    }
    go(t, d, out, &mut HashSet::new())
}

/// Does a value of type `t` hold a view instance (milestone V-a): itself,
/// a view of one, or a tuple, `Option`, `Result`, instance or closure
/// holding one?
pub fn holds_view_instance(t: &Type, d: &Defs) -> bool {
    // (Each type is walked once (`seen`): one met again adds nothing, as
    // its first visit either goes on or answered `false`. An exact cut, and
    // the walk ends with no limit, at any depth, LT2u's BLOCKER 3 and MINOR
    // 9.)
    fn go(t: &Type, d: &Defs, seen: &mut HashSet<Type>) -> bool {
        if !view_like(t, d) || !seen.insert(t.clone()) {
            return false;
        }
        if view_instance(t, d) {
            return true;
        }
        match t {
            Type::Ptr(e, _) => go(e, d, seen),
            Type::Struct(id) => d.structs[*id].fields.iter().any(|(_, f)| go(f, d, seen)),
            Type::Tagged(id) => match &d.enums[*id].generic {
                Some((_, args)) => args.iter().any(|a| go(a, d, seen)),
                None => false,
            },
            _ => false,
        }
    }
    go(t, d, &mut HashSet::new())
}

/// A value of type `t` treated as a tuple by the loans (milestone V-a,
/// plan §32.8.1): a tuple, or a view instance of a struct (its fields its
/// elements).
pub fn tuple_like(t: &Type, d: &Defs) -> bool {
    is_tuple(t, d) || (matches!(t, Type::Struct(_)) && (view_instance(t, d) || view_struct(t, d)))
}

/// Is `t` a closure-held view (milestone V-a, plan §32.3, VA2): a view
/// every view of which is held inside a view closure (a view closure, or
/// an instance, tuple, `Option` or `Result` of such)? Plain views (`str`,
/// `*T`, slices) and values holding one outside a closure aren't.
pub fn closure_held(t: &Type, d: &Defs) -> bool {
    fn plain(t: &Type, d: &Defs) -> bool {
        match t {
            // A trait object view is a plain view (milestone Y, YD47): its
            // type names no one evaluation, as a closure's does.
            Type::Ptr(_, View::Mut | View::Const) | Type::Slice(_, View::Mut | View::Const) | Type::Str | Type::DynPtr(_, View::Mut | View::Const) => true,
            // A rule 1 owner (milestone LT-S): as its elements (an owner of
            // plain views is plain, so U refuses it).
            _ if lts_owner(t, d) => plain(owner_elem(t).unwrap(), d),
            Type::Struct(id) if d.structs[*id].closure.is_some() || d.structs[*id].inst.as_ref().is_some_and(|(tm, _)| d.structs[*tm].closure.is_some()) => false,
            Type::Struct(id) => d.structs[*id].fields.iter().any(|(_, f)| view_like(f, d) && plain(f, d)),
            Type::Tagged(id) => match &d.enums[*id].generic {
                Some((_, args)) => args.iter().any(|a| plain(a, d)),
                None => d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| view_like(f, d) && plain(f, d))),
            },
            _ => false,
        }
    }
    view_like(t, d) && !plain(t, d)
}

/// Is a value of type `t` a view, or an `Option` or `Result` holding one
/// (milestone O)? Such values live only in parameters, locals and
/// temporaries, and carry the loans of the views they hold. `is_view`
/// without the enums: the views themselves only.
pub fn view_like(t: &Type, d: &Defs) -> bool {
    t.is_view() || view_struct(t, d) || !view_targets(t, d).is_empty()
}

/// Does type `t` mention the prelude's `Formatter` (milestone W's review,
/// core B-2): `Formatter` itself, a pointer to one, or an element, a
/// tuple's element or a generic instance's type argument holding one. A
/// function type's parameters don't count: a function value makes no
/// `Formatter` (a `fmt` as a value takes the `*Formatter` it passes on).
pub fn holds_formatter(t: &Type, d: &Defs) -> bool {
    match t {
        Type::Formatter => true,
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => holds_formatter(e, d),
        Type::Struct(id) => {
            let s = &d.structs[*id];
            ((s.tuple || s.closure.is_some()) && s.fields.iter().any(|(_, f)| holds_formatter(f, d))) || s.inst.as_ref().is_some_and(|(_, args)| args.iter().any(|a| holds_formatter(a, d)))
        }
        Type::Tagged(id) | Type::Enum(id) => {
            let e = &d.enums[*id];
            e.generic.as_ref().is_some_and(|(_, args)| args.iter().any(|a| holds_formatter(a, d))) || e.inst.as_ref().is_some_and(|(_, args)| args.iter().any(|a| holds_formatter(a, d)))
        }
        _ => false,
    }
}

/// Does a value of type `t` hold a writable view (`*T`, `[]T`), itself
/// or in an `Option` or `Result`?
pub fn view_writes(t: &Type, d: &Defs) -> bool {
    // (A view struct holding itself through an owner, milestone LT-S: the
    // inner one writes where the outer one does. A cycle cut, exact, not a
    // limit, BLOCKER 3's audit.)
    //
    // (Each type is walked once in the outermost call, KF3: a generic
    // instance's fields hold the same argument, `W<T> { a: T, b: T }`, so
    // `W<W<...>>` was walked 2^depth times, and so was a cycle of view
    // structs that each hold the next twice. The outermost answer is
    // reachability: is a writable view reachable from `t` by the walk's
    // edges? The cut is on the path only, so a path to one, if there is any,
    // is found. `view_writes` is asked within its walk only to be OR'ed
    // (`view_writes_in`), so a type met again answers `false`: on the path
    // it is the cut, and done it answered `false`, as a `true` ends the
    // walk. As `holds_writable`'s `seen`. Dropped when the outermost call
    // returns, as `d` may grow between calls.)
    if leaf_walk(t) {
        return view_writes_in(t, d);
    }
    if VW.with(|w| {
        let mut w = w.borrow_mut();
        if w.open == 0 {
            w.seen.clear();
        }
        !w.seen.insert(t.clone())
    }) {
        return false;
    }
    /// Closes the call when it returns or unwinds (the language server
    /// catches panics and keeps its thread, as `view_targets`' `Open`),
    /// ending the walk when the outermost call is over.
    struct Open;
    impl Drop for Open {
        fn drop(&mut self) {
            VW.with(|w| {
                if let Ok(mut w) = w.try_borrow_mut() {
                    w.open = w.open.saturating_sub(1);
                    if w.open == 0 {
                        w.seen.clear();
                    }
                }
            });
        }
    }
    VW.with(|w| w.borrow_mut().open += 1);
    let _open = Open;
    view_writes_in(t, d)
}

/// `view_writes`' walk (KF3): the types it met in the outermost call, and
/// the calls open.
struct ViewWrites {
    seen: HashSet<Type>,
    open: u32,
}

thread_local! {
    static VW: RefCell<ViewWrites> = RefCell::new(ViewWrites { seen: HashSet::new(), open: 0 });
}

fn view_writes_in(t: &Type, d: &Defs) -> bool {
    match t {
        Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut) | Type::DynPtr(_, View::Mut) => true,
        // A rule 1 owner (milestone LT-S): as its elements.
        _ if lts_owner(t, d) => view_writes(owner_elem(t).unwrap(), d),
        // A view instance of an enum (milestone V-a).
        Type::Tagged(id) if view_instance(t, d) || view_struct(t, d) => d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| view_writes(f, d))),
        Type::Tagged(id) => d.enums[*id].generic.as_ref().is_some_and(|(_, args)| args.iter().any(|a| view_writes(a, d))),
        Type::Struct(id) => (d.structs[*id].tuple || closure_of(*id, d).is_some() || view_instance(t, d) || view_struct(t, d)) && d.structs[*id].fields.iter().any(|(_, f)| view_writes(f, d)),
        _ => false,
    }
}

/// The parameters a returned view may view (the one-input rule): the view
/// parameters through whose target the view's own target type can be
/// reached (through fields, elements and what owners hold; views can't be
/// stored, so nothing else leads further). None if `ret` isn't a view. An
/// `Option` or `Result` of views counts as the views it holds (milestone
/// O), as a parameter or as the result.
pub fn view_sources(params: &[Type], ret: &Type, d: &Defs) -> Option<Vec<usize>> {
    let targets = view_targets(ret, d);
    if targets.is_empty() {
        return None;
    }
    let reaches_one = |p: &Type| targets.iter().any(|t| reaches(p, t, d, &mut Vec::new()));
    Some((0..params.len()).filter(|&i| view_targets(&params[i], d).iter().any(reaches_one)).collect())
}

/// Can a place of type `from` hold (or be) a `to`?
fn reaches(from: &Type, to: &Type, d: &Defs, seen: &mut Vec<Type>) -> bool {
    if from.erase_const() == to.erase_const() || from.is_flexible() || to.is_flexible() {
        return true;
    }
    if seen.contains(from) {
        return false;
    }
    // The type behind a trait object (milestone Y, YD48): reached from a
    // type that could be behind it.
    if let Type::Erased(dt) = to {
        if matches!(from, Type::Param(_) | Type::Erased(_) | Type::DynPtr(..)) {
            return true;
        }
        let t = dt.inst.trait_;
        let has = if d.traits.defs.get(t.0).is_some_and(|td| td.generic()) || d.traits.lang.is_lang(t) {
            crate::gtraits::satisfies_inst(from, &TraitInst { bindings: Vec::new(), ..dt.inst.clone() }, d, false).is_ok()
        } else {
            crate::check::ops::satisfies(from, t, d, false).is_ok()
        };
        if has {
            return true;
        }
    }
    seen.push(from.clone());
    match from {
        // A `box dyn` reaches through the type behind it; that type
        // reaches what a parameter bounded by its traits does (YD48).
        Type::DynPtr(dt, View::Own) => reaches(&Type::Erased(dt.clone()), to, d, seen),
        Type::Erased(dt) => crate::dynobj::closed(dt, d).iter().any(|i| {
            let Some(td) = d.traits.defs.get(i.trait_.0) else { return false };
            td.view_targets.iter().any(|vt| match vt {
                None => true,
                Some(x) => {
                    let x = subst(x, &[(td.self_param, from.clone())], *d);
                    x.erase_const() == to.erase_const() || reaches(&x, to, d, seen)
                }
            })
        }),
        // A rule 1 owner (milestone LT-S, LTSf-3) reaches through the views
        // its elements are or hold, as a view struct's fields do.
        Type::Array(e, _) | Type::Dyn(e) | Type::Ptr(e, View::Own) | Type::Slice(e, View::Own) if lts_elem(e, d) => {
            reaches(e, to, d, seen) || view_targets(e, d).iter().any(|x| x.erase_const() == to.erase_const() || reaches(x, to, d, seen))
        }
        Type::Array(e, _) | Type::Dyn(e) | Type::Ptr(e, View::Own) | Type::Slice(e, View::Own) => reaches(e, to, d, seen),
        Type::String => reaches(&Type::Int(IntTy::U8), to, d, seen),
        // A view struct (milestone V-b, plan §37.3.4) reaches through its
        // views too (`fn src(lx: *const Lexer) -> str` views what `lx`
        // holds).
        Type::Struct(_) | Type::Tagged(_) if view_struct(from, d) => {
            let fields: Vec<Type> = match from {
                Type::Struct(id) => d.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect(),
                Type::Tagged(id) => d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().cloned()).collect(),
                _ => unreachable!(),
            };
            fields.iter().any(|f| reaches(f, to, d, seen) || view_targets(f, d).iter().any(|x| x.erase_const() == to.erase_const() || reaches(x, to, d, seen)))
        }
        Type::Struct(id) => d.structs[*id].fields.iter().any(|(_, f)| reaches(f, to, d, seen)),
        Type::Tagged(id) => d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| reaches(f, to, d, seen))),
        // A type parameter (milestone W, plan §25.10): besides itself, the
        // view targets of its bounds' view-returning methods (and what they
        // hold); every type when such a target is another parameter. (U's
        // parameters, bounded by the prelude's traits only, stay leaves.)
        Type::Param(p) => {
            let Some(pd) = d.params.get(*p) else { return false };
            pd.bounds.iter().any(|t| {
                let Some(td) = d.traits.defs.get(t.0) else { return false };
                td.view_targets.iter().any(|vt| match vt {
                    None => true,
                    Some(x) => {
                        let x = subst(x, &[(td.self_param, Type::Param(*p))], *d);
                        x.erase_const() == to.erase_const() || reaches(&x, to, d, seen)
                    }
                })
            })
        }
        _ => false,
    }
}

/// The largest value klc accepts (1 TiB). Bigger types can't be allocated
/// anyway, and LLVM's size arithmetic overflows near 2^63 bytes.
pub const MAX_SIZE: u128 = 1 << 40;

/// Size and alignment in bytes, the same on both targets (LP64, natural
/// alignment). Saturates far above MAX_SIZE, at HUGE: every size is at
/// most HUGE and every alignment at most attrs::MAX_ALIGN, so the sums and
/// roundings below stay far inside u128; only an array's product needs
/// `saturating_mul`.
pub fn size_align(t: &Type, d: &Defs) -> (u128, u128) {
    match t {
        Type::Int(i) => (i.bits() as u128 / 8, i.bits() as u128 / 8),
        Type::F64 => (8, 8),
        Type::Bool => (1, 1),
        Type::Ptr(..) | Type::Fn(..) => (8, 8),
        Type::Str | Type::Slice(..) | Type::DynPtr(..) => (16, 8),
        Type::Dyn(_) | Type::String => (24, 8),
        Type::Array(e, n) => {
            // `s` is at most HUGE and `n` below 2^64, so the product can
            // pass u128's range: saturate (`[2^60][2^60][2^60]u8` wrapped
            // to size 0 and was accepted, KF1).
            let (s, a) = size_align(e, d);
            (s.saturating_mul(*n as u128).min(HUGE), a)
        }
        Type::Struct(id) => memo_layout(0, *id, || struct_layout(&d.structs[*id], d)),
        Type::Enum(id) => {
            let b = d.enums[*id].tag.bits() as u128 / 8;
            (b, b)
        }
        Type::Tagged(id) => memo_layout(1, *id, || {
            let e = &d.enums[*id];
            let tag = e.tag.bits() as u128 / 8;
            let (psize, palign) = e.payload_layout(d);
            let align = palign.max(tag);
            let size = (tag.div_ceil(palign) * palign + psize).min(HUGE);
            (size.div_ceil(align) * align, align)
        }),
        // A type parameter's layout is its instances' (milestone U): never
        // asked of a generic type.
        Type::Unit | Type::Never | Type::Error | Type::Param(_) | Type::Formatter | Type::Erased(_) => (0, 1),
    }
}

const HUGE: u128 = 1 << 100;

thread_local! {
    /// The layouts of the structs and tagged enums met while one layout is
    /// computed (its nesting depth, and the layouts): a struct holding two
    /// fields of one type would otherwise lay that type out twice, so
    /// nested instances (`P<P<P<i64>>>`, each `{ a: T, b: T }`) took time
    /// doubling with each level (the review's m5). Kept only during the
    /// outermost computation, while `Defs` is borrowed and so can't change.
    static LAYOUTS: RefCell<(u32, HashMap<(u8, usize), (u128, u128)>)> = RefCell::new((0, HashMap::new()));
}

/// What `f` computes of a struct's or enum's layout (`what`: 0 a struct's
/// size and alignment, 1 a tagged enum's, 2 a struct's LLVM alignment; 3
/// and 4 whether a struct or enum owns memory), memoised during the
/// outermost such computation (`LAYOUTS`).
fn memo_layout(what: u8, id: usize, f: impl FnOnce() -> (u128, u128)) -> (u128, u128) {
    if let Some(v) = LAYOUTS.with(|m| m.borrow().1.get(&(what, id)).copied()) {
        return v;
    }
    LAYOUTS.with(|m| m.borrow_mut().0 += 1);
    let guard = Depth;
    let v = f();
    LAYOUTS.with(|m| {
        let mut m = m.borrow_mut();
        if m.0 > 1 {
            m.1.insert((what, id), v);
        }
    });
    drop(guard);
    v
}

/// Decrements `LAYOUTS`' depth when a computation (or `layout_scope`) ends
/// or unwinds (the language server catches panics and keeps its thread),
/// and clears the memo when the outermost one is over.
struct Depth;

impl Drop for Depth {
    fn drop(&mut self) {
        LAYOUTS.with(|m| {
            if let Ok(mut m) = m.try_borrow_mut() {
                m.0 = m.0.saturating_sub(1);
                if m.0 == 0 {
                    m.1.clear();
                }
            }
        });
    }
}

/// Runs `f` with the layout memo (`LAYOUTS`) kept from one outermost
/// computation to the next (KF9): a loop asking each struct's layout in
/// turn laid a chain of nested structs out again for each, quadratic in
/// its length. The layouts mustn't change while `f` runs: where `f`
/// changes a struct's or enum's fields, it calls `layout_forget`.
pub fn layout_scope<R>(f: impl FnOnce() -> R) -> R {
    LAYOUTS.with(|m| m.borrow_mut().0 += 1);
    let _guard = Depth;
    f()
}

/// Forgets the layouts memoised so far (in a `layout_scope`, after a
/// struct's or enum's fields changed).
pub fn layout_forget() {
    LAYOUTS.with(|m| m.borrow_mut().1.clear());
}

/// Size and alignment of a struct (or a variant's payload) with these
/// fields in order, as LLVM lays out a non-packed struct type.
pub fn record_layout<'t>(fields: impl Iterator<Item = &'t Type>, d: &Defs) -> (u128, u128) {
    let (mut size, mut align) = (0u128, 1u128);
    for f in fields {
        let (s, a) = size_align(f, d);
        size = (size.div_ceil(a) * a + s).min(HUGE);
        align = align.max(a);
    }
    (size.div_ceil(align) * align, align)
}

/// Size and alignment of a struct: as `record_layout`, or with
/// `#[repr(packed)]` its fields one after the other at alignment 1, and
/// with `#[repr(align(N))]` at least N-aligned, its size a multiple of
/// that (milestone H, as Rust's and C's `__attribute__((packed))` /
/// `alignas`). With `#[repr(packed(N))]` (milestone Q2) each field is
/// aligned to the smaller of its own alignment and N, and so is the
/// struct (Rust's, and C's `#pragma pack(N)`).
pub fn struct_layout(s: &StructDef, d: &Defs) -> (u128, u128) {
    if s.c_laid() {
        let (_, size, align) = c_layout(s, d);
        return (size, align);
    }
    if s.packed == Some(1) {
        let size = s.fields.iter().map(|(_, t)| size_align(t, d).0).fold(0u128, |a, b| (a + b).min(HUGE));
        return (size, 1);
    }
    if let Some(n) = s.packed {
        let (mut size, mut align) = (0u128, 1u128);
        for (_, f) in &s.fields {
            let (fs, fa) = size_align(f, d);
            let fa = fa.min(n);
            size = (size.div_ceil(fa) * fa + fs).min(HUGE);
            align = align.max(fa);
        }
        return ((size.div_ceil(align) * align).min(HUGE), align);
    }
    let (size, align) = record_layout(s.fields.iter().map(|(_, t)| t), d);
    let align = align.max(s.align.unwrap_or(1));
    ((size.div_ceil(align) * align).min(HUGE), align)
}

/// The offset of each field of a struct (or tuple) in bytes, as
/// `struct_layout` lays them out.
pub fn field_offsets(s: &StructDef, d: &Defs) -> Vec<u128> {
    // A union's fields are all at 0; a bitfield's offset is the byte its
    // first bit is in (milestone Q2).
    if s.c_laid() {
        return c_layout(s, d).0.into_iter().map(|b| b / 8).collect();
    }
    let mut at = 0u128;
    let mut out = Vec::with_capacity(s.fields.len());
    for (_, t) in &s.fields {
        let (size, align) = size_align(t, d);
        let align = s.packed.map_or(align, |n| align.min(n));
        at = at.div_ceil(align) * align;
        out.push(at);
        at = (at + size).min(HUGE);
    }
    out
}

/// The offset of each value of a record laid out as `record_layout` does
/// (a variant's payload).
pub fn record_offsets<'t>(fields: impl Iterator<Item = &'t Type>, d: &Defs) -> Vec<u128> {
    let mut at = 0u128;
    let mut out = Vec::new();
    for t in fields {
        let (size, align) = size_align(t, d);
        at = at.div_ceil(align) * align;
        out.push(at);
        at = (at + size).min(HUGE);
    }
    out
}

/// Does the type `t` name f64 (milestone N): is it one, or a pointer,
/// slice, array, function, tuple, `Option` or `Result` of one?
pub fn has_f64(t: &Type, d: &Defs) -> bool {
    match t {
        Type::F64 => true,
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => has_f64(e, d),
        Type::Fn(ps, r) => ps.iter().any(|p| has_f64(p, d)) || has_f64(r, d),
        Type::Struct(id) => d.structs[*id].tuple && d.structs[*id].fields.iter().any(|(_, f)| has_f64(f, d)),
        Type::Tagged(id) => d.enums[*id].generic.as_ref().is_some_and(|(_, args)| args.iter().any(|a| has_f64(a, d))),
        _ => false,
    }
}

/// Does comparing two values of type `t` with `==` compare an f64
/// anywhere (milestone N's review): is it f64, or does it hold one by
/// value at any depth, in a struct's or tuple's field, an enum's
/// payload, or the elements of an array, slice or `[dyn]`? (A pointer is
/// compared by its address, so what it points to doesn't count.) Such a
/// value may hold a NaN, so it may not equal itself: `==` never takes the
/// shortcut "the very same memory".
pub fn compares_f64(t: &Type, d: &Defs) -> bool {
    fn go(t: &Type, d: &Defs, seen: &mut Vec<(bool, usize)>) -> bool {
        match t {
            Type::F64 => true,
            // A type with its own `PartialEq` (milestone W) compares as its
            // `impl` says: its `Eq` is its own promise.
            Type::Struct(_) | Type::Tagged(_) if user_impl_of(t, TraitId::PartialEq, d).is_some() => false,
            Type::Array(e, _) | Type::Slice(e, _) | Type::Dyn(e) => go(e, d, seen),
            Type::Struct(id) => {
                if seen.contains(&(false, *id)) {
                    return false;
                }
                seen.push((false, *id));
                let r = d.structs[*id].fields.iter().any(|(_, f)| go(f, d, seen));
                seen.pop();
                r
            }
            Type::Tagged(id) => {
                if seen.contains(&(true, *id)) {
                    return false;
                }
                seen.push((true, *id));
                let r = d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, seen)));
                seen.pop();
                r
            }
            _ => false,
        }
    }
    go(t, d, &mut Vec::new())
}

/// Does comparing two values of type `t` with `==` read through a raw
/// slice (milestone U's M1, D29): is it one, or does it hold one by value
/// at any depth, in a field, an element, a payload or the contents of a
/// slice or `[dyn]`? `==` compares a raw slice by content, reading memory
/// the program can't vouch for, so it needs `unsafe` wherever it is. (A
/// pointer or `box` compares by address: what it points to doesn't count.)
pub fn compares_raw(t: &Type, d: &Defs) -> bool {
    fn go(t: &Type, d: &Defs, seen: &mut Vec<Type>) -> bool {
        if seen.contains(t) {
            return false;
        }
        match t {
            Type::Slice(_, View::Raw) => true,
            Type::Array(e, _) | Type::Slice(e, _) | Type::Dyn(e) => go(e, d, seen),
            // A type with its own `PartialEq` (milestone W) compares by it.
            Type::Struct(_) | Type::Tagged(_) if user_impl_of(t, TraitId::PartialEq, d).is_some() => false,
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().any(|(_, f)| go(f, d, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, seen)))
            }
            _ => false,
        }
    }
    go(t, d, &mut Vec::new())
}

/// Does `t`'s layout use `#[repr(packed)]` or `#[repr(align(N))]`
/// anywhere (milestone H)? Such a value can't be passed to C by value
/// (cabi.rs), only through a pointer.
pub fn has_repr(t: &Type, d: &Defs) -> bool {
    fn go(t: &Type, d: &Defs, seen: &mut Vec<StructId>) -> bool {
        match t {
            Type::Array(e, _) => go(e, d, seen),
            Type::Struct(id) => {
                if seen.contains(id) {
                    return false;
                }
                let s = &d.structs[*id];
                if s.packed.is_some() || s.align.is_some() {
                    return true;
                }
                seen.push(*id);
                let r = s.fields.iter().any(|(_, f)| go(f, d, seen));
                seen.pop();
                r
            }
            Type::Tagged(id) => d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, seen))),
            _ => false,
        }
    }
    go(t, d, &mut Vec::new())
}

/// How klc's IR writes each struct and tagged union (milestone H). Most
/// are LLVM's natural layout of their fields, which is klc's
/// (`record_layout`), and keep the IR they always had. A packed struct is
/// a packed LLVM struct `<{ ... }>`. LLVM has no aligned struct type, so a
/// struct whose layout differs from LLVM's natural one (an
/// `#[repr(align(N))]` struct, or one holding such a type) is "explicit":
/// a packed LLVM struct with every padding byte written as `[k x i8]`, and
/// its fields at klc's offsets; a tagged union holding one is too, as
/// `<{ tag, [pad x i8], [payload x i8], [tail x i8] }>`.
pub struct LlLayouts {
    /// Per struct: None for a natural one, else (explicit) each field's
    /// index among the LLVM elements.
    pub structs: Vec<Option<Vec<usize>>>,
    /// Per enum: an explicit tagged union.
    pub enums: Vec<bool>,
    /// Per struct: LLVM's alignment of its type.
    pub struct_align: Vec<u128>,
}

impl LlLayouts {
    pub fn new(d: &Defs) -> LlLayouts {
        // (Each struct's layout once, KF9.)
        layout_scope(|| LlLayouts::make(d))
    }

    fn make(d: &Defs) -> LlLayouts {
        let mut l = LlLayouts { structs: Vec::new(), enums: Vec::new(), struct_align: Vec::new() };
        let mut memo_s: Vec<Option<bool>> = vec![None; d.structs.len()];
        let mut memo_e: Vec<Option<bool>> = vec![None; d.enums.len()];
        for id in 0..d.structs.len() {
            let explicit = struct_explicit(id, d, &mut memo_s, &mut memo_e);
            let map = explicit.then(|| struct_elems(&d.structs[id], d).1);
            l.structs.push(map);
        }
        for id in 0..d.enums.len() {
            l.enums.push(enum_explicit(id, d, &mut memo_s, &mut memo_e));
        }
        // LLVM's alignment of each struct, leaves first (memoized: a type
        // may hold another many times over).
        let mut sa: Vec<Option<u128>> = vec![None; d.structs.len()];
        for id in 0..d.structs.len() {
            l.struct_align_of(id, d, &mut sa);
        }
        l.struct_align = sa.into_iter().map(|a| a.unwrap_or(1)).collect();
        l
    }

    fn struct_align_of(&self, id: StructId, d: &Defs, sa: &mut Vec<Option<u128>>) -> u128 {
        if let Some(a) = sa[id] {
            return a;
        }
        let s = &d.structs[id];
        let a = if s.packed.is_some() || self.structs[id].is_some() {
            1
        } else {
            let mut a = 1;
            for (_, f) in &s.fields {
                a = a.max(self.align_with(f, d, sa));
            }
            a
        };
        sa[id] = Some(a);
        a
    }

    fn align_with(&self, t: &Type, d: &Defs, sa: &mut Vec<Option<u128>>) -> u128 {
        match t {
            Type::Struct(id) => self.struct_align_of(*id, d, sa),
            Type::Tagged(id) if self.enums[*id] => 1,
            Type::Array(e, _) => self.align_with(e, d, sa),
            _ => size_align(t, d).1,
        }
    }

    /// LLVM's ABI alignment of the type klc's IR writes for `t`.
    pub fn align(&self, t: &Type, d: &Defs) -> u128 {
        match t {
            Type::Struct(id) => self.struct_align[*id],
            Type::Tagged(id) if self.enums[*id] => 1,
            Type::Array(e, _) => self.align(e, d),
            _ => size_align(t, d).1,
        }
    }
}

/// LLVM's ABI alignment of the type klc's IR writes for `t` (see
/// `LlLayouts`).
fn ll_align(t: &Type, d: &Defs, ms: &mut Vec<Option<bool>>, me: &mut Vec<Option<bool>>) -> u128 {
    match t {
        Type::Struct(id) => {
            if d.structs[*id].packed.is_some() || struct_explicit(*id, d, ms, me) {
                1
            } else {
                memo_layout(2, *id, || (d.structs[*id].fields.iter().map(|(_, f)| ll_align(f, d, ms, me)).max().unwrap_or(1), 0)).0
            }
        }
        Type::Tagged(id) => {
            if enum_explicit(*id, d, ms, me) {
                1
            } else {
                let e = &d.enums[*id];
                (e.tag.bits() as u128 / 8).max(e.payload_layout(d).1)
            }
        }
        Type::Array(e, _) => ll_align(e, d, ms, me),
        _ => size_align(t, d).1,
    }
}

/// Do LLVM's natural offsets of these fields differ from klc's: is a
/// field's LLVM alignment not klc's?
fn fields_mismatch<'t>(fields: impl Iterator<Item = &'t Type>, d: &Defs, ms: &mut Vec<Option<bool>>, me: &mut Vec<Option<bool>>) -> bool {
    for f in fields {
        if ll_align(f, d, ms, me) != size_align(f, d).1 {
            return true;
        }
    }
    false
}

fn struct_explicit(id: StructId, d: &Defs, ms: &mut Vec<Option<bool>>, me: &mut Vec<Option<bool>>) -> bool {
    if let Some(Some(b)) = ms.get(id) {
        return *b;
    }
    let s = &d.structs[id];
    // A `packed(N)` struct (N > 1, milestone Q2) is always explicit: a
    // packed LLVM struct with its padding written; so are a union (its
    // bytes) and a struct with bitfields (their bytes as padding).
    let b = match s.packed {
        _ if s.c_laid() => true,
        Some(n) => n > 1,
        None => s.align.is_some_and(|a| a > record_layout(s.fields.iter().map(|(_, t)| t), d).1) || fields_mismatch(s.fields.iter().map(|(_, t)| t), d, ms, me),
    };
    if id < ms.len() {
        ms[id] = Some(b);
    }
    b
}

fn enum_explicit(id: EnumId, d: &Defs, ms: &mut Vec<Option<bool>>, me: &mut Vec<Option<bool>>) -> bool {
    if let Some(Some(b)) = me.get(id) {
        return *b;
    }
    let e = &d.enums[id];
    let b = e.tagged && (e.payload_layout(d).1 > 8 || e.variants.iter().any(|v| fields_mismatch(v.fields.iter(), d, ms, me)));
    if id < me.len() {
        me[id] = Some(b);
    }
    b
}

/// Does a variant's payload with these values need an explicit LLVM
/// layout (`payload_ty`)?
pub fn payload_explicit(fields: &[Type], d: &Defs) -> bool {
    let mut ms = vec![None; d.structs.len()];
    let mut me = vec![None; d.enums.len()];
    fields_mismatch(fields.iter(), d, &mut ms, &mut me)
}

/// The LLVM elements of an explicit record: each field's offset given,
/// gaps as byte arrays, and the tail to `size`: the element types' sizes
/// and each field's element index. (The caller writes the types.)
pub fn explicit_elems<'t>(fields: impl Iterator<Item = &'t Type>, offsets: &[u128], size: u128, d: &Defs) -> (Vec<Option<u128>>, Vec<usize>) {
    // Each element: Some(gap bytes) or None for the next field.
    let mut elems = Vec::new();
    let mut map = Vec::new();
    let mut at = 0u128;
    for (t, &off) in fields.zip(offsets) {
        if off > at {
            elems.push(Some(off - at));
        }
        map.push(elems.len());
        elems.push(None);
        at = off + size_align(t, d).0;
    }
    if size > at {
        elems.push(Some(size - at));
    }
    (elems, map)
}

/// The LLVM elements of an explicit struct (`explicit_elems`): a union
/// (milestone Q2) is one byte array, every field at element 0; a struct
/// with bitfields has its ordinary fields as elements and the bitfields'
/// bytes in the padding (a bitfield's index is `usize::MAX`: it is reached
/// by its byte offset, never as an element).
pub fn struct_elems(s: &StructDef, d: &Defs) -> (Vec<Option<u128>>, Vec<usize>) {
    let size = struct_layout(s, d).0;
    if s.union {
        return (vec![Some(size)], vec![0; s.fields.len()]);
    }
    let offsets = field_offsets(s, d);
    if !s.has_bits() {
        return explicit_elems(s.fields.iter().map(|(_, t)| t), &offsets, size, d);
    }
    let plain: Vec<usize> = (0..s.fields.len()).filter(|&i| s.bit_width(i).is_none()).collect();
    let offs: Vec<u128> = plain.iter().map(|&i| offsets[i]).collect();
    let (elems, sub) = explicit_elems(plain.iter().map(|&i| &s.fields[i].1), &offs, size, d);
    let mut map = vec![usize::MAX; s.fields.len()];
    for (k, &i) in plain.iter().enumerate() {
        map[i] = sub[k];
    }
    (elems, map)
}

/// The type definitions that types refer to by id.
#[derive(Clone, Copy)]
pub struct Defs<'a> {
    pub structs: &'a Structs,
    pub enums: &'a Enums,
    /// The type parameters (milestone U).
    pub params: &'a [ParamDef],
    /// The traits and their implementations (milestone W).
    pub traits: &'a Traits,
    /// The program has one of milestone LT1+'s F8 forms or positions (plan
    /// §38.35 F8, LD517): a view of a `str`, or of a value holding only
    /// read-only views, is then a view of a held target (`viewed_struct`,
    /// `held_target`). False while checking, and in every program main
    /// compiles.
    pub f8: bool,
}

/// No traits: for showing a type's name where the table isn't at hand.
pub fn no_traits() -> &'static Traits {
    static NONE: std::sync::OnceLock<Traits> = std::sync::OnceLock::new();
    NONE.get_or_init(Traits::default)
}

/// A trait (milestone W): an index into the trait table
/// (`Traits::defs`), whose first nine are the prelude's (lib/prelude.kl),
/// made first whatever the module order: U's eight bounds (Rust's names
/// for the operations Kl's built-ins perform on values, plan §23.3, now
/// traits) and `Drop`. A generic body may use an operation on a `T` only if
/// `T`'s bounds have its trait.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TraitId(pub usize);

/// A bound is a trait (milestone W; U's `Bound` was the prelude's eight).
pub type Bound = TraitId;

#[allow(non_upper_case_globals)]
impl TraitId {
    pub const Copy: TraitId = TraitId(0);
    pub const Clone: TraitId = TraitId(1);
    pub const PartialEq: TraitId = TraitId(2);
    pub const Eq: TraitId = TraitId(3);
    pub const PartialOrd: TraitId = TraitId(4);
    pub const Ord: TraitId = TraitId(5);
    pub const Debug: TraitId = TraitId(6);
    pub const Display: TraitId = TraitId(7);
    pub const Drop: TraitId = TraitId(8);

    /// U's eight bounds, the prelude's traits but `Drop`.
    pub const ALL: [TraitId; 8] = [TraitId::Copy, TraitId::Clone, TraitId::PartialEq, TraitId::Eq, TraitId::PartialOrd, TraitId::Ord, TraitId::Debug, TraitId::Display];
    /// The prelude's nine traits, in their ids' order.
    pub const PRELUDE: [TraitId; 9] = [TraitId::Copy, TraitId::Clone, TraitId::PartialEq, TraitId::Eq, TraitId::PartialOrd, TraitId::Ord, TraitId::Debug, TraitId::Display, TraitId::Drop];
    const NAMES: [&'static str; 9] = ["Copy", "Clone", "PartialEq", "Eq", "PartialOrd", "Ord", "Debug", "Display", "Drop"];

    /// Is it one of the prelude's?
    pub fn prelude(self) -> bool {
        self.0 < TraitId::NAMES.len()
    }

    /// A prelude trait's name ("?" for a program's trait: ask
    /// `Traits::name`).
    pub fn name(self) -> &'static str {
        TraitId::NAMES.get(self.0).copied().unwrap_or("?")
    }

    /// U's bound of this name (not `Drop`, which is no bound).
    pub fn from_name(n: &str) -> Option<TraitId> {
        TraitId::ALL.into_iter().find(|b| b.name() == n)
    }

    /// The prelude trait of this name (`Drop` included).
    pub fn prelude_named(n: &str) -> Option<TraitId> {
        TraitId::PRELUDE.into_iter().find(|b| b.name() == n)
    }

    /// The prelude traits this one implies directly (Rust's supertraits).
    pub fn implies(self) -> &'static [TraitId] {
        match self {
            TraitId::Copy => &[TraitId::Clone],
            TraitId::Eq | TraitId::PartialOrd => &[TraitId::PartialEq],
            TraitId::Ord => &[TraitId::Eq, TraitId::PartialOrd],
            _ => &[],
        }
    }
}

/// A set of traits, closed under their supertraits (`with`): a type
/// parameter's bounds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Bounds(Vec<TraitId>);

impl Bounds {
    /// The set with prelude trait `b` and what it implies added.
    pub fn with(mut self, b: TraitId) -> Bounds {
        if !self.0.contains(&b) {
            self.0.push(b);
            self.0.sort();
        }
        for &i in b.implies() {
            self = self.with(i);
        }
        self
    }

    /// The set with trait `b` and its supertraits (from the table) added.
    pub fn with_supers(mut self, b: TraitId, traits: &Traits) -> Bounds {
        if self.0.contains(&b) {
            return self;
        }
        self.0.push(b);
        self.0.sort();
        let supers: Vec<TraitId> = if b.prelude() { b.implies().to_vec() } else { traits.defs.get(b.0).map(|t| t.supers.clone()).unwrap_or_default() };
        for s in supers {
            self = self.with_supers(s, traits);
        }
        self
    }

    pub fn has(&self, b: TraitId) -> bool {
        self.0.contains(&b)
    }

    #[allow(dead_code)] // the checker asks from U3 on
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The traits in the set, in their ids' order.
    #[allow(dead_code)] // the checker asks from U3 on
    pub fn iter(&self) -> impl Iterator<Item = TraitId> + '_ {
        self.0.iter().copied()
    }
}

/// A trait with its type arguments and bindings (milestone I, plan
/// §28.3.1): what a bound, a supertrait or an `impl`'s header names.
/// `T: Iterator<Item = u64>` is `(Iterator, [], [(Item, u64)])`; a trait
/// without parameters named bare (every bound before I) has none.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TraitInst {
    pub trait_: TraitId,
    /// Its type arguments, the defaults filled in, in the trait's order.
    pub args: Vec<Type>,
    /// (index of the trait's associated type, its type), sorted.
    pub bindings: Vec<(usize, Type)>,
}

impl TraitInst {
    /// A trait named bare.
    pub fn bare(t: TraitId) -> TraitInst {
        TraitInst { trait_: t, args: Vec::new(), bindings: Vec::new() }
    }

    /// The instance with its types substituted (`subst`).
    pub fn subst(&self, map: &[(ParamId, Type)], d: Defs) -> TraitInst {
        if map.is_empty() {
            return self.clone();
        }
        TraitInst { trait_: self.trait_, args: self.args.iter().map(|a| subst(a, map, d)).collect(), bindings: self.bindings.iter().map(|(i, t)| (*i, subst(t, map, d))).collect() }
    }

    /// The same trait and arguments (bindings aside).
    pub fn same_trait(&self, o: &TraitInst) -> bool {
        self.trait_ == o.trait_ && self.args == o.args
    }
}

/// An associated type of a trait (milestone I): `type Item;`.
#[derive(Clone, Debug)]
pub struct AssocType {
    pub name: String,
    pub span: crate::diag::Span,
    /// Its bounds, over the trait's `Self` and parameters.
    pub bounds: Vec<TraitInst>,
}

/// An associated constant of a trait (milestone I): `let MIN: Self;`.
#[derive(Clone, Debug)]
pub struct AssocConst {
    pub name: String,
    pub span: crate::diag::Span,
    /// Its type, over the trait's `Self` and parameters.
    pub ty: Type,
    /// Its default value's index in `Traits::values`.
    pub default: Option<usize>,
}

/// An associated constant's value, written in a trait (a default) or an
/// `impl` (milestone I): checked once, in its item's scope, and worked out
/// per instance (plan §28.8).
#[derive(Clone, Debug)]
pub struct ConstValue {
    /// The constant's name and type, as written there.
    pub name: String,
    pub ty: Type,
    /// The type parameters its value may name: the trait's `Self` and
    /// parameters, or the `impl`'s.
    pub params: Vec<ParamId>,
    /// `Self` where it is written: an `impl`'s type (None in a trait,
    /// whose `Self` is a parameter).
    pub self_ty: Option<Type>,
    pub span: crate::diag::Span,
}

/// A method of a trait (milestone W): its function (the declaration,
/// keyed `Trait::m`: a template over `Self`, with the provided body if it
/// has one).
#[derive(Clone, Debug)]
pub struct TraitMethod {
    pub name: String,
    pub func: usize,
    pub provided: bool,
    /// It has a receiver (else an associated function).
    pub recv: bool,
    /// Whether a trait object can call it, and how (milestone Y, plan
    /// §36.5.2): worked out once its signature is resolved.
    pub dispatch: Dispatch,
}

/// Whether a trait's method has a vtable slot (milestone Y, plan §36.5.2):
/// its receiver, or why it has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispatch {
    /// Not worked out yet (before the signatures are resolved).
    Unknown,
    /// `self`: a read-only view.
    Ref,
    /// `var self`: a writable view.
    Mut,
    /// `self: Self`: by value, through a `box dyn` only (YD5).
    Value,
    /// No receiver (an associated function).
    NoRecv,
    /// Type parameters of its own.
    Generic,
    /// A `where` of its own.
    Where,
    /// `Self` elsewhere in its signature than the receiver.
    SelfIn,
}

impl Dispatch {
    /// It has a slot.
    pub fn slot(self) -> bool {
        matches!(self, Dispatch::Ref | Dispatch::Mut | Dispatch::Value)
    }
}

/// A trait (milestone W).
#[derive(Clone, Debug)]
pub struct TraitDef {
    /// Its key: `Shape`, `m.Shape`, `$prelude.Ord`.
    pub name: String,
    pub public: bool,
    /// Its name where it is declared.
    pub span: crate::diag::Span,
    /// The module it is declared in.
    pub module: usize,
    /// Its supertraits, as written (their own follow from them).
    pub supers: Vec<TraitId>,
    pub methods: Vec<TraitMethod>,
    /// `Self` inside it: a type parameter bounded by the trait.
    pub self_param: ParamId,
    /// The types its view-returning methods may give views of (plan
    /// §25.10): `u8` for a `str`, ...; `None` in the list stands for
    /// "every type" (a method's own parameter as the target).
    pub view_targets: Vec<Option<Type>>,
    /// Its type parameters (milestone I), `trait From<T>`, and their
    /// defaults (over `Self` and the parameters before them).
    pub params: Vec<ParamId>,
    pub defaults: Vec<Option<Type>>,
    /// Its supertraits with their arguments and bindings (milestone I),
    /// over `Self` and its parameters; `supers` are their traits.
    pub super_insts: Vec<TraitInst>,
    /// Its associated types and constants (milestone I).
    pub assoc: Vec<AssocType>,
    pub consts: Vec<AssocConst>,
    /// The end of its header (KF16b, the parser's `lt_cuts`): where a quick
    /// fix adds a bound on `Self`, from the `:` of its supertraits (`lo`
    /// is `hi` with none).
    pub head: crate::diag::Span,
}

impl TraitDef {
    /// Its own instance inside itself: `Self: Trait<P...>` (milestone I).
    pub fn own_inst(&self, id: TraitId) -> TraitInst {
        TraitInst { trait_: id, args: self.params.iter().map(|&p| Type::Param(p)).collect(), bindings: Vec::new() }
    }

    /// Is it generic (milestone I)?
    pub fn generic(&self) -> bool {
        !self.params.is_empty()
    }
}

/// What an `impl` is for (milestone W, plan §25.7): a struct or enum
/// (its template), or a built-in type constructor. One `impl` per (trait,
/// head).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Head {
    Struct(StructId),
    Enum(EnumId),
    Int(IntTy),
    Bool,
    F64,
    String,
    Array(u64),
    Dyn,
    Box,
    BoxSlice,
    Option,
    Result,
    Tuple(usize),
    RawPtr,
    RawSlice,
    Range(BuiltinStruct),
}

/// An implementation of a trait (milestone W): written (`impl Trait for
/// T { ... }`) or derived (`#[derive(PartialOrd)]`).
#[derive(Clone, Debug)]
pub struct ImplDef {
    pub trait_: TraitId,
    pub head: Head,
    /// The type it is for, with the `impl`'s parameters: `Self`.
    pub ty: Type,
    pub params: Vec<ParamId>,
    /// Per method of the trait: the function the `impl` writes, or None
    /// (the provided body, or for a derive the built-in operation).
    pub methods: Vec<Option<usize>>,
    /// The module it is written in.
    #[allow(dead_code)] // for the tools (klc doc's other modules' `impl`s)
    pub module: usize,
    /// From `impl` to its closing `}` (a derive's: the attribute).
    pub span: crate::diag::Span,
    /// The trait's name as written in its header.
    pub trait_span: crate::diag::Span,
    /// `#[derive(...)]` rather than written.
    pub derived: bool,
    /// The `ast::ImplDecl::id` (0 for a derive): its methods' keys'
    /// `impl#N`.
    #[allow(dead_code)] // for the tools
    pub key: u32,
    /// The trait's arguments (milestone I), over the `impl`'s parameters,
    /// the defaults filled in: `impl From<i16> for Fixed` has `[i16]`.
    pub trait_args: Vec<Type>,
    /// The value of each of the trait's associated types (Error where the
    /// `impl` gives none: reported), over the `impl`'s parameters.
    pub assoc: Vec<Type>,
    /// Each of the trait's associated constants' value (an index in
    /// `Traits::values`), None for the trait's default.
    pub consts: Vec<Option<usize>>,
    /// Its `where` assumptions on types that aren't its parameters
    /// (milestone I): checked where it is used.
    pub wheres: Vec<(Type, TraitInst)>,
    /// Written in one of klc's libraries (milestone I: `num`'s `impl
    /// Display for TryFromIntError`), which use no program's global: not
    /// "the program's `impl`s" a generic operation may run (W's WD15).
    pub library: bool,
}

impl ImplDef {
    /// The trait instance it implements (milestone I).
    pub fn inst(&self) -> TraitInst {
        TraitInst { trait_: self.trait_, args: self.trait_args.clone(), bindings: Vec::new() }
    }
}

/// The traits and their implementations (milestone W).
/// `Traits::proj_index`: a cache (a clone starts empty).
#[derive(Debug, Default)]
pub struct ProjIndex(pub std::sync::Mutex<(usize, std::collections::HashMap<(Type, TraitInst, usize), ParamId>)>);

impl Clone for ProjIndex {
    fn clone(&self) -> Self {
        ProjIndex::default()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Traits {
    pub defs: Vec<TraitDef>,
    pub impls: Vec<ImplDef>,
    /// (trait, head) -> index into `impls`, for a trait without
    /// parameters (W's table).
    pub table: std::collections::HashMap<(TraitId, Head), usize>,
    /// (trait, head) -> indexes into `impls`, for a generic trait
    /// (milestone I, plan §28.3.6): several per head, told apart by the
    /// trait's arguments.
    pub multi: std::collections::HashMap<(TraitId, Head), Vec<usize>>,
    /// The `where` assumptions on types that aren't parameters (milestone
    /// I, plan §28.2: `where i32: ops.Mul<T>`): each holds a parameter of
    /// the one item that makes it, so a global list can't leak.
    pub assumptions: Vec<(Type, TraitInst)>,
    /// The associated constants' values (milestone I).
    pub values: Vec<ConstValue>,
    /// klc's traits the operations reach by identity (milestone I).
    /// The projection parameters by (owner, trait instance, associated
    /// type), indexed as `params` grows (append-only): `gtraits::proj_param`
    /// in O(1) (the fifth verification's MINOR 3).
    pub proj_index: ProjIndex,
    pub lang: LangTraits,
}

/// The traits of klc's libraries that operators, conversions and `?`
/// reach by identity, never by name (milestone I, plan §28.3.9): None in
/// a build without them.
#[derive(Clone, Debug, Default)]
pub struct LangTraits {
    /// `ops.Add` ... `ops.Shr`, in `BinOp` order: Add, Sub, Mul, Div,
    /// Rem, BitAnd, BitOr, BitXor, Shl, Shr.
    pub binary: [Option<TraitId>; 10],
    /// The `...Assign` traits, in the same order.
    pub assign: [Option<TraitId>; 10],
    pub neg: Option<TraitId>,
    pub not: Option<TraitId>,
    pub index: Option<TraitId>,
    pub index_mut: Option<TraitId>,
    pub from: Option<TraitId>,
    pub into: Option<TraitId>,
    pub try_from: Option<TraitId>,
    pub try_into: Option<TraitId>,
    /// `num.TryFromIntError`.
    pub try_from_int_error: Option<StructId>,
    /// The prelude's `Iterator`, lib/iter.kl's `Sum` and `Product`
    /// (milestone I-b).
    pub iterator: Option<TraitId>,
    pub sum: Option<TraitId>,
    pub product: Option<TraitId>,
    /// lib/iter.kl's `sum_of` and `product_of`, the loops of the number
    /// types' built-in `Sum` and `Product` (plan §28.7.1).
    pub sum_of: Option<usize>,
    pub product_of: Option<usize>,
    /// Their loops over views of numbers (milestone LT2, LD215, LD233):
    /// `sum_ref_of` and `product_ref_of`.
    pub sum_ref_of: Option<usize>,
    pub product_ref_of: Option<usize>,
    /// lib/iter.kl's `IntoIter` and `BoxIter` (templates), which
    /// `into_iter()` on a `[dyn]T` and a `box []T` makes (plan §28.7.4).
    pub into_iter: Option<StructId>,
    pub box_iter: Option<StructId>,
    /// The prelude's `FnOnce`, `FnMut` and `Fn` (milestone J, plan §30.4.2):
    /// held by closures and function values by rule only.
    pub fn_once: Option<TraitId>,
    pub fn_mut: Option<TraitId>,
    pub fn_: Option<TraitId>,
    /// The prelude's `FromIterator` and `DoubleEndedIterator` (milestone
    /// E, plan §35.3, §35.5): `Option`/`Result` have the first by rule,
    /// the ranges the second by rule.
    pub from_iterator: Option<TraitId>,
    pub double_ended: Option<TraitId>,
    /// lib/iter.kl's `collect_option`, `collect_result` and `unzip_of`, the
    /// functions the rules and `unzip` call (plan §35.3.4, §35.3.5).
    pub collect_option: Option<usize>,
    pub collect_result: Option<usize>,
    pub unzip_of: Option<usize>,
}

impl LangTraits {
    /// Is `t` one of I's traits (the `ops` traits and the conversions:
    /// those whose built-in implementations rank last in method lookup and
    /// whose calls handlers follow per instance)?
    pub fn is_lang(&self, t: TraitId) -> bool {
        let one = |x: &Option<TraitId>| *x == Some(t);
        self.binary.iter().any(one)
            || self.assign.iter().any(one)
            || [&self.neg, &self.not, &self.index, &self.index_mut, &self.from, &self.into, &self.try_from, &self.try_into, &self.iterator, &self.sum, &self.product, &self.fn_once, &self.fn_mut, &self.fn_, &self.from_iterator, &self.double_ended].into_iter().any(one)
    }

    /// Which of the `Fn` traits `t` is (milestone J): the kind a closure
    /// needs to have it.
    pub fn fn_kind(&self, t: TraitId) -> Option<FnKind> {
        if self.fn_once == Some(t) {
            Some(FnKind::Once)
        } else if self.fn_mut == Some(t) {
            Some(FnKind::Mut)
        } else if self.fn_ == Some(t) {
            Some(FnKind::Fn)
        } else {
            None
        }
    }

    /// The `Fn` trait of kind `k`.
    pub fn fn_trait(&self, k: FnKind) -> Option<TraitId> {
        match k {
            FnKind::Once => self.fn_once,
            FnKind::Mut => self.fn_mut,
            FnKind::Fn => self.fn_,
        }
    }

    /// Is `t` one of milestone E's prelude traits (`FromIterator`,
    /// `DoubleEndedIterator`)?
    pub fn is_e(&self, t: TraitId) -> bool {
        [self.from_iterator, self.double_ended].contains(&Some(t))
    }

    /// Is `t` one of the conversion traits?
    pub fn is_conversion(&self, t: TraitId) -> bool {
        [self.from, self.into, self.try_from, self.try_into].contains(&Some(t))
    }
}

impl Traits {
    /// The trait's name as users see it (`Ord`, `m.Shape`).
    pub fn name(&self, t: TraitId) -> String {
        match self.defs.get(t.0) {
            Some(d) => crate::modules::shown_key(&d.name).into_owned(),
            None => t.name().to_string(),
        }
    }

    /// The `impl` of trait `t` for the head of type `ty`, if any.
    pub fn impl_for(&self, t: TraitId, ty: &Type, d: &Defs) -> Option<&ImplDef> {
        let h = head_of(ty, d)?;
        self.table.get(&(t, h)).map(|&i| &self.impls[i])
    }

}

/// The head of type `t` (milestone W): what an `impl` for it is for.
pub fn head_of(t: &Type, d: &Defs) -> Option<Head> {
    Some(match t {
        Type::Struct(id) => {
            let s = d.structs.get(*id)?;
            match (&s.inst, &s.generic) {
                (Some((tm, _)), _) => Head::Struct(*tm),
                (_, Some((b, _))) => Head::Range(*b),
                _ if s.tuple => Head::Tuple(s.fields.len()),
                _ => Head::Struct(*id),
            }
        }
        Type::Enum(id) | Type::Tagged(id) => {
            let e = d.enums.get(*id)?;
            match (&e.inst, &e.generic) {
                (Some((tm, _)), _) => Head::Enum(*tm),
                (_, Some((Builtin::Option, _))) => Head::Option,
                (_, Some((Builtin::Result, _))) => Head::Result,
                _ => Head::Enum(*id),
            }
        }
        Type::Int(i) => Head::Int(*i),
        Type::Bool => Head::Bool,
        Type::F64 => Head::F64,
        Type::String => Head::String,
        Type::Array(_, n) => Head::Array(*n),
        Type::Dyn(_) => Head::Dyn,
        Type::Ptr(_, View::Own) => Head::Box,
        Type::Slice(_, View::Own) => Head::BoxSlice,
        Type::Ptr(_, View::Raw) => Head::RawPtr,
        Type::Slice(_, View::Raw) => Head::RawSlice,
        _ => return None,
    })
}

/// What a type parameter belongs to (milestone U).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamOf {
    /// A function's own (a method's own too): `fn max<T>`.
    Func(usize),
    Struct(StructId),
    Enum(EnumId),
    /// An `impl` block's, `impl<T> Stack<T>`: the span of the type it names.
    Impl(crate::diag::Span),
    /// A trait's `Self` (milestone W).
    Trait(TraitId),
    /// A trait `impl`'s, `impl<T> Shape for Stack<T>` (milestone W): its
    /// index in `Traits::impls`.
    TraitImpl(usize),
    /// A trait's own type parameter, `T` of `trait From<T>` (milestone I).
    TraitParam(TraitId),
    /// A projection parameter (milestone I, plan §28.3.2): `T.Item` in an
    /// item with `T: Iterator`; the parameter of the item it belongs to
    /// (its owner's root), and `ParamDef::proj` says what it projects.
    Projection(ParamId),
}

/// A type parameter (milestone U).
#[derive(Clone, Debug)]
pub struct ParamDef {
    pub name: String,
    /// The bounds as written, in order (klc doc and hover show them).
    #[allow(dead_code)] // read from U5 on
    pub written: Vec<Bound>,
    /// The bounds with what they imply.
    pub bounds: Bounds,
    /// Its name where it is declared.
    pub span: crate::diag::Span,
    /// Its declaration, from the name to the last bound (a quick fix adds
    /// a bound at its end).
    pub decl: crate::diag::Span,
    pub of: ParamOf,
    /// Its bounds as trait instances (milestone I), with their arguments
    /// and bindings, closed under supertraits and merged per (trait,
    /// arguments); `bounds` holds their traits.
    pub insts: Vec<TraitInst>,
    /// The written bounds' instances, as `written` (same length).
    pub written_insts: Vec<TraitInst>,
    /// A projection parameter's (milestone I): its owner type, the trait
    /// instance and the associated type's index.
    pub proj: Option<(Type, TraitInst, usize)>,
    /// A method's own copy of a shared parameter (milestone I-b,
    /// `local_param_copies`): the parameter it copies.
    pub copy_of: Option<ParamId>,
}

impl ParamDef {
    /// Where a quick fix adds the bound `bound` to this parameter, and the
    /// text (KF16; not a projection's, whose bound is a `where`): after its
    /// bounds in its `<...>`, else `: bound` after its name there (bounds
    /// in a `where` stay as they are); a trait's `Self` after the trait's
    /// header (`TraitDef::head`), its supertraits' if it has some. `after`: the text of the
    /// file from the end of its declaration.
    pub fn bound_edit(&self, traits: &Traits, after: &str, bound: &str) -> (crate::diag::Span, String) {
        const WS: [char; 4] = [' ', '\t', '\n', '\r'];
        let mut at = self.decl.hi;
        let more = if let ParamOf::Trait(t) = self.of {
            let head = traits.defs[t.0].head;
            at = head.hi;
            head.lo != head.hi
        } else {
            self.decl.hi > self.span.hi || after.trim_start_matches(WS).starts_with(':')
        };
        (crate::diag::Span { lo: at, hi: at }, format!("{}{bound}", if more { " + " } else { ": " }))
    }

    /// A parameter with the bounds `written` (traits without arguments).
    pub fn new(name: String, written: Vec<Bound>, bounds: Bounds, span: crate::diag::Span, decl: crate::diag::Span, of: ParamOf) -> ParamDef {
        let written_insts = written.iter().map(|&t| TraitInst::bare(t)).collect();
        let insts = bounds.iter().map(TraitInst::bare).collect();
        ParamDef { name, written, bounds, span, decl, of, insts, written_insts, proj: None, copy_of: None }
    }
}

#[derive(Clone, Debug)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<(String, Type)>,
    /// A generic struct's type parameters (milestone U): a *template*,
    /// whose fields hold them. Empty for any other struct.
    pub params: Vec<ParamId>,
    /// An instance of a generic struct, `Stack<i64>` (milestone U): its
    /// template and type arguments, with the template's fields
    /// substituted. One whose arguments hold a parameter (`Stack<T>` in
    /// another generic item) is *abstract*, never laid out or lowered.
    pub inst: Option<(StructId, Vec<Type>)>,
    /// A tuple type (milestone Q), `(i64, str)`: an anonymous struct in the
    /// struct table (`Structs::tuple`) whose fields are named `0`, `1`, ...
    pub tuple: bool,
    /// `#[repr(packed)]` (milestone H): Some(1), no padding, alignment 1;
    /// `#[repr(packed(N))]` (milestone Q2): Some(N), each field and the
    /// struct aligned to at most N. A field more than N-aligned may be
    /// misaligned.
    pub packed: Option<u128>,
    /// `#[repr(align(N))]` (milestone H): at least N-aligned.
    pub align: Option<u128>,
    /// An instantiation of a built-in generic struct, `Range<T>` or
    /// `RangeInclusive<T>` (milestone Q2), with its type argument; None
    /// for a struct the program declares and for a tuple.
    pub generic: Option<(BuiltinStruct, Type)>,
    /// `union Name { ... }` (milestone Q2): C's union, every field at
    /// offset 0, its size the largest field's rounded up to its alignment,
    /// the largest field's (`c_layout`).
    pub union: bool,
    /// C bitfields (milestone Q2): per field, its width N for `name: T bits
    /// N` (T an integer type or bool), None for an ordinary field. Empty
    /// when the struct has no named bitfield.
    pub bits: Vec<Option<u32>>,
    /// Unnamed bitfields, `_: T bits N` (C's `T : N;`), which only move the
    /// fields after them: (the number of fields before it, T, N).
    pub pads: Vec<(usize, Type, u32)>,
    /// `#[allow(all_zero_drop)]` (milestone A, plan §27.4.1): an all-zero
    /// value of this type with a `Drop` is meant to be "not live".
    pub allow_zero: bool,
    /// A closure's type (milestone J, plan §30.4.1): what klc made of the
    /// closure expression (on the template; an instance's is its
    /// template's, `closure_of`).
    pub closure: Option<Box<ClosureDef>>,
    /// Marked `struct Lexer<'a>` (milestone V-b, plan §37.3.2, VB25): a
    /// view struct, whose `str` fields may view what it doesn't own and
    /// whose other fields may be views. An instance's is its template's.
    pub views: bool,
}

/// Which of the `Fn` traits a closure has (milestone J, plan §30.4.3): the
/// strongest its body allows, by what it does with its captures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FnKind {
    /// It moves a capture out (or calls an `FnOnce` one): `FnOnce` only.
    Once,
    /// It writes a capture, or through one, (or calls an `FnMut` one) and
    /// moves none out: `FnMut` and `FnOnce`.
    Mut,
    /// Anything else: all three.
    Fn,
}

impl FnKind {
    /// The trait's name.
    pub fn name(self) -> &'static str {
        match self {
            FnKind::Once => "FnOnce",
            FnKind::Mut => "FnMut",
            FnKind::Fn => "Fn",
        }
    }
}

/// How a closure holds a variable it captures (milestone J, plan §30.5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureMode {
    /// A copy of a `Copy` value (a view copied is a view).
    Copy,
    /// A copy of a static `str` (plan §30.5.2): a field may hold one, so
    /// it leaves the closure a value closure.
    StaticStr,
    /// The variable moved in.
    Move,
    /// A view of the variable: read-only (`*const T`) or writable (`*T`).
    View(View),
}

/// A variable a closure captures, as one of its fields.
#[derive(Clone, Debug)]
pub struct Capture {
    pub name: String,
    pub mode: CaptureMode,
    /// The variable's declaration.
    #[allow(dead_code)] // the language server's (milestone J's step J4)
    pub decl: crate::diag::Span,
    /// Its first use in the body.
    pub used: crate::diag::Span,
    /// The body writes it (or through it) / moves it.
    pub writes: bool,
    /// The body writes the capture itself (not only through it).
    pub assigns: bool,
    /// The variable is a `var`.
    pub of_var: bool,
    pub moves: bool,
    /// Where it first does (for messages).
    pub write_at: Option<crate::diag::Span>,
    pub move_at: Option<crate::diag::Span>,
}

/// What klc made of a closure expression (milestone J, plan §30.4.1).
#[derive(Clone, Debug)]
pub struct ClosureDef {
    /// As messages show it: `{closure@main.kl:12:15}`.
    pub shown: String,
    /// The head's span (from `move` or the first `|` to the last `|`).
    #[allow(dead_code)] // the language server's (milestone J's step J4)
    pub span: crate::diag::Span,
    /// `move` was written.
    pub move_: bool,
    pub kind: FnKind,
    /// Its parameters' types and its result's (of the template).
    pub params: Vec<Type>,
    pub ret: Type,
    /// The body function (milestone J, plan §30.5.8).
    pub body: usize,
    /// Its captures, one per field, in field order.
    pub captures: Vec<Capture>,
    /// The body's name: the enclosing function's key and the closure's
    /// number, `main.{closure#0}`, `Stack::push.{closure#1}`,
    /// `main.{closure#0}.{closure#0}` (plan §30.7).
    pub key: String,
    /// The enclosing function (a closure's body for a nested closure);
    /// None in a handler or a top-level constant.
    pub enc: Option<usize>,
}

/// The closure a struct is (milestone J): its own `ClosureDef`, or its
/// template's for an instance, with the instance's type arguments (the
/// template's own parameters for the template).
pub fn closure_of<'d>(id: StructId, d: &Defs<'d>) -> Option<(&'d ClosureDef, Vec<Type>)> {
    let s = d.structs.get(id)?;
    match &s.inst {
        Some((tm, args)) => d.structs.get(*tm)?.closure.as_deref().map(|c| (c, args.clone())),
        None => s.closure.as_deref().map(|c| (c, s.params.iter().map(|p| Type::Param(*p)).collect())),
    }
}

/// A closure type's kind, parameters and result, substituted for its
/// instance (milestone J, plan §30.4.3).
pub fn closure_sig(t: &Type, d: &Defs) -> Option<(FnKind, Vec<Type>, Type)> {
    let Type::Struct(id) = t else { return None };
    let (c, args) = closure_of(*id, d)?;
    let tm = match &d.structs[*id].inst {
        Some((tm, _)) => *tm,
        None => *id,
    };
    let map: Vec<(ParamId, Type)> = d.structs[tm].params.iter().copied().zip(args).collect();
    Some((c.kind, c.params.iter().map(|p| subst(p, &map, *d)).collect(), subst(&c.ret, &map, *d)))
}

/// The parameter types an `Fn` trait's `Args` stands for (milestone J,
/// plan §30.4.2): `()` none, a tuple its elements.
pub fn fn_args(t: &Type, d: &Defs) -> Option<Vec<Type>> {
    match t {
        Type::Unit => Some(Vec::new()),
        Type::Struct(id) if d.structs[*id].tuple => Some(d.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect()),
        _ => None,
    }
}

/// The `Args` type of parameter types `ps`: `()`, or their tuple.
pub fn fn_args_type(ps: &[Type], d: &Defs) -> Type {
    if ps.is_empty() { Type::Unit } else { Type::Struct(d.structs.tuple(ps.to_vec(), d.enums, d.params)) }
}

/// Is `t` a closure's type (milestone J)?
pub fn is_closure(t: &Type, d: &Defs) -> bool {
    matches!(t, Type::Struct(id) if closure_of(*id, d).is_some())
}

impl StructDef {
    /// A struct (or tuple) of these fields, without attributes.
    pub fn plain(name: String, fields: Vec<(String, Type)>) -> StructDef {
        StructDef { name, fields, tuple: false, packed: None, align: None, generic: None, union: false, bits: Vec::new(), pads: Vec::new(), params: Vec::new(), inst: None, allow_zero: false, closure: None, views: false }
    }

    /// Field `i`'s width if it is a bitfield (milestone Q2).
    pub fn bit_width(&self, i: usize) -> Option<u32> {
        self.bits.get(i).copied().flatten()
    }

    /// Does the struct have bitfields, named or not (milestone Q2)?
    pub fn has_bits(&self) -> bool {
        !self.bits.is_empty() || !self.pads.is_empty()
    }

    /// Is it laid out by `c_layout` (a union, or a struct with bitfields)?
    pub fn c_laid(&self) -> bool {
        self.union || self.has_bits()
    }
}

/// The layout of a union or of a struct with bitfields (milestone Q2), as
/// clang lays out the C type on both targets (the System V / Itanium
/// rules, which x86_64 and KlaussCPU share): each field's offset in bits,
/// the size and the alignment in bytes.
///
/// A bitfield of declared type T (size S, alignment A) and width N goes at
/// the next free bit if the N bits fit in the A-aligned S-byte unit holding
/// that bit, else at the start of the next such unit; a zero-width one
/// (`_: T bits 0`) moves the next field to the next A-aligned unit. An
/// ordinary field follows at the next byte, aligned as usual. A named
/// bitfield aligns the struct as its declared type; an unnamed one doesn't
/// (unless it is zero-width, it still takes room). In a union every field
/// is at bit 0, a bitfield taking its whole bytes.
pub fn c_layout(s: &StructDef, d: &Defs) -> (Vec<u128>, u128, u128) {
    let mut offs = vec![0u128; s.fields.len()];
    let (mut bits, mut align) = (0u128, 1u128);
    let cap = |a: u128| s.packed.map_or(a, |n| a.min(n));
    // A bitfield at the current position: its offset; the end and the
    // alignment it brings.
    let bitfield = |t: &Type, w: u128, named: bool, bits: &mut u128, align: &mut u128| -> u128 {
        let (ts, ta) = size_align(t, d);
        let (unit, ta8) = (ts * 8, ta * 8);
        if s.union {
            *bits = (*bits).max(w.div_ceil(8) * 8);
            if named {
                *align = (*align).max(ta);
            }
            return 0;
        }
        let mut fo = *bits;
        if w == 0 || (fo % ta8) + w > unit {
            fo = fo.div_ceil(ta8) * ta8;
        }
        *bits = fo + w;
        if named {
            *align = (*align).max(ta);
        }
        fo
    };
    let mut pads = s.pads.iter().peekable();
    for (i, (_, t)) in s.fields.iter().enumerate() {
        while let Some((_, pt, w)) = pads.next_if(|p| p.0 <= i) {
            bitfield(pt, *w as u128, false, &mut bits, &mut align);
        }
        if let Some(w) = s.bit_width(i) {
            offs[i] = bitfield(t, w as u128, true, &mut bits, &mut align);
            continue;
        }
        let (fs, fa) = size_align(t, d);
        let fa = cap(fa);
        align = align.max(fa);
        if s.union {
            bits = bits.max((fs * 8).min(HUGE));
            continue;
        }
        let at = bits.div_ceil(8).div_ceil(fa) * fa;
        offs[i] = at * 8;
        bits = ((at + fs) * 8).min(HUGE);
    }
    for (_, pt, w) in pads {
        bitfield(pt, *w as u128, false, &mut bits, &mut align);
    }
    let align = align.max(s.align.unwrap_or(1));
    let size = (bits.div_ceil(8).div_ceil(align) * align).min(HUGE);
    (offs, size, align)
}

/// Where a bitfield lies (milestone Q2): the byte its first bit is in, the
/// bit within that byte, its width, and the bytes to read (1 to 8: a
/// bitfield never straddles an aligned unit of its declared type).
#[derive(Clone, Copy, Debug)]
pub struct BitPlace {
    pub byte: u128,
    pub shift: u32,
    pub width: u32,
    pub bytes: u32,
}

/// Field `i` of struct `s` if it is a bitfield (milestone Q2).
pub fn bit_place(s: &StructDef, i: usize, d: &Defs) -> Option<BitPlace> {
    let width = s.bit_width(i)?;
    let off = c_layout(s, d).0[i];
    let shift = (off % 8) as u32;
    Some(BitPlace { byte: off / 8, shift, width, bytes: (shift + width).div_ceil(8) })
}

/// The built-in generic structs (milestone Q2): the range types, made by
/// `a..b` and `a..=b`. Each instantiation is an ordinary struct in the
/// struct table (`Structs::range`), fields `start` and `end` of the
/// integer type T, as `Option<T>` is an ordinary enum in the enum table:
/// layout, copies, `==` and debug information are a struct's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuiltinStruct {
    /// `Range<T>` (`a..b`): `start` included, `end` excluded.
    Range,
    /// `RangeInclusive<T>` (`a..=b`): both included; its ends are read
    /// by the methods `start()` and `end()`, as in Rust.
    RangeInclusive,
}

impl BuiltinStruct {
    pub fn name(self) -> &'static str {
        match self {
            BuiltinStruct::Range => "Range",
            BuiltinStruct::RangeInclusive => "RangeInclusive",
        }
    }

    pub fn from_name(n: &str) -> Option<BuiltinStruct> {
        match n {
            "Range" => Some(BuiltinStruct::Range),
            "RangeInclusive" => Some(BuiltinStruct::RangeInclusive),
            _ => None,
        }
    }

    pub fn inclusive(self) -> bool {
        self == BuiltinStruct::RangeInclusive
    }

    /// Its built-in methods, for messages and completion (a `Range`'s
    /// ends are its fields; a `RangeInclusive`'s are read by methods).
    pub fn methods(self) -> &'static [&'static str] {
        match self {
            BuiltinStruct::Range => &["contains", "is_empty", "len"],
            BuiltinStruct::RangeInclusive => &["start", "end", "contains", "is_empty", "len"],
        }
    }

    /// The name doc_builtins.rs knows the range method `m` by.
    pub fn doc_name(m: &str) -> &'static str {
        match m {
            "start" => "RangeInclusive.start",
            "end" => "RangeInclusive.end",
            "contains" => "Range.contains",
            "is_empty" => "Range.is_empty",
            _ => "Range.len",
        }
    }
}

/// The range type `t` is (milestone Q2): its kind and integer type.
pub fn range_of(t: &Type, d: &Defs) -> Option<(BuiltinStruct, IntTy)> {
    match t {
        Type::Struct(id) => d.structs.get(*id).and_then(|s| s.generic.as_ref()).and_then(|(b, a)| Some((*b, a.int()?))),
        _ => None,
    }
}

/// Is `t` a tuple type (milestone Q)?
pub fn is_tuple(t: &Type, d: &Defs) -> bool {
    matches!(t, Type::Struct(id) if d.structs[*id].tuple)
}

#[derive(Clone, Debug)]
pub struct EnumDef {
    pub name: String,
    /// The tag's integer type (`enum E: u8 { ... }`; i64 by default).
    pub tag: IntTy,
    pub variants: Vec<VariantDef>,
    /// Some variant carries values: a tagged union (`Type::Tagged`), else
    /// C-like (`Type::Enum`).
    pub tagged: bool,
    /// An instantiation of a built-in generic enum, `Option<T>` or
    /// `Result<T, E>` (milestone O), with its type arguments; None for an
    /// enum the program declares.
    pub generic: Option<(Builtin, Vec<Type>)>,
    /// A generic enum's type parameters (milestone U), as
    /// `StructDef::params`.
    pub params: Vec<ParamId>,
    /// An instance of a generic enum, `Tree<i64>`, as `StructDef::inst`.
    pub inst: Option<(EnumId, Vec<Type>)>,
    /// `#[allow(all_zero_drop)]` (milestone A), as `StructDef::allow_zero`.
    pub allow_zero: bool,
    /// Marked `enum Tok<'a>` (milestone V-b, VB25): a view enum, as
    /// `StructDef::views`.
    pub views: bool,
}

/// The built-in generic enums (milestone O). Each instantiation is an
/// ordinary tagged union in the enum table (`Enums::intern`), so `match`,
/// `==`, layout, moves and debug information treat it as any other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Builtin {
    /// `Option<T>`: `None` (tag 0, so zeroed memory is `None`) and
    /// `Some(T)`.
    Option,
    /// `Result<T, E>`: `Ok(T)` (tag 0) and `Err(E)`.
    Result,
}

impl Builtin {
    pub fn name(self) -> &'static str {
        match self {
            Builtin::Option => "Option",
            Builtin::Result => "Result",
        }
    }

    /// How many type arguments it takes.
    pub fn arity(self) -> usize {
        match self {
            Builtin::Option => 1,
            Builtin::Result => 2,
        }
    }

    pub fn from_name(n: &str) -> Option<Builtin> {
        match n {
            "Option" => Some(Builtin::Option),
            "Result" => Some(Builtin::Result),
            _ => None,
        }
    }
}

/// The variant names of the built-in generic enums, usable bare (`Some(x)`,
/// `None`, `Ok(v)`, `Err(e)`), with the enum each belongs to and its index
/// there.
pub const BUILTIN_VARIANTS: [(&str, Builtin, usize); 4] =
    [("None", Builtin::Option, 0), ("Some", Builtin::Option, 1), ("Ok", Builtin::Result, 0), ("Err", Builtin::Result, 1)];

/// The table of enums: the program's (indexed by `EnumId`, in declaration
/// order), then the instantiations of `Option` and `Result` it uses, added
/// when first met (`intern`), also while function bodies are checked
/// (`let x = Some(p)` makes `Option<Point>`), through a shared reference.
///
/// It is a segmented vector of `OnceCell`s: an element never moves once
/// set, so `&EnumDef`s handed out stay valid while more are added, without
/// `unsafe` code. Segment k holds `SEG0 << k` elements.
pub struct Enums {
    seg: Seg<EnumDef>,
    generic: RefCell<HashMap<(Builtin, Vec<Type>), EnumId>>,
    /// The instances of generic enums (milestone U), as `Structs::insts`.
    insts: RefCell<HashMap<(EnumId, Vec<Type>), EnumId>>,
    reserved: RefCell<HashMap<EnumId, (EnumId, Vec<Type>)>>,
    pub deferred: RefCell<Option<Vec<EnumId>>>,
    /// Milestone J's library regions (plan §30.7): while one's items are
    /// resolved or checked, the `Option`s and `Result`s made are marked
    /// (`j_only`) until something else asks for them (`promoted`, with
    /// the table's length then and the order of promotion), so a
    /// program's IR lists its types as it would without the regions
    /// (`order_key`) and those only the regions made only when used.
    pub j_ctx: Cell<bool>,
    j_only: RefCell<HashSet<EnumId>>,
    promoted: RefCell<HashMap<EnumId, (usize, usize)>>,
    /// Milestone LT2u (G4): as `Structs::lt2u_views`, view enums.
    lt2u_views: RefCell<HashSet<EnumId>>,
}

/// A segmented vector of `OnceCell`s that grows through a shared
/// reference: an element never moves once set, so references handed out
/// stay valid while more are added. Segment k holds `SEG0 << k` elements.
pub struct Seg<T> {
    segs: [OnceCell<Box<[OnceCell<T>]>>; SEGS],
    len: Cell<usize>,
}

const SEG0: usize = 64;
const SEGS: usize = 40;

impl<T> Default for Seg<T> {
    fn default() -> Self {
        Seg { segs: std::array::from_fn(|_| OnceCell::new()), len: Cell::new(0) }
    }
}

impl<T> Seg<T> {
    pub fn len(&self) -> usize {
        self.len.get()
    }

    pub fn get(&self, i: usize) -> Option<&T> {
        if i >= self.len() {
            return None;
        }
        let (k, off) = seg_of(i);
        self.segs[k].get().and_then(|s| s[off].get())
    }

    fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        if i >= self.len() {
            return None;
        }
        let (k, off) = seg_of(i);
        self.segs[k].get_mut().and_then(|s| s[off].get_mut())
    }

    pub fn push(&self, def: T) -> usize {
        let id = self.reserve();
        self.set(id, def);
        id
    }

    /// A new element's id, its value given later (`set`): an instance of
    /// a recursive generic type is referred to while it is made
    /// (milestone U). Until then `get` gives None.
    pub fn reserve(&self) -> usize {
        let id = self.len();
        let (k, _) = seg_of(id);
        self.segs[k].get_or_init(|| (0..SEG0 << k).map(|_| OnceCell::new()).collect());
        self.len.set(id + 1);
        id
    }

    /// Give the reserved element `id` its value.
    pub fn set(&self, id: usize, def: T) {
        let (k, off) = seg_of(id);
        let seg = self.segs[k].get().expect("a reserved segment");
        if seg[off].set(def).is_err() {
            unreachable!("element {id} is set twice");
        }
    }
}

impl Default for Enums {
    fn default() -> Self {
        Enums {
            seg: Seg::default(),
            generic: RefCell::new(HashMap::new()),
            insts: RefCell::new(HashMap::new()),
            reserved: RefCell::new(HashMap::new()),
            deferred: RefCell::new(None),
            j_ctx: Cell::new(false),
            j_only: RefCell::new(HashSet::new()),
            promoted: RefCell::new(HashMap::new()),
            lt2u_views: RefCell::new(HashSet::new()),
        }
    }
}

impl Clone for Enums {
    fn clone(&self) -> Self {
        let e = Enums::default();
        for d in self.iter() {
            e.push(d.clone());
        }
        *e.generic.borrow_mut() = self.generic.borrow().clone();
        *e.insts.borrow_mut() = self.insts.borrow().clone();
        *e.j_only.borrow_mut() = self.j_only.borrow().clone();
        *e.promoted.borrow_mut() = self.promoted.borrow().clone();
        *e.lt2u_views.borrow_mut() = self.lt2u_views.borrow().clone();
        e
    }
}

impl fmt::Debug for Enums {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// The segment and offset of element `i`.
fn seg_of(i: usize) -> (usize, usize) {
    let k = (usize::BITS - 1 - (i / SEG0 + 1).leading_zeros()) as usize;
    (k, i - SEG0 * ((1 << k) - 1))
}

impl Enums {
    pub fn len(&self) -> usize {
        self.seg.len()
    }

    /// Enum `i`, if there is one.
    /// A view enum (VB25): marked `<'a>`, or an instance LT2u marked (G4).
    pub fn is_views(&self, i: usize) -> bool {
        self.get(i).is_some_and(|e| e.views) || self.lt2u_views.borrow().contains(&i)
    }

    /// Mark instance `i` a view enum (milestone LT2u, G4).
    pub fn mark_views(&self, i: usize) {
        self.lt2u_views.borrow_mut().insert(i);
    }

    /// Did LT2u mark instance `i` (G4), rather than its declaration?
    pub fn lt2u_marked(&self, i: usize) -> bool {
        self.lt2u_views.borrow().contains(&i)
    }

    pub fn get(&self, i: usize) -> Option<&EnumDef> {
        self.seg.get(i)
    }

    pub fn iter(&self) -> impl Iterator<Item = &EnumDef> {
        (0..self.len()).map(move |i| &self[i])
    }

    /// Add an enum; its id.
    pub fn push(&self, def: EnumDef) -> EnumId {
        self.seg.push(def)
    }

    /// The instantiation `b<args>` (`Option<i64>`): the same id each time.
    /// Its variants hold the arguments as they are (an `Option` of a view
    /// is allowed: the option is then a view itself, check.rs).
    pub fn intern(&self, b: Builtin, args: Vec<Type>, structs: &Structs, params: &[ParamDef]) -> EnumId {
        let key = (b, args);
        if let Some(&id) = self.generic.borrow().get(&key) {
            if !self.j_ctx.get() && self.j_only.borrow_mut().remove(&id) {
                let n = self.promoted.borrow().len();
                self.promoted.borrow_mut().insert(id, (self.len(), n));
            }
            return id;
        }
        let (b, args) = key;
        let shown: Vec<String> = args.iter().map(|t| TypeDisplay { ty: t, defs: Defs { structs, enums: self, params, traits: no_traits(), f8: false } }.to_string()).collect();
        let name = format!("{}<{}>", b.name(), shown.join(", "));
        let v = |name: &str, value: i128, fields: Vec<Type>| VariantDef { name: name.to_string(), value, fields };
        let variants = match b {
            Builtin::Option => vec![v("None", 0, Vec::new()), v("Some", 1, vec![args[0].clone()])],
            Builtin::Result => vec![v("Ok", 0, vec![args[0].clone()]), v("Err", 1, vec![args[1].clone()])],
        };
        let id = self.push(EnumDef { name, tag: IntTy::U8, variants, tagged: true, generic: Some((b, args.clone())), params: Vec::new(), inst: None, allow_zero: false, views: false });
        self.generic.borrow_mut().insert((b, args), id);
        if self.j_ctx.get() {
            self.j_only.borrow_mut().insert(id);
        }
        id
    }

    /// Was `id` made only by milestone J's library regions (`j_ctx`)?
    pub fn j_lazy(&self, id: EnumId) -> bool {
        self.j_only.borrow().contains(&id)
    }

    /// Where `id` goes in the IR's list of types: by its id, but one the
    /// regions made first goes where something else first asked for it,
    /// as it would have been made there without them.
    pub fn order_key(&self, id: EnumId) -> (usize, u8, usize) {
        match self.promoted.borrow().get(&id) {
            Some(&(at, n)) => (at, 0, n),
            None => (id, 1, 0),
        }
    }
}

impl std::ops::Index<EnumId> for Enums {
    type Output = EnumDef;
    fn index(&self, i: EnumId) -> &EnumDef {
        let n = self.len();
        self.seg.get(i).unwrap_or_else(|| panic!("enum {i} of {n}"))
    }
}

impl std::ops::IndexMut<EnumId> for Enums {
    fn index_mut(&mut self, i: EnumId) -> &mut EnumDef {
        let n = self.len();
        self.seg.get_mut(i).unwrap_or_else(|| panic!("enum {i} of {n}"))
    }
}

/// The table of structs: the program's (indexed by `StructId`, in
/// declaration order), then the tuple types it uses (milestone Q), added
/// when first met (`tuple`), also while function bodies are checked,
/// through a shared reference, as `Enums` adds `Option`s.
pub struct Structs {
    seg: Seg<StructDef>,
    tuples: RefCell<HashMap<Vec<Type>, StructId>>,
    /// The instances of generic structs (milestone U): the same id for a
    /// template and argument list each time.
    insts: RefCell<HashMap<(StructId, Vec<Type>), StructId>>,
    /// The template and arguments of each instance being made (reserved,
    /// not yet set), for its name in the types of its own fields.
    reserved: RefCell<HashMap<StructId, (StructId, Vec<Type>)>>,
    /// While names.rs resolves the declarations, the templates' fields
    /// aren't all known: the instances made then, filled in afterwards
    /// (names.rs `fill_instances`). None once they are known.
    pub deferred: RefCell<Option<Vec<StructId>>>,
    generic: RefCell<HashMap<(BuiltinStruct, Type), StructId>>,
    /// Milestone LT2u (plan §38.37.2 G4, LD608): the instances of a
    /// program's generic structs given a plain view at an admission (or in
    /// an admitted instance): view structs, as if declared `<'a>`.
    lt2u_views: RefCell<HashSet<StructId>>,
}

impl Default for Structs {
    fn default() -> Self {
        Structs {
            seg: Seg::default(),
            tuples: RefCell::new(HashMap::new()),
            generic: RefCell::new(HashMap::new()),
            insts: RefCell::new(HashMap::new()),
            reserved: RefCell::new(HashMap::new()),
            deferred: RefCell::new(None),
            lt2u_views: RefCell::new(HashSet::new()),
        }
    }
}

impl Clone for Structs {
    fn clone(&self) -> Self {
        let s = Structs::default();
        for d in self.iter() {
            s.push(d.clone());
        }
        *s.tuples.borrow_mut() = self.tuples.borrow().clone();
        *s.insts.borrow_mut() = self.insts.borrow().clone();
        *s.generic.borrow_mut() = self.generic.borrow().clone();
        *s.lt2u_views.borrow_mut() = self.lt2u_views.borrow().clone();
        s
    }
}

impl fmt::Debug for Structs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl Structs {
    pub fn len(&self) -> usize {
        self.seg.len()
    }

    /// Struct `i`, if there is one.
    /// A view struct (VB25): marked `<'a>`, or an instance LT2u marked (G4).
    pub fn is_views(&self, i: usize) -> bool {
        self.get(i).is_some_and(|s| s.views) || self.lt2u_views.borrow().contains(&i)
    }

    /// Mark instance `i` a view struct (milestone LT2u, G4).
    pub fn mark_views(&self, i: usize) {
        self.lt2u_views.borrow_mut().insert(i);
    }

    /// Did LT2u mark instance `i` (G4), rather than its declaration?
    pub fn lt2u_marked(&self, i: usize) -> bool {
        self.lt2u_views.borrow().contains(&i)
    }

    pub fn get(&self, i: usize) -> Option<&StructDef> {
        self.seg.get(i)
    }

    pub fn iter(&self) -> impl Iterator<Item = &StructDef> {
        (0..self.len()).map(move |i| &self[i])
    }

    /// Add a struct; its id.
    pub fn push(&self, def: StructDef) -> StructId {
        self.seg.push(def)
    }

    /// The tuple type of these elements (milestone Q): the same id each
    /// time. Its name is as messages show it, `(i64, str)`.
    pub fn tuple(&self, elems: Vec<Type>, enums: &Enums, params: &[ParamDef]) -> StructId {
        if let Some(&id) = self.tuples.borrow().get(&elems) {
            return id;
        }
        let shown: Vec<String> = elems.iter().map(|t| TypeDisplay { ty: t, defs: Defs { structs: self, enums, params, traits: no_traits(), f8: false } }.to_string()).collect();
        let name = if shown.len() == 1 { format!("({},)", shown[0]) } else { format!("({})", shown.join(", ")) };
        let fields = elems.iter().enumerate().map(|(i, t)| (i.to_string(), t.clone())).collect();
        let id = self.push(StructDef { tuple: true, ..StructDef::plain(name, fields) });
        self.tuples.borrow_mut().insert(elems, id);
        id
    }

    /// The range type `b<t>` (milestone Q2; `t` an integer type): the
    /// same id each time. Its name is as messages show it, `Range<i64>`.
    pub fn range(&self, b: BuiltinStruct, t: Type) -> StructId {
        if let Some(&id) = self.generic.borrow().get(&(b, t.clone())) {
            return id;
        }
        let name = format!("{}<{}>", b.name(), t.int().map_or("{error}", IntTy::name));
        let fields = vec![("start".to_string(), t.clone()), ("end".to_string(), t.clone())];
        let id = self.push(StructDef { generic: Some((b, t.clone())), ..StructDef::plain(name, fields) });
        self.generic.borrow_mut().insert((b, t), id);
        id
    }
}

/// The tables `Structs` and `Enums` keep beside their defs, whole, each
/// sorted by the id it gives (self-hosting: `klc dump-hir` reads them
/// through `Structs::tables` and `Enums::tables`, which destructure the
/// containers, so a new table is a compile error there: SH2a0's built
/// review, NIT A).
pub struct StructTables {
    pub tuples: Vec<(Vec<Type>, StructId)>,
    pub insts: Vec<((StructId, Vec<Type>), StructId)>,
    pub reserved: Vec<(StructId, (StructId, Vec<Type>))>,
    pub deferred: Option<Vec<StructId>>,
    pub generic: Vec<((BuiltinStruct, Type), StructId)>,
    pub lt2u_views: Vec<StructId>,
}

pub struct EnumTables {
    pub generic: Vec<((Builtin, Vec<Type>), EnumId)>,
    pub insts: Vec<((EnumId, Vec<Type>), EnumId)>,
    pub reserved: Vec<(EnumId, (EnumId, Vec<Type>))>,
    pub deferred: Option<Vec<EnumId>>,
    pub j_ctx: bool,
    pub j_only: Vec<EnumId>,
    pub promoted: Vec<(EnumId, (usize, usize))>,
    pub lt2u_views: Vec<EnumId>,
}

/// A map's entries, sorted by `key` (an id: each is given once).
fn by_id<K: Clone, V: Clone, I: Ord>(m: &HashMap<K, V>, key: impl Fn(&(K, V)) -> I) -> Vec<(K, V)> {
    let mut v: Vec<(K, V)> = m.iter().map(|(k, x)| (k.clone(), x.clone())).collect();
    v.sort_by_key(|e| key(e));
    v
}

fn sorted_ids(s: &std::collections::HashSet<usize>) -> Vec<usize> {
    let mut v: Vec<usize> = s.iter().copied().collect();
    v.sort_unstable();
    v
}

impl Structs {
    pub fn tables(&self) -> StructTables {
        let Structs { seg: _, tuples, insts, reserved, deferred, generic, lt2u_views } = self;
        StructTables {
            tuples: by_id(&tuples.borrow(), |e| e.1),
            insts: by_id(&insts.borrow(), |e| e.1),
            reserved: by_id(&reserved.borrow(), |e| e.0),
            deferred: deferred.borrow().clone(),
            generic: by_id(&generic.borrow(), |e| e.1),
            lt2u_views: sorted_ids(&lt2u_views.borrow()),
        }
    }
}

impl Enums {
    pub fn tables(&self) -> EnumTables {
        let Enums { seg: _, generic, insts, reserved, deferred, j_ctx, j_only, promoted, lt2u_views } = self;
        EnumTables {
            generic: by_id(&generic.borrow(), |e| e.1),
            insts: by_id(&insts.borrow(), |e| e.1),
            reserved: by_id(&reserved.borrow(), |e| e.0),
            deferred: deferred.borrow().clone(),
            j_ctx: j_ctx.get(),
            j_only: sorted_ids(&j_only.borrow()),
            promoted: by_id(&promoted.borrow(), |e| e.0),
            lt2u_views: sorted_ids(&lt2u_views.borrow()),
        }
    }
}

impl std::ops::Index<StructId> for Structs {
    type Output = StructDef;
    fn index(&self, i: StructId) -> &StructDef {
        let n = self.len();
        self.seg.get(i).unwrap_or_else(|| panic!("struct {i} of {n}"))
    }
}

impl std::ops::IndexMut<StructId> for Structs {
    fn index_mut(&mut self, i: StructId) -> &mut StructDef {
        let n = self.len();
        self.seg.get_mut(i).unwrap_or_else(|| panic!("struct {i} of {n}"))
    }
}

#[derive(Clone, Debug)]
pub struct VariantDef {
    pub name: String,
    /// The tag value (fits the tag type).
    pub value: i128,
    /// The values the variant carries, in order (empty for none).
    pub fields: Vec<Type>,
}

impl EnumDef {
    /// The enum's type.
    pub fn ty(&self, id: EnumId) -> Type {
        if self.tagged { Type::Tagged(id) } else { Type::Enum(id) }
    }

    /// Size and alignment of the payload area: the largest payload, aligned
    /// for the most aligned one.
    pub fn payload_layout(&self, d: &Defs) -> (u128, u128) {
        let (mut size, mut align) = (0u128, 1u128);
        for v in &self.variants {
            let (s, a) = record_layout(v.fields.iter(), d);
            size = size.max(s);
            align = align.max(a);
        }
        (size.div_ceil(align) * align, align)
    }
}

/// Formats types with struct and enum names, for messages.
pub struct TypeDisplay<'a> {
    pub ty: &'a Type,
    pub defs: Defs<'a>,
}

impl fmt::Display for TypeDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&type_name(self.ty, self.defs, Form::Shown))
    }
}

/// How `type_name` writes a type (milestone U).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// For messages, hover, klc doc and DWARF type names: `Pair<i64, str>`,
    /// `*const Stack<i64>`, `fn(i64) -> i64`.
    Shown,
    /// For symbols and DWARF function names: no spaces, so tools that
    /// split on white space take a name whole: a space after `const`,
    /// `raw` or `box` written `:` (those words can't be names, so the form
    /// stays one-to-one), `, ` as `,`, ` -> ` as `->`: `Pair<i64,str>`,
    /// `*const:i64`, `fn(i64)->i64`.
    Symbol,
    /// `Symbol` with klc's internal libraries' types as they are keyed
    /// (`$iter.Take<Range<i64>>`, not `iter.Take<..>`): one-to-one where
    /// `Symbol` isn't (a program's own `iter.kl` beside lib/iter.kl, the
    /// tools review's MAJOR 1), for a symbol that would otherwise collide
    /// (mono.rs `unique_symbols`).
    Linkage,
}

/// A type's name, in either form: the one function every name of an
/// instance comes from (milestone U, plan §23.6). An instance's name is
/// made from its template and arguments, never parsed back.
pub fn type_name(t: &Type, d: Defs, form: Form) -> String {
    let mut out = String::new();
    write_type(&mut out, t, d, form);
    out
}

fn write_type(out: &mut String, t: &Type, d: Defs, form: Form) {
    use std::fmt::Write;
    let sym = form != Form::Shown;
    // A word before a type: `const `, or `const:` in a symbol.
    let word = |w: &str| if sym { format!("{w}:") } else { format!("{w} ") };
    match t {
        Type::Int(i) => out.push_str(i.name()),
        Type::F64 => out.push_str("f64"),
        Type::Bool => out.push_str("bool"),
        Type::Str => out.push_str("str"),
        Type::String => out.push_str("String"),
        Type::Unit => out.push_str("()"),
        Type::Never => out.push('!'),
        Type::Error => out.push_str("{error}"),
        Type::Formatter => out.push_str("Formatter"),
        Type::Param(p) => out.push_str(d.params.get(*p).map_or("{param}", |p| p.name.as_str())),
        Type::Array(e, n) => {
            let _ = write!(out, "[{n}]");
            write_type(out, e, d, form);
        }
        Type::Slice(e, v) => {
            out.push_str(&match v {
                View::Mut => "[]".to_string(),
                View::Const => format!("[]{}", word("const")),
                View::Own => format!("{}[]", word("box")),
                View::Raw => format!("[]{}", word("raw")),
            });
            write_type(out, e, d, form);
        }
        Type::Ptr(e, v) => {
            out.push_str(&match v {
                View::Mut => "*".to_string(),
                View::Const => format!("*{}", word("const")),
                View::Own => word("box"),
                View::Raw => format!("*{}", word("raw")),
            });
            write_type(out, e, d, form);
        }
        Type::Dyn(e) => {
            out.push_str("[dyn]");
            write_type(out, e, d, form);
        }
        // A trait object (milestone Y): `box dyn Shape`, `*const dyn
        // Iterator<Item = i64>`, `box dyn Fn(i64) -> bool`.
        Type::DynPtr(dt, v) => {
            out.push_str(&match v {
                View::Mut => "*".to_string(),
                View::Const => format!("*{}", word("const")),
                View::Own => word("box"),
                View::Raw => format!("*{}", word("raw")),
            });
            write_dyn(out, dt, d, form);
        }
        Type::Erased(dt) => write_dyn(out, dt, d, form),
        Type::Fn(ps, r) => {
            out.push_str("fn(");
            for (i, p) in ps.iter().enumerate() {
                if i > 0 {
                    out.push_str(if sym { "," } else { ", " });
                }
                write_type(out, p, d, form);
            }
            out.push(')');
            if **r != Type::Unit {
                out.push_str(if sym { "->" } else { " -> " });
                write_type(out, r, d, form);
            }
        }
        // (`get`: the language server may show a type from a table it
        // hasn't refreshed yet; an instance being made isn't set yet.)
        // A closure (milestone J, plan §30.4.1): `{closure@main.kl:12:15}`;
        // in a symbol's form an instance's type arguments follow.
        Type::Struct(id) if d.structs.get(*id).is_some_and(|s| s.closure.is_some() || s.inst.as_ref().is_some_and(|(tm, _)| d.structs.get(*tm).is_some_and(|t| t.closure.is_some()))) => {
            let (c, args) = closure_of(*id, &d).unwrap();
            out.push_str(&c.shown);
            let own = d.structs[*id].inst.is_none();
            if sym && !own && !args.is_empty() {
                write_inst(out, "", &args, d, form);
            }
        }
        Type::Struct(id) => match d.structs.get(*id) {
            // `Range<T>` (milestone Q2), of a type parameter too.
            Some(s) if s.generic.is_some() => {
                let (b, t) = s.generic.as_ref().unwrap();
                write_inst(out, b.name(), std::slice::from_ref(t), d, form);
            }
            // A template (M2 of U's review) is written with its own
            // parameters, as its fields name it: `Tree<T>`.
            Some(s) if !sym && s.inst.is_none() && !s.params.is_empty() => {
                let ps: Vec<Type> = s.params.iter().map(|&p| Type::Param(p)).collect();
                write_inst(out, &s.name, &ps, d, form);
            }
            // A tuple of trait objects (milestone Y, the built review's
            // core MINOR 1): its elements written with the traits' table
            // (the stored name was made without it).
            Some(s) if !sym && s.tuple && s.name.contains("dyn ?") => {
                out.push('(');
                for (i, (_, f)) in s.fields.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    write_type(out, f, d, form);
                }
                out.push_str(if s.fields.len() == 1 { ",)" } else { ")" });
            }
            Some(s) if !sym => out.push_str(lib_name(&s.name)),
            Some(s) if s.tuple => {
                out.push('(');
                for (i, (_, f)) in s.fields.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_type(out, f, d, form);
                }
                out.push_str(if s.fields.len() == 1 { ",)" } else { ")" });
            }
            Some(s) => match &s.inst {
                Some((tm, args)) => write_inst(out, sym_name(&d.structs[*tm].name, form), args, d, form),
                None => out.push_str(sym_name(&s.name, form)),
            },
            None => match d.structs.reserved.borrow().get(id) {
                Some((tm, args)) => write_inst(out, &d.structs[*tm].name, args, d, form),
                None => out.push_str("{struct}"),
            },
        },
        Type::Enum(id) | Type::Tagged(id) => match d.enums.get(*id) {
            // An `Option` or `Result` of a trait object (milestone Y): its
            // trait's name from the table (the stored name was made
            // without it).
            Some(e) if !sym && e.generic.as_ref().is_some_and(|(_, a)| a.iter().any(|x| type_name(x, Defs { traits: no_traits(), ..d }, form).contains("dyn ?"))) => {
                let (b, args) = e.generic.as_ref().unwrap();
                write_inst(out, b.name(), args, d, form);
            }
            Some(e) if !sym && e.generic.is_none() && e.inst.is_none() && !e.params.is_empty() => {
                let ps: Vec<Type> = e.params.iter().map(|&p| Type::Param(p)).collect();
                write_inst(out, &e.name, &ps, d, form);
            }
            Some(e) if !sym => out.push_str(&e.name),
            Some(e) => match (&e.generic, &e.inst) {
                (Some((b, args)), _) => write_inst(out, b.name(), args, d, form),
                (_, Some((tm, args))) => write_inst(out, &d.enums[*tm].name, args, d, form),
                _ => out.push_str(&e.name),
            },
            None => match d.enums.reserved.borrow().get(id) {
                Some((tm, args)) => write_inst(out, &d.enums[*tm].name, args, d, form),
                None => out.push_str("{enum}"),
            },
        },
    }
}

/// `dyn Trait<A, Name = T>` (milestone Y), the `Fn` traits in their sugar.
fn write_dyn(out: &mut String, dt: &DynTrait, d: Defs, form: Form) {
    let sym = form != Form::Shown;
    out.push_str(if sym { "dyn:" } else { "dyn " });
    let t = dt.inst.trait_;
    let name = match (form, d.traits.defs.get(t.0)) {
        (Form::Linkage, Some(td)) => td.name.clone(),
        _ => d.traits.name(t),
    };
    out.push_str(&name);
    let l = &d.traits.lang;
    let (comma, arrow, eq) = if sym { (",", "->", "=") } else { (", ", " -> ", " = ") };
    if l.fn_kind(t).is_some() {
        out.push('(');
        if let Some(ps) = dt.inst.args.first().and_then(|a| fn_args(a, &d)) {
            for (i, p) in ps.iter().enumerate() {
                if i > 0 {
                    out.push_str(comma);
                }
                write_type(out, p, d, form);
            }
        }
        out.push(')');
        let ret = std::iter::once(&dt.inst).chain(dt.supers.iter()).find(|i| Some(i.trait_) == l.fn_once).and_then(|i| i.bindings.first()).map(|(_, r)| r);
        if let Some(r) = ret
            && *r != Type::Unit
        {
            out.push_str(arrow);
            write_type(out, r, d, form);
        }
        return;
    }
    let mut parts: Vec<String> = dt.inst.args.iter().map(|a| type_name(a, d, form)).collect();
    for i in std::iter::once(&dt.inst).chain(dt.supers.iter()) {
        for (a, ty) in &i.bindings {
            let an = d.traits.defs.get(i.trait_.0).and_then(|td| td.assoc.get(*a)).map_or("?", |x| x.name.as_str());
            parts.push(format!("{an}{eq}{}", type_name(ty, d, form)));
        }
    }
    if !parts.is_empty() {
        out.push('<');
        out.push_str(&parts.join(comma));
        out.push('>');
    }
}

/// A struct's name as shown: milestone I's libraries' (`$num.X`) as their
/// modules are written (`num.X`). (W's `$cmp` keeps its spelling: the
/// symbols of programs before I don't change.)
fn lib_name(n: &str) -> &str {
    n.strip_prefix('$').filter(|r| r.starts_with("num.") || r.starts_with("ops.") || r.starts_with("iter.")).unwrap_or(n)
}

/// A struct's name in a symbol: `lib_name`'s, or its key in `Linkage`.
fn sym_name(n: &str, form: Form) -> &str {
    if form == Form::Linkage { n } else { lib_name(n) }
}

/// `Name<A, B>` (`Name<A,B>` in a symbol).
fn write_inst(out: &mut String, name: &str, args: &[Type], d: Defs, form: Form) {
    out.push_str(name);
    out.push('<');
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            out.push_str(if form != Form::Shown { "," } else { ", " });
        }
        write_type(out, a, d, form);
    }
    out.push('>');
}

/// Does `t` hold a type parameter anywhere (milestone U): is it one, or
/// made of one, or a template or abstract instance?
pub fn has_param(t: &Type, d: &Defs) -> bool {
    match t {
        Type::Param(_) => true,
        Type::DynPtr(dt, _) | Type::Erased(dt) => dt.types().any(|x| has_param(x, d)),
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => has_param(e, d),
        Type::Fn(ps, r) => ps.iter().any(|p| has_param(p, d)) || has_param(r, d),
        Type::Struct(id) => match d.structs.get(*id) {
            Some(s) if s.tuple => s.fields.iter().any(|(_, f)| has_param(f, d)),
            Some(s) if s.generic.is_some() => has_param(&s.generic.as_ref().unwrap().1, d),
            Some(s) => !s.params.is_empty() || s.inst.as_ref().is_some_and(|(_, a)| a.iter().any(|x| has_param(x, d))),
            None => d.structs.reserved.borrow().get(id).is_some_and(|(_, a)| a.iter().any(|x| has_param(x, d))),
        },
        Type::Enum(id) | Type::Tagged(id) => match d.enums.get(*id) {
            Some(e) => {
                !e.params.is_empty()
                    || e.inst.as_ref().is_some_and(|(_, a)| a.iter().any(|x| has_param(x, d)))
                    || e.generic.as_ref().is_some_and(|(_, a)| a.iter().any(|x| has_param(x, d)))
            }
            None => d.enums.reserved.borrow().get(id).is_some_and(|(_, a)| a.iter().any(|x| has_param(x, d))),
        },
        _ => false,
    }
}

/// The type parameters occurring in `t` (at any depth), in order.
pub fn params_in(t: &Type, d: &Defs, out: &mut Vec<ParamId>) {
    match t {
        Type::Param(p) => {
            if !out.contains(p) {
                out.push(*p);
            }
        }
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => params_in(e, d, out),
        Type::Fn(ps, r) => {
            ps.iter().for_each(|x| params_in(x, d, out));
            params_in(r, d, out);
        }
        Type::DynPtr(dt, _) | Type::Erased(dt) => dt.types().for_each(|x| params_in(x, d, out)),
        Type::Struct(id) if d.structs[*id].tuple || d.structs[*id].generic.is_some() => d.structs[*id].fields.iter().for_each(|(_, f)| params_in(f, d, out)),
        Type::Tagged(id) if d.enums[*id].generic.is_some() => d.enums[*id].generic.as_ref().unwrap().1.iter().for_each(|a| params_in(a, d, out)),
        _ => {
            if let Some((_, _, args)) = generic_parts(t, d) {
                args.iter().for_each(|a| params_in(a, d, out));
            }
        }
    }
}

/// The template and type arguments of a struct or enum type (milestone
/// U): an instance's, or a template's own parameters for the template;
/// None for any other type.
pub fn generic_parts(t: &Type, d: &Defs) -> Option<(bool, usize, Vec<Type>)> {
    match t {
        Type::Struct(id) => {
            let s = d.structs.get(*id)?;
            match &s.inst {
                Some((tm, a)) => Some((false, *tm, a.clone())),
                None if !s.params.is_empty() => Some((false, *id, s.params.iter().map(|p| Type::Param(*p)).collect())),
                None => None,
            }
        }
        Type::Enum(id) | Type::Tagged(id) => {
            let e = d.enums.get(*id)?;
            match &e.inst {
                Some((tm, a)) => Some((true, *tm, a.clone())),
                None if !e.params.is_empty() => Some((true, *id, e.params.iter().map(|p| Type::Param(*p)).collect())),
                None => None,
            }
        }
        _ => None,
    }
}

/// `t` with each type parameter `p` of `map` replaced by its type
/// (milestone U): through every type made of it, re-making the instances,
/// tuples and `Option`s/`Result`s it holds with substituted arguments.
pub fn subst(t: &Type, map: &[(ParamId, Type)], d: Defs) -> Type {
    if map.is_empty() || !has_param(t, &d) {
        return t.clone();
    }
    let s = |x: &Type| subst(x, map, d);
    match t {
        Type::Param(p) => match map.iter().find(|(q, _)| q == p) {
            Some((_, x)) => x.clone(),
            // A projection parameter (milestone I, plan §28.3.2): the
            // projection of its owner, substituted, normalized again.
            None => match d.params.get(*p).and_then(|pd| pd.proj.as_ref()) {
                Some((owner, inst, a)) => {
                    let o2 = s(owner);
                    let i2 = inst.subst(map, d);
                    if o2 == *owner && i2 == *inst {
                        return t.clone();
                    }
                    crate::gtraits::project(&o2, &i2, *a, d).unwrap_or(Type::Error)
                }
                None => t.clone(),
            },
        },
        Type::Array(e, n) => Type::Array(Box::new(s(e)), *n),
        Type::Slice(e, v) => Type::Slice(Box::new(s(e)), *v),
        Type::Ptr(e, v) => Type::Ptr(Box::new(s(e)), *v),
        Type::Dyn(e) => Type::Dyn(Box::new(s(e))),
        Type::Fn(ps, r) => Type::Fn(ps.iter().map(s).collect(), Box::new(s(r))),
        Type::DynPtr(dt, v) => Type::DynPtr(Box::new(dt.map(&mut |x| s(x))), *v),
        Type::Erased(dt) => Type::Erased(Box::new(dt.map(&mut |x| s(x)))),
        Type::Struct(id) if d.structs[*id].tuple => {
            let elems: Vec<Type> = d.structs[*id].fields.iter().map(|(_, f)| s(f)).collect();
            Type::Struct(d.structs.tuple(elems, d.enums, d.params))
        }
        Type::Struct(id) if d.structs[*id].generic.is_some() => {
            let (b, a) = d.structs[*id].generic.clone().unwrap();
            Type::Struct(d.structs.range(b, s(&a)))
        }
        Type::Tagged(id) if d.enums[*id].generic.is_some() => {
            let (b, args) = d.enums[*id].generic.clone().unwrap();
            Type::Tagged(d.enums.intern(b, args.iter().map(s).collect(), d.structs, d.params))
        }
        _ => match generic_parts(t, &d) {
            Some((false, tm, args)) => Type::Struct(struct_instance(tm, args.iter().map(s).collect(), d)),
            Some((true, tm, args)) => {
                let id = enum_instance(tm, args.iter().map(s).collect(), d);
                d.enums[tm].ty(id)
            }
            None => t.clone(),
        },
    }
}

/// The instance `tmpl<args>` of a generic struct (milestone U): the same
/// id for the same arguments, and the template itself for its own
/// parameters. Its fields are the template's, substituted (later, while
/// the templates' fields aren't all known: `Structs::deferred`).
pub fn struct_instance(tmpl: StructId, args: Vec<Type>, d: Defs) -> StructId {
    let t = &d.structs[tmpl];
    if args.len() == t.params.len() && args.iter().zip(&t.params).all(|(a, p)| *a == Type::Param(*p)) {
        return tmpl;
    }
    let key = (tmpl, args);
    if let Some(&id) = d.structs.insts.borrow().get(&key) {
        return id;
    }
    let (tmpl, args) = key;
    let id = d.structs.seg.reserve();
    d.structs.insts.borrow_mut().insert((tmpl, args.clone()), id);
    d.structs.reserved.borrow_mut().insert(id, (tmpl, args.clone()));
    let name = type_name(&Type::Struct(id), d, Form::Shown);
    let deferred = d.structs.deferred.borrow().is_some();
    let fields = if deferred { Vec::new() } else { struct_inst_fields(tmpl, &args, d) };
    let allow_zero = d.structs[tmpl].allow_zero;
    let views = d.structs[tmpl].views;
    d.structs.seg.set(id, StructDef { inst: Some((tmpl, args)), allow_zero, views, ..StructDef::plain(name, fields) });
    d.structs.reserved.borrow_mut().remove(&id);
    if let Some(v) = d.structs.deferred.borrow_mut().as_mut() {
        v.push(id);
    }
    id
}

/// The fields of the instance `tmpl<args>`: the template's, substituted.
pub fn struct_inst_fields(tmpl: StructId, args: &[Type], d: Defs) -> Vec<(String, Type)> {
    let map: Vec<(ParamId, Type)> = d.structs[tmpl].params.iter().copied().zip(args.iter().cloned()).collect();
    d.structs[tmpl].fields.iter().map(|(n, f)| (n.clone(), subst(f, &map, d))).collect()
}

/// The instance `tmpl<args>` of a generic enum (milestone U), as
/// `struct_instance`: the template's tag, variants and values, with its
/// variants' values substituted.
pub fn enum_instance(tmpl: EnumId, args: Vec<Type>, d: Defs) -> EnumId {
    let t = &d.enums[tmpl];
    if args.len() == t.params.len() && args.iter().zip(&t.params).all(|(a, p)| *a == Type::Param(*p)) {
        return tmpl;
    }
    let key = (tmpl, args);
    if let Some(&id) = d.enums.insts.borrow().get(&key) {
        return id;
    }
    let (tmpl, args) = key;
    let id = d.enums.seg.reserve();
    d.enums.insts.borrow_mut().insert((tmpl, args.clone()), id);
    d.enums.reserved.borrow_mut().insert(id, (tmpl, args.clone()));
    let name = type_name(&Type::Tagged(id), d, Form::Shown);
    let deferred = d.enums.deferred.borrow().is_some();
    let t = &d.enums[tmpl];
    let mut variants: Vec<VariantDef> = t.variants.iter().map(|v| VariantDef { name: v.name.clone(), value: v.value, fields: Vec::new() }).collect();
    if !deferred {
        for (v, fs) in variants.iter_mut().zip(enum_inst_fields(tmpl, &args, d)) {
            v.fields = fs;
        }
    }
    d.enums.seg.set(id, EnumDef { name, tag: t.tag, variants, tagged: t.tagged, generic: None, params: Vec::new(), inst: Some((tmpl, args)), allow_zero: t.allow_zero, views: t.views });
    d.enums.reserved.borrow_mut().remove(&id);
    if let Some(v) = d.enums.deferred.borrow_mut().as_mut() {
        v.push(id);
    }
    id
}

/// The values of each variant of the instance `tmpl<args>`: the
/// template's, substituted.
pub fn enum_inst_fields(tmpl: EnumId, args: &[Type], d: Defs) -> Vec<Vec<Type>> {
    let map: Vec<(ParamId, Type)> = d.enums[tmpl].params.iter().copied().zip(args.iter().cloned()).collect();
    d.enums[tmpl].variants.iter().map(|v| v.fields.iter().map(|f| subst(f, &map, d)).collect()).collect()
}

/// The note for a type that another method's own `where` bounds
/// (milestone I-b, IB13, IB41; the verifications' MAJOR 1 and the second's
/// MINOR 1): a projection `I.A` or a type holding one, `Bx<I.A>`.
/// `wheres` are the methods' own bounds, each (the type, "`Tr.twice`'s
/// `where Self.A: Copy`"). Such a `where` binds only its method, as in
/// Rust; I-a let every method of the trait or `impl` rely on it.
pub fn own_where_note(ty: &Type, d: &Defs, wheres: &[(Type, String)]) -> Option<String> {
    // (A method's own copies of shared parameters, in its body after the
    // check, stand for those: the third verification's MINOR 3.)
    let mut ps = Vec::new();
    params_in(ty, d, &mut ps);
    let back: Vec<(ParamId, Type)> = ps.iter().filter_map(|p| d.params.get(*p).and_then(|pd| pd.copy_of).map(|o| (*p, Type::Param(o)))).collect();
    let ty = &if back.is_empty() { ty.clone() } else { subst(ty, &back, *d) };
    let mut found: Vec<&str> = wheres.iter().filter(|(t, _)| t == ty).map(|(_, s)| s.as_str()).collect();
    found.dedup();
    let (first, them) = match found.len() {
        0 => return None,
        1 => (format!("{} is that method's own", found[0]), "it"),
        n => (format!("{} and {} are those methods' own", found[..n - 1].join(", "), found[n - 1]), "them"),
    };
    // (A projection of a trait's `Self` is bounded in the trait; any other
    // type in the `impl`'s `where`.)
    let shown = type_name(ty, *d, Form::Shown);
    let whole = match ty {
        Type::Param(p) if d.params.get(*p).is_some_and(|pd| pd.proj.is_some()) => {
            let pd = &d.params[*p];
            let root = match pd.of {
                ParamOf::Projection(r) => r,
                _ => *p,
            };
            match d.params.get(root).map(|r| &r.of) {
                Some(ParamOf::Trait(_)) => format!("for every method of the trait, bound the associated type where the trait declares it (`type {}: ...;`)", pd.name.rsplit('.').next().unwrap_or("A")),
                _ => format!("for every method of the `impl`, put it on the `impl` (`impl<...> ... where {shown}: ...`)"),
            }
        }
        _ => format!("for every method, put it on the `impl` (`impl<...> ... where {shown}: ...`)"),
    };
    Some(format!("{first}, as in Rust (Kl before I-b let every method rely on {them}): write the `where` on this method too, or, {whole}"))
}
