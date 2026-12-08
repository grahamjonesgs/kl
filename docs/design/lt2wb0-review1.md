*Recorded as it stood when LT2w-b was deferred (Graham, 2026-12-07). The design was not revised against these findings. Finding 2 was fixed as VBH (§38.40). The probes it cites were in the supervisor's scratch (~/.cache/kl-lt2wb-review/probes/) and are not in the repo.*

# LT2w-b0 (A6 redesigned against F8 as built): design review 1

Reviewed: ~/.cache/kl-lt2w-tmp/lt2wb0.md (LD681–LD692), against lt1pc
(e2aafbf; klc-lt1pc-89a55df) and main cf95ba5 (klc-main-cf95ba5).

Probes: ~/.cache/kl-lt2wb-review/probes/. Each NAME.kl has a header comment,
and most have a Rust twin NAME.rs. `run.py` builds each with main's and
lt1pc's klc and with rustc, under `timeout` and `ulimit -v 4000000`, and
deletes the binaries. All verdicts are in `results.txt`.
- No compiler has A6 yet. So the a* probes run as REF today, and each one's
  "A6 verdict" is reasoned from the design and the code.
- The verdicts the findings rest on come from main's or lt1pc's own behaviour
  (the m, g, l, v, w, r and c probes), run as noted.

Counts: **2 BLOCKER, 5 MAJOR, 7 MINOR, 2 NIT.**

---

## 1. BLOCKER: LD682's list misses V-b1's "own loans" fallback; an implicit lend gives an A6 view the wrong held set (a14)

**Program** (a14_box_lend_assign_uaf.kl, Rust twin: E0502):
```
var v: [dyn]i64 = []; v.push(11);
var o: [dyn]i64 = []; o.push(1);
var b = box &v;                 // box *[dyn]i64: a rule 1 owner, main (t05)
let c = &(**b)[0];              // a child of v's loan, through b (main, l04)
var p0 = &o;
var q = &p0;                    // A6 form; q: **[dyn]i64, inferred
q = b;                          // check.rs `lend`: box *X as **X, H::Retype
while i < 64 { (*q).push(i); i += 1; }
print(*c, "\n");                // reads freed memory
```

**What goes wrong:**
- `q = b` isn't an `&` form. It is check.rs `lend` (an owner used where a
  view of what it holds is expected), which builds `H::Retype(b)` of type
  `**[dyn]i64`.
- The walk sees an A6-typed value at `Ctx::Local(q)`. Under A6-2 it is
  "never storage", so it is an F8 view. `q`'s type isn't written, so LD735
  doesn't apply, and the walk passes it.
- borrow.rs's `H::Retype` arm ("an implicit borrow of what the owner holds",
  borrow.rs:4520) returns only the loan of `*b`. It sets no `held_of`.
- `vs_assign` (borrow.rs:2570) then takes "`v`'s own loans where those are
  unknown". So `q`'s held set is {loan of `*b`}, not b's {loan of `v`}.
- The pushes through `(*q)` are writes through that wrong loan. `c`, a child
  of v's loan, is not invalidated.

This is the "dropped loan" the brief asks for. The held set isn't empty. It
holds the wrong loan, so invariant 1 and LD682 don't see it. The same fallback
exists in `collect` (joins, borrow.rs:5541: `let q = if k { &p } else { b }`).
At a call the path is fail-closed: `self.vs` leads to `held_or_fail` and
`HeldUnknown`, and main refuses the twins l01/l02. So only local assignments
and joins are open.

**This hole is in main today** (finding 2), through V-b1's isomorph. A6 adds a
new way into it.

**Fix:**
- Refuse an implicit lend of an owner whose content is an A6 pointee
  (`box *X`, `box Option<*X>`) wherever an A6 view is expected.
- Better, fix it at the root (finding 2): in the Retype owner-lend arm, when
  `viewed_struct(e.ty)` is `Some`, give the lent view the owner's held loans
  (as `&*b` does through `owner_place`), or emit `HeldUnknown`. Do the same in
  `vs_assign`'s and `collect`'s fallback for any held-target type.
- Add a14 and its join variant to tests/fail.
- Add "a value with no `held_of` (a lend, a join arm)" to A6-2's list and to
  invariant 1.

## 2. BLOCKER (main, outside LT2w-b's scope): a use after free in main today, V-b1's implicit lend of a `box W` (l05, l06, l08)

