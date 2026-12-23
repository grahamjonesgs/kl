# Decisions that still bind

An index for a maintainer of the Kl language and its compiler, `klc` (written in Kl, in klk/). Each
line states a decision and says where its reasons are. It lists only what binds today. A decision
that was replaced is marked **superseded**, with what replaced it. For how klk is built, read
klk/ARCHITECTURE.md. For what a step code in a comment means, read klk/GLOSSARY.md.

Abbreviations. PLAN = SELF_HOSTING_PLAN.md (the archive; section numbers are `## N.` headings).
KLP = KL_LANGUAGE_PLAN.md. OI = OPEN_ITEMS.md (what is still open). OIH =
OPEN_ITEMS_HISTORY.md (what was done, and the older text of the open items). DFG = DECISIONS_FOR_GRAHAM.md. "Graham" is the
project's owner; "Claude's decision" means one made by the building agent and left for Graham to
review. Graham approved those up to PLAN section 16 on 2026-12-12 ("Approve all"); later ones were
approved in batches or by the design reviews (PLAN section 60, 2026-12-16 for SH5/SH6). Items still
waiting are in DFG's "Needs your ruling" list and are marked **open** here.

## 1. The rules for changing the language

- **The governing rule.** No program that compiled before a change may change in behaviour, in the
  diagnostics that decide whether it is accepted, or in its IR, unless the change lists the
  difference and it is approved. Every milestone's design checks it. KLP 25 (intro), 28.13.
- **Fixes are made once, in klk.** Since h2 klk is the only `klc`; the language and the
  tools were frozen during SH5 and SH6 and fixes then landed in both compilers. PLAN 60, 85.
- **When Kl gets in the way of klk, record it and work around it** (OI; the limits found so
  far are OIH 1h); fix the language only
  if it blocks the work or the fix is cheap. PLAN 6 item 4.
- **Recorded costs, not planned work:** let-chains, `|` alternatives that bind names, checked integer
  methods, LLVM lifetime markers (OIH 1h items 22 to 25). PLAN 6 item 8.
- **Output improvements are allowed one reviewed step at a time** where klk kept the Rust compiler's
  quirks: a line and column for invalid UTF-8, outline ranges covering the whole item, "klc" not "klk"
  in user text, a cap on how much of a long line a diagnostic echoes. Each updates the stored
  answers as a read change. Post-h2 decision 7; PLAN 98, 125.
