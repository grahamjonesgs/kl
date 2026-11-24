//! f64's methods (milestone N): `H::FloatOp`.
//!
//! The ones IEEE 754 defines exactly are LLVM's intrinsics (`sqrt`,
//! `floor`, `ceil`, `trunc`, `round`, `fabs`, `copysign`), which become an
//! instruction on the PC and the C library's function on KlaussCPU: correct
//! rounding gives the same bits everywhere. `min`, `max`, `clamp`, `signum`
//! and `powi` are written out here, so that every target computes them the
//! same way (`powi` as compiler-rt's `__powidf2` does, in a function
//! generated once, `@kl.f64.powi`). The transcendental ones (`sin`, `pow`,
//! `ln`, ...) call the C library's libm: glibc, musl and picolibc may differ
//! in the last bit, and so may -O0 and -O2 on one target (LLVM folds a call
//! on constants with the host's libm).

use super::*;

/// The constant of an f64, in LLVM's exact form.
fn c(x: f64) -> String {
    const_f64(x.to_bits())
}

impl Module<'_> {
    /// Declare LLVM's `llvm.NAME.f64` with `n` f64 operands.
    fn need_intrinsic(&mut self, name: &str, n: usize) -> String {
        let f = format!("@llvm.{name}.f64");
        self.need_decl_owned(format!("declare double {f}({})", vec!["double"; n].join(", ")));
        f
    }

    /// `@kl.f64.powi(double a, i32 b)`: compiler-rt's `__powidf2`, so that
    /// the result doesn't depend on how a target's LLVM expands `powi`.
    fn powi_fn(&mut self) -> &'static str {
        const NAME: &str = "@kl.f64.powi";
        if self.powi_done {
            return NAME;
        }
        self.powi_done = true;
        let _ = write!(
            self.helpers,
            "define internal double {NAME}(double %a, i32 %b) {{
entry:
  br label %loop
loop:
  %x = phi double [ %a, %entry ], [ %x2, %next ]
  %n = phi i32 [ %b, %entry ], [ %n2, %next ]
  %r = phi double [ 1.0, %entry ], [ %r2, %next ]
  %odd = and i32 %n, 1
  %isodd = icmp ne i32 %odd, 0
  %rx = fmul double %r, %x
  %r2 = select i1 %isodd, double %rx, double %r
  %n2 = sdiv i32 %n, 2
  %done = icmp eq i32 %n2, 0
  br i1 %done, label %end, label %next
next:
  %x2 = fmul double %x, %x
  br label %loop
end:
  %neg = icmp slt i32 %b, 0
  %inv = fdiv double 1.0, %r2
  %res = select i1 %neg, double %inv, double %r2
  ret double %res
}}

"
        );
        NAME
    }
}