**Program** (l08_vs_box_lend_uaf_demo.kl, accepted by main and lt1pc):
```
struct W<'a> { r: *[dyn]i64 }
var v: [dyn]i64 = []; v.push(11);
var b = box W { r: &v };
let c = &(*b.r)[0];
let w: *W = b;                        // lend, Retype: held = own loans (vs_assign)
while i < 64 { (*w).r.push(i); i += 1; }
// junk allocated
print(*c, "\n");                      // main prints 124993025420008
```
- l05 (`w = b` with an inferred type) and l06 (`let w: *W = b`) are accepted
  by main and lt1pc. rustc refuses l05 (E0502).
- Passing `b` straight to a call is refused (l01/l02: "klc can't tell what
  this `W` holds here"). So only the local and join paths are open.
- **Fix:** as in finding 1, in main. The governing rule's soundness exception
  applies: it is fail-closed, listed and argued.
- I report it here because A6's held writes reuse exactly this machinery, and
  LT2w-b's build should not start on a base with it.

## 3. MAJOR: the governing premise is false (1). Main accepts `*Option<*i64>` through VB50's `take` (g01, g02)

The design says no main program has an A6 form, or an A6 pointee behind a
`*`, and that the shared predicates are therefore inert for main. Neither holds:
- **g01** (main: acc `true false`; rustc: same). `take(&(*w).o)` with
  `o: Option<*i64>`, through `w: *W`. check.rs's take-argument arm (VB50/VB55)
  makes `&(*w).o` of type `*Option<*i64>`.
  - A6-1 says "there is no other `&` of an A6 pointee… a field reached
    through a view is refused".
  - Built literally, that refuses g01.
  - `is_f8_addr` has the explicit exemption `!(self.take_arg &&
    through_vs(..))`, which the design never mentions for A6.
- **g02** (lt1pc: acc; after LT1p-c merges, a main program). The same `take`
  in a function that is F8-on, because of a `str` F8 form.
  - A6-1 widens `held_target` and `viewed_struct` under `Defs::f8`.
  - So in that function `&(*w).o` now takes borrow.rs's
    `H::AddrOf(x) if held_target(..)` arm, not main's take path.
  - The design's "F8's programs must be unchanged… A6-2's guards only add
    refusals" doesn't cover this. The change is a re-routing, not a refusal.

**Fix:**
- State the VB50 exemption in A6-1, and in the A6 form predicate.
- Make A6's widening of `held_target` and `viewed_struct` skip the take
  argument (or argue that the held arm gives the same verdict and text).
- Add g01, g02 (and g09, g10, g11: main's texts) to the G class and to
  tests/run or tests/fail as they stand.
- Correct the governing list's premise.

## 4. MAJOR: the governing premise is false (2). LT2w-a's R9 closure parameters are `*const *X`; A6-3 and A6-4 reach main's programs (w01–w04, tests/fail/lt2w_fr1_w12, w29)

Main accepts `v.iter_mut().filter(|x| **x > 1)` (w01: `1 12`, as rustc),
`.find(|x| ..)` (w03) and `.max_by_key(|x| **x)` (w04). In each, `x` is
`*const *i64` (`*const Self.Item`, Item `*i64`): an A6-4 type, made by
inference in a closure, in a library instance's `Fn` bound.
- **A6-3/LD683** refuses an A6 pointee type in "a closure's annotation, an
  `Fn` bound, a type argument". If the refusal is type-based (as `held_target`
  and the walk are), w01, w03 and w04 are newly refused. The design must say
  the refusal covers only types written in the program (names/regions.rs at
  the declaration), never substituted library instances or inferred closure
  parameters.
- **A6-4/LD684** adds a `ro_through_vs` arm and retypes `*q` for every
  `q: *const P` with `a6_pointee(P)`, in check.rs, program-wide. check.rs's
  `Defs` has `f8: false`, so nothing scopes the arm to A6 functions.
  - In main's tests/fail/lt2w_fr1_w12 (`let s = (**x)[..]; s[0] = 5`), `*x`
    becomes `*const [dyn]i64`. check.rs then reports "cannot assign to an
    element of a read-only slice" before W4's expected "a view of a writable
    view can only be read here…".
  - The same happens to w29 (`z(**x)`: a lend now refused as read-only) and
    likely s05/s06 and the r9h tests.
  - The design lists none of these diagnostics changes. Its claim is that
    texts change "only in main's tests/fail programs that A6 accepts".
- borrow.rs's VB49 `match` path (keyed by `ro_through_vs`) changes for
  `match **x` in such closures.
- A closure that is itself F8-on (it has an F8 `str` form) and is a filter
  predicate gets both R9's and A6's held treatment of `x`, a mix nobody has
  designed.

**Fix (fail closed either way):**
- Either scope A6-4's arm to A6 views, keyed by the place (an A6 form, an A6
  local or an A6 parameter), not by the type, and exclude R9 parameters
  (`prog.admitted.r9`).
