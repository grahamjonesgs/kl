# Decisions recorded "by Claude, for Graham to review"

Built 2026-12-15 from main 80b63db (SELF_HOSTING_PLAN.md, OPEN_ITEMS.md), the plan sections
of three unmerged branches, and the SH4 and SH5 design documents. Newest step first.

Abbreviations. PLAN = SELF_HOSTING_PLAN.md, OI = OPEN_ITEMS.md as it was then (now
OPEN_ITEMS_HISTORY.md; its "near line N" citations are approximate there). "main" = on main 80b63db.
Branches: sh5a0-fix (PLAN section 41), sh5f1 (section 42), sh5a1 (section 43), none merged.
Everything here is open unless it is in "Already approved" at the end. Your 2026-12-12
"Approve all" covered the PLAN decisions up to and including section 16 (SH2c2a), so
section 17 (SH2c2b) onward is what still waits for you. Recommended order of attention:
the "needs your ruling" list first, then the rest as a skim.

## Needs your ruling (explicitly left to you, not just "review")

- **Pattern depth guard** (SH1; OI 1h item 21, OI near line 3340): klc's 512 `nested` limit
  applied to patterns, one line in each compiler. Makes a very deep pattern a clean error
  instead of a SIGSEGV, but newly refuses patterns over 512 deep (a governing-rule exception).
  Still open; klk works around it with a 64 MB / 128 MB stack (SH4-1/3).
- **mono's 1,024-character type-argument limit counts closure names, which hold the file's
  name** (KF2/KF5; OI near line 3859): the same program compiles or not by its file name.
  Fixing it changes the limit's meaning. Not fixed.
- **Quadratic cases in klc, found not fixed** (KF2; OI near line 3625): field chains through
  views, chains of `str` comparisons (8,191 of them: 5.6 GB), wide lists (100,000-arm match
  218 s), whole-line diagnostics. Also `klc_slow_w2_24.kl` (a possible KF3).
- **Tuple of aliasing views hole** (OI near line 3860 and 4167): refuses programs main accepts,
  so it needs your ruling; not fixed.
- **`size_align` wraps array sizes in u128** (SH2a; OI near line 3351): `[2^60][2^60][2^60]u8`
  is 0 bytes, a soundness hole in klc. klk saturates and says "too large". Not fixed; huge.kl
  is a known difference.
- **ld.lld "InputSection too large" message prints a garbage offset** (KF4; OI near line 4321):
  a shift where an addition was meant in klausscpu-llvm's Relocations.cpp. Cosmetic.
- **LD681-LD692** are still deferred (OI near line 3059 and 3724).

## Decisions by step, newest first

### SH5f1 (branch sh5f1, PLAN section 42 there; not merged)
- **Soundness of dropping the bridge's `sh5-f8` refusal** (42.2): instead the drops pend every
  function in `f8_fns`, so a program with an F8 view that needs loans' flow is still never
  built; the refusal moves, `f8_fns` is checked equal to klc's. 129 corpus programs.
- **`sh5-r9` removed from `klk build` early** (42.1): SH5's design removes it at SH5e with R9H;
  this step removes it now and keeps only R9H's pend (a move of an owner out of an R9
  parameter). Design table should say SH5f1.
- **Merge of main 132c2a1** (42.3): `checked_parts` runs in `front()` right after hook A, only
  for `klk build`/`test`; `klk check` still pends them. Six marks, `would_oblige` gone.
- **"klc refuses, klk builds" count** (42.4): 746 after the merge; this step's +5 are programs
  `sh5-r9` refused only incidentally (klc errors are loans' or own.rs's, which `--trust` waives).
- **Baseline rewritten** to 2,405 entries (24 new, 189 no longer seen) (42.4).
- **`KLK_BUILD_PENDS` gets `f8_fn`** (review fix, 42.5): the pass rule alone missed 42 jobs
  whose klc errors are the unported F8 flow.

### SH5a1 (branch sh5a1, PLAN section 43 there; not merged)
- **Classes klk is given at a run** (43.3 item 1): initial class if no earlier run in the
  segment, else the final class; a candidate that runs before and after is "uncertain" and
  pends `interim-classes` (15 runs of 2.5 million).
- **The cfg form is its own form** (`own --only cfg`); without it `stage own` pends every body
  on `base` (item 2).
