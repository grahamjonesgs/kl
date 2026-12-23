# Step codes in klk's source: a glossary

klk's comments cite codes such as `LD587`, `KF19`, `LT2x`, `R4b`, `SH5h` and `P8c`. Each is the name of
a step or a decision in the project's plans. The comment usually says what the code does, so read the
comment first. The code only tells you where the long story is. This page says what each family of
codes was and where its history lives.

Start with ARCHITECTURE.md (how klk fits together) and ../DECISIONS.md (the decisions that still
bind). The plans are archives:

| document | what it holds |
|---|---|
| `SELF_HOSTING_PLAN.md` (the plan; "PLAN" below) | Writing klk: one numbered section per step, "as built", with its decisions, reviews and measurements. About 22,000 lines. Search for `## N. CODE` to find a step. |
| `KL_LANGUAGE_PLAN.md` (the language plan) | The language, by milestone: design, decisions (`LD`, `VB`, ...), reviews, fixes. About 52,000 lines. |
| `OPEN_ITEMS.md` | What is still open, deferred or parked, by topic. |
| `OPEN_ITEMS_HISTORY.md` | The old open-items file, verbatim: what was chosen and done, and the "Fixed during self-hosting (KFn)" entries. |
| `DECISIONS_FOR_GRAHAM.md` | Decisions made by Claude and waiting for review (SH2c2b to SH5f1). |

A code is a reference, not a requirement. Nothing in the source depends on it.

## The counts