- Or keep it type-keyed and list every changed tests/fail text, program by
  program.
- Add w01–w04 to G.

## 5. MAJOR: A6-4 misses every implicit Deref, so `q[0] = 5`, `q[..]` and `q.sort()` write through `q: *const []i64` (a01–a03)

**The flaw:**
- A6-4 retypes the explicit `*q`. But check.rs builds `Deref(q)` in other
  places too:
  - `auto_deref` is a free function with no `Defs`, used by Index
    (check.rs:4863), Slice (4931), field access (6647), `dyn_method` and
    `slice_method` (sorts.rs:25);
  - `receiver()`'s `deref` closure.
- `place_access` decides writability from types only: an Index whose base is
  `Slice(_, Mut)` is `Write` (check.rs:4102).
- The Index arm applies `ro_type` to the *element* (i64 → i64), not the base.

**The programs** (`let s = a[..]; let q = &s;` gives `q: *const []i64`):
- a01: `q[0] = 5`. Accepted by the design as written; rustc E0594.
- a02: `let w = q[..]; wr(w)`. A writable slice copied out of `*const *X`,
  against A6-4's own "a copy out is read-only"; rustc E0596.
- a03: `q.sort()`. rustc E0596.

`(*q)[0] = 5` is refused, so the rule depends on spelling. Invariant 3 ("a
type error at every depth") is false.

**Why the isomorphism doesn't carry it:** main's VB49 is safe because the
weakening sits on the Field read (`(*w).s` gets `[]const`; c01 and c02 are
refused on main). An A6 pointee *is* the slice, with no field to weaken.

**Memory safety:** the held loan is genuinely writable, and element writes
don't free, so I found no use after free. But this is a Kl-only class, and it
breaks the invariant LD684 states.

**Fix:**
- Apply A6-4 in one helper that every Deref construction uses: make
  `auto_deref` a method, and cover `receiver`'s `deref`.
- Or make `place_access` consult `ro_through_vs` for an Index or Slice whose
  base is a Deref.
- Test a01–a03, tuple `q.0` (covered by the Field arm), and `for x in q`.

## 6. MAJOR: LD674's K class is unreachable as designed. k01 and k02 need an unlisted change to the one-input rule (a04; lt1pc r04, r05)

**The flaw:**
- k01 is `fn get<'x>(q: **'x i64) -> *'x i64 { &**q }`.
- names.rs `one_input` uses types.rs `view_sources` and `reaches`.
- `reaches(*i64, i64)` is false: a plain view isn't followed ("views can't be
  stored, so nothing else leads further").
- So klc says "`get` returns a view (*i64), but has no view parameter for it
  to view".

**Evidence:**
- lt1pc refuses the read-only twins this way: r04 `-> *'x const i64 { *q }`
  and r05 `{ &**q }` with `q: *const *'x const i64`.
- k02 (`(*q).nref()`) is refused the same way.

The isomorphism holds for V-b1 (m28) only because `reaches` walks view
structs' fields.

**Consequences:**
- K = 3 (LD674, LD691's "K = 3 exactly") isn't what the design builds: K = 1
  at most (k03).
- To reach 3, the builder must extend `reaches` with an arm for `Ptr(e, _)`
  where `a6_pointee`. That is a shared predicate used for every function's
  and trait method's signature.
- The extension looks inert for main, where owners' elements and fields
  already consult `view_targets`. But it needs its governing argument and
  cmp.py. It could also make an F8 signature with two candidate sources
  ambiguous ("has 2 view parameters it could view").

**Fix:** decide now.
- (a) Leave `reaches` alone, and record k01/k02 as refused, as rustc does.
  This is fail-closed, and the simplest choice.
- (b) Add the arm, scoped to A6 pointees, with the argument and tests (an F8
  signature with an A6 parameter and another view parameter).

Either way, update LD674, LD689 and LD691.

## 7. MAJOR: Rust agreement. "K = 3, with 0 other programs accepted that rustc refuses" is false; the inherited Kl-only classes are unlisted (a05, a06, b06)

A6 runs main's own Kl-only classes through the new form. Each is accepted by
the design's rules, and rustc refuses each:
- **a05** `let p = &n; let q = &p; let a = *q; *p = 5; print(*a)` (rustc
  E0506). A6-4 accepts `let a = *q` explicitly as "main's VB49 copy class";
  a write through `p` while `a` lives is then accepted. Main's twin v05 is
  accepted (`5`).
- **a06** `var p = &n; let a = p; let q = &p; **q = 5; *a = 6` (rustc E0499
  with a reborrow, E0382 with a move). This is main's copy-alias class (v06,
  accepted). Its V-b1 twin v04 is accepted on main.
- **b06 as written** (`var k = 2` in a block, retarget, use after). Main
  accepts a view of a block's scalar outliving the block (m16; V-b1 twin v09
  accepted, rustc E0597). So A6 accepts b06, which the corpus lists as
  B-S/REF. Only a drop type (v11's `[dyn]i64`) is refused.

These look memory-safe in Kl's model: copies are followed per holder, and
scalar slots live for the function. They are approved main classes, not new
risk. But Graham's rule needs every Kl-only acceptance listed.

**Fix:**
- Add a decision: "A6 inherits main's Kl-only classes: VB49's read-only copy
  across a write, writable-view copies (v06), scalar scope (m16)", citing
  the main decisions.
- Restate K as "new classes: k01–k03 (or fewer, finding 6)".
- Put a05, a06 and b06 in the corpus as K-inherited.
- Rewrite b06 with a `[dyn]i64` `k`, so that it tests the flow.

## 8. MINOR: corpus rows that contradict the rules (a07, b06, b08)

- **b01** as written uses `let p = &n`. `&p` of a `let` local is read-only:
  main's m01, lt1pc's f05 ("a pointer to a `let` variable is read-only").
  So `q: *const *i64`, and A6-4 refuses `**q = 5` (a07). The corpus expects
  `acc 5`. Its Rust twin uses `let mut p` and `&mut p`. Build step 1 says
  "b01 behaves as designed": it won't. Use `var p` (o3's shape).