impl<'a> FnLower<'a, '_> {
    /// An f64 method's value: the receiver and any more values are
    /// evaluated first, in order.
    pub(super) fn float_op(&mut self, op: hir::FloatOp, args: &'a [hir::Expr], span: Span) -> Val {
        use hir::FloatOp as F;
        let mut v = Vec::new();
        for a in args {
            let x = self.expr(a);
            if self.terminated {
                return Val::None;
            }
            v.push(x.s());
        }
        let x = v[0].clone();
        let call1 = |s: &mut Self, name: &str, x: &str| {
            let f = s.m.need_intrinsic(name, 1);
            s.val(format!("call double {f}(double {x})"))
        };
        let r = match op {
            F::Abs => call1(self, "fabs", &x),
            F::Sqrt => call1(self, "sqrt", &x),
            F::Floor => call1(self, "floor", &x),
            F::Ceil => call1(self, "ceil", &x),
            F::Round => call1(self, "round", &x),
            F::Trunc => call1(self, "trunc", &x),
            // Rust's: x - x.trunc() (NaN and the infinities give NaN).
            F::Fract => {
                let t = call1(self, "trunc", &x);
                self.val(format!("fsub double {x}, {t}"))
            }
            F::Min | F::Max => self.min_max(op == F::Min, &x, &v[1]),
            F::Clamp => {
                let (lo, hi) = (&v[1], &v[2]);
                // Rust panics unless min <= max (so neither is NaN).
                let ok = self.val(format!("fcmp ole double {lo}, {hi}"));
                let (good, bad) = (self.new_label("clamp.ok"), self.new_label("clamp.bad"));
                self.cond_br(&ok, &good, &bad);
                self.start(&bad);
                let msg: &[u8] = b"clamp: min > max, or either was NaN";
                let mp = self.m.bytes(msg);
                let loc = self.m.loc(span);
                self.panic_call(format!("call void @kl_panic(ptr {mp}, i64 {}, ptr {loc})", msg.len()));
                self.start(&good);
                let below = self.val(format!("fcmp olt double {x}, {lo}"));
                let a = self.val(format!("select i1 {below}, double {lo}, double {x}"));
                let above = self.val(format!("fcmp ogt double {a}, {hi}"));
                self.val(format!("select i1 {above}, double {hi}, double {a}"))
            }
            F::Powi => {
                let f = self.m.powi_fn();
                self.val(format!("call double {f}(double {x}, i32 {})", v[1]))
            }
            F::IsNan => self.val(format!("fcmp uno double {x}, {x}")),
            F::IsFinite | F::IsInfinite => {
                let a = call1(self, "fabs", &x);
                let pred = if op == F::IsFinite { "olt" } else { "oeq" };
                self.val(format!("fcmp {pred} double {a}, {}", c(f64::INFINITY)))
            }
            F::IsSignNegative | F::IsSignPositive => {
                let b = self.val(format!("bitcast double {x} to i64"));
                let pred = if op == F::IsSignNegative { "slt" } else { "sge" };
                self.val(format!("icmp {pred} i64 {b}, 0"))
            }
            // Rust's: NaN for a NaN, else 1.0 with x's sign (so -1.0 for
            // -0.0).
            F::Signum => {
                let f = self.m.need_intrinsic("copysign", 2);
                let one = self.val(format!("call double {f}(double {}, double {x})", c(1.0)));
                let nan = self.val(format!("fcmp uno double {x}, {x}"));
                self.val(format!("select i1 {nan}, double {}, double {one}", c(f64::NAN)))
            }
            F::Copysign => {
                let f = self.m.need_intrinsic("copysign", 2);
                self.val(format!("call double {f}(double {x}, double {})", v[1]))
            }
            // Rust's constants: 180/π and π/180, each correctly rounded.
            F::ToDegrees => self.val(format!("fmul double {x}, {}", c(180.0 / std::f64::consts::PI))),
            F::ToRadians => self.val(format!("fmul double {x}, {}", c(std::f64::consts::PI / 180.0))),
            F::ToBits => self.val(format!("bitcast double {x} to i64")),
            F::FromBits => self.val(format!("bitcast i64 {x} to double")),
            _ => {
                let name = op.libm().expect("a libm function");
                let params = vec!["double"; v.len()].join(", ");
                self.m.need_decl_owned(format!("declare double @{name}({params}) #0"));
                let ops: Vec<String> = v.iter().map(|a| format!("double {a}")).collect();
                self.val(format!("call double @{name}({})", ops.join(", ")))
            }
        };
        Val::S(r)
    }

    /// Rust's `min` and `max`: a NaN gives the other value; of two equal
    /// values, `min` the one with the sign bit if either has it (`-0.0`),
    /// `max` the other, so that every target gives the same bits.
    fn min_max(&mut self, min: bool, a: &str, b: &str) -> String {
        let ai = self.val(format!("bitcast double {a} to i64"));
        let bi = self.val(format!("bitcast double {b} to i64"));
        let both = self.val(format!("{} i64 {ai}, {bi}", if min { "or" } else { "and" }));
        let eq = self.val(format!("bitcast i64 {both} to double"));
        let pred = if min { "olt" } else { "ogt" };
        let c1 = self.val(format!("fcmp {pred} double {a}, {b}"));
        let r1 = self.val(format!("select i1 {c1}, double {a}, double {eq}"));
        let c2 = self.val(format!("fcmp {pred} double {b}, {a}"));
        let r2 = self.val(format!("select i1 {c2}, double {b}, double {r1}"));
        let an = self.val(format!("fcmp uno double {a}, {a}"));
        let r3 = self.val(format!("select i1 {an}, double {b}, double {r2}"));
        let bn = self.val(format!("fcmp uno double {b}, {b}"));
        self.val(format!("select i1 {bn}, double {a}, double {r3}"))
    }
}