- **`Escape` warnings are SH5a2's** (item 3).
- **Fall-through and return** spelled `FALL` and `NONE`, as borrow.rs's arms (item 4).
- **Frames**: `call_shared` / `call_shared_rest` split to keep the recursive path small (item 5).
- **Size**: graph.kl 9,560 lines against the design's 5,400 (item 6); klk grows about 7,000.
- **Merge of main 132c2a1** (43.4): `checked_parts` moved into `front()` after hook A.

### SH5a0 (branch sh5a0-fix, PLAN section 41 there; not merged)
Decisions 1-14 (41.5), review decisions 15-17 and F1 (41.6/41.7):
- 1 `own-diags` prints diagnostics, not a `FROM TO` range; temporaries are numbered by a
  pre-order walk (`x7`, `a2`).
- 2 Pass ranges for every pass after hook A, not only SH5's (`debug`, `mono`, `late`).
- 3 Hidden `KLC_SH5_TIMES` env var under `--sh5`.
- 4 Probe corpus keyed by sha256, digests committed (about 630 KB), paths not.
- 5 The cache: C and D only where reached; keys by contents; holds a copy of the klc used.
- 6 `klk check` exits 1 on klk's own errors (only over-refusing); everything else "not judged" (3).
- 7 Group `a1` (the graph) added to the pending groups.
- 8 The site table is made by `sh5.py sites`; group of a new line is a heuristic marked `new`.
- 9 Deferred: seeded mutants (to SH5a2), pend injection (to SH5c), R3 unknown-tests.
- 10 `klk build --dump-at X --sh5` prints klk's section before the dump.
- 11 `Static` events are LT1's, not LT2x's. 12 R3's lt2x test is the builder's whole gate.
- 13 KNOWN gated both ways (later amended by 15). 14 Non-UTF-8 probes and bare-metal `--lib`.
- 15 "Missing in klk" is withdrawn: pending only where klk says so.
- 16/F1 A `pending-item` span must be exactly one item on one of klk's steps (`b2`, `d`),
  checked against the program text, not klk's AST. 17 The function in R1's keys deferred to SH5a2.

### SH5b-1 (main, PLAN section 39)
- No pass runs when any function pends (the program exits 3), so a missing body can't make a
  verdict klc doesn't.
- `stmt_lo` not recorded (it places only a quick fix).
- `owner_impls` in first-seen order (klc's map order is a HashMap's; klc also first-seen since KF6).
- `closure_helps` / `all_written` flag matches viewparams.rs's always-true predicate.
- Size 3,950 lines, past the ~2,500 report point; ported one for one, went to the gate in one step.

### SH2d3 (main, PLAN section 38)
- Edges recorded by free functions in expand.kl behind thin `Ck` wrappers.
- A pending function keeps the edges it got to (a subset of klc's, so only klc's cycles are reported).
- E3's cap stays under `--keep-going` past a refusal (renamed `cap-partial-edges`).
- Tables in id order: no new hirform comparison; the raw dumps' byte comparison covers it.
- Two hook-D differences (mono's call ids and own instances) listed, same with main's klk.
- NIT 2: a built-in closure checked after an "unsure" one is set pending though checked; harmless.
- SH2d3's scope (design rows 6 and 8; section 19.1 "Left") owed before SH5, not before SH4.

### KF4: `-ffunction-sections` for klausscpu-linux (main, OI "Fixed during self-hosting (KF4)")
- driver.rs compiles klausscpu-linux programs with `-ffunction-sections` (bare metal already did);
  klk's `hosted` mirrors it. Same IR, executables about 200 bytes more `.text`.
- `--lib` for klausscpu-linux (an archive for C) is not changed: a library over about 5 MB of
  code would need the same from klc or from the C program's link.

### SH4-4 (main, PLAN section 37 and its review and follow-up notes)
- Option A's next lever (dropping each body's AST) can't free anything in klk's flat AST, so the
  `for` split instead; peak 216 to about 104 MiB, IR byte-identical.
- NIT 3 (write-then-rename of the output) not done: klc has the same race.
- The IR is streamed through an unlinked spill file (`--spill-dir`; on the board it must be on
  /data, not tmpfs); concurrent-build and killed-klk issues fixed in the review.