- **b08** (`let q: *const *i64 = &p`) is refused by LD735/LD683 (a written
  type in a body), not by A6-4. So nothing in the corpus tests A6-4's `**q = 5`
  refusal itself. a07 is that test; keep it as B-S.
- **b06**: see finding 7.

## 9. MINOR: A6-2 and invariant 1's list misses routes that are fail-closed today but unpinned

- **An implicit lend at a call** (a08: `grow(b)` with `b: box *[dyn]i64`).
  `held_or_fail` gives `HeldUnknown`, so it is fail-closed. Main's twins
  l01/l02 are refused. Pin it.
- **The join** `collect` fallback (finding 1).
- **check.rs's refusals that keep A6 types out of iteration:**
  - `for w in &v` (m02);
  - `iter_mut()` (m03);
  - `iter()` (m08);
  - `into_iter` (g05);
  - slices of views (m09);
  - U's view type arguments (g03, g08);
  - a closure's view capture of a `*X` local (m11, which would be a hidden
    `**X`);
  - impls on views (t01, t04).

  The design lists only LD732's borrow.rs arm (bs15). Each of these must
  stay, and none is in G. Add them, so that a widened shared predicate can't
  lift one silently.

## 10. MINOR: elision and `'static` (a11, a12)

- A6-3 says an elided inner lifetime is "a fresh input lifetime". A result's
  can't be an input. `fn pass(q: **i64) -> **i64` (a11) is unspecified;
  rustc gives E0106.
  - If the result's inner reads `'static` (as F8's LD539 for `str`),
    `ret_f8` is `None`. The walk's `Ctx::Ret` then refuses `q`, which is
    fail-closed, but with a misleading text.
  - Say it: an elided inner lifetime in a result is refused (Rust's E0106).
- A6-3 refuses only a *written* `'static`. `fn f<'a>(q: *'static *'a i64)`
  (a12) implies `'a: 'static` (lifetimes_static_implied), as does
  `<'a: 'static>`. `param_f8`'s "all outlive `'static`" then reads it as not
  F8, so the walk refuses callers' A6 views. That is fail-closed. But refuse
  "an inner lifetime that outlives `'static`" at the signature, with A6's
  text.

## 11. MINOR: what `X` may be