- **Stored answers are updated with klk from now on, each change read** (the expected results of
  tests/expect and the gates' records). PLAN 81.6 item 4, 70.3, 85.6.

## 2. The language: memory, ownership, views

- **Syntax is Rust-like; memory is explicit** with `defer`, bounds-checked slices, no GC. Graham,
  2026-11-20. KLP 2.
- **Leaks stay a run-time matter** (the leak checker). No linear types, no `Drop`-free guarantee.
  `unsafe { }` with raw pointers is the escape hatch. Graham, 2026-11-22. KLP 9.
- **Views are second class.** A view (`*T`, `[]T`, `str`, and structs holding them) cannot outlive
  what it views, cannot be invalidated by growth, and cannot be written through while another view of
  the place is live. Lifts of the rule are explicit: views in owners and structs (V-b1, LT-S), named
  lifetimes (LT1). KLP 9, 37, 38.
- **Named lifetimes are Rust-style, in signatures and structs, with Kl's elision**, so most code
  writes none. Graham, 2026-12-04. KLP 38 (LD1 to LD755 are its decisions).
- **The lifetime work is frozen** (Graham, 2026-12-23): no new lifetime or view features, only soundness
  bugs fixed; nothing is removed; the guide has it as appendix A. PLAN 154.
- **LD decisions approved:** LD1 to LD479 as a batch; LD500 to LD755 on 2026-12-12, including VBH's
  newly refused programs; **LD681 to LD692 are deferred** (OIH 1h near the LT items; DFG).
- **The one-input rule** for returning views. Graham, 2026-11-22. KLP 9.5.
- **Automatic drop** (milestone A) is on: owners with a `Drop` are dropped at scope end, moves
  cancel the drop (the empty value as the flag), and a checked build reports a live all-zero value at
  its automatic drop (AD31). Approved 2026-11-26. KLP 27.
- **Tuples holding views are never stored and cannot be pointed into**; a tuple's `str` is never
  static (milestone Q decisions). OIH 1b; KLP 20, 31 (TH).
- **`x.into()` on a type parameter** works when some declared bound of this or another function says
  `X: From<st>`; it no longer depends on method order. Post-h2 decision 2 (KF17). PLAN 88.1.
- **`Into`/`TryInto` come by rule, not by blanket impls**; there are no blanket `impl`s. KLP 28.4.
- **Static dispatch for traits; `dyn Trait` is the one dynamic form** (milestone Y). YD30: `box e`
  refuses every view-like type. KLP 25.9, 36.18.
- **Closures:** value closures and view closures are different (J, V-a); a closure is called in the
  receiver mode it was made with (CC); implicit trait calls are checked as method calls (OP). KLP 30,
  32, 33, 34.
- **The owner rule looks inside enum variants as it does in struct fields.** Post-h2 decision 3
  (KF18). PLAN 88.
- **A method's `where` on its `impl`'s own type parameter binds the whole `impl`** (as today); only
  about 11 exist. Rust binds only the method. Post-h2 decision 1, option (b), revisit with a later
  traits milestone. PLAN 88 and the post-h2 design section 4.1.

## 3. Limits and numbers

- **Nesting depth is 512 for types, patterns and expressions in `nested`;** deeper is a clean error,
  not a crash. klk's checker walks an input at depth 16,384, scaled to the stack. KF1, KF2 (OIH 1h
  items 21 and the KF2 entry); PLAN 12, 63.
- **The type-argument limit is 32 levels or 1,024 characters of name**, where a closure counts as the
  fixed stand-in `{closure}` (9 characters), whatever its file. Post-h2 decision 4 (KF17, N4). PLAN
  88.2. (Replaces the old rule that counted the file's name; DFG listed it as open.)
- **klk raises its own stack to min(hard limit, 128 MB)** and gives it back before running clang or
  tests. SH4 design S1; PLAN 30.
- **The fixed point's peak memory ceiling is 128 MiB** (klk on its own source); klk/tools/peak-ceiling.txt
  is the number the gates enforce. PLAN 45.10; the earlier 110 and 118 MiB are superseded.
- **Executables for klausscpu-linux are compiled with `-ffunction-sections`**, as bare metal always
  was (about 200 bytes more `.text`). KF4; OIH "Fixed during self-hosting (KF4)".
- **A program over about 1 MiB of code for klausscpu-linux links** because of that; `--lib` for
  klausscpu-linux (an archive for C) is not changed.
- **Many-arm `match`es no longer take quadratic time in the coverage check** (KF19: a 60,000-arm match went from 10.7 s to 0.25 s; some shapes stay quadratic, PLAN 98.4). PLAN 98.
- **Invalid UTF-8 in a source file is an error with a line and column** (D3). Post-h2 decision 7. PLAN 98.6.
- **Accept a UTF-8 BOM at the start of a file and skip it** (post-h2 decision 8; FX1, PLAN 135; lands
  with FX1, not yet on main).
- **There is one compiler, `klc`, written in Kl** (klk/). The Rust klc was retired at h2 and lives
  only at git tag `seed-1`. PLAN 85.
- **Bootstrap is by a seed:** bitcode in bootstrap/ (`klc-seed.bc.xz`, `SEED`), checked by
  `bootstrap/build.sh --verify-seed` against the chain back to the Rust klc at the tag. A new seed is
  made with reseed.sh, tagged `seed-N` on merge. Seed 2 was made after module parts (RS). PLAN 76, 85,
  117.
- **The embedded library is the one in lib/.** A klc whose embedded library is not this tree's lib/
  fails (`check_lib`, `KLK_LIB`). Library changes rerun libpin.py. PLAN 27 (E7, E8), 76.
- **The fixed point is the standing gate:** klk builds klk builds klk, the last two identical, on the
  PC and (by IR digest) on the board. PLAN 33, 40, 45.
- **IR identity is byte identity,** normalised only where a difference is shown harmless. Used for
  the stored answers and `tests/ir.sums`. PLAN 1, 3; SH4 design.
- **Where klk's output depends on an iteration order, the order is first-seen and fixed** (owner
  impls, held-class reruns), as the Rust klc's were made at KF6 and KF8. PLAN 56.