### SH4-5 (main, PLAN section 40)
- The design put packing in fixedpoint.sh `--board-pack`; it is in klk/tools/board-run.sh instead.
  Both board locks held (3 hours wait), output fetched, /data/klk-run removed afterwards.

### SH4b6 and integ-sh4 (main, PLAN sections 36 and 35)
- Dead SH4b refusals removed (`hpend`, `sh4b-dyn`, `pending F<id>` for `stage mono`); the
  remaining lowering refusal is `lower stand-in`; `step_rank` still lists "SH4b" so check.kl and
  the full oracle stay untouched.
- Stages `lower` and `mono` fail closed on any pending line.
- BUILD_FLOOR raised to 4,009 identical / 288 refused (36). Merge choices in check.kl: all three
  outlined tables kept; frames did not grow (35).
- A stand-in probe that builds with nothing pending passes keepgoing only with klc's exact IR;
  stale `klk-stderr` pins removed from fo1a, fo1b, fo3, fo4, fo5.
- Fail baseline rewritten 3,248 to 2,765 (see SH4b3).

### SH4b3 and sh4b4-fix (main, PLAN sections 34 and 32.2)
- `Dest.ty` carries the position the dyn view rules need (`VarAt` / `arg_callee` encodings).
- Supertraits sorted by (trait id, node id) where klc sorts by the Debug text; unobservable today.
- New stand-in reason `check error-type` replaces `check SH4b`.
- A call of a `dyn Fn*` pends d.
- Fail-gate decisions F1-F3: the ratchet holds `pends` and `exit` too; unseen entries fail a
  full sweep and `stderr` entries carry a digest; the probes live in the repo
  (klk/tools/fail-probes), not in ~/.cache.
