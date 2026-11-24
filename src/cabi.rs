//! C interop (milestone F): which Kl types can cross to C, and how each
//! target's C compiler passes them, so that klc's calls of `extern fn`s and
//! the wrappers of `export fn`s match clang exactly.
//!
//! Layout: a Kl struct is laid out as LLVM lays out its `%struct` type
//! under the target's data layout, which is also how clang lays out the C
//! struct with the same fields in the same order (natural alignment, no
//! reordering, tail padding to the alignment): `i8`..`u64` are
//! `int8_t`..`uint64_t`, `bool` is C's `bool` (one byte, 0 or 1), a C-like
//! enum is its tag's integer type, a pointer is a pointer, `[N]T` is
//! `T[N]`. tests/run/ffi_layout checks sizeof and offsetof against clang
//! on every target.
//!
//! Calling convention, what clang does for these types (checked against
//! `clang -S -emit-llvm` on each target; tests/run/ffi_abi exchanges every
//! shape with C):
//! - **Scalars**: an integer narrower than 64 bits is extended by the
//!   producer: `signext`/`zeroext` by its signedness, `bool` `zeroext`
//!   (x86_64 leaves `int` and `unsigned` unextended; KlaussCPU
//!   sign-extends both, as RV64 does). Pointers and 64-bit integers as
//!   they are.
//! - **x86_64 (System V)**: a struct of up to 16 bytes goes in one or two
//!   integer registers (Kl has no floating point, so every eightbyte is of
//!   class INTEGER): as one or two arguments `i8`..`i64` holding its bytes,
//!   and comes back as `iN` or `{ i64, iN }`. If the registers left (six,
//!   less one for an sret pointer) can't hold all of it, the whole struct
//!   goes on the stack (`byval`), as clang decides; a larger struct always
//!   does, and is returned through an `sret` pointer.
//! - **KlaussCPU** (clang/lib/CodeGen/Targets/KlaussCPU.cpp, the same for
//!   Linux and bare metal): a struct of up to 8 bytes is one `iN` (N its
//!   size in bits), up to 16 bytes `[2 x i64]`, in registers or stack
//!   slots whatever is left; a larger one is passed as a pointer to a copy
//!   the caller makes (the callee may change it) and returned through an
//!   `sret` pointer.

use crate::target::Target;
use crate::types::{size_align, Defs, Type, TypeDisplay, View};

/// How one parameter is passed.
#[derive(Clone, Debug, PartialEq)]
pub enum Pass {
    /// A scalar: its LLVM type and extension attribute ("", "signext" or
    /// "zeroext").
    Scalar(String, &'static str),
    /// A struct in registers: its bytes as these LLVM types at these
    /// offsets, each part an argument of its own (x86_64's two eightbytes)
    /// or one argument (KlaussCPU's `iN` or `[2 x i64]`).
    Direct(Vec<(String, u64)>),
    /// A pointer to a copy: x86_64's `byval` with this alignment (the
    /// callee gets a copy on the stack), or KlaussCPU's plain pointer
    /// (None) to the caller's copy, which the callee may change.
    Indirect(Option<u64>),
}

/// How the result comes back.
#[derive(Clone, Debug, PartialEq)]
pub enum Ret {
    Void,
    Scalar(String, &'static str),
    /// In registers: one part is that type; two make the literal struct
    /// `{ A, B }`.
    Direct(Vec<(String, u64)>),
    /// Written through a hidden first parameter, `sret`.
    Sret,
}

/// A C function's signature as the target passes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sig {
    pub params: Vec<Pass>,
    pub ret: Ret,
}

/// The LLVM type of a scalar that can cross to C.
pub fn scalar_ll(t: &Type, d: &Defs) -> String {
    match t {
        Type::Int(i) => format!("i{}", i.bits()),
        Type::Bool => "i1".into(),
        Type::Enum(id) => format!("i{}", d.enums[*id].tag.bits()),
        _ => "ptr".into(),
    }
}

/// The extension attribute of a scalar of type `t` on `target`.
fn ext(target: Target, t: &Type, d: &Defs) -> &'static str {
    let int = match t {
        Type::Bool => return "zeroext",
        Type::Int(i) => *i,
        Type::Enum(id) => d.enums[*id].tag,
        _ => return "",
    };
    match int.bits() {
        64 => "",
        32 if target == Target::X86_64Linux => "",
        32 => "signext",
        _ if int.signed() => "signext",
        _ => "zeroext",
    }
}