Made by `klk/tools/stepcodes.py` (run it to refresh this table; `--top N`, `--codes MIN`, `--files N`
and `--family NAME` give the detail). It scans klk/*.kl and lib/*.kl comments and all of klk/tools/*.
The counts are references, so a code cited twice in one line counts twice. Short labels such as `P3`
or `R2` also match some unrelated uses (a parameter named `P1`), so treat the small ones as upper
bounds. Counted at main 0cae555c.

```
family       refs distinct  files
LD            296      150     34
LANGDEC       194       89     33
KF            220       23     49
LT            436       12     45
SH            540       71     78
MILESTONE     746       27     70
PHASE_R       138        6     21
PHASE_C       169        3     10
PHASE_P       140       13     46
PHASE_D        34        3     16
LINT          173       10     24
RULE          470       37     42
SECTION       740      234    116
total        4296
```

(Families that appear in only one or two places, such as `RS`, are not counted. `FX1` is the byte-order-mark fix, PLAN 135, landing after this count.)

The files that cite most: graph.kl and loans.kl (LD, LT, RULE and LANGDEC: the ownership and loans
rules), check_infer.kl (LD, RULE), pipeline.kl and tools/edge.py (SH), super.kl and lsp_server.kl
(the C steps), lint_rules.kl and lint.kl (L), types.kl and names.kl (KF).

## How the families relate

Two projects made the codes.

1. **The language** (KL_LANGUAGE_PLAN.md, 2026-11 to 2026-12): milestones named by a letter or two
   (`Q2`, `W`, `I`, `J`, `TH`, `V-a`, `Y`, `LT`), each with decisions numbered in a series (`LD`, `VB`,
   `JD`, ...). Their rules have letter-and-digit names (`F8`, `G4`, `R9`, `X7`, `W1`).
2. **Self-hosting and after** (SELF_HOSTING_PLAN.md, 2026-12-07 on): writing klk (`SH0`..`SH6`), fixing
   what that found (`KF`), retiring the Rust compiler (`h2`, section 85), then the post-h2 work: the
   language server (`R`, `C`), codebase clean-up (`P`, `D`, `RS`), and lint (`L`).

## Language decision series

### LD: lifetime decisions (296 references, 150 distinct)

The numbered decisions of the named-lifetimes design (`LT`), "LD" to keep them apart from the steps
`LT1`..`LT3`. About 800 exist, each a bold one-paragraph entry with a "Why". History: KL_LANGUAGE_PLAN.md
section 38 ("Milestone LT"); find one with `grep -n "\*\*LD587\." KL_LANGUAGE_PLAN.md`. LD1..LD479 were
approved as a batch; LD500..LD755 on 2026-12-12 except LD681..LD692 (still deferred, OPEN_ITEMS).

Cited five or more times:

| code | meaning |
|---|---|
| LD587 | raw-made `str`s never enter a holder in an active function; a dynamic `str` holder is confined by the ownership check's judgement too |
| LD675 | children of a call that admitted a writable plain view are writable only through writable loans |
| LD739 | an F8 result is a view whose pointee writes a lifetime other than `'static` |
| LD670, LD671 | `Peekable`'s `T` is W1's one item exception; the trait-object test that replaced LD666's fallback |
| LD557 | the value test is `Ev::Confine`'s emptiness; W4 joins only non-static strs |
| LD569 | the tools: hovers at holders and written bounds; quick fixes QF1..QF3, each offered only if the edit checks clean |
| LD232 | R9's parameter is read in place only |
| LD155 | "a subset at `'k`" is a subset of the held set, with one lifetime per declaration |
| LD244 | `IntoIter` / `BoxIter` reached from an admitted instance are a user-facing "not yet" |

### Other decision series (LANGDEC: 194 references)

Decisions of earlier milestones, in KL_LANGUAGE_PLAN.md under that milestone's "Decisions" section.

| prefix | milestone | where |
|---|---|---|
| `JD` | J, closures | section 30.15 |
| `YD` | Y, `dyn Trait` | sections 36.18, 36.23 |
| `VA` | V-a, adapters that hold a view closure | section 32 |
| `VB` | V-b, views in structs | section 37.21 |
| `AD` | A, automatic drop | section 27.16 |
| `ED` | E, `collect`, the growable vector, `rev()` | section 35 |
| `ID`, `IB` | I, generic traits | section 28.16 |
| `WD` | W, traits | section 25.18 |

Cited five or more times:

| code | meaning |
|---|---|
| JD36 | the sorts and `retain` work on `str` elements, by an exemption for lib/slice.kl's helpers checked by a walk |
| AD31 | a checked build reports a live all-zero value at its automatic drop (a hidden live flag per dropped local) |
| ED25 | the `FromIterator` obligations are judged at the program's calls |
| YD30 | `box e` refuses every view-like type; mono checks every `box` and box vtable at its instance |
| VB15 | associated types may be views when every method of the `impl` returning them is held-only |
| VB45 | a view field of a view struct takes only a static value or a copy or reslice of the same field |
| VB49 | the soundness argument for writes through views of view structs (the "retyping" predicate) |
| VA22 | conjunctions over `impl`s only where they must be (trait method judged by the resolved `impl`) |
| VA29 | VA28's mixed rule is checked on concrete types, not by sets (`mixed_in`) |

## Language milestones (MILESTONE: 746 references)

A comment that says "(milestone LT2x, LD568)" cites a language milestone. Each has its own section in
KL_LANGUAGE_PLAN.md; the table is by section number there.

| code | what | section |
|---|---|---|
| `milestone U` | user generics | 23 |
| `Q2`, `milestone Q` | quick wins (and quick wins 2: ranges and more) | 20, 24 |
| `milestone W` | traits | 25 |
| `milestone X` | the open items after W | 26 |
| `milestone A` | automatic drop | 27 |
| `milestone I` | generic traits | 28 |
| `LH` | the two-phase loan hole | 29 |
| `milestone J` | closures | 30 |
| `TH` | the tuple-of-views hole | 31 |
| `V-a` | adapters that hold a view closure | 32 |
| `CC` | fix: a closure is called in the receiver mode it was made with | 33 |
| `OP` | fix: implicit trait calls are checked as method calls | 34 |
| `milestone E` | `collect`, a growable vector, `rev()` | 35 |
| `milestone Y` | `dyn Trait` | 36 |
| `V-b` | views in structs | 37 |
| `LT` | named lifetimes (steps below) | 38 |
| `milestone H`, `N`, `O`, `P`, `R`, `S` | hardware (21), floating point (22), Option and Result (14), printing (16), methods (13), the `os` module (15) | as listed |
| `J-b` | J's second build step (closures through generics; JD decisions) | 30 |

(`INT0`, `F64`, `I64`, `U8` and the like in the source are type names, not codes.)

## LT: the lifetimes steps (436 references)

Section 38 of KL_LANGUAGE_PLAN.md, "§38.13 the steps". Decisions are the `LD` series. Every LT step was
a change to the Rust klc first; klk ported each at SH5 (section 49 and 50 of the plan).

| code | meaning |
|---|---|
| `LT-S` | views stored in owners and trait objects in concrete code; no new syntax |
| `LT1` | named lifetimes in signatures and declarations, with Kl's elision; the checker without flows |
| `LT1b-2` | declarations with two lifetimes |
| `LT1x` | stores between parts of one view struct (the "xpart" rule; R1 there) |
| `LT1+` | the flows: store effects, setters, stores through pointers to locals, `&` of view-holding places (F8) |
| `LT1p` | the flow pass of LT1+ in loans (`lt1p`), SH5f-2 |
| `LT2` | read-only plain views through generic code (rules R1..R9) |
| `LT2u` | the instance check of a generic call over plain views (rules G1..G7) |
| `LT2w` | writable `iter_mut()` through the adapters (rules W1..W5; `LT2w-a`) |
| `LT2x` | owners of `str`s and the `box dyn` sink; confined holders (rules X1..X9, X7 the main one) |
| `LT3a`, `LT3b` | LT's tools and messages: hovers, quick fixes, error wording |

## SH: self-hosting steps (540 references)

SELF_HOSTING_PLAN.md: the milestones are in section 4, each step has "N. CODE as built". SH is the
oracle-driven port: klk must agree with the Rust klc on every program, verdict and IR byte.

| code | meaning | plan |
|---|---|---|
| `SH0` | the library a compiler needs (HashMap, spawn, text) | 8 |
| `SH1` | the front end: lexer, parser, AST, module loader | 9 |
| `SH2a0`..`SH2a2` | klc's AST dump; names and types, first parts | 10-12 |
| `SH2b1`, `SH2b2` | the checker's core; names/traits | 13, 14 |
| `SH2c1`, `SH2c2a`..`c` | generics, inference, closures, iterators | 15-18 |
| `SH2d`, `SH2d1`..`d3` | the rest of checking, expansion records for mono | 19, 38 |
| `SH3a`..`SH3e` | mono, drops, lowering to LLVM IR, `klk build` | 20-27 |
| `SH4` | the fixed point: klk builds itself; `SH4-4` its memory; `SH4-5` on the board | 33, 37, 40 |
| `SH4b`, `SH4b1`..`b6` | `dyn` and the machine (devices, handlers) in lowering and the checker | 28-36 |
| `SH5`, `SH5a0`..`SH5h-3` | ownership, borrowing and lifetimes: oracle (a0), graph (a1), drops and loans' bases (a2), J and V-a checks (b), held classes (c), loans' regions (d), R9's closures (e), flows (f), LT2x and LT2w (g), instance checks and removing `--trust` (h) | 39-57 |
| `SH5m` | seeded ownership mutants of tests/run | 58 |
| `SHM1`, `SHM3` | klk's memory and the board's speed | 45, 59 |
| `SH6`, `SH6a`..`SH6i` | the tools and the switch: `fs` and `child` libraries (a), fmt (b), `-g`, `--checked`, `run` (c), doc (d), the checker's IDE hooks (e), the language server (f1..f3), rename and quick fixes (g), h1 self-contained binary and seeds (h), `--self-check` (i) | 60-76 |
| `SH6s-1`..`s-3` | klk stands alone: stored expected results, module headers, the pending machinery deleted | 70, 80, 79 |
| `h2` | klc (Rust) retired; klk is `klc` | 85 |

## KF: klk fixes (220 references, 23 distinct)

Bugs in klc or klk found while building klk, fixed under Graham's decision of 2026-12-09, each a
branch with its own plan section (the entries so far: "Fixed during self-hosting (KFn)" in OPEN_ITEMS_HISTORY).

| code | meaning | plan |
|---|---|---|
| `KF1` | klc crashes and overflows: pattern depth now counted (512), `==` byte counts, huge `[v; n]` globals | OPEN_ITEMS_HISTORY 1h |
| `KF2` | klc blow-ups: adapter chains doubling compile time, deep nesting, stack sizing | OPEN_ITEMS_HISTORY 1h |
| `KF3` | generic instance in a signature doubling the check; `unsafe fn` as a value; "klc bug" leaking | OPEN_ITEMS_HISTORY 1h |
| `KF9` | the first Fable review's crash and blow-ups, and klk's usage text | 63 |
| `KF10`, `KF11`, `KF12` | help text; a `--timeout` past a Duration; stdout and non-UTF-8 arguments | 69 |
| `KF13` | two checker blow-ups klc had fixed | 77 |
| `KF14` | `x.into()` under a function's own `where` | 78 |
| `KF15` | three open klc/klk bugs | 82 |
| `KF16`, `KF16b` | quick fixes that broke the program or did nothing | 83, 84 |
| `KF17`, `KF18` | KF17: the stale "doesn't convert" message and the type-argument length limit that counted the file's name; KF18: the owner rule inside enum variants | 88 |
| `KF19` | many-arm `match`es | 98 |
| `KF20` | views held by `format`'s arguments | 93 |
| `KF21` | `lint --fix` safety | 131 |

## Post-h2 phases

Design: ~/.cache/kl-posth2-tmp/posth2-design.md (outside the repository; its decisions 1 to 9c are
summarised in DECISIONS.md) and SELF_HOSTING_PLAN.md sections 87 to 133.

### PHASE_R, PHASE_C: the language server (R: 138, C: 169)

`R1`..`R7`, `R4a`, `R4b` in lsp*, super and pipeline files; the same labels elsewhere are the loans
rules (see RULE).

| code | meaning | plan |
|---|---|---|
| `R1` | cancel an analysis that a newer edit has made stale | 87 |
| `R2` | exact invalidation: keep analyses until an edit can change them | 89 |
| `R3` | lazy publish: publish diagnostics for the document edited first | 92 |
| `R4a`, `R4b` | module answers: report on the parity, then answer a module from its program's analysis | 120, 123 |
| `R7` | a cheaper single analysis | 118 |
| `C1` | the lost edit: a notification the dying worker had not handled | 102 |
| `C2` | the watchdog for a hung checker (adaptive limit) | 107 |
| `C3` | lazy restore after a worker restart | 112 |

### PHASE_P, PHASE_D: the codebase (P: 140, D: 34)

| code | meaning | plan |
|---|---|---|
| `P1`, `P1a`..`P1e` | comments in klk's own terms, one family per merge | 105, 106, 109, 114, 115 |
| `P2` | site keys in klk's terms | 99 |
| `P3` | delete the comparison code only the retired forms used | 96 |
| `P4` | the debug dumps moved into `klc-tools` | 100, 101 |
| `P5`, `P7` | one `fold_const`; the `trim` helpers | 99 |
| `P6` | one pipeline driver | 128 |
| `P8b` | module parts: a module split over files, declared by its owner | 110 |
| `P8c` | check.kl split into parts (check_exprs, check_calls, ...) | 121 |
| `P9`, `P9b` | scaffolding and names, the deferred renames | 125, 133 |
| `D1` | fast developer build (`build-tools.sh --fast`, -O0) | 96 |
| `D2` | the `klc` / `klc-tools` pairing check by build id | 101 |
| `D3` | invalid UTF-8 in source | 98 |
| `RS` | reseed: seed 2, built from a klk that has module parts | 117 |

### LINT: `klc lint` (173 references)

Design: ~/.cache/kl-posth2-tmp/lint-design.md. `L1a` the command, `.kllint` and first rules (plan 86);
`L1b` lint attributes and the registry (90); `L3` the checker's facts and four rules (104; also
cited in check*.kl as the facts it records); `L4` the remaining tree and source rules (91); `L5`
the repository lint-clean (111); `L6` klk's style lints (116); `L7` names for klc's warnings (97);
`L8` the library linted (122).

## RULE: the loans' and checker's named rules (470 references)

Letter-and-digit names for rules inside one design, such as `F8`, `G4`, `R9`, `X7`, `W1`. Their
meaning is set by the milestone they were defined in, and the same label can mean different things
in different sections. The common ones:

| code | meaning | defined in |
|---|---|---|
| `F1`..`F10`, `F8` | LT1+'s flow rules; F8 is the `&` of a view-holding place (an "F8 view") | KL plan 38 (LT1+) |
| `R1`..`R9` | LT1x's cross-part rules (R1, R3) and LT2's rules for plain views (R9: closures' held parameters; R3': `admitted_after`) | KL plan 38 |
| `G1`..`G7` | LT2u's instance-check rules; G4: generic types holding a plain view are view structs | KL plan 38 |
| `W1`..`W5` | LT2w's writable-view rules (W1 depth; W4 non-static strs) | KL plan 38 |
| `X1`..`X9` | LT2x's confinement rules (X7); also the review labels of milestone X (section 26) | KL plan 26, 38 |

Review labels such as `M1` ("major finding 1"), `N2` (a nit) or `MINOR 3` are local to one review in
one section. They mean nothing without the section; the comment normally names it.

## SECTION: `§N` references (740 references, 234 distinct)

`§N` or `§N.M` in klk's comments cites a section of SELF_HOSTING_PLAN.md when the comment says so
("SELF_HOSTING_PLAN §101") and the number is above 38. A small number with a milestone beside it
("plan §27.4", "§38.35") is a KL_LANGUAGE_PLAN.md section. A bare `§1` to `§10` is a section of the file it appears in
(often a script header) or of ARCHITECTURE.md; read the sentence. The most cited:

| reference | what |
|---|---|
| §81, §81.7 | h2 preparation: klc's answers stored, the gates with klk alone; 81.7 is its review fix-ups (cited by the gate scripts in klk/tools) |
| §100, §101 | P4 and D2 |
| §123 | R4b |
| §89, §107 | R2, C2 |
| §85, §86, §87 | h2, L1a, the first phase A step |
| §38.35 (KL plan) | LT1+'s F-rules |
| §27.4 (KL plan) | automatic drop: how a move cancels a drop |
| §31.2 (KL plan) | the tuple-of-views hole |