- 55 tests/fail dyn files move pends to builds (klc refuses them only in SH5's checks); 4 reach
  mono's "klc bug: a `box` holds a view" because SH5's obligations aren't checked.

### SH4-0 and SH4-2 (main, PLAN section 33)
- Under `--trust` the bridge no longer refuses `sh5-obligations`: klc reads the obligations and
  call-only/view verdicts only to report errors (870 newly built jobs byte-identical; klk's IR of
  klk/main.kl equals klc's at both targets). `sh5-admitted` and `sh5-f8` stay refused.
- `--dumps` is a hard gate on everything but two owned hold-outs (`may_grow`, `index_calls`,
  `proj_stops` differences listed).

### SH4b5 (main, PLAN section 32 and 32.1)
- H1 a pending function the rules need to see refuses the program (fail closed).
- H2 `contexts`'s and the after-mono rules' errors print with the checker's warnings as one list.
- H5 a pending function of the program or a library module using a register Linux refuses
  refuses a program with a `linux_lib` record.

### SH4b4 (main, PLAN section 31)
- M1 machine entries have their own table `MachOutlined` (merge-safety with SH2c2c).
- M2 until `linux_library_uses`, a Linux program using a refused register in a library is refused
  whole. M3 entries on the recursive path return a plain `i64`.
- M4 `Dev.reg.field.trigger()` / `.m()` go through `device_call`.

### SH4-1 and SH4-3 (main, PLAN section 30)
- T1 the `--trust` refusal comes after the usage checks. T2 klk gives back its soft stack limit
  before clang and tests run. T3 `klk_limit` retired with `build_limit`; the oracle's `--stack 64`
  stays for now.

### SH4b1 and SH4b2 (main, PLAN sections 28, 29)
- B1 bare-metal mmio is `direct`, from the target (klc's dump header prints "mock" for Direct).
- B2 a `-> !` intrinsic is called as a function (none exist). B3 a pending handler excuses its
  body's symbol in stages.py.

### SH3e2 (main, PLAN section 27)
- E5 klk finds its surroundings from its library directory (host from /proc/sys/kernel/arch).
- E6 bare-metal glue compiled one file at a time with explicit `-o`; output identical to klc's.
- E7 the library pin is of the contents, not a path; E8 whoever changes lib/ or klrt.c reruns
  libpin.py. E9 `klk test` runs via coreutils `env KLC_TEST=K timeout -s KILL T PROGRAM`
  (timeout is exit 124; differences from klc listed).

### SH3e1 (main, PLAN section 26)
- E1 a pending generic built-in library function stands in as a bodiless intrinsic and is
  refused only if mono reaches it. E2 `klk build` accepts a superset of klc until SH2d/SH5.
- The checker records `admitted` at SH2c2, not at SH5 (so klk can build itself at SH4).

### SH2d1 and SH2d2 (main, PLAN sections 19, 19.1-19.3; SH2c2c section 18)
- The SH2d split; a closure after one listed pending is itself pending d (numbering).
- MAJOR 1 stated: closures that hold a view pend c in `targs_ok`: 556 of the programs' own
  functions and 2,413 library ones compared only at the closure level.
- MINOR 1 hirform compares a program's own closures without the id; 849 library closures stay
  pending d. MINOR 3 `CkOutlined.closure` kept (inlining varies build to build).
- `D_METHODS` order (`unzip_call`, `not_double_ended`, `fetch_update`); fall-through to the
  field's message. `slice_method`, `seq_method`, `unzip_call` id fixes. Merge with SH2d keeps
  SH2d's `collect_ok`. SH2d3 owed before SH5.
- SH2c2c: `exempt` and R3' on implicit calls not kept; MINOR schedules (`admitted` gate form to
  SH5a0, `shown_j` to SH2d2); the review's mutants/probes routed to SH2d.

### SH2c2b (main, PLAN section 17)
- `BUILT` stays `'b2'` at SH2c2b's end; tags.py treats inline IntoIter/Iter/IterMut literals as d's;
  `call_edges`/`trait_edges` not made before SH4; `index_calls` recorded for SH5; the
  gate's pend-ratchet inputs and the "pends d counted per input" rule.

## Already approved (one line each)

- PLAN decisions up to and including section 16 (SH2c2a): approved 2026-12-12 ("Approve all and
  go with your suggestions", OI near line 3724). That covers the step splits (SH2c1/c2a/c2b),
  R7 (`[dyn]T` built-ins stay in SH2), `sh5-own`, the oracle's pending and gating rules (source
  tags, globals, earliest step, the `Fn`-bound d tag), R6's relaxed frame budget, KF2's nesting
  limit (16,384, scaled to the stack) and stack sizing, and the language batch LD500-LD755
  (except LD681-LD692), including VBH's newly refused t04, p37, p41.
- SH4 library question: the library path is pinned for the fixed point now, `include_str` later
  (Graham 2026-12-12; sh4-design 1.4).
- Overnight decisions of 2026-11-23/24 (OI 1, 1b, 1c) approved 2026-11-24; the open design choices
  of Q, H, N and the U and W work approved 2026-11-25/26 (OI 1d); automatic drop A approved
  2026-11-26; generic traits I (ID, IB) and language batch decisions (JD, YD, THD, VA, ED, VB, LD up
  to 479) approved as batches; Graham said "go ahead and merge without me" on 2026-11-30.
- SH0-SH2c2a decisions: the oracle forms (`sigs`, `hir`), the "not ported" list for names/traits.rs
  check-side steps, pending-step choices (b2/c/d/SH4b), `source_tags` loosening, SH2b2's exit
  additions, SH2c's split, pending-c lists: all inside the 2026-12-12 approval above.
- SH4 and SH4b design decisions S0-S7 (sh4-design.md, revised, Revision 1 check approved; per
  project memory the SH4/SH4b designs are approved): S0 SH4b before SH5; S1 klk raises its own
  stack to min(hard, 128 MB); S2 stage 3 on the board is IR only, by digest; S3 PC peak target
  115 MB, board by swapping run, option A only if needed (it was needed: SH4-4); S4 `--trust`
  required; S5 checked, -O0, `klk test` and dump comparisons; S6 no frame work in SH4; S7 SH4b
  about 7,000 lines.
- SH5 design decisions 1-8 (sh5-design.md, revised, check approved; per project memory approved):
  hidden `--sh5` klc section; language freeze for rules, dual landing for fixes; graph first;
  debug-only checks and tools not ported; the 36,914-probe corpus as a standing gate; `klk check`
  never accepts unchecked code; one Opus builder and reviewer at a time; the SH2c2c / SH5b / SH5f
  line for R1/obligations/f8 records. Revision 1 check: `mixed_in` ported at SH5a2, and a
  "would record" flag at SH2c2c.