/// The bytes of an aggregate of `size` bytes (at most 16) in registers.
fn direct_parts(target: Target, size: u64, align: u64) -> Vec<(String, u64)> {
    match target {
        Target::X86_64Linux => {
            let mut v = vec![(format!("i{}", size.min(8) * 8), 0)];
            if size > 8 {
                v.push((format!("i{}", (size - 8) * 8), 8));
            }
            v
        }
        _ if size <= 8 => vec![(format!("i{}", size * 8), 0)],
        // Kl has no 16-byte-aligned type, so never clang's i128.
        _ => {
            debug_assert!(align <= 8);
            vec![("[2 x i64]".into(), 0)]
        }
    }
}

/// Classify a signature whose types `problem` accepted.
pub fn classify(target: Target, params: &[Type], ret: &Type, d: &Defs) -> Sig {
    let x86 = target == Target::X86_64Linux;
    let ret = match ret {
        Type::Unit | Type::Never => Ret::Void,
        Type::Struct(_) => {
            let (size, align) = size_align(ret, d);
            if size <= 16 { Ret::Direct(direct_parts(target, size as u64, align as u64)) } else { Ret::Sret }
        }
        t => Ret::Scalar(scalar_ll(t, d), ext(target, t, d)),
    };
    // x86_64: the integer registers left for arguments.
    let mut free: u64 = if ret == Ret::Sret { 5 } else { 6 };
    let mut out = Vec::new();
    for p in params {
        out.push(match p {
            Type::Struct(_) => {
                let (size, align) = size_align(p, d);
                let (size, align) = (size as u64, align as u64);
                if size > 16 {
                    Pass::Indirect(if x86 { Some(align.max(8)) } else { None })
                } else {
                    let parts = direct_parts(target, size, align);
                    let need = parts.len() as u64;
                    if x86 && need > free {
                        // Not all of it fits in the registers left: all of
                        // it goes on the stack.
                        Pass::Indirect(Some(align.max(8)))
                    } else {
                        free = free.saturating_sub(need);
                        Pass::Direct(parts)
                    }
                }
            }
            t => {
                free = free.saturating_sub(1);
                Pass::Scalar(scalar_ll(t, d), ext(target, t, d))
            }
        });
    }
    Sig { params: out, ret }
}

/// Where a type appears in a C function's signature.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pos {
    Param,
    Result,
    /// What a `*T` or `*const T` points to, or a struct's field: memory C
    /// reads, so it must have C's layout.
    Memory,
}

/// Why a value of type `t` (at `pos`) can't cross to C, and what to use
/// instead; None when it can.
pub fn problem(t: &Type, pos: Pos, d: &Defs) -> Option<(String, String)> {
    problem_in(t, pos, d, &mut Vec::new())
}

