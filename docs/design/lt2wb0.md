*Recorded as it stood when LT2w-b was deferred (Graham, 2026-12-07). Not built; its design review (lt2wb0-review1.md) found 2 BLOCKER, 5 MAJOR, 7 MINOR and 2 NIT, all open. BLOCKER 2 (main's V-b1 lend hole) was fixed separately as VBH (§38.40). Paths under ~/.cache are the supervisor's scratch files.*

# LT2w-b0: A6 (`&` of places holding a writable view) redesigned against F8 as built

*Short redesign (LD667's condition: "if LT1+'s review changes F8, LT2w-b
is redesigned in a short LT2w-b0"). It is checked against lt1pc a4b6384:
plan §38.35.16 and §38.35.19, LD720–LD739, and
~/.cache/kl-lt1pc-final/verify.md (LT1p-c-f). This file is not in the plan,
because lt2w's head is frozen for its final verification. The text moves
into §38.38 when LT2w-b gets its branch. The decisions are LD681–LD692,
decided by Claude, for Graham to review.*

## What changed under A6

The design of §38.38.2 (A6), LD662–LD664, LD669, LD672 and LD674 assumed
F8 as LT1p-0 designed it: program-wide `held_view`, and "static storage" as
a few named places. F8 as built changed in six ways:

1. **Per-function scoping** (LD732, `Program::f8_fns`, `Program::with_f8`).
2. **A fail-closed walk** (LD731). Anything that isn't recognisably storage
   is an F8 view.
3. **Function values** (LD738). A function with an F8 position can't be a
   function value.
4. **Written types in bodies** (LD735). A local whose type is written takes
   no F8 view.
5. **Non-F8 callees' results** (LD739). They have an empty held set,
   "static text", with a four-part argument.
6. **swap/take** (LD733, LD737). F8 forms swap loans; `swap(q, r)` and
   `take(q)` through views are costs.

Several of these defaults read a view as **static storage** with an **empty
held set**: LD721, LD722, LD731's storage list, LD732's `for w in &ws`, and
LD739. Each is sound only because an F8 pointee holds read-only `str` or
`*const` views, and E3′ storage holds only static text.

**A writable view is never static in that sense.** Main has owners of
writable views (`var v: [dyn]*i64`, LT-S; probe ~/.cache/kl-lt2w-tmp/b0/o1:
`*v[0] = 2` runs) and writable views of globals (`&G`, o6). So A6 can reuse
F8's *following* machinery, but none of F8's *static defaults*. Every place
where F8 would give an A6 view an empty held set must refuse instead. That
is the redesign's main change (LD682).

## The rules, each with its argument

**A6-1. The forms** (LD681, which replaces LD662's form list):
- `&x` of a local (a parameter included) whose type is an **A6 pointee**:
  - `*X` or `[]X` with `X` view-free and not a type parameter;
  - `Option<*X>`;
  - a tuple of those, possibly with view-free parts.
- `&x.f` of a **local** view struct's field of such a type (b10).
- The type is `**X`, `*const *X`, `*Option<*X>`, and so on.
- There is no other `&` of an A6 pointee. All of these are refused with
  main's "can't take a pointer to a view" text, or a "not yet":
  - an owner's element (`&v[0]` of `[dyn]*i64`, c19);
  - a field reached through a view (`&(*w).r`);
  - a global;
  - a temporary;
  - `&q` of an A6 view (b09, LD664 kept).
- `types::a6_pointee` is a new predicate. `f8_pointee` is unchanged: it
  still excludes writable holdings (`!holds_writable`, `View::Const` only).
  `held_target` and `viewed_struct` take `f8_pointee(t) || a6_pointee(t)`
  under `Defs::f8`.

*Argument.* A6 forms name a place that is a local, or a local's field, so
the place's loans are the local's own loans, and V-b1's snapshot
(`held_of`) is exact. Every other A6 place would need either a snapshot
of an owner's element (F7's owner-leaf case, not designed for writable
holdings) or F8's static reading, which is false for writable views.

**A6-2. No static default for A6** (LD682). These F8 defaults apply only
to `f8_pointee`, never to `a6_pointee`:
- LD721: a non-F8 parameter of an F8 pointer type reads as static;
- LD722: a pointee with no local root reads as static;
- LD731's storage list: `&` of a global, of a plain struct's field or of an
  owner's element, `&*q` of those, a local given only those, a call at a
  non-F8 result, a field or element read from a value;
- LD732's `for w in &ws` over an owner of pointees;
- LD739's "a call's result that isn't F8 views static text".

Where F8 would take one of these routes for an A6 pointee, klc refuses
("not yet: a pointer to a writable view (`*i64`) reaches this only from a
variable", with the place). In f8walk.rs `storage()`, an A6-pointee view is
never storage: an A6 view is always an F8 view, or refused.

*Argument.* The F8 defaults are sound because what they read (E3′ storage,
an owner of `str`s, a `'static` pointee) holds only static text. An owner
of `*i64`s holds live writable loans (o1), so an empty held set there would
drop them: a write through `*q` would invalidate nothing. Refusing keeps
the held set exact. The walk's other half, refusing an F8 view where it
can't go (closures, literals, `dyn` calls, non-F8 parameters), still
applies to A6 views (LD672).

**A6-3. Signatures** (LD683, which replaces LD663; LD545 kept):
- In a parameter's or the result's type, **at the top only**, a writable
  view to an A6 pointee is an F8 position.
- Its inner lifetime may be written (`**'a X`, `*Option<*'a X>`). If it is
  elided, it is a fresh input lifetime, as in Rust.
- A written `'static` inner lifetime is refused, as "not yet".
- The same is true for `*const *X`.
- An A6 pointee type anywhere else is refused, as "not yet" or main's text:
  - nested (`(**X, i64)` by value; `Option<**X>`);
  - a struct field;
  - a function type (`fn(**i64)`);
  - an `Fn` bound;
  - a closure's annotation;
  - a trait method's signature;
  - a type argument;
  - a body annotation (LD735).
- Every function with an A6 position is in `f8_fns` (LD732), and it can't
  be a function value (LD738).

*Argument.* With an elided inner lifetime fresh, every A6 position carries
a non-`'static` pointee lifetime. So LD739's definition ("an F8 result is a
view whose pointee writes a lifetime other than `'static`") counts every
A6 result. A non-F8 result can never be `**X`. LD739's four refusals carry
over:
1. `Ctx::Ret`: unchanged.
2. `Ctx::Arg`: unchanged.
3. "No pointee is a view": A6 makes one, but only at the positions above,
   all F8. A non-F8 function has none to return.
4. No trait method or function type may hold an A6 pointee, so a `dyn` or
   function value call has no A6 result. LD738 covers values of functions
   that have one.

Elision differs from F8's (LD539: an elided `str` pointee is `'static`).
That is safe because no main program has a `**X` (main refuses
"what a pointer points to can't be a view"), so no existing program
changes.

**A6-4. The `*const *X` weakening** (LD684). `*q` of `q: *const *X`, and
every place reached through it, has the read-only type `ro_type(*X)`,
which is `*const X`. This is exactly main's VB49 for `*const W`:
`check::ro_through_vs` gains the arm `Deref(x)` where `x: *const P` with
`a6_pointee(P)`, and `ro_type` is applied at that `Deref`, as check.rs
already does for a field read (:6701).
- Main's errors then follow from the types:
  - "cannot assign through ..., a read-only pointer" (b08; probe b0/v1 is
    main's `*const W` twin);
  - "`push` changes the `[dyn]`, and `*q` is read-only" (v2);
  - "... returns a writable pointer: expected *X, found *const X" (v3, v5).
- `&**q` is a read-only borrow, because the loan's write flag comes from
  the place's type.
- A copy out, `let a = *q;`, is a `*const X` copy: main's VB49 copy class,
  accepted (v4 is main's twin). It holds `p`'s loan as a read-only copy.
  Its children are read-only, and a later write through `p` that frees
  invalidates them (LD674's argument: every copy of a writable loan is
  followed in each holder).

*Argument.* Writable access through a `*const` path is a type error, so
the held set's writable loans are reached only for reading. This is the
argument V-b1 already makes for `*const W` (VB49, LD92, LTSfu's LD302,
LD304), through `**X` ≅ `*W` with `struct W<'a> { r: *X }`. It doesn't
need LT2w-a's `clamped_ro` (LD678), which exists for R5's children, whose
types can't be weakened. An A6 child's type can, so the type does it.

**A6-5. Held writes through `**X`** (LD685, LD662's held-write clause
kept). Through `q: **X`:
- `**q = v`, `(*q).push(1)` and `&**q` writable are accesses through the
  held set's writable loans, by V-b1's `held_target`. A write that frees
  or moves invalidates the children of those loans, made through `*q` or
  through `p` before `&p` (b04 refused, as V-b1's v1/v4 for `*W`).
- `*q = r` is LT1+'s F1 held write (`held_write`). `r`'s loans flow into
  `p`'s set, the write closure Λw coming from writable loans only (b05
  accepted, b06 refused).
- While `q` lives, `p` is borrowed writably (main's `&p` loan), so any use
  of `p` conflicts (bs30).

This is what F8 never needed. F8's held sets are read-only views of `str`
text, so F8 has stores (F1) but no writes through the holding.

*Argument.* Through the isomorphism, `**q = v` is `*(*w).r = v`, which
main checks for view structs holding writable views. The new part is only
that `held_target` resolves `*q` itself, a pointee that is a view, not a
field. That case exists in F8 (`*q` of `*str<'a>` reads the snapshot), and
A6 adds the writable tier V-b1 already has for fields.

**A6-6. No writable copy out of `**X`** (LD669 kept). `*q` (or `*o`'s
payload) whose type holds a writable view may only be:
- read in place;
- a method receiver;
- an argument of a call whose result holds no view.

LD674's Kl-only class (k01–k03) stays, and so does its fallback (k03 is
refused if the setter flow's argument fails). After A6-4 a copy out of
`*const *X` holds no writable view, so this rule is about `**X` only.

**A6-7. swap/take** (LD686).
- `swap(&a, &b)` of two A6 forms moves their loans (LD733's arm, taking
  `a6_pointee`), the same as view structs' swap.
- A mixed swap, with an A6 view on one side only, is refused (LD542's
  analogue). There is no storage side.
- `take(&o)` of `o: Option<*X>` leaves `None`: a static store, a read of
  the place's set (`Fresh`), as F8.
- `take(&p)` of `p: *X` has no zero value, so it is refused (LD727,
  main's).
- `swap(q, r)` and `take(q)` through A6 views kept in variables or
  parameters are LD737's costs.

*Argument.* Each is a swap of two view structs' loans, or a store of an
empty set.

**A6-8. own.rs** (LD687). F9 (LD519/LD543) is about `str` static-ness and
doesn't apply to A6 pointees. A move out through an A6 view (`let a = **q`
of `q: **[dyn]i64`) is main's "cannot move this ... out of `**q`: it is
reached through `q`, a view" (borrow.rs `mov_from`, the same refusal R9H
uses). A unit test pins that an A6 local doesn't enter own.rs's `f8` set.

**A6-9. The follow-ups** (LD688, the LT1p-c-f items that touch A6):
- **MINOR 1** (a join with a `Never` arm read as not storage). This is
  irrelevant to A6, since A6 views are never storage. If LT1p-c-f's fix
  ("a `Never` arm is storage") lands first, A6 keeps
  `!a6_pointee`-guarded storage, so a join of an A6 view with `panic` stays
  an A6 join.
- **MINOR 2** (an F8 result uses one lifetime for the view and its
  pointee). This is A6's cost too: `fn first<'a, 'b>(q: *'b *'a i64) ->
  *'b *'a i64` is refused unless `'a == 'b` (C class).
- **NIT 1** (`take(&x)` of `str`). Not A6's.

## Invariants for a reviewer to attack

1. **No A6 view ever has an empty held set that should be non-empty.**
   Attack every F8 static default (A6-2's list):
   - `&v[0]` of `[dyn]*i64`;
   - `for w in &v`;
   - a non-F8 parameter of type `**i64`, which A6-3 makes impossible;
   - a `dyn` call;
   - a function value;
   - a join with storage;
   - a `Never` arm;
   - `&*q` of an A6 view (LD731 B1's shape: `&*q` is what `q` is);
   - a reborrow through a copied local.
2. **Every A6 pointee type outside A6-3's positions is refused**, including
   in trait methods, function types, `Fn` bounds, closures, type arguments,
   struct fields, and nested by-value aggregates.
3. **Writable access through a `*const` path is a type error at every
   depth.** Attack:
   - `(*q).0` of a tuple pointee;
   - the payload of `*Option<*X>` through `*const`;
   - a `match *q` binding;
   - a method with `var self` on `*q`;
   - `&(**q)[..]` writably.
4. **A write through `*q` invalidates every child of the held loans**,
   including children made through `p` before `&p` and through a copy of
   `*q` (k01's class).
5. **`f8_fns` contains every function with an A6 form, position, call or
   value.** An A6 view can't reach a function outside the set (LD732's
   argument, with A6-2's refusals in place of LD721/LD722).
6. **One level** (b09). `&q` of an A6 view is refused, and so are A6
   pointees whose `X` holds a view or is a type parameter.
7. **Generic instances are rechecked** (LD734). A6 pointees have no `Param`
   (A6-1), so no instance has an A6 local that its template lacks.

## The corpus

Existing probes are in ~/.cache/kl-lt2w-tmp/probes (with .rs twins). The
"lt1pc" column is klc at a4b6384. The new probes (in bold below) are specified here and are
written at LT2w-b1. ~/.cache/kl-lt2w-tmp/b0 has the main probes this
design cites (o1–o7, v1–v5).

| Class | Programs | main / lt1pc | LT2w-b | rustc |
|---|---|---|---|---|
| B (wins) | b01 `let q = &p; **q = 5`; b02 `bump(q: **i64)`; b03 `grow(q: **[dyn]i64)`; b05 `retarget<'a>(q: **'a i64, r: *'a i64)`; b07 `clear(o: *Option<*i64>)`; b10 `&w.r` of a local view struct; **b14** `swap(&p1, &p2)`; **b15** `take(&o)` of `Option<*i64>`; **b16** `&p` of a writable-view parameter | REF | acc, rustc's output | acc (b01 `5`, b02 `2`, b03 `2`, b05 `7 1`, b07 `false`, b10 `2`) |
| B-S (soundness) | b04 child, then a push through `*q`; b06 a retarget to a shorter-lived local; b08 a write through `*const *i64`; b11, b12 a writable copy out (LD669); b13 a closure capture (LD672); **bs14** `&v[0]` of `[dyn]*i64`; **bs15** `for w in &v` of `[dyn]*i64`; **bs16** an A6 function as a value; **bs17** `let q: **i64 = &p`; **bs18** `**i64` in a trait method; **bs19** `let a = *q` (`*const`), a child of `a`, then `(*p).push`; **bs20** `(*q).push(1)` through `*const *[dyn]i64`; **bs21** `match *q` binding through `*const *Option<*i64>`, then a write; **bs22** `fn(**i64)` as a type; **bs23** `&*q` of an A6 view, then a push through `p` (B1's shape); **bs24** an A6 view in `Some(..)`, a struct literal, a `dyn` call | REF | REF | REF (bs14, bs15, bs16, bs18 and bs22 are costs where rustc accepts, listed in C) |
| K (Kl-only, LD674) | k01 `&**q` reborrow out; k02 a method result through `*q`; k03 `*q` to a flowing setter | REF | acc (or k03 REF, failing closed) | REF E0621/E0506 |
| C (costs) | b09 `&q` of `**i64`; c19 `&ws[0].r`; bs14, bs15, bs16, bs18, bs22; **c22** a one-lifetime result (MINOR 2's form); **c23** `**T`; **c24** `swap(q, r)` through views | REF | REF, with the reason | acc |
| G (governing) | the 6 G programs of §38.38.1, and main's VB49 programs (v1–v5 in b0/) | as main | as main | |

The build adds probes up to LD668's practice: about 60 programs over A6's
forms, A6-2's list and A6-4's paths. The rule is K = 3 exactly (k01–k03),
with 0 other programs accepted that rustc refuses.

## The governing list

- **No main program has an A6 form or position.** Main refuses each one,
  with "can't take a pointer to a view", "what a pointer points to can't
  be a view", or "can't be an Option<*i64>: it holds a view". So
  `f8_fns`, and therefore every A6 code path, is empty for them.
- The predicates added to shared code (`ro_through_vs`, `held_target`,
  `storage()`) take `a6_pointee`, which is false for every type main
  accepts behind a `*`.
- cmp.py against main at the build's base must show 0 newly refused and 0
  IR differences. Diagnostics should change only in main's tests/fail
  programs that A6 accepts (b-shaped, if any; listed at build time).
- F8's programs (lt1pc's tests) must be unchanged: `f8_pointee` is
  untouched, and A6-2's guards only add refusals for `a6_pointee`.

## Files and sizes (≈, code; tests not counted)

| File | What | Lines |
|---|---|---|
| types.rs | `a6_pointee`; `held_target`/`viewed_struct` take it under `Defs::f8` | +30 |
| check.rs | A6 forms in `A::AddrOf`; `ro_through_vs` arm and `ro_type` at `Deref` (A6-4); LD669 | +55 |
| names/regions.rs | A6 positions (top only), elided = fresh, `'static` refused; refusal elsewhere | +40 |
| check/f8walk.rs | A6 views never storage; A6 forms and positions mark `f8_fns` | +25 |
| borrow.rs | A6-2's refusals at LD721/LD722/LD732/LD739's sites; LD733's arm; messages | +50 |
| own.rs | none (a unit test only) | 0 |
| lt2wb_tests.rs | unit tests: predicates, positions, weakening, the static defaults | +120 |
| docs | ch. 6 (pointers to views), ch. 12 row, ch. 21 limits, README | ≈ +50 |

The total is about +200 code lines, against LT2w-0's +190 (check, names,
regions, borrow, loans). It is smaller in loans.rs, because F8's held
machinery already exists, and larger in borrow.rs, because of A6-2.

## Build steps

1. **LT2w-b1** (branch `lt2wb` from main, after LT2w-a and LT1p-c have both
   merged): `a6_pointee`, A6-1 forms, A6-3 signatures, A6-4 weakening,
   with unit tests. B01, b02, b08 and b09 behave as designed.
2. **LT2w-b2**: f8walk and borrow.rs (A6-2, A6-5, A6-6, A6-7), and the
   corpus's tests: B to tests/run, B-S and C to tests/fail, K to tests/run
   with comments naming LD674.
3. **LT2w-b3**: docs; cmp.py against main; corpora (K = 3); suites;
   vscode-test; kits; then the built review.

## Decisions (LD681–LD692, decided by Claude, for Graham to review)

- **LD681.** A6 forms are `&` of a local or a local view struct's field
  whose type is an A6 pointee (`*X`, `[]X`, `Option<*X>`, tuples of them;
  `X` view-free, not a type parameter). This replaces LD662's form list.
  - Why: only a local's loans give an exact snapshot.
  - Cost: c19, and `&v[0]` of an owner of writable views (bs14).
- **LD682.** No F8 static default applies to A6 pointees (LD721, LD722,
  LD731's storage, LD732's `for` over an owner, LD739's empty result
  set). Klc refuses instead.
  - Why: a writable view is never static text. An owner of `*i64`s holds
    live loans (o1), so an empty held set would drop them.
- **LD683.** A6 positions are F8 positions at the top of a signature only.
  An elided inner lifetime is fresh; `'static` is refused; an A6 pointee
  type is refused everywhere else (fields, function types, `Fn` bounds,
  closures, trait methods, type arguments, bodies). This replaces LD663.
  - Why: it makes every A6 result an F8 result, so LD739's four-part
    argument holds unchanged.
  - Cost: bs16, bs18, bs22.
- **LD684.** `*q` of `q: *const *X` has main's read-only type (VB49's
  `ro_type`, `ro_through_vs`).
  - Why: writable access through a `*const` path becomes a type error, as
    for `*const W`.
  - LT2w-a's `clamped_ro` isn't needed here.
- **LD685.** Writes through `**X` are V-b1 held writes through
  `held_target`, and `*q = r` is F1's `held_write` (LD662's clause, now
  stated against F8's machinery).
  - Why: F8 never writes through a holding, so this is V-b1's writable tier
    reached through an F8 pointee.
- **LD686.** swap/take: LD733's swap of two A6 forms; a mixed swap refused;
  `take(&o)` of `Option<*X>` accepted; `take(&p)` of `*X` refused (no zero
  value); LD737's costs apply.
- **LD687.** F9 doesn't apply to A6 pointees. A move out of an owner
  through an A6 view is main's `mov_from` refusal.
- **LD688.** LT1p-c-f's MINOR 1 doesn't affect A6 (A6 views are never
  storage). MINOR 2's one-lifetime cost is A6's too (c22).
- **LD689.** LD664 (one level), LD669 (no writable copy out of `**X`),
  LD672 (A6 views are F8 views) and LD674 (the Kl-only class, with its
  k03 fallback) are kept.
  - LD669's scope narrows to `**X`, since LD684 makes copies out of
    `*const *X` read-only.
- **LD690.** LT2w-b branches from main once LT2w-a and LT1p-c have merged,
  as `lt2wb`. It doesn't stack on lt2w.
  - Why: lt2w's head is frozen for its final verification, and A6 needs
    F8 in main.
- **LD691.** The corpus: B 9 (6 + b14–b16), B-S 17 (6 + bs17–bs24 and the
  refused halves), K 3, C 10, G as listed. The build grows it to about 60,
  with K = 3 exactly.
- **LD692.** A6's `X` excludes type parameters (`**T` is c23).
  - Why: F8's `f8_pointee` excludes `Param`, and LD734's recheck of
    instances assumes an instance has no F8 local its template lacks.

## The least-certain parts

1. **`held_target` on a pointee that is a writable view (A6-5).** F8
   resolves `*q` to the snapshot for a `str`, and V-b1 handles writable
   fields. Whether the writable tier reaches a non-field pointee without
   new code is the first thing LT2w-b1 checks (b01, b04). If it doesn't,
   A6-5 adds a `held_target` case (+20 lines).
2. **A6-4 at a `match`.** `ro_pat` (check.rs :8241) must see a scrutinee
   `*q` of `*const *Option<*X>` as read-only (bs21). VB49's `match` path
   (borrow.rs :6478) is keyed by `ro_through_vs`, which A6-4 extends. Pin
   it with a test.
3. **k03 under F8's per-function scoping** (LD674's fallback). The caller
   and the setter are both F8-on. If the flow's argument needs the setter's
   body to be in `f8_fns` and it isn't, k03 is refused and recorded.