- **A type parameter below the top** (a13): `fn grow<T>(q: **[dyn]T, x: T)`.
  LD692 excludes only `X = T`, while F8's `f8_pointee` excludes only a direct
  `Param`.
  - An instance at a plain view (LT2u's PVAs) is a view of a view of an
    owner of views.
  - Only LT2u's G2a ("a view of a view"; LT2u-e: "LT2w's A6 is concrete
    only") keeps it out.
  - Use `!has_param(X)`, and record invariant 7's dependency on G2a as a
    "relies on this" note in both streams.
- **LT2x holder types:** `[dyn]str`, `[N]str` and `box dyn Tr` are view-free
  by type. They are safe only because LT2x refuses a view of a dynamic holder
  (x02, x03) and E3′ refuses non-static stores through views (x01). State it.
- **Mixed tuples** (`(*const i64, *i64)`) are neither F8 nor A6 pointees.
  List them as a cost.

## 12. MINOR: unlisted costs and unspecified writes (a09, a10)

- a09: `fn bump(o: *Option<*i64>) { if let Some(r) = *o { *r += 1 } }`.
  - A6-6/LD669 refuses the binding.
  - rustc accepts it with match ergonomics (`2`).
  - This is the natural use of b07's type, and it is missing from C.
- a10: `(*q).0 = &m`, a store into a part of an A6 pointee, which rustc
  accepts. A6-5 names only `*q = r`. Say whether a part store is F1's
  `held_write` with a path (as V-b1's `(*w).r = r`, v13), or refused.
- Is `(*q)[a..b]` bound to a local LD669's refused "binding" or LD674's
  reborrow? Say which.

## 13. MINOR: the least-certain parts

- **#1** (`held_target` on a pointee that is a view): the fallback is
  `HeldUnknown`, which is fail-closed. Fine.
- **#2** (A6-4 at `match`): "pin it with a test" isn't a fallback. If
  `ro_pat` misses, a binding through `*const` is writable, which fails open.
  The fallback should refuse `match` and `if let` on `*q` of `*const P` that
  binds a view, until it is pinned.
- **#3** (k03): fail-closed. Fine. But see finding 6: k01/k02 are the
  uncertain ones.
- **The riskiest parts aren't named:**
  - A6-4 over implicit Derefs (finding 5);
  - the one-input rule (finding 6);
  - the shared predicates against main's `*Option<*X>` and R9's `*const *X`
    (findings 3 and 4);
  - the lend fallback (finding 1).

## 14. MINOR: size

≈ +200 code lines is optimistic. LD669 (A6-6) needs its own use classifier:
read in place, receiver, or argument of a call whose result holds no view,
and every other use of `*q` refused. That is an R9/W4-sized walker, ≈ +50–80,
and it sits inside check.rs's +55 with the forms and A6-4.

With findings 1, 3, 4, 5, 6 and 10 (≈ +60–90), I estimate **+300–420 code
lines**, about 1.0–1.35× the plan's +310. That is well under the 2× escape, so
it is no shelving concern. But state it.

## 15. NIT: say "writable" in `a6_pointee`

`*X` and `[]X` mean writable views only: `*const X` and `[]const X` are F8
pointees already. Write it in A6-1 and in the predicate's doc.

## 16. NIT: LD739's argument 3 needs its code comments updated

LD739's argument 3 ("no pointee is a view") is now false for A6 positions, as
A6-3 concedes. The "LD739 relies on this" comments (f8walk.rs `Ctx::Ret`,
`Ctx::Arg`; borrow.rs `call_shared`; check.rs `&` of a view-holding value)
should say "or an A6 pointee, at an F8 position only (LD683)", so that the
next change to them sees A6.

---

## Answers to the brief's questions, in short

1. **Soundness.**
   - LD682's list is incomplete: the lend/`vs_assign` fallback is a use after
     free through A6 (finding 1), and in main today (finding 2).
   - The F8 static-default sites themselves are covered:
     - borrow.rs:2112 (LD721) and :4306 (LD722) don't fire for A6 types; the
       latter falls to `HeldUnknown`;
     - :3349 and :5280 (LD732), :5987 (LD739) and f8walk `storage()` are in
       A6-2.
   - Aliasing (joins, loops, reborrows `&*q`, stores through a reborrow or a
     copy) behaves as V-b1's twins do on main (f01–f04, v01, v07, v08, v10).
   - LD683 holds for written types, but not for R9's inferred closure
     parameters (finding 4).
   - LD684 fails at implicit Derefs (finding 5).
   - LD686/LD687 look right. The swap and take arms are LD733's, and moves
     out are `mov_from`'s.
2. **The governing rule.**
   - A6-4's program-wide arm changes main's tests/fail texts (finding 4).
   - A6-1's refusal and the `held_target` widening touch VB50's `take`
     (finding 3).
   - A `reaches` change for k01/k02 would touch every signature (finding 6).
3. **Rust agreement.**
   - Beyond k01–k03, A6 accepts a05, a06, b06 and a01–a03 (findings 5 and 7).
   - LD674's argument holds for k03's class (v10's twin is refused on main),
     but k01/k02 aren't reachable (finding 6).
   - Costs missing from the list: a09, mixed tuples, and the a11 result
     elision.
4. **Least-certain parts:** finding 13.
5. **Size:** finding 14. ≈ +300–420, under 2×.

**Counts: 2 BLOCKER (1, 2), 5 MAJOR (3–7), 7 MINOR (8–14), 2 NIT (15, 16).**