fn problem_in(t: &Type, pos: Pos, d: &Defs, seen: &mut Vec<usize>) -> Option<(String, String)> {
    let show = |t: &Type| TypeDisplay { ty: t, defs: *d }.to_string();
    let no = |why: String, help: &str| Some((why, help.to_string()));
    match t {
        Type::Int(_) | Type::Bool | Type::Enum(_) | Type::Error | Type::Never => None,
        Type::Unit if pos == Pos::Result => None,
        Type::Unit => no("() has no C type".into(), "leave it out"),
        // A raw pointer is opaque to C: whatever it points to.
        Type::Ptr(_, View::Raw) => None,
        Type::Ptr(e, View::Mut | View::Const) => problem_in(e, Pos::Memory, d, seen)
            .map(|(why, help)| (format!("C would read what it points to, and {why}"), format!("{help}; or pass a raw pointer (`*raw {}`), which C sees as an opaque pointer", show(e)))),
        Type::Ptr(_, View::Own) => no(
            format!("a box ({}) can't cross to C: C doesn't follow Kl's ownership", show(t)),
            "pass a view of what it holds (`*T`, which a box lends), or a raw pointer (`b as *raw T`)",
        ),
        Type::Str if pos == Pos::Result => no(
            "a str has no C type: it is a pointer and a length, and isn't NUL-terminated".into(),
            "for a C string use `*raw u8` (C's `char *`): `unsafe { c.str(p as *const u8) }` views one C gives, and `c.string(s)` makes one for C (`use c;`)",
        ),
        Type::Str => no(
            "a str has no C type: it is a pointer and a length, and isn't NUL-terminated".into(),
            "for a C string use `*const u8`: `let cs = c.string(s);` makes a NUL-terminated copy and `c.ptr(cs)` its pointer (`use c;`); or a pointer and a length",
        ),
        Type::Slice(_, View::Own) => no(
            format!("a box ({}) can't cross to C: C doesn't follow Kl's ownership", show(t)),
            "use a pointer to its first element (`&b[0]`, a view) and its length; or a raw pointer",
        ),
        Type::Slice(e, _) => no(
            format!("a slice ({}) has no C type: it is a pointer and a length", show(t)),
            &format!("pass a pointer to the first element and the length (`p: *const {}, n: u64`, called with `&xs[0], xs.len as u64`)", show(e)),
        ),
        Type::String => no(
            "a String can't cross to C: it is an owner, and its text isn't NUL-terminated".into(),
            "pass a C string: `c.string(s)` makes a NUL-terminated copy (`use c;`); or a pointer to its bytes and its length (`&s[0]`, `s.len`)",
        ),
        Type::Dyn(_) => no(
            format!("an owner ({}) can't cross to C: C doesn't follow Kl's ownership", show(t)),
            "pass a pointer to its elements and their number (`&xs[0]`, `xs.len as u64`)",
        ),
        // `Option<T>` and `Result<T, E>` (milestone O).
        Type::Tagged(id) if d.enums[*id].generic.is_some() => {
            let is_option = d.enums[*id].name.starts_with("Option<");
            no(
                format!("{} can't cross to C: Kl's `Option` and `Result` have no C layout", show(t)),
                if is_option {
                    "pass the value and a separate bool (or a C-like enum) saying whether it is there, or a raw pointer that is null for `None` (`*raw T`)"
                } else {
                    "return the value through a pointer parameter and an error code as the result (an integer or a C-like enum), as C functions do"
                },
            )
        }
        Type::Tagged(_) => no(
            format!("the enum {} holds values (a tagged union), which has no C layout", show(t)),
            "use a C-like enum (variants without values), or a struct",
        ),
        Type::Fn(..) => no(
            format!("a Kl function value ({}) can't cross to C: Kl functions don't use C's calling convention", show(t)),
            "C can call a Kl function declared `export fn` by its name",
        ),
        Type::Array(e, _) if pos == Pos::Memory => problem_in(e, Pos::Memory, d, seen).map(|(why, help)| (format!("its elements can't cross: {why}"), help)),
        Type::Array(..) if pos == Pos::Result => no(
            format!("C returns no array ({}) by value", show(t)),
            "return a struct that holds the array, or fill an array C is given a pointer to",
        ),
        Type::Array(e, _) => no(
            format!("C passes no array ({}) by value", show(t)),
            &format!("pass a pointer: `*{}` to the whole array, or `*{}` to its first element", show(t), show(e)),
        ),
        // A tuple (milestone Q).
        Type::Struct(id) if d.structs[*id].tuple => no(
            format!("a tuple ({}) can't cross to C: Kl's tuples have no C layout", show(t)),
            "declare a struct with the same fields (C sees a struct), or pass the values one by one",
        ),
        // Milestone H: a packed or `#[repr(align(N))]` struct has C's
        // layout in memory, but C's calling conventions treat such structs
        // specially, which klc doesn't follow: pass a pointer.
        Type::Struct(_) if pos != Pos::Memory && crate::types::has_repr(t, d) => no(
            format!("{} is (or holds) a `#[repr(packed)]` or `#[repr(align(N))]` struct, which klc passes to C only through a pointer", show(t)),
            &format!("pass a pointer (`*{0}` or `*const {0}`): C sees the same layout", show(t)),
        ),
        Type::Struct(id) => {
            if seen.contains(id) {
                return None;
            }
            let def = &d.structs[*id];
            if size_align(t, d).0 == 0 {
                return no(format!("struct `{}` has size 0, which no C struct has", def.name), "give it a field, or leave it out");
            }
            seen.push(*id);
            for (n, ft) in &def.fields {
                if let Some((why, help)) = problem_in(ft, Pos::Memory, d, seen) {
                    seen.pop();
                    return Some((format!("struct `{}` has no C layout: its field `{n}` is {}, and {why}", def.name, show(ft)), help));
                }
            }
            seen.pop();
            None
        }
    }
}