- **No pending machinery.** Everything klk accepts it checks; `--trust` is gone and nothing is
  "pending". SH5h-2, SH5h-3, SH6s-3. PLAN 55, 57, 79.
- **Source files carry no lint attributes** (klk/.kllint sets klk's levels): the seed that builds
  klk/main.kl's modules cannot read them. `klk_lint_attributes` enforces it. PLAN 111; ARCHITECTURE 7.
- **A module may be several files** (`part check_exprs;`, `part of check;`), declared by the owner as
  in Dart; check.kl is split that way. Post-h2 decision 5 (a). PLAN 110, 121.
- **klk is built with the library path pinned for the fixed point, `include_str` later** (the library
  is now embedded by the build). Graham, 2026-12-12 (sh4-design 1.4). PLAN 6, 76.
- **`klk check` never accepts unchecked code; no program is built that was not checked.** SH5 design
  decision 5. PLAN 39 to 57.
- **IR is streamed through an unlinked spill file** (`--spill-dir`; on the board on /data, not tmpfs);
  the output file is written without write-then-rename (as klc did). PLAN 37 (SH4-4).
- **One compiler driver, `pipeline.kl`'s plan record and `drive`.** P6. PLAN 128.
- **Debug dumps live in `klc-tools`,** not in `klc`. P4. PLAN 100, 101; D2's build id checks the
  pair match. PLAN 101.

## 5. Tools: lint, formatter, language server

- **`klc lint` with `.kllint`;** rules warn by default, `-D warnings` makes them errors. The rules are
  described by the lint design; Graham delegated which warn. The repository is lint-clean (gate
  `lintrepo`). PLAN 86, 90, 91, 104, 111, 122.
- **`klc fmt` output is byte-identical to the Rust fmt's** for the corpus; changes to it are
  reviewed. PLAN 66.
- **The language server crashes safely:** a lost edit is reported and restored (C1); a hung analysis
  is stopped by a **watchdog, adaptive** (the larger of 60 s and 10 times the document's last good
  analysis; off on the board unless set; configurable from VS Code). Post-h2 decision 6 (b). PLAN 102,
  107.
- **Analyses are kept until an edit can change them** (R2), published lazily (R3), restored lazily
  (C3); a request is cancelled when a newer edit arrives (R1). PLAN 87, 89, 92, 112.
- **An answer about a module of an open program comes from the program's analysis.** Decision 9 (a),
  2026-12-19: accept R3's answers. 9 (b), 2026-12-20: **fall back** when the program's analysis stops
  before the phase that would report the module's errors. 9 (c), 2026-12-21: accept R4a's report,
  the answers that disappear in erroneous programs included. The outline range covers the whole item
  (decision 7). PLAN 92.3, 92.8, 120, 123.
- **Two programs:** `klc` and `klc-tools` (fmt, doc, the language server, the debug dumps), sharing
  klk's front end and checker. SH6 design, Graham 2026-12-16. PLAN 60.
- **The corpus's expected results are stored in the repository** and checked without any other
  compiler (SH6s-1); the unit tests' golden dumps are a subset. PLAN 60.1, 70, 75.

## 6. The board and platform

- **A user program drives hardware through a kernel driver** under Linux; direct mappings if the CPU
  gains an uncached PTE bit. Graham, 2026-11-20. KLP 2, 5.
- **Interrupts and timers:** several `every` handlers share one timer at the gcd, in declaration
  order. OIH 1b; KLP 20.
- **Floating point is software on KlaussCPU.** KLP 22.
- **Atomics are SeqCst only, integers only.** KLP 21.
- **The board's stage 3 is checked by IR digest, not by byte comparison; it needs both board locks.**
  SH4 design S2; PLAN 40.
- **The board's stage 3 speed is CPU-bound and closed as a topic** (about 20 to 23 minutes).
  PLAN 58.9, 59.
- **A native macOS ARM64 target** is scoped only (steps M0 to M5, post-h2 design section 5).
  Decision 10: the Linux library's clock and errno calls may go through small runtime helpers, which
  changes the IR digest of every program using `os` as one reviewed, mechanical update, **decided at
  step M0**. Not started.

## 7. Open and known (not decisions yet)

These are in DFG's "Needs your ruling" list and OI. Each is a known difference or hole, not a rule.

- **Pattern depth guard:** klk counts patterns in `nested` (512) since KF1, which newly refuses
  deeper patterns, a governing-rule exception that DFG still lists for Graham's ruling. OIH 1h item 21.
- **Quadratic cases:** field chains through views, long `str` comparison chains (8,191 of them used
  5.6 GB), matches of tuples, variants and ranges (literal arms were fixed by KF19). OI; OIH KF2, KF19.
- **Tuple of aliasing views:** the hole is closed (milestone TH refuses the aliasing tuple where it
  is made); what is left is precision, refusing what Rust accepts. OI; OIH 2.
- **`size_align` wraps array sizes in u128** (`[2^60][2^60][2^60]u8` is 0 bytes). klk saturates and
  says "too large"; huge.kl was a known difference from the Rust klc, retired at h2. DFG; OIH SH2a.
- **ld.lld's "InputSection too large" prints a wrong offset** (a shift in klausscpu-llvm). Cosmetic.
- **LD681 to LD692** are deferred (see section 2).
- **Post-h2 plan, not done:** R6 (debounce; R5 left nothing for it to gain, PLAN 130.3), R7b, and
  the native macOS target (steps M0 to M5, planned for later); the moves klk/ to src/ and
  klk/tools to tools/selfhost/ "when wanted" (PLAN 81.6 item 5, 85.6). PLAN 147.

## 8. Superseded

| decision | replaced by |
|---|---|
| "Closures: no captures for now" (2026-11-20) | closures in milestone J (KLP 30) |
| "Generics: built-in containers only" (2026-11-20; reversed 2026-11-24) | user generics U, then traits W (KLP 23, 25) |
| Compiler written in Rust, the Rust klc as reference | klk is `klc`; Rust klc at tag `seed-1` (PLAN 85) |
| `--trust` mode and the "pending" reasons (SH4) | removed at SH5h-3 and SH6s-3 (PLAN 57, 79) |
| "Language freeze during SH5/SH6, dual landing of fixes" | one compiler since h2; fixes land once (PLAN 85) |
| SH6 "short trial period" and "lighter checking" (2026-12-16) | done; the trial and burn-in ended at h2 |
| Fixed-point peak ceiling 110, then 118 MiB | 128 MiB (PLAN 45.10) |
| mono's limit counting the closure's file name | the `{closure}` stand-in (KF17) |
| LD212 (R9 parameter reading) | LD232 (revises it) |
| LD666's fallback | LD671 (the trait-object test) |
| The process rules of PLAN 6 items 3 and 5 (lighter reviews, two agents, Sonnet/Opus split) | the supervisor's own working rules; they bind the build process, not the language |