/// The C names klc's own code uses (the runtime, runtime/klrt.c, and the
/// IR's declarations): an `extern fn` or `export fn` of one of them would
/// clash with klc's.
pub fn reserved(name: &str) -> bool {
    if matches!(name, "main" | "memcmp") {
        return true;
    }
    if !name.starts_with("kl_") {
        return false;
    }
    if name.starts_with("kl_irq_") || name == "kl_every_body" {
        return true;
    }
    // Any `kl_` name of the runtime's, as a whole word.
    let b = crate::driver::KLRT_C.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    crate::driver::KLRT_C.match_indices(name).any(|(i, _)| (i == 0 || !word(b[i - 1])) && b.get(i + name.len()).is_none_or(|&c| !word(c)))
}

/// The C library's names that klc's runtime calls (the undefined symbols
/// of runtime/klrt.c's object in every configuration: hosted, Linux,
/// checked, bare metal), and the ones LLVM itself calls for memory copies:
/// an `export fn` of one of these would take the C library's place, and
/// the runtime's calls would reach the Kl function. (Declaring one as an
/// `extern fn` is fine.) tests/suite.rs `runtime_symbols_reserved` checks
/// the list against klrt.c's objects.
pub const RUNTIME_LIBC: &[&str] = &[
    "atexit", "calloc", "clock_gettime", "__errno_location", "_exit", "exit", "fflush", "fputc", "free", "fwrite", "getenv",
    "getrlimit", "ioctl", "malloc", "memcpy", "memmove", "memset", "memcmp", "nanosleep", "open", "realloc", "setitimer",
    "sigaction", "sigaddset", "sigdelset", "sigemptyset", "sigismember", "sigprocmask", "sigsuspend", "snprintf",
    "stderr", "stdout", "strcmp", "strcspn", "strerror", "strlen", "strncmp", "strtoull", "write", "__heap_end", "_stack_top",
];

/// Do two Kl types mean the same C type, as far as calling it goes (a C
/// function declared twice)? Its calls then pass the same values the same
/// way. A raw pointer is any pointer (C sees an opaque `void *`); other
/// pointers of any kind to one type are one; a C-like enum is its tag's
/// integer; 64-bit integers of either signedness are one (no extension).
pub fn same_c_type(a: &Type, b: &Type, d: &Defs) -> bool {
    let int = |t: &Type| match t {
        Type::Int(i) => Some(*i),
        Type::Enum(id) => Some(d.enums[*id].tag),
        _ => None,
    };
    match (a, b) {
        (Type::Ptr(_, View::Raw), Type::Ptr(..)) | (Type::Ptr(..), Type::Ptr(_, View::Raw)) => true,
        (Type::Ptr(x, _), Type::Ptr(y, _)) => same_c_type(x, y, d),
        (Type::Array(x, n), Type::Array(y, m)) => n == m && same_c_type(x, y, d),
        _ => match (int(a), int(b)) {
            (Some(x), Some(y)) => x.bits() == y.bits() && (x.signed() == y.signed() || x.bits() == 64),
            _ => a == b,
        },
    }
}
