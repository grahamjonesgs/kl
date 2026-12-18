# Self-hosting: klc written in Kl

*Drafted 2026-12-07, during the LT1+/LT2u/LT2x/LT2w batch, to start after it.
Status: **approved by Graham on 2026-12-07** (decisions in §6); the batch
closed 2026-12-08 (main 5714a9e); SH0 is next.*

## 1. Goal

A Kl compiler written in Kl (call it **klk** while both exist) that:

1. compiles itself, reaching a fixed point (the compiler it builds builds an
   identical compiler);
2. accepts and refuses the same programs as the Rust klc, with the same IR,
   over klc's whole test suite (tests/run, tests/fail, tests/ir.sums);
3. runs on the PC and on the board (klausscpu-linux), where it compiles itself
   natively, with no Rust cross-compiler involved.

The Rust klc stays the reference compiler until goal 2 is met, and stays
buildable after it.

## 2. Where we start

- **The Rust klc is about 94,000 lines**, not counting test files. About
  15,000 of those are tools: the language server, `klc doc`, `klc fmt`, ide,
  json and markdown. The compiler itself is about 78,000 lines: the lexer
  (650), the parser (4,300), names and modules, the type checker (check.rs
  10,000 plus check/), ownership and borrowing (own.rs, borrow.rs 7,900,
  loans.rs, lifetimes and regions), monomorphisation (mono*.rs) and lowering
  (lower.rs 5,800 plus lower/), with drops, debug info and the C ABI.
- **klc writes LLVM IR as text and runs clang.** klk can do the same, so it
  needs no LLVM bindings. That is the largest simplification.
- **Kl already has what a compiler needs:** enums with payloads, `match`,
  `box`, `[dyn]`, `String`/`str`, `Option`/`Result`, traits, generics,
  closures, iterators, `sort`, modules, file I/O and `args` (lib/os.kl), and
  `extern fn` to C.
- **Views in structs** (V-b1, LT1, LT-S, LT1+) allow the usual zero-copy
  lexer and parser, with tokens as `str` slices of the source. tests/run
  already has small ones (viewstructs_u1_lexer_q72,
  lifetimes_xpart_w06_nested_parser).
- **The batch adds the rest of that style:**
  - LT1p-c: `&lexer` and `&parser` when they hold views;
  - LT2u: a program's own generic code given plain views (`id<str>`,
    `largest<str>`). **Not** a `HashMap<str, Id>`: a `[dyn]` holds only
    static strs, and `[dyn]` of a generic instance holding views isn't
    followed (OPEN_ITEMS §1h, found in SH0). Tables of names are `StrMap`
    and `StrSet`, with owned keys and `i64` ids;
  - LT2w: writable views through iterators.
- **What is missing:**
  - a hash map: SH0 built it (collections);
  - process spawning: SH0 built `process`;
  - shared ownership (no `Rc`/`RefCell`), which a compiler can do without by
    using arenas addressed by integer ids;
  - experience at scale: the largest Kl program in the tests is about 2,000
    lines, and klk will be 10–20 times that.

## 3. Principles

1. **The Rust klc is the oracle.** Every klk stage is judged against it on
   klc's own test suite: the same verdicts, the same IR (tests/ir.sums), and
   the same diagnostics where klk produces them. No stage merges on its own
   judgement of correctness.
2. **Safety comes from the Rust klc until klk has its own checker.** klk's
   source is compiled by the Rust klc, so klk is memory-safe even before it
   checks anything itself. A klk without the borrow checker must refuse to
   act as a checker: it says so, and it builds only code the Rust klc has
   accepted (SH4's `--trust` mode, below).
3. **Port, don't redesign.** klk follows klc's structure and pass order, so
   klc's plan sections, decisions (LD numbers) and tests apply to it
   unchanged. Where Kl forces a different shape (arenas instead of shared
   ownership), the difference is recorded.
4. **Write ordinary Kl.** klk should be the code a user would write. Where Kl
   gets in the way (a cost, a "not yet", slow compiles), record it in
   OPEN_ITEMS as a language finding. Don't work around it in silence.
5. **The same process as the language work**, lightened for SH0–SH4 (§6):
   design ahead, one design review, the designer builds, a built review, the
   oracle as the merge gate, the board, then merge; SH5 adds a fresh final
   verification. The same governing rule applies to any change to klc or the
   library that this work needs.

## 4. Milestones

Each milestone has its own branch and its own exit test. The sizes are
estimates in lines of Kl, tests not counted.

### SH0: the library a compiler needs (≈ 800–1,500)
- `HashMap<K, V>` and `HashSet<K>` with a `Hash` trait: owned keys first,
  then `str` keys once LT2u is in main. Open addressing or Robin Hood; the
  same API as Rust's where it exists.
- `os.spawn` / `os.run` (posix_spawn plus waitpid, through `extern fn`), with
  exit status and captured output. Temporary files made safely (klc's own
  `/tmp` finding from K6 applies).
- `String` building and formatting helpers that turn out to be missing;
  `text` additions such as char classes and number parsing.
- **Exit:** unit tests (`klc test`), doc tests, and the board.

### SH1: the front end (≈ 6,000–9,000)
- The lexer, parser and AST, with arenas and ids, and the module loader.
- **Oracle:** a canonical dump of the AST (an addition to the Rust klc, e.g.
  a hidden `klc dump-ast`) compared for every file in tests/, lib/ and the
  guide. Parse errors match in position and text.
- **Exit:** every file klc parses, klk parses to the same dump.

### SH2: names, types and checking, without ownership (≈ 12,000–18,000)
- Name resolution, modules and `use`; the type checker with generics, traits,
  inference, `dyn`, closures, operators, `Option`/`Result` and match
  exhaustiveness.
- **Oracle:** a typed-HIR dump from both compilers. Type errors match klc's
  texts for tests/fail programs whose refusal comes from typing.
- **Exit:** the same typed HIR on every program klc accepts.
- **Scope note (Graham, 2026-12-09; design ~/.cache/kl-sh2-tmp/sh2-design.md, reviewed):** the Rust
  in scope is ~37,000 lines (names, names/traits, types.rs and the messages were missing from the
  estimate above), so SH2 is **≈ 43,000 lines of Kl** (the review's ~46,000, less the ~3,000 deferred).
  **Shortest route to SH4:** SH2 builds first what klk's own source and the libraries it loads need
  (generics, traits, closures, iterators, f64, FFI); `dyn` (check/dyn_.rs, names/dyntrait.rs;
  not dyn_methods.rs, corrected at SH2b1: see SH4b below) and the machine part (devices, registers, handlers, atomics, waits) move to
  **SH4b**, after SH4. The SH5-file functions SH2 code branches on (regions' `of_fn`/`around`/`f8_sig`,
  plainargs' `admit_*`, callonly's `pending_arg`, viewparams' `view_pending`, `lt2u::mark`) are ported
  up to their answers and type effects; only their records are SH5's. Steps SH2a0 (klc's dump, landed
  alone with cmp.py 0/0/0), a1, a2, b1, b2, c, d, each with its own built review.
- **SH2b2's exit also names (the SH2a2 built review's MINOR 3; decided by Claude, for Graham to
  review):** names/traits.rs's check-side passes `missing_methods`, `impl_rules` and
  `impl_method_wheres` ported, their diagnostics compared per item through hook A's `pass` labels,
  names/traits.rs's site coverage reported in the hook-A form, and their three `FILE fn NAME`
  entries gone from klk/tools/unreachable.txt. (`own_wheres`, `local_param_copies`,
  `proj_stop_texts` and `normalized` land with SH2b2 or with SH2c's generic.rs, whichever reads them
  first; the rule-use obligations are viewparams' records, SH5's.)

### SH3: mono and lowering to LLVM IR (≈ 10,000–15,000)
- Monomorphisation, drops, closures, `dyn` vtables, the runtime calls, the C
  ABI, debug info (or a first version without it), and running clang.
- **Oracle:** tests/ir.sums. klk's IR must be byte-identical to klc's for
  each program and target (x86_64-linux, klausscpu-linux, klausscpu-none).
- **Exit:** tests/run passes with identical IR on all three targets.
- **The drop half (Graham, 2026-12-09):** automatic drops are planned by borrow.rs (`borrow::check`
  returns `drops::analyse`'s plans; `drops::apply` writes them into the HIR), after hoist.rs rewrites
  the HIR. SH3 therefore ports hoist.rs, `number_exits`, drops.rs and borrow.rs's CFG builder and
  move/drop-plan half (not the loans, the borrow checking or their messages, which stay SH5's), so
  that SH3 and SH4 reach identical IR. Mono re-runs that half on instances (mono.rs `check_funcs`).
  Adds ~3,000–4,000 lines. `dyn`'s vtables (mono_dyn.rs, lower/dyn_.rs) and the machine's lowering
  move to SH4b.

### SH4: the fixed point
- The Rust klc builds klk (stage 1); stage 1 builds klk (stage 2); stage 2
  builds klk (stage 3). Stage 2 and stage 3 must give identical IR.
- klk at this point checks types but not ownership, so it runs in a
  `--trust` mode: it says it doesn't check borrowing, and the build scripts
  use it only on code the Rust klc has accepted.
- On the board: stage 2 cross-built, then stage 3 built on the board by
  stage 2, with the IR compared with the PC's.
- **Needs (from SH1):** klk reads klc's library texts at run time (`--lib`,
  `KLK_LIB`; Kl has no `include_str`, OPEN_ITEMS §1h item 18). Before the
  fixed point either Kl gets `include_str` or klk's library path is pinned
  (stage 2 and 3 must read the same library files as stage 1).
- **Needs (from SH1): the stack.** klk runs on main's 8 MB stack and dies
  with a bare SIGSEGV on patterns ~2,800 deep (OPEN_ITEMS §1h item 21);
  frame sizes on klausscpu differ. Before the board stages: the pattern
  depth guard (Graham's decision: it newly refuses patterns more than 512
  deep), or klk's limit measured on the board. **Done at KF1** (2026-12-09):
  klc and klk count patterns in `nested` (512); the 8 MB stack on the board
  is still to be measured with the deepest 512-level inputs.
- **Exit:** the fixed point on the PC and on the board; klk's build time
  measured against klc's; and **`klk build klk/main.kl`'s IR byte-identical
  to `klc build --emit-ll klk/main.kl`** on x86_64-linux and klausscpu-linux
  (a difference stage 2 and stage 3 share is invisible to the fixed point
  alone; SH3e1's built review, MINOR 5). klk/main.kl is in `stages.py
  build`'s corpus at both targets, refused until then.

### SH4b: `dyn` and the machine, after the fixed point
- What SH2 and SH3 deferred (Graham, 2026-12-09): trait objects (check/dyn_.rs,
  names/dyntrait.rs, mono_dyn.rs, lower/dyn_.rs) and the machine (devices, registers, `wait`,
  atomics, `critical`, intrinsics, interrupt and `every` handlers, `contexts`, and their lowering).
  Neither klk nor a library it loads uses them. ≈ 3,000 lines in the checker, more in lowering.
- **Correction (SH2b1, 2026-12-09; R7):** check/dyn_methods.rs was listed here, but it isn't about
  trait objects: it is milestone E's built-in methods of `[dyn]T` (`push`, `reserve`, `pop`,
  `remove`, `insert`, `extend`, ...), which klk's own source uses throughout. It stays in SH2:
  `push` and `reserve` are SH2b1's (built), the methods that call lib/slice.kl's generic helpers go
  with generic calls (SH2c). Decided by Claude, for Graham to review.
- **Oracle:** SH2's and SH3's, with their "deferred" pending reasons removed.
- **Exit:** SH2's and SH3's exits on every program.

### SH5: ownership, borrowing and lifetimes (≈ 25,000–35,000)
- own.rs, borrow.rs, loans.rs, lifetimes, regions and every LT and VB rule,
  with their texts.
- This is the bulk of the work and the most soundness-critical part. Port it
  in the order the rules were built, each with its plan section's tests:
  V-a, V-b1, LT-S, LT1, LT1x, LT2, LT1+, LT2x, LT2w, LT2u, R9H, VBH, …
- **Oracle:** tests/fail (the same refusals and texts), tests/run (the same
  acceptances), and the batch's probe corpora (~/.cache/kl-*-review/probes),
  which give thousands of hard cases with known verdicts.
- **Reviews:** an adversarial built review per rule group, as for the
  language work. A program klk accepts and klc refuses is a BLOCKER.
- **Exit:** klc's whole suite with the same verdicts and IR; `--trust`
  removed.

### SH6: the tools and the switch (later, optional)
- `klc fmt`, `klc doc`, `klc test` and the language server in Kl. Then the
  decision whether klk becomes klc: the Rust klc kept as the bootstrap
  compiler (a pinned version that builds klk) or retired.

## 5. Risks

| Risk | What we'd do |
|---|---|
| Kl's costs (programs Rust accepts and Kl refuses) make compiler code awkward | Record each in OPEN_ITEMS with the klk code that hit it; fix the language where it's cheap (the costs from the batch's follow-ups first) |
| klc can't compile a 30,000-line program well: compile time, memory, mono limits, debug stack depth | Measure from SH1 on; split modules; fix klc where it is the bottleneck (these are klc bugs worth finding) |
| IR identity is too strict (ordering, names, temporaries) | Make klc's IR output deterministic first; compare normalised IR only where a difference is shown harmless |
| SH5's size and soundness risk | Gate each rule group as a milestone with a fresh verification; refuse when unsure (fail closed), as in the language work |
| klk on the board is slow | Expected, as for clang on the board; measure, and use the PC for the test suite |
| Two compilers drifting while the language changes | Freeze language work during SH5, or require each language change to land in both. From SH1: a change to lexer.rs, parser.rs, modules.rs's `load_files` or jlib.rs runs klk/tools/oracle.sh before it merges, or records the klk follow-up |

## 6. Decisions (Graham, 2026-12-07)

1. **Start after the batch:** yes. LT2w-b was deferred and LT2u-e shelved
   for it; SH0 starts once LT2u and VBH are merged and the full board run is
   done.
2. **Name and place:** **klk**, in this repo (a `klk/` directory), sharing
   tests/, lib/ and the plan.
3. **Process for SH0–SH4: lighter** than §3 principle 5: a design and one
   design review, the build, one built review, and **the oracle as the merge
   gate** (the same verdicts and IR as klc over its suite). No separate fresh
   final verification. The full pipeline, with a fresh final verification,
   returns for SH5.
4. **When Kl gets in the way:** record it in OPEN_ITEMS, work around it with
   a comment, and fix the language or klc only when it blocks the work or the
   fix is cheap.
5. **Agents:** up to 2 at once. Spend is kept low: mostly one agent;
   Sonnet for library, tooling, tests and measurement, Opus for reviews and
   the compiler core.

**Graham, 2026-12-08/09 (SH2's design review):**
6. **Shortest route to SH4:** SH2 builds first what klk's source and its libraries need; `dyn` and the
   machine part move to SH4b (§4).
7. **SH3 ports the drop half** of borrow.rs with hoist.rs and drops.rs (§4 SH3).
8. **No language work now:** let-chains, `|` alternatives that bind names, checked integer methods and
   LLVM lifetime markers stay recorded costs (OPEN_ITEMS §1h 22–25); klk's recursive dispatchers only
   dispatch (each arm a method).
9. **klc's oracle change** (`Diag.site`, `dump-ast --merged`, `dump-hir`) approved, landed alone as
   SH2a0 with its own cmp.py run and both suites.

Still open, to ask when they come up:
- a language freeze during SH5, or dual landing;
- whether SH6 (tools, and replacing klc) is in scope;
- how strict IR identity is (the default: byte-identical, normalised only
  where a difference is shown harmless).

## 7. Rough size and order

| Milestone | Kl lines (est.) | Depends on |
|---|---|---|
| SH0 library | 800–1,500 | main today (`StrMap`: owned keys, `str` lookups) |
| SH1 front end | 6,000–9,000 | SH0; LT1p-c for `&lexer` |
| SH2 types | ≈ 43,000 (was 12,000–18,000) | SH1; names as `StrSet` ids (not `str`-keyed tables) |
| SH3 mono and IR | 13,000–19,000 (with the drop half) | SH2 |
| SH4 fixed point | small | SH3 |
| SH4b `dyn`, machine | ≈ 3,000 + lowering | SH4 |
| SH5 ownership | 25,000–35,000 | SH4 |
| SH6 tools | 10,000+ | SH5 |

SH0–SH4 give a self-hosting compiler that type-checks, about 30,000–45,000
lines. SH5 makes it a full replacement. The estimates are from klc's Rust
line counts. Kl has no macros, so code klc generates with them (or
repeats) will be written out, and the estimates may run high.

## 8. SH0 as built (2026-12-08)

Branch `sh0` from beb41e6 (commits SH0-1 to SH0-6, then the built review's fix round, SH0-7 on). The design (docs/design is not used: a short
design was reviewed, ~/.cache/kl-sh0-review/review.md: 1 BLOCKER, 1 MAJOR, 6 MINOR, 3 NIT, all applied).

- **Four new library modules, none touching an existing one:** `hash` (the `Hash` trait, `Hasher`, a
  fixed FxHash-style hash with a murmur finalizer, no seed), `collections` (`HashMap<K, V>`,
  `HashSet<K>`, `StrMap<V>`, `StrSet`), `process` (`Command` with `status` and `output`, `ExitStatus`,
  `temp_file`, `temp_dir`, `remove_dir`, `is_file`, `is_dir`, `canonicalize`) and `ascii` (character
  classes, `digit_value`, `parse_u64` with exact overflow, `len_utf8`). **Why modules and not `os` and
  `text`:** klc emits every function, struct and extern declaration of every module a program loads, so
  an addition to `os` or `text` would change the IR of every program that uses them (the review's
  BLOCKER 1). klc changes: the library list (before `iter`), `YIELDING`, the `kl_os_` extern rule for
  `process`, the bare-metal refusal of `use process;`, and the runtime's new libc names in
  `RUNTIME_LIBC`.
- **Tables** keep entries in insertion order in dense arrays with an open-addressed index (linear
  probing, at most 3/4 full, backward-shift deletion, `remove` is `swap_remove`), so iteration order
  depends only on the operations. `keys()` and `values()` are slices (Kl can't write an iterator over
  pairs of pointers). Names for SH1: `StrSet.intern(s) -> i64`; keep `i64` symbol ids, not `str`
  slices.
- **`HashMap<str, V>` can't exist**, nor a view struct as a library table's key: OPEN_ITEMS §1h
  (12 limits with their code and workarounds). This corrects §2 and §7 above.
- **Runtime:** `kl_os_spawn` (posix_spawnp, an empty signal mask, default SIGPIPE and SIGALRM, pipes
  above descriptor 2, stdin from /dev/null when capturing), `kl_os_wait`, `kl_os_mktemp`
  (mkstemps/mkdtemp: random names, `O_EXCL`, 0600/0700), `kl_os_filetype`, `kl_os_rmdir`. `output()`
  drains stdout and stderr with one `poll` loop and closes both pipes before it waits.
- **Governing rule:** cmp.py (OLD klc-main-beb41e6): 3,003 programs, 17,844 builds, 0 newly refused,
  0 IR differences; diagnostics differ in 12 programs (the note listing klc's built-in libraries names
  the four new ones). No exception: the runtime's process helpers (klrt.c's `KL_PROCESS` part) are compiled only for a program
  that loads `process` (klc passes `-DKL_PROCESS` when the IR declares `@kl_os_spawn`), and the libc names
  they use (`PROCESS_LIBC`) are refused as `export fn` only in such a program; any other program's binary
  is main's.
- **Benchmark** (x86-64, -O2, one run, not gated; i64 keys 1e6 / `str` keys 1e5):

  | | insert | get | remove |
  |---|---|---|---|
  | Kl `HashMap<i64, i64>` 1e6 | 130 ms | 46 ms | 94 ms |
  | Rust std (SipHash) | 71 ms | 69 ms | 71 ms |
  | Rust std (the same Fx hash) | 30 ms | 15 ms | 29 ms |
  | Kl `StrMap<i64>` 1e5 | 12 ms | 7 ms | 13 ms |
  | Rust `HashMap<&str, _>` (SipHash / Fx) | 6 / 3 ms | 2 / 2 ms | 2 / 2 ms |

  (The Kl `StrMap` insert copies each key into a String.) Sources: ~/.cache/kl-sh0-tmp/bench/.
- **Left for SH1/SH3** (the review's gap list): `Command.current_dir`, stdin for `Command`, an
  ordered map (klc uses `BTreeMap` 28 times), `shift_remove`, set operations and `retain`/`drain`.
- **SH0-f (a ratchet, decided later):** klc emits every free function, struct and extern of every module a
  program loads, so **any later addition to `hash`, `collections`, `process` or `ascii` that is a free
  function, a struct or an extern changes the IR of every program that uses them** (and their ir.sums
  lines, which the SH0 programs now have). Methods are pruned; `Command.current_dir` (a field, perhaps a
  new extern) and an ordered map (a struct) are not. Test-only items are therefore kept out of the four
  files (tests/libtests/). Whether klc prunes unreached items of these modules, or such additions count as
  governing-rule exceptions listed program by program, is for SH1 to decide; nothing is built now.
- **The built review's fix round:** `Command` no longer has a count field and the runtime counts the
  arguments from the buffer's length (safe code can set any field of a pub struct: a memory error
  otherwise); `output()` returns the read error; `pipe2` and `mkostemps` with `O_CLOEXEC`;
  `StrSet.intern` probes once.

## 9. SH1 as built (2026-12-08)

Branch `sh1` from 57c3c08 (SH1-1 to SH1-7, then the built review's fix round, SH1-8 on). Design:
~/.cache/kl-sh1-tmp/sh1-design.md, reviewed (~/.cache/kl-sh1-review/review.md: 0 BLOCKER, 1 MAJOR,
7 MINOR, 6 NIT; the MAJOR, every MINOR and the NITs applied, NIT 4's Debug-escaping test at the fix
round). Built review: ~/.cache/kl-sh1-built-review/review.md (0 BLOCKER, 1 MAJOR, 3 MINOR, 6 NIT;
mergeable after the fixes, all taken in SH1-8 on).

- **The oracle in klc (SH1-1):** hidden `klc dump-ast [--tokens | --modules [--digest-builtin]] FILE`
  (src/dump.rs): Rust's `{:?}` of every token, tree node, `ModInfo` and region, then the diagnostics
  twice (the list as pushed, with every span, and rendered). `modules::load` is split into
  `load_files` (the loader) and `merge` (SH2's). cmp.py: 3,026 programs, 17,982 builds, 0 newly
  refused, 0 IR differences, 0 diagnostics differences (klc unchanged since).
- **klk (klk/, 10,263 lines of Kl in 12 files):** diag, symtab (interned names, fixed ids for the
  words the parser tests), wide (128-bit literal values), paths (Rust's `Path` on `/` paths), lexer,
  ast (arenas of plain data, ids, one shared list pool), parser (a port of parser.rs), jlib and
  modules (the loader before `merge`), dump, debugesc (which characters Rust's `{:?}` escapes, a
  table generated with klc's toolchain by klk/tools/esc_ranges.rs) and main (`klk dump-ast`, the
  same options and output as klc's, plus `--lib DIR`; a library directory that can't be read is an
  error, exit 2).
- **The harness** (klk/tools/oracle.sh, oracle.py, edge.py): every .kl of tests/, lib/ and
  examples/, the guide's blocks, the review probes found on the machine (counted apart, with a
  digest), the Kl literals of klc's unit tests (item-shaped ones, and all of parser.rs's; jlib.rs's
  and modules.rs's in the loader form), 153 edge files (depth 511/512/513 at every nesting site,
  patterns 512 to 25,000 deep, angle splits, tabs, CRLF, files that aren't UTF-8, names Rust's
  `{:?}` escapes, unreadable modules, files that reach rare messages and recovery paths, the
  reviews' probes) and 14,281 seeded mutants (deletions, truncations, swaps, and insertions of
  tokens, bracketed runs and keywords; every 8th also in the loader form); the loader form on
  cmp.py's 3,050 programs, on slices under `KLC_NO_I_LIBS` and `KLC_NO_J_LIBS`, and on every edge
  file; a coverage report of the message sites of lexer.rs, parser.rs (with the texts passed through
  `ident`, `int_lit`, `bound_ref`) and modules.rs's loader. A timeout, a klc status other than 0 or
  1, or stderr is a difference; known differences (edge.KNOWN) must still differ.
- **Result:** tokens 7,515, ast 21,796 and modules 5,499 inputs, all equal, and the one known
  difference differs; lexer sites 15/15 reached, parser 186/204 reached and 18 listed unreachable
  with their reasons (klk/tools/unreachable.txt), modules 8/8. The built review's 12 mutations of
  klk that change its behaviour each fail the gate (4 passed it before the fix round; 3 more are
  equivalent or nearly so, and one of those now fails too). klk built `--checked --leak-check`
  is equal on the corpus too. klc builds klk in 3.0 s. `klk dump-ast` is a little faster than
  klc's (parser.kl 14 vs 21 ms; 16,000 lines 30 vs 47 ms; `--modules` of klk itself 31 vs 42 ms;
  most of both is printing).
- **Stack:** klk runs on `main`'s 8 MB stack, klc on a 64 MB thread; patterns have no depth limit.
  klk takes ~2,800 pattern levels on 8 MB and ~22,700 on 64 MB, klc ~32,700; past its limit klk dies
  with a bare SIGSEGV. The harness runs klk with a 64 MB stack limit, and checks 25,000 levels as a
  recorded known difference. The depth guard that would remove it is Graham's decision (OPEN_ITEMS
  §1h item 21; SH4's needs). (Built at KF1: patterns count in `nested`, and nest_pattern_25000 is
  an equal comparison.)
- **Left out, in one place:** the parser's roles (the language server's highlighting) and the
  diagnostics' fixes (`klc fix`), both SH6; `load`'s `Files.context` loop (the language server's,
  SH6); `merge` (keys, `use m.{a}`, qualified names: SH2). klk reads klc's libraries from a
  directory (`--lib`, `KLK_LIB`, else `lib`), which SH4 must pin or replace with `include_str` (SH4
  above).
- **Kl limits found:** OPEN_ITEMS §1h items 16–21. None blocked; klc wasn't changed for them.
- **SH0-f** (additions to `hash`, `collections`, `process`, `ascii`): not exercised; klk's helpers
  are in klk/, so nothing was added to the libraries.

## 10. SH2a0 as built (2026-12-09)

Branch `sh2` from d2b4fe1. Design ~/.cache/kl-sh2-tmp/sh2-design.md with its Revision 1 (the review's
changes and Graham's decisions of 2026-12-08/09). SH2a0 is klc's change alone, plus klk's `merge`.

- **klc (SH2a0-1), hidden, no behaviour change:** `Diag::site` (`#[track_caller]` on
  `Diag::error`/`warning`, `Diags::error` and the message helpers; never rendered, not in the
  language server's JSON); `klc dump-ast --merged [--digest-builtin]` (the merged tree, then
  `Modules`: each module's imports, the keys, the items and the devices, sorted) and `--sites` (where
  each diagnostic was made); `klc dump-hir [--sigs] [--digest-builtin] [--target T] [--mmio M]
  [--lib]` (src/dump_hir.rs): after names (`--sigs`), or at check.rs's hook A (before
  `callonly::analyse`) and hook B (before `hoist_lends`), the declarations, the functions as
  S-expressions with types by structure, the tables in id order, then the diagnostics, the phase
  counts (`phases names N A N B N`, `-` where a hook wasn't reached), the diagnostics pushed while
  each item was checked (`item LABEL FROM TO`; the labels are listed under SH2a0-fix below) and the
  sites.
  Everything printed is destructured without `..` and matched without `_` (R5).
  - cmp.py against main d2b4fe1: 3,026 programs, 17,982 builds, 0 newly refused, 0 IR differences,
    0 diagnostics differences; run output: the same 11 noise programs as SH1.
  - The language server, klc against main d2b4fe1 on 238 tests/fail programs (open, wait for the
    diagnostics, ask for every diagnostic's code actions): all replies the same (607 diagnostics,
    40 quick fixes with edits). (klc has no `fix` command: its fixes are the server's code actions.)
- **klk (SH2a0-2):** klk/merge.kl (modules.rs's `merge`, `Modules` and its lookups, `module_clashes`,
  `check_ref` with the did-you-mean of diag.rs's `suggest`, now in diag.kl, and the `Rewriter`), and
  `klk dump-ast --merged`. Kl's shape: names are symbols, so `Modules`' tables are keyed by the key's
  symbol and each module's imports are a table beside `list`; the tree is rewritten in its arenas.
  Left out: `check_ref`'s quick fix (the language server's, SH6).
- **The harness:** the `merged` form (--merged --digest-builtin) on every loader-form input, and the
  coverage of merge's 15 `Diag::error` sites by klc's `--sites`; one new edge file (a name brought
  in that is a device's). Result: tokens 7,525, ast 21,806, modules 5,500 and merged 5,500 inputs,
  all equal (the recorded `nest_pattern_25000` stack difference in ast, modules and merged); lexer,
  parser and loader sites as at SH1; merge sites 15 of 15 reached.
- **R2's pending-tag script** goes with SH2a1, where the checker's verdicts it compares first exist.
- **SH2a0-fix (the built review: 0 BLOCKER, 1 MAJOR, 1 MINOR, 9 NIT):**
  - **MAJOR 1, R1's answers printed:** `marks` (LT2u's view marks of structs and enums, `j_lazy`,
    the promoted enums' `order_key`) in `--sigs` and at hooks A and B; each function's regions whole
    (`fnregions` in `--sigs`, a `regions` line in hook A's functions), with `sources`, `all_static`
    (per parameter, own and held) and `any_obj`; `Admitted` whole in `--sigs` and at A and B (with
    `str_collect`, `w_calls`, `own`, `own_values`, the R9 `closures`); at B `lt2x` (worked out
    without filling `Admitted`'s cache), `f8_fns` and `f8_fn`. Still left out, as SH5's records:
    `verdicts`, `view_verdicts`, `lt_leaves`, `t_outlives`, `inst_regions`, `own_instances`.
  - **MINOR 1, the items:** `fn K` (through retype's klc-bug check), `global K` (a `var`), `let K`,
    `extern K`, `assoc K`, `handler interrupt D.S` / `handler every N UNIT` (both interrupt paths),
    and the item-level passes `pass private_in_public`, `pass missing_methods`, `pass into_fixes`,
    `pass impl_method_wheres`, `pass impl_rules`, `pass c_library handlers`. A diagnostic in none of
    them (between names and hook A: none known; after A: by phase and site, R4) is in the "outside"
    group, compared in order once the pass that makes it is ported.
  - **NITs:** `#[track_caller]` on `mismatch_value` (1); klk's `sorted` is `sort_by`, `is_file` is
    `process.is_file` (2); edge files mod_pub12 and mod_pub13 (the `pubs.len <= 12` mutant now
    fails on mod_pub12) (3); diag.rs notes the panic-location effect (4); `dump-hir --test` (5);
    `ON` cleared at the end (6); hook B prints `renamed struct|enum ID OLD -> NEW` for what the
    passes after A renamed (7); `merged_lines` destructures `ast::Module` (8); the records (9).
  - **Determinism (design §2's first task):** the review ran `dump-hir` five times on 583 programs
    (release and debug), all stable; after the fix, 163 programs twice each with and without
    `--sigs`: 0 differences, 0 nonzero exits.

## 11. SH2a1 as built (2026-12-09)

Branch `sh2` (on 998f276, SH2a0-fix-3; main's merge commit cd0097a isn't in it, and sh2 merges
onto it cleanly). Design R7's step a1: names' collection without the
traits. klc isn't changed (SH3a0 owns src/dump_hir.rs meanwhile).

- **klk, new files:** types.kl (types.rs less `LlLayouts`: the interner, `type_name`, `subst`, the
  instances, the layouts, the view and owner predicates), hir.kl (hir.rs whole: arenas, `Plan`
  interned as `PlanId`, the two statement walkers, `Program`, and names/regions.rs's `FnRegions` with
  the `Program` methods that read it: `regions_of`, `sources_of`, `call_regions`, `call_sources`,
  `unvouched_result`, `two_lts`, `split_leaves`, `split_ty`), ovf.kl, attrs.kl, cdata.kl, cabi.kl
  (the checker half), device.kl (declarations), names.kl (`Globals` as `Names`, `resolve_in`, and
  collect's steps), regions.kl (R1's a1: `DeclLts`, `check_items`, `of_fn`, `around`, `f8_sig`),
  collect.kl (`collect`'s driver: the signatures, `c_names`, `c_globals`, `main`'s checks), and
  dumphir.kl with `klk dump-hir --sigs`. R1's other a1 decisions are types.kl's `is_pva`,
  `pva_writable`, `ro_pva`, `storable_arg` (plainargs' refusal) and `lt2u_mark`/`mark_views`.
- **What SH2a1 leaves pending** (`pending a2|const own|lib LABEL` in klk's dump): every trait and
  trait `impl` (and its methods); a type parameter's bounds and every `where` (the function, or each
  method of a bounded `impl`, is pending); a trait object, a projection or a qualified path in a
  signature; whether a type with an `impl Drop` or `impl Iterator` owns or iterates (`has_drop` and
  `is_iterator` ask, and the asking item is pending); a non-literal array length (`const`). A pending
  function's later checks (the one-input rule, `c_signature`, `test_signature`, its regions'
  diagnostics) wait with it, and `main`'s "no `main`" waits while an item of the program's own is
  pending (a trait step's refusal would silence it).
- **klc's runtime text:** klk reads runtime/klrt.c from `KLK_RUNTIME`, else `LIB/../runtime/klrt.c`
  (`cabi.reserved`'s names); klk's diagnostics have no quick fixes (SH2a0-f, accepted 2026-12-09).
- **The harness, form `sigs`** (klk/tools/sigs.py; decided by Claude, for Graham to review): klc's
  dump numbers instances, functions and parameters in the order its trait steps make them, so the
  comparison is per item, keyed by name: declared structs and enums, functions with their regions,
  globals, type parameters, devices and registers line by line less the id; klk's instances must be
  among klc's (one way: klc's trait steps make more), and no id is compared but the declared
  structs' and enums' (`struct-id`, `enum-id`, exactly), until SH2a2's whole `--sigs` and SH2d's id
  tables (SH3 lowers in klc's id order); the methods, name tables, `main`, `broken`, `layouts_ready`
  and `expansion_edges` less the pending or trait functions' entries. Pending items aren't compared,
  and R2's check (klk/tools/tags.py, from klc's dumps) fails any pending item whose tags don't hold
  its reason. Run on the programs, the review probes, the edge files, every 8th mutant and the
  KLC_NO_I_LIBS/KLC_NO_J_LIBS slice. The diagnostics, as built, were compared as a subset in a
  program with a pending item of its own; SH2a1-fix makes that per item (below).
- **Result (oracle.sh, 2026-12-09):** 48,584 comparisons, all equal except the recorded pattern-depth
  difference (limit 21, now listed for `sigs` too): tokens 7,540, ast 21,821, modules 5,502, merged
  5,502, sigs 8,219. In `sigs`: 112,114 functions and 114,229 declared types compared; 13,749 of the
  programs' own 31,785 functions pending (43%; R2's tags allow 14,320; 6,789 of the 13,749 only for a
  bound), and the libraries' trait `impl` methods pending in every program; 3,335 diagnostics
  compared exactly, over the 5,578 inputs compared exactly (1,803 of them with a diagnostic), and
  2,640 inputs compared as a subset, in which 504 of klc's diagnostics were excused; R2's check
  passes on every pending item. klk is 27,659 lines of Kl in 24 files; klc builds it in about 9 s.
  (Numbers corrected by the built review's NIT 1.)

### SH2a1-fix (the built review, 2026-12-09)

The built review (~/.cache/kl-sh2a1-built-review/review.md): 0 BLOCKER, 2 MAJOR, 4 MINOR, 6 NIT,
mergeable after the fixes. Fixed on `sh2` in SH2a1-fix-1 to -3; no klc change.

- **MAJOR 1, diagnostics per item** (R3): a klc diagnostic klk lacks is excused only when it, or a
  note of it, lies in the extent (klc's merged tree) of an item klk lists as pending, or it is "the
  program has no `main` function" held back while an item of the program's own is pending. Every
  other diagnostic is compared exactly, in klc's order and count, in every program; the review's
  sub1.kl (a refusal of a non-pending function in a program with a trait) is now caught. A struct's
  or enum's `#[derive]` is a trait step's: klk lists it `pending a2 derive NAME` (its item is still
  compared).
- **MAJOR 2, layouts aren't gated yet.** klc's `--sigs` prints no sizes, alignments or offsets, and
  klc isn't changed in SH2a1, so types.kl's `size_align`, `record_layout` and the enum layouts are
  compared only through what they refuse ("too large"). Mutant M3 (a record's alignment taken from
  its last field) passes the gate today. A layout corpus is in the edge files (edge.py `LAYOUT`:
  records with padding, nesting, arrays, tuples, enums with payloads, `Option` and `Result`,
  `#[repr(packed)]`, `packed(2)`, `align(N)`, unions, bitfields, generic instances, sizes near 1 TiB;
  each `main` prints `size_of`, `align_of` and `offset_of`): SH2b2's hook-A comparison will catch
  layouts through klc's folded constants, or SH3a0's dump if it prints per-type layouts, whichever
  lands first. Until then M3 isn't killed; the path that kills it is recorded here when it lands.
  **Gated since SH2b1-5 (2026-12-09):** the sigs form runs `dump-hir --sigs --layouts` on both compilers and compares every `layout` line (size, align, offsets; `bits` for unions and bitfields; `payload` and `variants` for tagged enums; `generic` for templates) whole when nothing in the input is pending, else klk's lines by name less the pending types' and pending functions' (klk/tools/sigs.py). The full sigs run: 6,514 inputs, 486,801 layouts compared, 0 differ. Mutant M3 (types.kl's `record_layout` taking the last field's alignment) fails it: 174 inputs differ, every one on a `layout` line (first `shapes.Grid size 14 align 2` against klk's `size 13 align 1`).
- **MINOR 1, site coverage:** the sigs form reports the message sites of names.rs,
  names/regions.rs and attrs.rs from klc's `sites` (a `#[track_caller]` function's site by its
  message, as its line is its caller's), and `--coverage-exit` fails on any not reached nor listed.
  Edge files (edge.py `SIGS`) reach 66 more, among them m2_around.kl, which kills mutant M2; the 7
  left are in klk/tools/unreachable.txt with their reasons (the parser never builds them, or only
  klc's libraries could). An edge file's first line `// sigs-flags: ...` passes dump-hir's flags
  (`--target klausscpu-none`, `--lib`).
- **MINOR 2:** klk prints `f8` and `marks lt2u` (R1's a1 answers). The marks, `j_lazy` and the
  promoted entries are compared over klk's types in klc's order; F8 exactly, or klk's `true` implying
  klc's while an item of the program's own is pending.
- **MINOR 3:** an `impl N` label must be one of klc's `impl-id`s, a `derive N` one of klc's items
  with `#[derive]`; the bounds tag matches a type parameter's bounds, not a lifetime's (`'b: 'a`).
- **MINOR 4, a recorded difference:** klc's `size_align` multiplies an array's size in u128 without
  saturating, so `[2^60][2^60][2^60]u8` is 0 bytes in klc (a soundness hole, OPEN_ITEMS) and too large
  in klk, which saturates (`wide.mul_cap`). klk is right; huge.kl (and the review's huge2, huge3) are
  in edge.KNOWN until klc is fixed.
- **NITs:** 1 the numbers above; 2 the branch base above; 3 hir.kl has `shown_msg` and
  `Program.regs`; 4 limit 27 reworded (a *writable* borrow); 5 the one-way instances and the ids
  above; 6 the decisions' costs (OPEN_ITEMS' SH2a1 row).
- **Result (oracle.sh --coverage-exit, 2026-12-09):** exit 0. 48,745 comparisons, all equal but the
  recorded differences (the pattern depth, limit 21; huge.kl, huge2.kl, huge3.kl): tokens 7,579, ast
  21,860, modules 5,524, merged 5,524, sigs 8,258. In `sigs`: 112,649 functions and 114,793 declared
  types compared; 13,761 of the programs' own 31,883 functions pending; 4,091 diagnostics compared
  exactly in 2,176 of 8,255 inputs, and 513 of klc's excused in 265 inputs (35 of them the held-back
  "no `main`"). Message sites: lexer 15/15, parser 186 + 18 listed, loader 8/8, merge 15/15,
  names.rs 117 + 2 listed, names/regions.rs 27 + 1, attrs.rs 27 + 4, none missing. (One edge file
  added after the run, sig_view_type_arg.kl, is equal in every form.)
- **The review's mutants, on a scratch copy of the fix's klk, through the sigs form:** M1 fails it
  (tests/fail/modules_unknown_types), M2 (m2_around.kl), M4 (tests/fail/union_decl_errors.kl), M5
  (sig_view_type_arg.kl, and the earlier review's probe f03_zip_alias_fn.kl), M6
  (tests/run/array_sum.kl); a klk that skips the several-views refusal fails it on sub1.kl and on
  tests/fail. M3 fails it since SH2b1-5 (the layouts gated, MAJOR 2 above).

## 12. SH2a2 as built (2026-12-09)

Branch `sh2` (on SH2a1-fix, 13fe991). Design R7's step a2: names' trait steps (names/traits.rs) and
gtraits.rs in klk. klc isn't changed.

- **klk:** traits.kl (new: `collect_traits`, `collect_impls`, `impl_methods`, `collect_derives`,
  `impl_heads`, `lang_traits`, `bound_instances` with `impl_args`, `impl_assoc`, `param_bounds` and
  `where_pred`, `view_targets`, `impl_signatures`, `impl_clashes`, and dyntrait.rs's `dispatch`, the
  trait tables' answer); types.kl gains gtraits.rs (instances interned as `Tg.Inst` nodes,
  `satisfies`, `project`, `impl_for_inst`, the built-in rules, unification and overlap) and ops.rs's
  predicates; names.kl gains `Globals`' trait methods (`resolve_bound`, `close_insts`,
  `bound_param`, `make_projs`, `project_named`, `resolve_qualified`, `push_local_bounds`, ...);
  regions.kl gains `writes_lifetimes` and `check_items`' trait and trait-`impl` arms. collect.kl runs
  the steps in klc's order, with the signatures' `Self`, local bounds and the one-input rule that
  waits for the traits' view targets (`later_one_input`).
- **Left pending:** a trait object (`pending SH4b`: dyn_.rs, dyn_methods.rs, names/dyntrait.rs's
  `resolve_dyn` and `dyn_later` are SH4b's) and a non-literal array length (`pending const`). A trait
  step that meets one makes its item pending (`impl KEY`, `trait NAME`, `fnsig KEY`).
- **Not ported (decided by Claude, for Graham to review):** names/traits.rs's steps that check.rs
  runs (`missing_methods`, `into_fixes`, `impl_rules`, `impl_method_wheres`, the rule-use
  obligations) and the tables only check reads (`own_wheres`, `local_param_copies`,
  `proj_stop_texts`, `normalized`): SH2b2's, with the checker that reports them (design §1 row 2,
  R7's "rows 1–2"; klc's hook-A dump labels them `pass ...`; corrected from "SH3's" by the built
  review's MINOR 3), and the rule-use obligations are SH5's records. A diagnostic's quick fix stays
  unported (SH2a0-f).
- **The harness, form `sigs`:** the trait items are now compared: each trait's block (with its
  methods, associated types and constants) by name, each `impl` by key, the type parameters'
  bounds and instances, the functions' `trait_fn`, `wheres`, `local_bounds` and
  `local_assumptions`, and the trait tables (`trait-table`, `trait-multi`, `assumption`, `value`,
  `proj`, `lang`, `trait-id`, `impl-id`, `bound-refs` by trait, `where_spans`, `proj_stops`,
  `asserted`, `missing`, `pending_mixed`). Not compared: klc's raw `table` lines and check's lines
  (`admitted`, `own_list`, `linux_lib`); the LT2u marks and F8, and the diagnostics per item, as in
  SH2a1-fix. R2's tags: a trait object is SH4b's.
- **Result (oracle.sh --coverage-exit, 2026-12-09, on SH2a1-fix):** exit 0. 48,750 comparisons, all
  equal but the recorded differences (the pattern depth; huge.kl, huge2.kl, huge3.kl): tokens 7,580,
  ast 21,861, modules 5,525, merged 5,525, sigs 8,259. In `sigs`: 855,246 functions compared and 360
  pending, all the programs' own (of 31,886; SH2a1-fix: 13,761, and every library trait method),
  114,806 declared types compared and 55 pending; 4,732 diagnostics compared exactly in 2,496 of
  8,256 inputs, 60 of klc's excused (inside a pending item) in 26 inputs; no input is compared as a
  subset any more (SH2a1 as built: 2,640). Message sites as at SH2a1-fix, none missing. R7's exit
  holds: `--sigs` equal on every input but the SH4b items, `const` still pending. klk is 33,582 lines
  of Kl in 25 files (traits.kl 2,239).
- **The SH2a1 fix check's follow-ups (SH2a1-f), done here:**
  - MINOR 5: a note in a pending item excuses a diagnostic only when klc made it outside the files
    klk ports (by klc's `sites`; sigs.py `PORTED`), as check.rs's constants at an array length; a
    diagnostic made in a ported file is excused only by its own span. Derives aren't pending since
    SH2a2's trait step, so their extent no longer excuses anything, and the derive refusals (attrs.rs
    390, 400, 405, names/traits.rs 988-1010) are compared: NIT 9's three sites are klk's from here.
    The fix check's probes are edge files (`fx_*`); n4 and d1-d4 fail a klk that drops their
    diagnostics.
  - NIT 7: a diagnostic made outside the ported files at a top-level `let`, while a `const` item is
    pending, is excused (c1, c2 equal).
  - NIT 8: layout_unions.kl (a packed struct holding a union, bitfields in a union) and
    sig_packed_bits.kl (packed bitfields, refused). **Exit criterion of the step that gates layouts**
    (klk's `layout` lines against SH3a0's `klc dump-hir --layouts`, on sh2 once sh3 merges, or else
    SH2b2's hook A): mutant M3 (a record's alignment from its last field) fails the gate.
    Met in SH2b1-5: both files' `layout` lines are compared and equal, and M3 fails the gate (§11
    MAJOR 2).
  - NIT 10: huge.kl's third struct is `Fits` (`Ok` was refused as the built-in).
  - Site coverage of SH2a2's own file (the coordinator's ask before the review): the sigs form
    reports names/traits.rs too (gtraits.rs and check/ops.rs have no diagnostic sites). Its
    collection steps' sites no corpus program reached are reached by four edge files
    (`sig_traits_*`), which found one klk bug: `type_span` didn't answer for a trait (klc's shares
    the types' namespace), so a trait defined twice got klc's unreachable "defined twice" instead of
    "already the name of a type", and `broken` lacked it; fixed in names.kl. Listed in
    unreachable.txt: the functions `--sigs` never runs (`missing_methods`, `impl_rules`,
    `impl_method_wheres`: check.rs's, SH2b2's; listed by function, `FILE fn NAME`), and two sites
    with reasons (a trait defined twice, `Drop` for a non-struct; a third, a projection with no
    candidate's binding, was reachable: SH2a2-fix).
  - The harness after them (`--coverage-exit`, exit 0): 48,807 comparisons, all equal but the
    recorded differences; `sigs` 8,272 inputs, 361 own functions and 56 types pending, 4,736
    diagnostics compared exactly in 2,503 inputs, 62 excused in 28; sites as before, none missing.
  - With names/traits.rs gated (`--coverage-exit`, exit 0): 48,827 comparisons, all equal but the
    recorded differences; `sigs` 8,276 inputs, 4,763 diagnostics compared exactly in 2,507 inputs, 62
    excused in 28; names/traits.rs 66 sites reached and 13 listed, none missing.

### SH2a2-fix (the built review, 2026-12-09)

The built review (~/.cache/kl-sh2a2-review/review.md, at 4b3b553): 0 BLOCKER, 2 MAJOR, 5 MINOR,
6 NIT. Fixes SH2a2-fix-1..5:

- **MAJOR 1:** every derived `impl` has key 0, so sigs.py's `impl` dict kept one per program (mutant
  a15, a derived `impl`'s params left empty, passed). Now, where nothing is pending, every `impl` line
  is compared in klc's order (ids too); where something is, by key, a derived one by its trait and
  type. rv4_u12_derive_generic.kl kills a15.
- **MAJOR 2:** gtraits' and ops' built-in answers are gated by edge files: sig_answers_derivable,
  _iteration, _convert, _arith and _bits ask 42 bounds (`Copy`, `Clone`, `PartialEq`/`Eq`,
  `PartialOrd`/`Ord`, `Debug`, `Display`, `hash.Hash`, `Iterator`, `DoubleEndedIterator`,
  `FromIterator` (with the `Option` rule), `Sum`, `Product`, `Fn`/`FnMut`, `From`, `Into`, `TryFrom`,
  `TryInto`, `Index`/`IndexMut`, every operator and assignment-operator trait with matched and
  mismatched operands, `Neg`, `Not`) of 35 kinds of type (each integer width class, `bool`, `f64`,
  `str`, `String`, unit, the pointer kinds, `box`, arrays, vectors, slices, tuples, `Option`,
  `Result`, structs with and without `Drop`, a union, an enum, a derived struct, a function type, a
  range, an iterator, a generic struct) through an associated type's bound, `--sigs`' way of asking
  them; plus the review's probes u7, u8b, u10, u11 (edge `rv4_*`). Mutants a6, a7, a8, a18 and a19
  fail the gate.
- **MINOR 1:** where nothing is pending (most inputs), instances are compared both ways in klc's
  order, so their ids too. **Kept "klk's among klc's" only where something is pending** (decided by
  Claude, for Graham to review): a pending item may leave instances unmade, and a pending
  function's parameters may make instances klc's trait step never asks for; the `impl`s there are
  compared by key.
- **MINOR 2:** "`...` can't be worked out here" is reachable (a projection deeper than klc makes
  projections, the review's u1 and u2, now edge files); its unreachable.txt entry is gone, and
  mutant a17 fails the gate.
- **MINOR 3:** the check-side trait passes are SH2b2's, not SH3's (here, OPEN_ITEMS,
  unreachable.txt); SH2b2's exit names `missing_methods`, `impl_rules` and `impl_method_wheres`
  (§4 SH2).
- **MINOR 4:** R2's SH4b tag reads a function's or trait's signature, not its bodies (tags.py
  `no_bodies`, used by tag_check too): a `dyn` only in a function's body (u6, an edge file) can't
  make a signature pending; for globals, see the fix check's F2 below.
- **MINOR 5:** OPEN_ITEMS §1h item 32 reworded (no `take`/`as_ref` method and no `var` binding in a
  pattern; the built-in `take(&field)` moves an owner out); item 33's cost too. klk's `rule_hits`
  uses take, push and put back.
- **NITs:** 1 and 2 (OPEN_ITEMS' numbers; the pending globals, traits and `impl`), 3 (`PORTED` names
  src/check/ops.rs) and 5 (the workarounds commented at their sites) done. **NIT 4** was
  deferred here on a false reason (that klc's line prints no span); it is done in SH2a2-fix-6, below.
  **NIT 6** (klc takes an
  associated type's bound's default `Rhs = Self` as the trait's `Self`: a wrong refusal) goes to
  KF1; traits.kl follows when KF1 merges.
- **Pending, all told (NIT 2):** 361 of the programs' own 32,012 functions (351 SH4b, 10 `const`), 56 declared types (21 SH4b,
  35 `const`), and, as the review counted at 4b3b553, 212 globals (183 SH4b, 29 `const`), 3 traits
  and 1 `impl`.
- **The harness (`--coverage-exit`):** exit 0. 48,934 comparisons, all equal but the recorded differences:
  tokens 7,624, ast 21,905, modules 5,551, merged 5,551, sigs 8,303. In `sigs`: 859,447 functions
  compared, 361 pending; 116,886 declared types compared, 56 pending; 6,189 diagnostics compared
  exactly in 2,528 inputs, 62 excused in 28. Sites: names.rs 117 + 2 listed, regions.rs 27 + 1,
  attrs.rs 27 + 4, names/traits.rs 67 + 12; none missing.
- **Mutants** (the sigs form of the gate, stopping at the first difference): all 13 fail. The review's a15
  (first at tests/run/fixes_review_trait_fns.kl), a17 (u1), a18 (u10), a19 (u11), a6
  (tests/fail/gtraits_decl), a7 (u10), a8 (u8b); SH2a1's M1, M2, M4, M5, M6 and sub1; M3 waited for
  the layout path, and fails it since SH2b1-5 (§11 MAJOR 2). (The harness also reads the review's probes on this machine; checked apart, the
  edge files alone kill them: sig_answers_derivable kills a6, a7, a18 and a19, sig_answers_arith
  a8, rv4_u12 a15, rv4_u1 and rv4_u2 a17.)
- **The fix check** (review.md "Fix check", at 1f01349): 0 BLOCKER, 0 MAJOR, 2 MINOR, 1 NIT,
  mergeable; on the repo's own corpus (no review probes) every mutant that isn't equivalent fails but
  M3. SH2a2-fix-6:
  - **F1 (NIT 4 done):** klc's `bound-refs` line is `{:?}` of `(trait, BoundRef)`, spans and all; klk
    prints the same form (dumphir.kl through dump.kl's `bound`, now public), and sigs.py compares the
    line whole, so which written bound stands behind each trait is gated.
  - **F2:** `no_bodies` also drops closure bodies (`body: Expr { ... }`) and a global's initializer
    (from `, init: `): a global's signature is its declared type. The fix check's g1 (a `dyn` only in
    a global's initializer closure) is edge file rv4_g1_dyn_global_init.kl; a false `pending SH4b
    globalsig G` in its klk output now fails the tag check ("its tags are none").
  - **F3:** OPEN_ITEMS' SH2a2 row has the post-fix numbers and fixes 1..6.
  - The harness after them: exit 0. 48,939 comparisons, all equal but the recorded differences (tokens 7,625, ast
    21,906, modules 5,552, merged 5,552, sigs 8,304); `sigs` 859,538 functions compared, 361 pending
    (of the programs' own 32,015), 116,898 types compared, 56 pending; 6,189 diagnostics compared
    exactly in 2,528 inputs, 62 excused in 28; sites as above, none missing.

## 13. SH2b1 as built (2026-12-09)

Branch `sh2` (from main 8f5a13d; main ba6bfcb merged in for SH3a0's `--layouts`). Design R7's row
SH2b1: FnChecker's core and C calls in klk, with klc's hook-A HIR as the oracle. klc isn't changed.
Commits SH2b1-1 to SH2b1-11, then main 49c9607 (SH3a1's hirio.kl) merged in, then the
records.

- **klk:** check.kl (new, ~7,500 lines: `Ck`, check.rs's function loop and FnChecker's core:
  blocks, statements, locals and scopes, places and read-only reports, literals, names, `if`,
  `while`, `loop`, `for` over sequences and views, `break`/`return`, operators and ops.rs's built-in
  answers, `==`, casts, index and slice, `&`, `*`, `alloc`, `box`, fields and struct literals,
  arrays, strings, `size_of`/`align_of`/`offset_of`, the built-ins, `print`/`format`, calls of
  functions, methods, inherent functions and C functions (FFI, `extern`, `export`), `take`/`swap`;
  cdata.rs's `union_access`, `bit_fits` and `bitfield_no_view` and `intrinsic_ok`, ported ahead
  because they are small); uses.kl (closures.rs's `Walk` and `writes_through`, R1's own::walk_*);
  dumphir.kl's hook-A printer (functions, locals, the regions line, the expression tree, the
  per-item diagnostic ranges, `--digest-builtin`); R1's b1 items in types.kl (`strip`,
  `local_of_place`, `ro_pva`).
- **Left pending** (`fn ID "KEY" pending STEP`), by the step R7 gives the construct, and where R7
  doesn't say, by the nearest (decided by Claude, for Graham to review):
  - **b2:** variants and `E.from_int`, `Option`/`Result`/range/`f64` methods, globals, ranges and
    range or pattern `for`, int-to-C-enum casts, asserts, a C variadic call's extra arguments, a
    signature with a non-literal array length;
  - **c:** generic types' and traits' associated calls (`T.f`, `Self.f`), generic struct literals,
    trait-method calls, inherent constants (`T.N`), a user `Index`, user operators, `Formatter`
    methods, a function's own `where`;
  - **d:** closures, `Fn`-bounded calls, iterator loops, the D_METHODS (`iter`, `into_iter`,
    `bytes`, `copied`, `cloned`, `sort*`, `retain`, `unzip`, `fetch_update`, `rev`, `next_back`);
  - **SH4b:** `dyn`, atomics, device paths and registers, shared and misaligned views,
    `wait`/`critical`, `free`/`clone` of a `box dyn`, linux_calls' records.
- **R1's b1:** `mark` and `literal_formable` sit at generic struct literals and generic variants
  (check.rs 5788, 7751), which are c's and b2's, so they go with those steps.
- **R7 corrected:** dyn_methods.rs was placed in SH4b, but it is milestone E's `[dyn]T` methods
  (`push`, `reserve`, `pop`, ...), which klk itself uses. b1 ports `push` and `reserve`; the
  slice-helper methods (generic helper calls) pend c. §4's scope note and SH4b now say so.
- **SH3a1's asks (SH2b1-6):** `K_SINST`, `K_EINST`, `K_ENUM`, `K_RANGE` are `pub`; `RegAccess`'s
  fields are `lo, width`, as klc's; call ids are one count from 1, 0 meaning none, as klc's, and the
  printer prints `id` when it is above 0.
- **The layouts gate (SH2b1-5):** klk prints and compares `layout` lines in the sigs form
  (`--layouts`); 486,801 compared, 0 differ; mutant M3 now fails the gate in 174 inputs.
- **Closure types (SH2b1-8):** dumphir.kl named a closure's struct by `shown`
  (`{closure@main.kl:12:15}`), klc's dump by `key` (`main.{closure#0}`, dump_hir.rs:240), found by
  the SH3a1 review. No gate could see it: klk makes no `ClosureDef` before d's step; `--sigs` has no
  closure types (klc makes them in FnChecker, after hook A; none in 45 closure-heavy programs' sigs
  dumps), and in the hir form a function with a closure is pending d. d's step compares them first.
- **The harness, form `hir`** (now in the default forms): per function, klc's and klk's hook-A
  blocks, built-in modules' functions by digest; a pending function must carry the step's tag
  (R2: tags.py's `fn_tags` from klc's HIR, the diagnostic sites of its items, and, for what klc
  refused (`{error}`), its source: `source_tags`, decided by Claude, for Graham to review); each
  checked function's diagnostics exactly (R3). An ungated measurement reports the klc sites reached
  in checked functions with equal diagnostics.
- **Kl limits:** OPEN_ITEMS §1h items 34–37.
- **`source_tags`' loosening, measured** (ungated report line): of the 362,525 pending functions
  in the corpus (no mutants), 133 pass the tag check only by their source's tags (SH4b 27, b2 33, c
  29, d 44); in klk's own source, 4 (all c).
- **klk's own source** (`klk dump-hir klk/main.kl`, equal to klc's): 1,854 of its own functions,
  454 checked and equal, 1,400 pending (b2 1,229, c 97, d 74, SH4b 0); of the 386 built-in
  functions it loads, 158 checked (by digest), 228 pending.
- **The oracle** (`--coverage-exit`, all forms, 300-file mutants): 57,283 comparisons. tokens 7,635,
  modules 5,552, merged 5,552 and sigs 8,314 inputs all equal (sigs: 860,693 functions, 117,055
  types and 607,119 layouts compared, 6,189 diagnostics exact, 62 excused); its six differences (five
  mutants' tags, ast deep30000.kl) were fixed or recorded in SH2b1-11, and the rerun of ast and hir
  is clean: ast 21,916 inputs equal; hir 8,314 inputs equal, 408,178 functions compared (393,008 by
  built-in digest), 1 differs (huge3.kl, KNOWN), 0 pending wrongly, 461,374 pending (SH4b 1,205, b2
  247,772, c 164,788, d 47,609), 1,118 diagnostics compared exactly. Without mutants: 6,524 inputs,
  320,762 functions compared, 362,525 pending, 694 diagnostics. Recorded differences: huge*.kl
  (klc's u128 wrap), nest_pattern_25000.kl and deep30000.kl (stacks). Message-site coverage: none
  missing. Sites reached (not gated): 131 klc sites; of check.rs's 200 sites outside the later
  steps' functions, 84.
- **After merging main 49c9607 (SH3a1):** hirio.kl reads klc's `RegAccess` field `.0` into `lo` and
  `.1` into `width` (the SH3a1 built review's MINOR 1) and uses types.kl's `K_*` (NIT 1). `klc test
  klk/main.kl` 20 passed; `klc fmt --check klk` clean. `stages.py roundtrip --every 2`, seeds 1 and
  2: 2,441 programs × targets, 7,323 dumps, all equal three ways (hook reached 5,606), 0 klk
  failures.
- **The SH3a1 fix check's merge condition (MINOR 6):** the reviewer's cross-check
  (~/.cache/kl-sh3a1-review/scripts/xcheck.py and xsigs.py, with probes/xcheck-probe.patch on a
  copy of the merged klk/; klc main ba6bfcb), the whole corpus: klc's raw B dump read by hirio and
  printed by dumphir.kl's plain printer against klc's plain hook A: **4,288 equal, 0 differ** (594
  never reach A). The script's ` bytes[..]` mask had to go: SH2b1's printer prints them now, as
  klc's does (with the mask: 11 differences, all such strings). xsigs, hirio's tables by the sigs
  printer against klc's `--sigs`: 4,284 equal, 4 differ, the same four as the review's (klc's own
  `name` text for `dyn` types at collection). The SH3 builder makes it a standing gate.

### SH2b1-fix (the built review, 2026-12-09)

The built review (~/.cache/kl-sh2b1-review/review.md): 0 BLOCKER, 2 MAJOR, 6 MINOR, 4 NIT. Fixed
on branch `sh2b1-fix` (from c02b862, main 1bdd93a (KF1) merged in, SH2b1-13 cherry-picked) in
SH2b1-fix-1 and -2, then merged into `sh2`. No klc change.

- **MAJOR 1, b1's own sites mapped to later steps.** tags.py maps the sites SH2b1 ported to b1:
  dyn_methods.rs up to the library helpers' calls (c's after them, `PART_FILES`); cdata.rs's
  `union_access`, `bit_fits`, `bitfield_no_view` (`union_compare` and `holds_union` b2's,
  `PART_FNS`); `intrinsic_ok` left SH4b's list. "operator `X` can't be applied to T" and "cannot X
  a value of type T" are c's only when T isn't built in (a type of the program's or a parameter,
  whose helps are user_ops.rs's); on a built-in type they are b1's refusal. The field
  did-you-mean rule is gone (b1's). "has no method" and "has no function `f` here" stay c's: klc
  builds them from traits.rs's `traits_visible`, generic.rs's `own_where_note_ty` and
  iter_for.rs's `iterator_method_note`, and klk pends c on every method call it doesn't resolve
  (decided by Claude, for Graham to review). klk ports dyn_methods.rs's `[dyn]str` and
  view-element refusals, and gives a `[dyn]` method back to the field lookup when lib/slice.kl's
  helper isn't loaded (`KLC_NO_I_LIBS`). The review's mutants M and N fail the gate (below).
- **MAJOR 2, `E.f()`:** a non-generic enum's own function is b1's (`assoc_call`, and `E.f` by
  `method_value`), as a struct's; edge file b1_enum_assoc.kl. `source_tags`' trait-method rule
  leaves out the names the program's types have as inherent functions (`Shape::area`).
- **MINOR 1:** the hir and sigs forms run each program with its own `// flags:` options
  (`--target`, `--lib`, `--mmio`) and once more for each other target its `// targets:` line
  names (`linux`: klausscpu-linux, `baremetal`: klausscpu-none). Mutant O (bare-metal `syscall`)
  fails the gate.
- **MINOR 2:** edge files b1_cast_bool.kl, b1_loop_var_write.kl, b1_slice_as_str.kl, each b1
  construct alone; mutants E, H and J fail the gate.
- **MINOR 3:** p_extend.kl: `.extend(` and `.extend_from_slice(` are c by source (their helpers'
  type-argument refusals come from names.rs, no site tag). cm12000.kl and m12000.kl are KNOWN klc
  crashes (KF2, OPEN_ITEMS "For a klc fix stream").
- **MINOR 4, frames:** klk/tools/frames.py lists klk's frames from objdump. On the recursive
  checking path (x86-64, -O2): `Ck.expr` 408 B, `binary` 3,592, `call` 2,440, `field_access`
  2,440, `addr_of` 4,424, `name` 5,048, `index` 328, `block` 184, `if_expr` 648. R6's 2 KB budget
  is exceeded by four; the budget is relaxed to what fits: every nest_* edge file (511 and 512
  levels of each kind) compares equal with klk on an **8 MB** stack (`--stack 8`: ast, sigs and
  hir, 56 inputs each). Recorded, not changed (decided by Claude, for Graham to review).
- **MINOR 5:** the hir report counts the pending functions whose own step is among klc's HIR or
  site tags (not only a later one, and not by source).
- **MINOR 6:** deep30000.kl's KNOWN entry says it is a klc crash (KF2); OPEN_ITEMS records the
  family.
- **NITs:** 1, the sigs report counts only the layouts compared (a layout klc has and klk lacks
  isn't flagged while something is pending: a pending body's types, a `dyn` call's argument
  tuple, are klc's alone); 2, OPEN_ITEMS §1h 31, 35 and 36 reworded (`-> str<'static>`; Rust
  refuses the same; Kl's own gap is `match &o`); 3, `let`'s extended temporaries go in front of
  the queue, as klc's `insert(k, s)`; 4, the hir report counts klk's diagnostics outside every
  function item (loader and signature diagnostics, not compared by R3).
- **This branch only** (sh2 has SH2b2-1 and -2): a range literal checks its ends, an error in one
  being the range's; `==`/`!=` with a user `PartialEq` and the order with a user `PartialOrd`/`Ord`
  are c by source. Found by the runs: a library enum's variants (`cpu.Sr.TLB_HI`) are b2 by
  source (klc hides them under a call `intrinsic_ok` refuses); a number type's associated call
  is c only when a trait seen there has the name.
- **klk's own source** (`klk dump-hir klk/main.kl`, equal to klc's): 614 functions checked and
  equal (158 by digest), 1,634 pending (b2 1,367, c 176, d 91), every one with its own step's tag
  among klc's HIR or site tags; **none** pends by its source's tags alone (the 4 c's before MAJOR 2
  were `IntTy::of`-style inherent functions the trait-method rule read as trait calls).
- **The oracle on SH2b1-fix-1** (`--coverage-exit`, all forms, 300-file mutants): 57,676
  comparisons, **all equal** but the six KNOWN (ast and hir of deep30000.kl, cm12000.kl,
  m12000.kl; each still differs, as recorded). tokens 7,666, ast 21,916, modules 5,568, merged
  5,568, sigs 8,479 (875,417 functions, 119,218 types, 615,729 layouts compared; 6,261
  diagnostics exact, 70 excused), hir 8,479 inputs (the flags and targets runs included): 416,999
  functions compared (401,678 by digest), 0 differ, **0 pending wrongly**, 466,986 pending (SH4b
  1,426, b2 251,957, c 165,635, d 47,968), 466,754 of them with their own step's tag; 1,089
  diagnostics compared exactly; 192 pass by source tags alone (not gated). Message sites: none
  missing.
- **The review's 15 mutants (A to O), rerun on SH2b1-fix-1** (hir form, no seeded mutants, the
  review's scripts/mkmut.py replacements): **all 15 fail the gate**; E, H and J on the new edge
  files, M on tests/fail/lt2u_g06_default_targ_str.kl, N on tests/fail/struct_errors.kl, O on
  tests/fail/cpu_syscall_baremetal.kl at `--target klausscpu-none`.
- **Merged into `sh2`** (over SH2b2-1 to -5): the range literal is SH2b2-2's `range_lit` (this
  branch's end check dropped), `E.V` and `E.V(..)` are SH2b2-5's variants first, then an enum's own
  function (`assoc_call`, `method_value`); tags.py keeps SH2b2-3's `?` rule. tests/run and
  tests/fail compare with 0 differences after the merge.

## 14. SH2b2 as built (2026-12-10)

Branch `sh2` (on SH2b1's; SH2b1-fix merged in after SH2b2-5). Design R7's row SH2b2: patterns,
`match` and coverage, `Option`/`Result` and `?`, ranges, `f64`, constants and globals, and the
check-side trait passes, with klc's hook-A HIR as the oracle. klc isn't changed. Commits SH2b2-1
to SH2b2-9 (33be1e2), then the built review's fixes SH2b2-fix-1 on `sh2b2-fix`, merged into `sh2`.

- **klk:** check.kl (~13,800 lines now): patterns (bindings, `@`, ranges, slices, tuples,
  structs, variants), `match`, `if let`, `while let`, `let`-`else`; cover.kl (new, 743 lines, a
  port of coverage.rs: constructors, wide ranges split, specialisation, the `tried` set, witnesses,
  the step limit, range-overlap warnings); tuples, labelled blocks, range values and range `for`
  (stepped ranges, the range adapters); `Some`/`None`/`Ok`/`Err`, `?` and its error conversion;
  `Option`/`Result`/range methods and fields (combinators pend d); non-generic enum variants,
  `E.from_int`, int-to-C-enum casts; asserts; C variadic calls (cabi's promotions, the i128 fold
  helpers); `f64` (float.rs); unions; constants and globals (`check_globals`, `const_global` with
  its cycle message, `fold_const`); the passes `missing_methods`, `impl_method_wheres`
  (with `normalized`) and `impl_rules`, printed as hook-A `pass` items (their fixes aren't printed).
- **No step b2 is left pending.** `Pend.Const` still maps to b2 (check.kl's `pend_step`,
  `resolve_type`): a length the hook couldn't work out, never hit, and now refused by the gate
  (BUILT = b2): fail-closed (the review's NIT 2).
- **Array lengths in signatures** (`[T; N]`, `N` a constant): names.kl evaluates them while it
  collects, but the evaluator is the checker's, and check.kl imports names.kl. Names holds
  `len_hook`, a function value check.kl sets; it builds a whole checker for the constant and
  hands that checker's HIR, globals and constants to the next `new_ck` through check.kl's
  module-level `var PRE` (OPEN_ITEMS §1h item 41).
- **The harness:** hirform's `BUILT = 'b2'` (a pending b2, or earlier, fails); globals compared
  (lines, values, pending steps) and the three passes' items compared as labels; oracle.py counts
  traits.rs's pass sites as reached (unreachable.txt drops them).
- **Decisions for Graham** (decided by Claude, for Graham to review):
  - a pending global is gated by its line's HIR tags, a generic enum's instance (c), its item's
    diagnostic sites, and its declaration's source (`global_source_tags`: `dyn` → SH4b, a closure
    or combinator → d, a trait's method called → c);
  - a function using a klk-pending global may pend that global's step (5 uses, all fair; it applies
    even when the global's type is written);
  - "a trait's associated constant isn't one here" → c (generic.rs's);
  - an atomic operation on a `shared` variable → SH4b by source (fixed to the `shared` names by
    the review's MINOR 1);
  - `Pend.Const` → b2 left as it is (above).
- **Measured, not fixed (the review's NITs 1 and 3):** the new recursive paths have big frames
  (fold_const 2,872 B, sub_pattern 2,424 B, check_coverage 3,512 B, Cov.useful 2,408 B; R6 asks
  for dispatch-only bodies): the 500-deep pattern, `Option` and constant probes pass at an 8 MB
  stack; split them when klk runs on the board. Coverage takes about 4× klc's time
  (tests/fail/match_too_complex.kl: 5.6 s against 1.4 s, ~42 M allocations, from string
  sub-problem keys and hash-consing by string); the `--checked` build, which never reuses memory,
  runs out of 4 GB on it. Interned keys would fix both; left for SH4's speed work.
- **Kl limits:** OPEN_ITEMS §1h items 41–43.
- **The oracle at SH2b2-9** (`--coverage-exit`, all forms): 57,797 comparisons, all equal; hir
  516,005 items the same, 0 differ, **0 pending wrongly**, pending SH4b 1,523, c 319,062, d 50,750
  (no b2); message sites: none missing.

### SH2b2-fix (the built review, 2026-12-10)

The review (~/.cache/kl-sh2b2-review/review.md): BLOCKER 0, MAJOR 1, MINOR 3, NIT 3; 24 mutants,
21 killed, 3 explained (E stack-only, M a corpus gap its probe now kills, O speed-only); verdict
approve after MAJOR 1.

- **MAJOR 1:** tags.py's c rule for a call or function value with type arguments
  (`(Call :T @a-b name <T> ...`) had a lazy `.*?` that ran past the call into later match arms
  (` <arm`), so any function with a call before a `match`, or with a `?`, got a c tag and a b2
  construct wrongly pended c passed the gate (the review's mutant Q: 631 of 653 passed). The lazy
  part now stays in the call's head (`(?:(?! @\d+-\d+ ).)*?`), for `Call` and `FuncRef` alike;
  mutant Q now fails on 24 of 40 tests/run inputs with `?` (7 in the whole corpus before).
- **MINOR 1:** the name rules follow the constructs: an atomic call is SH4b only on a `shared`
  variable's name; `map`/`filter`/`ok`/... are combinators (d) only when no type of the program
  has an inherent function of that name, and a global's "trait method → c" rule skips inherent
  names too.
- **MINOR 2:** `global_source_tags` finds a global of another module in its own file, by its
  name, as a function's source tags do (it read only the main file: a global in a module pended
  rightly failed the gate).
- **MINOR 3:** this section, and §1h items 41–43.
- **NITs:** the review's nine probes are edge files (edge.py `SH2B2_REVIEW`: among them
  sh2b2_rem_neg1, the only input killing mutant M, and sh2b2_cov_enums and sh2b2_let_forms, the only
  ones killing mutant B), with MINOR 2's two-module program (`mod_sh2b2_mf`); frame sizes and
  coverage speed recorded above; `Pend.Const` left fail-closed.

## 15. SH2c1 as built (2026-12-10)

SH2c split in two (decided by Claude, for Graham to review): **SH2c1** is generic.rs's calls and
traits.rs's method calls, with what they need; **SH2c2** is the rest of traits and generics in
bodies (listed below). Built on sh2 after merging main c6675fa (fa3f6a1): SH2c-1 440b1fe,
SH2c-2 d3e39b7, all in check.kl's last two `impl Ck` blocks.

- **SH2c-1, generic calls (check/generic.rs):** `unify`, `infer` (ranks 0–2, the expected type
  first, `BoxNew` first), `settle` ("can't infer ... for ..."), `targs_ok`, `check_bounds` and
  `arg_bounds` with their messages and notes (the bound's span, `bound_fix_help`, `why_text`),
  `type_args`, `typed_assoc` (`T.<A>.f`, `Self.f`); wired into name calls, generic function
  values, associated calls (and "`T` isn't generic, so it takes no type arguments") and method
  calls on generic instances (`template_owner`).
- **SH2c-2, trait method calls (check/traits.rs):** `candidates` (three passes), `has_trait`,
  `traits_visible`, `trait_method_call` with J's function-argument check, `trait_call_on` and
  `trait_receiver`; the dispatch order in `path_call` as klc's (Formatter, built-in receivers
  unless the method is the built-in type's own, ranges, `f64` after `FloatOp`); Formatter calls
  (`write`/`write_debug`, the self-recursion warning); generic struct literals (`Self { .. }` in a
  generic `impl` too), generic variants (written `.<A>` or `Self.`, or inferred) and patterns of
  generic structs and enums (`instance_of`).
- **`pending` keeps the earliest step** of those given, not the first given: klc's refusal can
  come after a later step's construct klk met first. (The built review: it decides no verdict in
  the corpus yet; `Cell { v: f() }`, named here first, pends d under either rule, since the
  literal's `infer` sees `{error}` and stops; that case needs tags.py's `Fn`-call d tag.)
- **Decisions for Graham** (decided by Claude, for Graham to review):
  - pending **c**: two or more trait candidates; a call through an `Fn`-family bound (the
    `fn_trait_named` message is SH2c2's); `any`/`all`/`find`/... with `var self`; a generic
    trait's method; a view struct's own `impl`; a generic type with views (`lt2u::mark`,
    `literal_formable`); a type argument holding a view (`storable_arg`); an `Fn`-bounded or
    binding-bounded generic in `infer`; a bound on a conversion, iterator or E trait, or a function
    with its own `where` (the message's later forms); `Trait.m(...)` (`trait_path_call`);
    `f.<A>(...)`;
  - pending **d**: a closure argument in `infer`; E's `collect`/`partition`/`unzip`, except c when
    a view is among the types (plainargs.rs's admission meets them first);
  - tags.py: a function whose signature has an `Fn`-family bound gets a d tag (`FN_BOUND_SIG`):
    klc's refusal of what follows a call through it leaves `{error}`;
  - a generic function as a value checks the signature's pending step first (a `box dyn` return
    pends SH4b, as a call does).
- **Left for SH2c2:** user_ops.rs (operator traits), convert.rs (`into`, `from`, `into_by_rule`),
  associated constants, qualified paths (`<T as Tr>.f`), `trait_path_call` and
  `type_trait_call`, generic traits (`trait_hint`), the ambiguous-call and missing-bound
  (`require`) messages, `j_temp`, R1's c admissions (plainargs, callonly, viewparams), view
  structs' `impl`s (`vs_self`), a function's own `where` (`push_local_bounds`), `self_type_expr`,
  and the expansion edges (`call_edges`, `trait_edges`).
- **SH2c2's exit includes `admitted`** (SH3e1's built review, MAJOR 1; §26's SH3e1-fix): when R1's c
  admissions stop pending, the checker records `Program.admitted` as klc does (`calls`, `own`,
  `own_values`, `w_calls`, `closures`, `str_collect`; `boxed_views` is SH4b's), since it computes the
  answers. The bridge then copies it, and `bridge sh5-admitted` refuses only an admitting call
  missing from the record. Without it, every program with an admission (klk's own 14 among them) is
  refused by klk build. klc also **exempts** some plain-view calls without a record (generic.rs's `exempt`: a view
  struct's own `impl`, `vs_self`; callonly.rs's call-only and result-only parameters; `str` elements
  into lib/slice.kl, `slice_str`). SH2c2's checker puts their call ids in `Ck.exempt_calls` (SH3e2-8),
  which the scan skips. Without that, tests lt2_w27, lt2x_a15 and lt2x_a28 are over-refused (fail
  safe; the SH2 builder's note).
- **Pending left** (tracing build over tests/run and tests/fail, sites of klk's own pendings): 33,491
  after SH2c-1, 10,947 after SH2c-2: d 9,816 (call_value's closure calls 6,650), SH4b 373, c 758
  (the largest: `storable_arg` type arguments 143, `infer`'s bound cases 160, a view struct's
  `impl` 68, `f.<A>(...)` 63).
- **Kl limits:** none new (§1h items 20 and 29 met again: locals named `used` and `tl`).
- **The oracle at SH2c-2** (`--coverage-exit`, all forms): 57,951 comparisons, all equal; hir
  754,802 functions the same, 0 differ, **0 pending wrongly**, pending SH4b 1,422, c 46,659,
  d 87,649 (c was 319,062 at SH2b2); message sites: none missing.

### SH2c1-fix (the built review, 2026-12-10)

The review (~/.cache/kl-sh2c1-review/review.md): BLOCKER 0, MAJOR 2, MINOR 3, NIT 2; 21 mutants,
17 killed, 3 survivors (E, G, I), 1 equivalent; verdict approve after MAJORs 1 and 2. Built on
`sh2c1-fix` from 5c4923d.

- **MAJOR 1:** `bound_text_later` pended c whenever any function of the program had its own
  `where`, and the prelude's `Iterator::max`/`min` have one: every unmet bound at a call pended,
  and the ported bound messages were never compared (mutant E survived). It is now klc's
  condition (`own_where_ty`, `own_where_note_ty`'s): `t`, a method's copies of shared parameters
  mapped back, is the type of some function's local bound or local assumption. Mutant E (the
  message's text changed) now fails on tests/fail/generics_bounds.kl and bound_note_span.kl.
- **MAJOR 2:** `check_bounds` stopped at the first parameter with an unmet bound; it checks every
  one now (`ok = self.arg_bounds_in(..) && ok`, klc's `&=`): the probe's `Cell::get` gets klc's two
  errors. Edge file `sh2c1_bounds_each.kl` (edge.py `SH2C1_REVIEW`).
- **MINOR 1:** a generic enum's variants written `E.<A>.V` or through a generic `impl`'s `Self.V`
  reach `variant` (`variant_enum` takes klc's `enum_name` forms for a generic enum; `path_pend`
  and `type_base` try it first). Edge file `sh2c1_variants_written.kl`, with a type-argument
  count error; `.<A>` on an enum that isn't generic stays c's.
- **MINOR 2** (recorded): the gate can't see c over-pending while `BUILT = 'b2'`: any pending c
  passes where klc's HIR has a generic call. The review's tracing count of the decisive new
  sites (own functions, tests/run, tests/fail, every review probe): c 1,025 (`storable_arg`
  type arguments 362, an `Fn`-bounded parameter in `infer` 334 — `learn_fn_bound`, generic.rs's,
  the largest deferral in SH2c1's own file — binding bounds 93, a view struct's own `impl` 77,
  `Trait.m(...)` 36, a generic trait's method 27, a parameter's missing bound 23, a generic type
  with views 18, E's collect with a view 11, `ImplBound` 7, ...), d 553 (a closure argument 546).
  **SH2c2's built review sets `BUILT = 'c'` first**, so the c pends become failures (decided by
  Claude, for Graham to review). Mutant G (a dropped receiver level, hidden by an old c pend)
  is this blind spot.
- **MINOR 3:** tags.py's `Fn` d tag is narrowed to a function whose klc HIR holds `{error}` and
  whose body calls a parameter bounded by `Fn`/`FnMut`/`FnOnce` (`fn_bound_called`); its one user
  is tests/fail/closures_result.kl's `cell`.
- **NIT 1:** `str_has` is check.kl's own `contains` (lib/text.kl's can't be imported: check.kl
  has a `contains` and locals named `text`, §1h items 20 and 29); `is_some_eq(o, x)` is `o == Some(x)`.
  Kept, for SH2c2: `same_param_of` (a derived `PartialEq` on `types.ParamOf` and `Span` would
  replace it) and `generic_head`'s packed `i64` (klc's `Option<(i64, i64)>`).
- **NIT 2:** `path_call`'s unread `generic` is gone.
- **Survivors:** E is killed (above); G is MINOR 2's blind spot, for `BUILT = 'c'`; I (the first
  reason stands) decides nothing in the corpus (the review's check 1), left as it is.
- **The oracle at SH2c1-fix-1** (`--coverage-exit`, all forms): 57,991 comparisons, all equal;
  hir 755,700 functions the same, 0 differ, **0 pending wrongly**; pending SH4b 1,422, c 46,681,
  d 87,711 (at SH2c-2: 754,802 functions, c 46,659, d 87,649; the corpus grew by the review's 7
  probes and the 2 edge files); item diagnostics compared 2,962 (2,880); message sites: none
  missing.

## 16. SH2c2a as built (2026-12-11)

SH2c2 split again (decided by Claude, for Graham to review): **SH2c2a** is the call and path forms of
traits and generics; **SH2c2b** is the rest of c, chiefly R1's admissions of views as type
arguments, which are most of what still pends c and about 5,000 lines of klc (check/plainargs.rs,
callonly.rs, viewparams.rs, lt2u.rs). `BUILT = 'c'` waits for SH2c2b. Built on sh2 from 9a6392d:
SH2c2-1 87f6ad4, SH2c2-2 31f218c, SH2c2-3 b977f0a, SH2c2-4 (frames), in check.kl's last `impl Ck`
blocks.

- **SH2c2-1:** type arguments written: `f.<A>(...)`, `x.m.<A>(...)` (a method's own, a trait
  method's own) and `f.<A>` as a value (`call_with_type_args`, `type_args_value`, with their
  messages); `infer` learns from a function value given for an `Fn`-bounded parameter
  (`learn_fn_bound`, `param_fn`, `fn_output_pattern`) and from its bounds' bindings
  (`I: It<Item = T>` with `I` known gives `T`).
- **SH2c2-2:** a view struct's own `impl`'s method (`vs_self`; `resolved_fn`); `Trait.m(...)`
  (`trait_path_call`: its "no method", `Fn.call`, `Drop.drop` and "can't infer `Self`" messages);
  `T.m(...)`, `Self.m(...)` (a type parameter's or a built-in type's `Self`), `i64.m(...)`,
  `bool`/`String`/`f64` (`self_type_expr`, `type_trait_call`, and "... has no function `m`
  here"). *(Review MINOR 3: a trait function of a struct or enum named by its type,
  `Square.unit()` or `Self.m()` in a struct's `impl`, still pended at `path_pend`; SH2c2b-9 sends
  the non-generic ones to `type_trait_call`, §17.)*
- **SH2c2-3:** generic traits' candidates (`trait_hint_for`, `lazy_hint` for `Trait.m(...)`): an
  integer literal for an open trait parameter, the one candidate that fits, and the two "can't
  tell which `impl ...` this is" messages; `resolved_fn` of built-in and generic traits; the
  "can't infer what `x.into()` converts to" message.
- **SH2c2-4, frames:** SH2c2-3's gate failed on the SH3d1 review's cm12000.kl (a 12,000-long
  method chain; klk segfaulted on 64 MB): LLVM inlined `call_with_type_args` and the type paths
  into `call` and `type_args_value` into `expr`, and each level of a chain holds both frames
  (5.6 KB at SH2c2-3; 4.4 KB at 9a6392d). They are called through function values now
  (`CkOutlined`, lower.kl's `Outlined`: Kl has no `noinline`, §1h 38), and `path_call` is split
  at its receiver: the head evaluates it, the rest (`path_call_on`) is called through `o`. A level
  is `call` 1,608 B + `expr` 2,792 B; cm12000 passes on 56 MB. *(Corrected by the built review:
  `expr` 2,792 B and `infer` 3,224 B made 15,000-term `+` and 12,000-link `as` chains overflow 64
  MB, which klc and 9a6392d take (MAJOR 1; the "left for SH4" decision is overturned). Fixed in
  SH2c2a-fix-1: `expr` 184 B, `infer` 1,416 B, chains of 16,384 pass, §17. The review's MINOR 1
  found CkOutlined did nothing, but its mutants kept the initialiser; what keeps a method out of
  line is that its address is taken, and removing the entries does grow `call`, `expr_rest`,
  `field` and `unary` (measured in fix-1), so CkOutlined stays.)*
- **Decisions for Graham** (decided by Claude, for Graham to review):
  - the split above, with `BUILT = 'c'` at SH2c2b's end;
  - a generic trait's `Trait.<A>.m(...)` (`trait_path_call_with`), the `ambiguous` message (two
    candidates) and a trait object as `Trait.m`'s first argument (SH4b) still pend;
  - ~~`infer`'s hint is unpacked into a struct with a `has` flag (`HintIn`)~~: rejected by the
    review (MINOR 5): `*p` of a view of the `Option` matches without moving; HintIn removed in
    SH2c2a-fix-1.
- **Left for SH2c2b** (the tracing build's decisive c sites over tests/run and tests/fail, 438 in
  all, from 752 at SH2c1): R1's admissions, `storable_arg` type arguments in `targs_ok` (164);
  a function's own `where` (`push_local_bounds`, `local_param_copies`, `hir::retype`: 36); a
  struct's constants and generic or trait functions as values (`inherent_const`, `assoc_const`,
  `method_value`, `trait_path_value`, `type_trait_value`: 30 + 8); lib/slice.kl's generic helpers
  on `dyn` elements (34); user_ops.rs (operators, `Index`, `==` with a user `PartialEq`, compound
  assignment: 20 + 19 + 6 + ...); a generic or trait function of a struct called bare
  (`bare_generic_trait`: 21; *review MINOR 3: really "a trait function of a struct or enum named
  by its type, `Square.unit()`, `Self.m()` in a struct's `impl`: `assoc_self`"*); a type parameter's missing bound and an `impl`'s unmet bound at a
  method call (12); `method_names` in a field's message (10); `j_temp` (6); qualified paths
  (`<T as Tr>.f`); `into_by_rule`; the expansion edges (`call_edges`, `trait_edges`); and NIT 1's
  `same_param_of` and `generic_head`.
- **Kl limits:** OPEN_ITEMS §1h item 45 (`&opt` as a match's scrutinee; corrected by the review).
- **The oracle at SH2c2-4** (`--coverage-exit`, all forms): 58,005 comparisons, all equal; hir
  780,965 functions the same, 0 differ, **0 pending wrongly**; pending SH4b 1,423, c 19,489,
  d 89,915 (at 9a6392d: 755,950 the same, c 46,697, d 87,723: 25,000 more functions are compared,
  mostly the prelude's, and a few hundred of the programs' own move from c to d); item
  diagnostics compared 3,052; message sites: none missing.

## 17. SH2c2b as built (2026-12-12)

Built on sh2 after SH2c2a (a921d7e's gate was SH2c2b-12's), with the SH2c2a review's fixes
(~/.cache/kl-sh2c2a-review/review.md: 0 BLOCKER, 1 MAJOR, 6 MINOR, 3 NIT) folded in as SH2c2a-fix-N,
and main e5502f2 merged (467388b). All in check.kl's last `impl Ck` blocks, klc untouched.

- **SH2c2b-1 to -8:** R1's admissions as the gate's inputs reach them: a plain view admitted into a
  program's template (plainargs.rs `admit_own`, the admission context through `infer` to
  `targs_ok`), a generic struct literal or variant given a plain view (`form_live`, LT2u's mark,
  `literal_formable`), a function value of a template given one (`admit_value`, `writable_dest`);
  inherent constants (`Type.NAME`); operators, indexing and `op=` on the program's types
  (user_ops.rs: `op_call`, `implicit_call_ok`, `op_error`, `op_help`, `rhs_hint`, `literal_lhs`,
  `trait_index`, `trait_compound`); a function's own `where` (`push_local_bounds`,
  `local_param_copies`, `hir::retype`).
- **SH2c2b-9 to -13:** a trait's function of a type that isn't generic (`Square.unit()`, the
  review's MINOR 3); trait_unary, inherent_const and unary's error out of `expr`'s frame; `==`
  with a user `PartialEq`; a type parameter's missing bound and an `impl`'s unmet bound at a method
  call (`require`, `impl_param_arg`); `into_by_rule`; a `[dyn]`'s pop, truncate, clear, extend,
  extend_from_slice, insert, remove and swap_remove through lib/slice.kl's helpers.
- **SH2c2b-14:** check.rs's `private_in_public` pass (the SH3 gate's finding 1): a pub item showing
  a private type, a private trait as a pub function's bound or a pub trait's supertrait. *The oracle
  doesn't compare item passes' diagnostics yet* ("outside every function item", §10's SH2a0-fix MINOR 1):
  the port was checked by hand: over tests/fail's 35 module programs, the pass's diagnostics are
  klc's (klk prints the pass's empty item where klc stopped earlier, or for errors that pend).
- **SH2c2b-15 to -17:** `x.m(...)` with no method `m` (`method_names`, `iterator_method_note`);
  trait functions and constants as values through a type parameter or associated types
  (`trait_path_value`, `type_trait_value`, `trait_fn_value`, `assoc_const`, `type_path_expr`);
  `j_temp`.
- **SH2c2b-18 to -25:** `Trait.<A>.m(...)` (`trait_path_call_with`) and `I.Item.f(...)`;
  `arg_bounds_in`'s message (`inst_unmet`); `?`'s `From` conversion (`F.from(e)` checked as the call
  it stands for); comparison errors' derive help and `impl_bound_text`; qualified paths
  (`<T as Trait>.NAME`, `<T as Trait<A>>.f(...)`); `ambiguous`; `S.NAME` of a type that isn't
  generic through a trait (`owner_value`) and `method_value`'s "has no function" error;
  `Conv.<i16>.conv(...)` (a trait's function of a generic type's written instance).
- **SH2c2b-26, -27:** `Tree.<i64>.clone` as a value; `check_bounds`' `where` messages
  (`where_unmet`, `why_inst_text`); `==` and `<` on a type parameter without the bound
  (`missing_bound` through `require`) and `==` with an `impl`'s bounds unmet (`eq_error`,
  outlined).
- **The review's fixes:** SH2c2a-fix-1 (MAJOR 1, MINOR 1: frames: `expr` 2,792 → 184 B, `infer`
  3,224 → 1,416 B through `expr_rest`, `hint_literal`, `bind_rounds`, `hint_fill` in `CkOutlined`;
  HintIn removed; the review's chain inputs and stage-edge's chain16384, the SH3 gate's finding 2,
  pass on 64 MB; edge.py's `chain_{add,as,call}_16384.kl` with KNOWN entries for the AST printer's
  forms), fix-2 (MINORs 2, 4, 5, 6, NITs 2, 3; NIT 1 is OPEN_ITEMS' KF item), fix-3 (§16 corrected).
  SH2c2b-22 outlines `binary`'s error too (`binary` 2,600 → 1,064 B), -27 `equality`'s. Frames at
  the end: `expr` 184, `expr_rest` 2,712, `call` 1,656, `infer` 1,416, `field` 2,248, `binary`
  1,096, `equality` 2,120, `cast` 2,824 B; bc/as 16,000, cm/gc 16,000 and chain16384 pass on 64 MB.
- **Decisions for Graham** (decided by Claude, for Graham to review):
  - `BUILT` stays `'b2'`: c still pends (314 functions at g4, below), so SH2c2b ends at a green
    split, not at `BUILT = 'c'`; what is left is listed below as SH2c2c;
  - tags.py: klc's inline iterator literals (`(StructLit :S[$iter.IntoIter<...`, `Iter`,
    `IterMut`) are d's, as the `into_iter()` they stand for is (SH2c2b-9);
  - the expansion edges (`call_edges`, `trait_edges`) aren't made: nothing the oracle compares
    reads them before lowering (SH4); `F.from(e)`'s and qualified calls' edges likewise;
  - `index_calls`' records are left with SH5's; V-a's and J's own pends are kept as d's;
  - `CkOutlined` is kept, with the measurements of fix-1 (§16's correction);
  - `private_in_public` is ported though the oracle can't compare it yet;
  - the review's two-parameter probe went into edge.py's `SH2C2A_REVIEW` (its 15 probes), not a
    new tests/ program.
- **Left (SH2c2c)**, from the tracing build after SH2c2b-25 over the gate's 20,720 inputs (339
  functions pending c; the decisive site of each; SH2c2b-26 and -27 then took a `where` unmet at a
  call (22 + 1), `Tree.<i64>.clone` (19 in part), `==` and `<` on a type parameter without the
  bound or with an `impl`'s unmet (11 + 5)):
  - R1's admissions in `targs_ok`: a library callee's set for a plain view type argument
    (`admit_param`, sorts.rs: 93), callonly.rs's and viewparams.rs's (closure-held views, view
    parameters: 52 + 6), a view struct's `Self` holding a plain view (7);
  - a generic type's trait function named by its type or `Self` when its bound is unmet or its
    arguments don't fit (`trait_fn_unmet`, `bare_generic_self_ok`, `assoc_args_error`,
    `bare_generic_trait_call`/`_value`; `Self.clone` in `impl<T> S<T>`: 21 + 20 + 18 + 3);
  - a qualified path with fields or a method after the constant (`qualified_split`'s expression:
    14);
  - E's `collect` and its kin given views (13; collect.rs is SH2d's);
  - `inst_unmet`'s rarer forms (an `Fn` bound's text with a closure's kind, a projection's
    binding, an `impl`'s bound, `own_where_note`: 8 + 4 + 2);
  - `bound_fix` (3), a generic struct's own constant or generic function as a value (3), a range of
    a type parameter (2), and single sites (`formatter_operand`, `require` of `Debug`, a generic
    `impl`'s `Self.V`, `printable`);
  - the expansion edges (`call_edges`, `trait_edges`), not compared before SH4.
- **The oracle** (`--coverage-exit`, all forms, under the lock):
  - g3 at a921d7e (SH2c2b-12): 801,366 functions the same, 0 differ, 0 pending wrongly; pending
    SH4b 1,440, c 544, d 90,081;
  - g4 at 92b4819 (SH2c2b-18, after the review's fixes): 58,213 comparisons, all equal but the
    KNOWN AST-printer entries (cm8000, cm12000 and the three chain_*_16384 files' ast, modules and
    merged forms; their hir forms are equal); hir 804,223 functions the same, 0 differ, **0 pending
    wrongly**; pending SH4b 1,446, c 314, d 90,267; 3,643 diagnostics compared; message sites none
    missing;
  - g5 at f2aff0c (SH2c2b-27, the code's head) was queued under the lock at 16:57 behind four
    other sweeps; its result is ~/.cache/kl-sh2-tmp/sh2c2b/g5/full.log (DONE holds the exit code).
    SH2c2b-19 to -27 were checked meanwhile by targeted runs: one.py on every gate input whose
    function pended at the sites each step took (0 bad), the quick runs over tests/run, tests/fail
    and every review's probes (no crash, no difference), and the chain inputs on 64 MB.

### SH2c2b's built review and its fixes (SH2c2b-fix, 2026-12-12)

The review (~/.cache/kl-sh2c2b-review/review.md): 0 BLOCKER, 1 MAJOR, 3 MINOR, 2 NIT; approve after
MAJOR 1. The fixes are on `sh2c2b-fix` (from e93a029), so main can take SH2c2b alone.
- **MAJOR 1 (the gate couldn't fail when ported work turned into a c pend; the review's mutants S,
  every user operator pending c, and T, every missing-bound message pending c, passed): the
  pending ratchet.** oracle.py reads klk/tools/pend_baseline.txt: each program's own function
  pending c by (input, target, function), and each input's count of its own functions pending d,
  as digests. A function newly pending c, or an input with more pending d, fails the gate
  (`NEW PENDING c`, `MORE PENDING d` in the report). `--pend-only` runs klk alone over the hir
  form's inputs (a minute or two); `--write-pend-baseline HEAD` rewrites the file. The baseline is
  e93a029's klk. A step that ports lowers it and says so in its as-built section; a new test that
  pends rewrites it in the same commit. (Decided by Claude, for Graham to review:) the inputs
  judged are the repo's, the edge files, the guide's blocks and the unit inputs, at each of a
  program's targets; the machine's review probes, the mutants and the KLC_NO_* slice are left
  out, since they change without the repo changing (the mutants and the slice are resampled
  whenever a file is added). d is counted per input, because about 66,000 functions pend d. Mutants S
  and T, re-run with `--pend-only`, now fail: S has 170 functions newly pending c (outside the edge
  probes: tests/hw/fixed_cycles 20, gtraits_irq 18, tests/run/fixed_basic 10, examples/fixed_vs_f64
  10, the guide's operators chapter 10, ...), and T has 15 (tests/fail/generics_bounds `eq`, `lt`;
  closures_lib_args `gen`; the guide's `count`, `twice`). S with `pending("d")` in place of c fails
  on d: 45 inputs pend more d. The baseline at e93a029 (with this fix's edge files and test) has
  86 functions pending c and 11,387 pending d over 3,458 inputs.
- **MINOR 1 (§17's Left list missed forms):** added here, for SH2c2c:
  - implicit calls (an operator, `[]`, `?`'s `From`) give `targs_ok` no admission context
    (klc's `admit_live`): a plain view as their type argument pends c (a comment at
    `implicit_call_ok` says so);
  - `clone(x)` and `assert_eq(a, b)` on a type parameter without the bound (`clone_call`,
    `assert_call`: klc's `missing_bound`, two lines over the ported `require`);
  - a trait constant through a built-in type's name (`i64.ZERO`, `type_base`);
  - a generic literal given a writable view (`W { t: &x }` with `var x`): klc gives U's refusal
    through `type_arg_ok`; klk's literal branch requires `ro_pva` first and pends c;
  - §16's NIT 1 leftovers, `same_param_of` and `generic_head`, are still there.
- **MINOR 2 (four mutants died only on the review's probes):** its eight probes are edge.py's
  `SH2C2B_REVIEW` (mutants E, I, P), and its module probe is tests/fail/sh2c2b_pip (klc's 21
  diagnostics: private_in_public's forms and another module's private constant, mutant M).
- **MINOR 3:** *the oracle doesn't compare item passes' diagnostics* (`pass private_in_public` and
  the other names/traits.rs passes' items, "outside every function item"): they are checked by hand
  (the review: all 87 module programs of tests/run and tests/fail and its probe, klc's exactly).
  tests/fail/sh2c2b_pip holds klc's side of the review's case (mutant L, a dropped `break`, changes
  its count). A comparison in hirform is left for later.
- **NITs, noted (not changed):** NIT 1: `Compound { kind, v }` stands for klc's three-variant enum,
  struct-or-enum ids are packed into one `i64` (`id * 2 + 1`) in `owner_value`, `assoc_trait_call`
  and `named_types`, and `private_in_public` tests `*b >= 9` for "not a prelude trait": Kl has enums
  with payloads and tuples, so these are habits, not Kl limits; NIT 2: `named_types` recurses into
  an untagged generic `Enum`'s arguments where klc pushes the enum. Every generic enum the review
  tried is `Tagged`, so it is probably unreachable.
- **Observations, for SH3/SH5:** the admission marks klk makes (`lt2u_mark`) aren't seen by the
  oracle (mutant O survives); the expansion edges aren't made, so SH3e1's "klc refuses, klk builds"
  list (expansion errors) may grow as more programs reach `klk build`.
- **The fix check's MINOR and g5's difference (SH2c2b-fix-3):** the baseline's keys are
  readable (`c INPUT|TARGET|"NAME"`, `d INPUT|TARGET d=N`), and `--write-pend-baseline` lists
  the lines it adds and removes, so a rewrite shows in the diff and the log (45 KB). g5's one hir
  difference dates from f97f1bc: a guide mutant whose `let total = prices.into_iter()...`, a global
  with `prices` unknown, pended d where klc's tag is c. klk's `D_METHODS` pend now skips a
  receiver already refused (`{error}`), as klc goes on after the error: that input, its reduced
  form and the same call in a function are equal to klc. The baseline was rewritten at this
  klk: c 86, d 11,387, unchanged.
- **The gate:** targeted: the oracle on the new inputs (edge/sh2c2b_*, tests/fail/sh2c2b_pip),
  all forms: 64 comparisons equal, hir 1,107 functions the same, 0 pending wrongly; the ratchet
  at e93a029's klk: 0 new. The full gate at df9f506 is queued under the lock (behind SH2c2b's g5,
  itself still queued): ~/.cache/kl-sh2-tmp/sh2c2bfix/g1/full.log (DONE holds the exit code).
## 18. SH2c2c as built (2026-12-12)

Built on `sh2c2c` from e93a029 with main 40f01cb merged (021bc5c: klk/pipeline.kl, `klk build`,
§26's `bridge sh5-admitted`). All in klk (check.kl's last `impl Ck` blocks, names.kl, traits.kl,
types.kl, pipeline.kl), klc untouched.

- **SH2c2c-1, `admitted` recorded** (SH2c2's exit, SH3e1's built review MAJOR 1): the checker
  keeps klc's call ids: `generic_args_own` gives the call's id before `infer` (`admit_cid`, carried
  with `admit_next` to `settle` and `targs_ok`), `last_call`/`take_call` as klc's (assoc_call's
  generic call, method calls, generic function calls, trait calls, `trait_path_call_with`,
  `type_trait_call`, `helper_call`, `qualified_call`), `targs_ok_lib` as `targs_ok_at`. `admit_own`
  records `own`, `admit_value` `own_values` (the function and the type list: lists are hash-consed,
  so ids compare by value). The bridge copies `Ck.admitted` into the program; pipeline.kl's
  `admitting` skips a call in `own`/`calls` and a function value in `own_values`.
- **SH5's "would record" flag** (the SH5 design's Revision 1 check, change 2): `Names.would_oblige`
  is set where klc pushes a callonly.rs or viewparams.rs obligation, klk pushing none (SH5b's):
  - `pending_arg` (J: a callable view for an `Fn`-bounded parameter, `()` for one only an `FnOnce`
    bound's result names; `in_fn_output`, `callable_view`), which also covers `view_pending_j`;
  - `view_pending` (V-a: a closure-held view, not for a function value nor a projection);
  - `rule_use`/`rule_obligation` (E's `FromIterator` rules met by a bound): `Names.rule_uses` on
    the hits of `listen_begin`/`listen_end` around `arg_bounds_in`, `check_bounds`' projection and
    `where` bounds (not in `collect_option`/`collect_result`: `rule_template`) and traits.kl's
    associated type bound;
  - `collect_obligation`: `collect` with views still pends (c, and d: collect.rs is SH2d's); its
    port sets the flag there (a note at the site).

  `klk build` refuses a program with the flag as **`bridge sh5-obligations`** (pipeline.kl, beside
  `sh5-f8`). `klk check` doesn't pend on it here: tags.py has no SH5b step, so the oracle would count
  every such function as pending wrongly; its use in `klk check` is SH5's. With J's and V-a's
  obligations accepted, `targs_ok` follows klc's order (E's rules' functions, J, V-a, `slice_str`,
  the admissions, U's refusal).
- **SH2c2c-2, R1's admissions:**
  - `admit_param` for klc's library callees: the audited set (plainargs.rs `SET`, as `lt2_set`'s
    "identity|params" rows) and `identity` (`lt2_identity`: a library `impl`'s function as "TRAIT
    for HEAD::m" through its `trait_fn`), `admit_ctx`'s identities (the resolved `impl` function
    when it overrides and is the set's), R6 (`lt2_drop_code`: a type parameter runs none), the
    record in `admitted.calls`; R3′ on an admitted call's result (`admitted_result_ok`:
    `hidden_owner`, `str_collect` for a `[dyn]str`), outlined as `admitted_after`;
  - `slice_str` (JD36, LT-S rule 8) for `truncate`/`rotate_in`; `lib_callee` around U's refusal for
    a library callee (LT3b's help);
  - an implicit call's (`implicit_call_ok`): `admit_live` with all its type arguments (`admit_all`,
    `Self` first) and its id;
  - a view struct's `Self` (VB15): `admit_vs_self`, `admit_impl_args`' admission of the resolved
    `impl` function's parameters as `Self` binds them (`impl_over_params`), a program's `impl`
    through `admit_own`.
- **SH2c2c-2, the rest:** `trait_fn_unmet` and `bare_generic_self_ok` with `generic_trait_cands`
  (`S.<T>.eq(...)`, `S.<Q>.clone`, `Self.clone` in `impl<T> S<T>`; the value forms outlined as
  `unmet_value`); a qualified path with fields after the constant (`<P as Bounded>.MIN.x`:
  `qualified_split` gives the constant's index, the fields are klc's synthetic field accesses with
  its spans); `S.<A>.m(...)` where `S` names no type, trait or function (a missing module's
  mutants: the value's error); an `impl`'s unmet bound in `arg_bounds` and `inst_unmet` (klk's
  `why_text` already gives `impl_bound_text`).
- **SH2c2c-4 to -10** (after the SH2c2b-fix merge; each step lowers the pending baseline):
  klc's `missing_bound` for `clone`, `assert_eq`/`assert_ne`, `print`/`format` and `append` to a
  String on a type parameter (through `require`/`printable_top`), and `clone`'s "it isn't `Clone`"
  with an `impl`'s unmet bound (-4, -5); a number type's trait constant or function
  (`i64.ZERO`, `f64.zero`: `number_has`, then `assoc_const` and `type_trait_value`, -6); a generic
  literal given a writable view meets U's refusal through `type_arg_ok`, as klc's (-7); types.rs's
  `own_where_note` over names' `own_wheres` in `require`, `where_unmet`, `arg_bounds` (with
  `hidden_prelude_note`; `bound_text_later` removed), `inst_unmet` and a struct's missing method
  (-8, -9); `inst_unmet`'s projection binding ("`I.Item` isn't known to be ...", -9); `for`'s
  by-value message on a type parameter without `Copy` ("may own memory", `bound_fix`'s help, -10).
  The SH2c2b review's MINOR 1 items are done but `same_param_of`/`generic_head` (kept).
- **Decisions for Graham** (decided by Claude, for Graham to review):
  - (superseded by SH2c2c-16 and -17, below: LT2w's W tier and R9's positions were left pending
    c here at first);
  - `exempt` (klc's debug-only record) isn't kept; R3′ isn't applied to an implicit call's result
    (the set's operators give `bool`, `Ordering`, `Option<Ordering>`);
  - (superseded by SH2c2c-17: a plain view with no admission context meets U's refusal, as klc's);
  - **for the SH3 builder:** pipeline.kl's `admitting` refuses calls klc exempts without a record
    (`exempt` is klc's debug-only set): `vs_self`'s (VB15; tests/run/lt2_w27_ne_ord_max_viewstruct.kl,
    `Self.cmp` in a view struct's own `impl`: klc's `admitted` is `calls [2, 3]`, its `max` and
    `clamp`) and `slice_str`'s (JD36, LT-S rule 8: `truncate`/`rotate_in` at `str`,
    tests/run/lt2x_a15_insert_truncate_clear.kl and lt2x_a28_str_read_out_and_kept.kl, which pended
    c before SH2c2c-2); J's and V-a's are `sh5-obligations` anyway. The scan needs those exemptions,
    or the checker a record of them (a decision for the SH3 builder: klk's `admitted` matches klc's).
- **Left** (the tracing build at 05178ea, SH2c2c-10, over the gate's 20,720 inputs: 65 functions
  pending c, from 314 at g4, 298 after SH2c2c-1 and 86 after -2): LT2w's W tier at a library
  callee (16); `collect` and its kin given views (13, collect.rs: SH2d's); `inst_unmet`'s `Fn`
  bound text with a closure's kind (8); the generic types' forms left in `type_base` and
  `path_pend` (`S.<A>.f` with the type's own generic functions, a generic enum's variants and
  `from_int`, `Self.f` of a trait: 7 + 3 + 1 + 1, 4 + 1); a qualified path's method after the
  constant and `assoc_trait_call`'s (2); R9's positions at an admitted call (2); a range of a type
  parameter (2); singles (`require` of a parameter's `Debug` in a built-in method, a generic
  `impl`'s `Self.V` pattern, the `Formatter` sites). `BUILT` stayed `'b2'`; all of these are
  taken by SH2c2c-13 to -17 (below), and `BUILT` is `'c'` at SH2c2c-18.
- **Checks** (each step): one.py on every gate input whose function pended at the sites the step
  took (finally all 107 inputs pending c at SH2c2c-1's tally: 0 bad; the one pre-existing mismatch,
  tests_fail_op_views_kl_i6_t98's `add_assign` pending d against tags b2/c, is in g1's mutants, not
  in g4's); the quick runs over tests/run, tests/fail and every review's probes (no crash, no
  difference); the chain inputs on 64 MB; `klc test klk/main.kl` 22 passed; `stages.py build` over
  tests/run's lt2*, j*, va*, e_*, vb* (292: 34 byte-identical, 0 differ, 0 failed). Frames: `expr`
  184, `expr_rest` 2,712, `call` 1,736, `infer` 1,416, `targs_ok` 1,224, `generic_args_own` 744,
  `field` 2,360 B (`admitted_after`, `unmet_value` outlined). SH2c2c-4 to -10, each: one.py on the
  gate inputs that pended at the sites taken (0 bad) and on small probes of the messages (equal);
  the quick runs (no crash, no difference); the ratchet (0 new); the chain inputs on 64 MB; at -10
  `klc test klk/main.kl` 22 passed. Frames at -10: `field` 2,536 B (-6's number-type path), the
  rest as above but `targs_ok` 1,272 B.
- **The pending ratchet** (SH2c2b-fix, merged into sh2c2c): against e93a029's baseline, SH2c2c's
  klk has 0 functions newly pending c, and 34 fewer (86 → 52 over the judged inputs). Six inputs have
  one more function pending d, each moved from c to d (J's and V-a's pends in klc's order:
  closures_recursion `deeper`; the `main` of lt2_s19_for_over_instance_static, lt3b_m1_own_iter_dyn,
  lt3b_m9_other_param, op_views (its `convert` is checked now) and tests/run/lt2_w23_sum_own_iter).
  The hir form's tags gate these moves. The baseline was rewritten at 55f7b83: c 52, d 11,393. The
  review's probes (edge/sh2c2b_*, tests/fail/sh2c2b_pip) are equal at 55f7b83 in all forms; 2 of
  their functions still pend c.
  Lowered at each step since: c 34, d 11,393 at 05178ea. After merging SH2c2b-fix-3 (readable
  keys, the `{error}`-receiver fix), it was rewritten at the merge with the same counts.
- **The oracle:** the full gate was queued under the lock at 17:52 behind other sweeps; its klk was
  replaced with each step's while it waited, and is the SH2c2b-fix-3 merge's (HEAD file):
  ~/.cache/kl-sh2-tmp/sh2c2c/g1/full.log (DONE holds the exit code).

### SH2c2c, the rest (2026-12-14)

- **Main d1669b5 merged** (8f588eb: SH2c2a+b, SH3e1/e2, KF3). The oracle's klc is from now on
  main 4051083's (~/.cache/kl-batch-tmp/klc-main-4051083). pipeline.kl's `admitting` skips the
  recorded admissions and `Ck.exempt_calls` (VB15's `Self`, J's pending argument, JD36's `str`,
  filled by the checker at SH2c2c-13), as SH3e2-8 asked.
- **SH2c2c-12, KF3-2 mirrored:** `type_args_value` gives check.rs's `only_called` error for a
  generic `unsafe` or `extern` function given its type arguments as a value.
- **SH2c2c-13 to -17, the last c pends** (the tracing build's 77 sites over the gate's inputs, each
  checked with one.py on every input that pended there: 0 bad):
  - -13: `Ck.exempt_calls`; a `Result`'s `Debug` requirement (`require`); `Self.V` in a generic
    enum's `impl`; `formatter_value` and `formatter_operand`'s messages;
  - -14: check.rs's `Field` arms on a type's name (`type_name_field`, `method_value`,
    `assoc_self`, `has_trait_fn`, `assoc_args_error`, `bare_generic_trait_value`); `for` over a
    range of a type parameter; an unseen trait's method; `Self.X` of a type that isn't generic;
  - -15: `call`'s enum and struct arms (`lookup_type_name`; `path_pend` is gone);
    `assoc_call`'s trait part (`assoc_trait_call`, `bare_generic_trait_call`); `arg_bounds_in`'s
    `Fn` bound text and a closure of a weaker kind;
  - -16: LT2w's W tier at a library callee (`admit_checked`: W1, W1's depth, W3, `w_ok` with
    plainargs.rs's `W_SET`, `w_source`, `w_item`; `admitted.w_calls` recorded) and R9's
    positions at an admitted call (`r9_args`; `admitted.closure_structs` recorded);
  - -17: `collect`/`partition`/`unzip` given views go the trait method's way (R1's admission,
    R3′, SH5's `would_oblige` through `collect_would_oblige`); collect.rs's refusals there
    (`collect_untyped`, `collect_target_ok`'s "can't build") pend d: SH2d ports collect.rs
    (decided by Claude, for Graham to review: the merge with SH2d takes SH2d's `collect_ok` and
    keeps the views path); the W tier on an admitted call's result (`admitted_result_ok`: W1's
    depth, W3 with `writable_in_owner` giving the owner); a qualified constant's method
    (`<T as Tr>.C.f(...)`: klc's synthetic callee and its span, `Ck.q_callee`); `Self { }`
    outside a generic `impl`, `clone`'s `BoundInst` (klc doesn't refuse it), `f.write`'s missing
    bound, U's refusal for a plain view with no admission context: as klc's. Where klc's text
    names a library function by `shown_j` (a `$` name), klk pends d (SH2d2's `shown_j`).
- **SH2c2c-18:** hirform's `BUILT = 'c'`; the pending baseline rewritten at 594d37d: **c 0**,
  d 11,471 over 3,463 judged inputs (11,393 before: the KF3 inputs' and the moved c's).
  Over all the gate's 21,412 inputs the tracing count of the programs' own functions pending c is 0.
- **Checks at -17:** the quick runs over tests/run, tests/fail and every review's probes (no
  crash, no difference); the ratchet; the chain inputs on 64 MB (all 0); frames `expr` 136,
  `expr_rest` 2,712, `call` 904, `infer` 1,416, `field` 2,408, `targs_ok` 1,128 B; at -18
  `klc test klk/main.kl` 22 passed (`klc fmt --check klk` flags check.kl, as it does at the merge
  8f588eb: not this step's).
- **SH2d1's mutants A and C at `BUILT = 'c'`** (§17 on `sh2d`, the SH2d1 review's MAJOR 1): run
  on a scratch merge of `sh2c2c` 594d37d and `sh2d` 43d88b5 (9 conflicts in check.kl, resolved:
  both `CkOutlined` sets, SH2d's `closure_bound` at the `Closure` arms, its `callable`/
  `call_callable` with SH2c2c's `q_callee` span, its `collect_ok` with SH2c2c's views path), the
  mutants as the review's mkmut3.py, the quick hir runs:
  - tests/run (9,152 functions) and tests/fail (6,916): **neither mutant differs** from the
    unmutated merge; with closures that hold views now admitted, tests/ still has no closure that
    tells them apart (nothing in tests/ captures a 9–16-byte `let`, or writes through a capture
    whose kind a bound then checks);
  - the edge files (edge.py's `SH2D1_REVIEW`, the review's probes): **both fail**: A on
    sh2d1_caps `pair_copy` (2 functions differ), and **C now on sh2d1_viewkind** (`need_fn` given a
    view closure that writes through its capture: compared at `BUILT = 'c'`, pending c before);
  - the merge has one function pending c, `pends` in edge sh2d1_numbering: SH2d's `$slice.sort`
    of `str` elements (JD36's exemption, `lts_elem`) pends c in its `sort` path, which at
    `BUILT = 'c'` fails "not a later step". **For SH2d's merge:** port it (or pend it d) before
    merging after SH2c2c.
- **The gate at -19** (g2, ~/.cache/kl-sh2-tmp/sh2c2c/g2/full.log; klc main 4051083's;
  `--coverage-exit`, all forms, 14,280 mutants): 58,602 comparisons; tokens, ast, modules, merged
  and sigs equal but edge.KNOWN's printer entries; ratchet c 0, d 11,471, 0 new; hir 8,672 inputs,
  **4 differ**: three are the SH2d2 review's probes, written on this machine during the run's
  queue (~/.cache/kl-sh2d2-review/probes: `collect`/`partition` with a wrong argument count and
  IB17's note pending d against tags c, as main's klk does; `nth_back` on an iterator that isn't
  `DoubleEndedIterator`, where klk gave the struct's "no method" since SH2c2c's lang candidates
  reach it); the fourth is the mutant tests_fail_lts_dyn_param_free_kl_i0_t89 (a global pending
  SH4b against no tags), main's, recorded in §17 on `sh2d`.
- **SH2c2c-20** (the three probes): IB17's note and help in `call_value` (check.rs's, no
  `shown_j`); `nth_back`/`rfind`/`rfold` on an iterator pend d (collect.rs's `not_double_ended`,
  SH2d2's; `rev`/`next_back` were in `D_METHODS` already); `collect`/`partition`/`unzip` without
  views and with a wrong argument count go the trait method's way (klc checks the count first).
  All the SH2d2 review's probes are then equal; the quick runs, the ratchet (0 new) and the chain
  inputs as at -17. **For SH2d's merge:** these three sites are SH2d2's too; take SH2d's.
- **The gate at -20** (g3, ~/.cache/kl-sh2-tmp/sh2c2c/g3/full.log, klk 7cdc1ae; the same run):
  58,606 comparisons; tokens 7,862, ast 22,142, modules 5,628, merged 5,628, sigs 8,673 inputs,
  all equal (edge.KNOWN's 11 printer entries as recorded); hir 8,673 inputs, 8,672 equal,
  **1 differs**: the mutant tests_fail_lts_dyn_param_free_kl_i0_t89 (main's, above; exit status 1
  for it alone). hir items 813,736 functions the same, **0 differ, 0 pending wrongly**; pending
  SH4b 1,476, **c 0**, d 92,260; 4,169 diagnostics compared, 0 differ; sigs items 898,024
  functions, 374 pending; message sites none missing. Ratchet: own functions pending c 0, d
  11,471 over 3,463 inputs, 0 new.

### SH2c2c's built review (2026-12-14)

~/.cache/kl-sh2c2c-review/review.md: BLOCKER 0, MAJOR 0, MINOR 5, NIT 3; **approve for merge**
(its gate: hir 8,682 of 8,683 equal, the t89 mutant main's; 0 pending wrongly; `admitted` equal at
hook B in all 175 programs where both reach it; 17 mutants, 10 killed, the rest named below).

- **NITs 1 and 2** fixed at SH2c2c-23: `admitted_result_ok`'s doc comment (W1's depth and W3 are
  ported) and `type_args_value`'s doc comment back above its function (KF3-2 had put
  `only_called` between them).
- **NIT 3:** `klk build` accepts a superset of what klc accepts until SH2d and SH5, now visibly:
  4 programs that d1669b5's klk refused (`bridge sh5-admitted`) build where klc refuses later, at
  its borrow and instance checks: lt2_s35_ord_max_outlives_text, r08b_max_user_iter,
  r11b_global_fn_value_ret and v2n_iter_adapter_user (stages.py "klc refuses, klk builds (checks
  not ported)").
- **For SH2d (its builder applies these; decided by Claude, for Graham to review):**
  - **MINOR 1:** a call of an `Fn`-bounded value with the wrong argument count
    (`s.f(1, 2)`, `<T as Tr<F>>.C.f(1, 2)`) pends d in `call_value` where klc's error is a c site
    (check.rs 7569): "pending wrongly" at `BUILT = 'c'`, outside the corpus. SH2d's
    `call_callable` fixes it; the review's two files (~/.cache/kl-sh2c2c-review/for-sh2d/
    sh2c2c_fn_field_count.kl, sh2c2c_qconst_callable.kl) go to SH2d's probes, not sh2c2c's.
  - **MINOR 3:** the mutants no input kills at this step, C (W3's owner through a generic
    argument or a tuple), E (`collect_would_oblige`), J (`str_collect`), K (R9's
    `closure_structs`) and M (the `$` pend), are reached first by SH2d's paths; SH2d's built review
    reruns them (the review's scripts/mkmut.py) with the inputs the review names (a `partition` of
    an `IterMut`, `collect` of a closure-held view, `split(' ').collect()` and an R9 closure struct
    compared at hook B). I is equivalent in practice; N is MINOR 2's.
  - **MINOR 4:** pipeline.kl's `admitting` still refuses calls klc accepts without a record
    (`pending_arg`'s `()`, closure calls' view arguments, the sort's `slice_str`): record those
    exemptions in `exempt_calls` where the checker makes them, or narrow the scan to plainargs.rs's
    call forms.
  - **The merge (review §7):** 10 conflict hunks in check.kl (`CkOutlined` and its literal twice)
    and 2 in pend_baseline.txt (regenerate it). `CkOutlined` keeps both sides' fields; `printable`
    and `f.write` keep sh2c2c's `missing_bound` and take SH2d's `closure_bound`; `clone_call`
    keeps sh2c2c's `ImplBound`/`BoundInst` arms and SH2d's `Closure(_) => {}`; `call_value` takes
    SH2d's `callable`/`call_callable` with `q_callee`'s span and name; `collect` keeps
    `views_collect` and takes SH2d's `collect_ok`; the IB17 note either. In `slice_method` drop the
    `pend_args("c")` for `elem == STR || lts_elem(elem)` and set `slice_str` around
    `generic_args` for `elem == STR` only (sorts.rs 106), passing the call's id as `targs_ok_at`
    expects so it reaches `exempt_calls`; then sh2d1_numbering and for-sh2d/sh2c2c_sort_str.kl
    are equal. And SH2d1's mutants A and C: move sh2d1_caps's `pair_copy` and sh2d1_viewkind's case
    into tests/run and tests/fail so the corpus carries them.
- **Scheduled (decided by Claude, for Graham to review):**
  - **MINOR 2 (no gate form compares `admitted`):** SH5a0, as part of stages.py's views form
    (the records at hook B; the SH5 design's §2.2), with a baseline of `bridge sh5-admitted`
    refusals that fails on a new one; inputs: the 175 programs both reach B with, plus the
    review's probes sh2c2c_admitted.kl and sh2c2c_wadm.kl. Until then `admitted`'s equality rests
    on the builder's runs and this review; fail closed keeps a lost record safe.
  - **MINOR 5 (`shown_j`):** SH2d2, with its `$` paths. The deferral is honest only because every
    `$` name reaches `admitted_result_ok` from a d-tagged function today.
- **Main 474d7fe merged** (SH4b1+2; 6271376, no conflicts; check.kl untouched by it). Gates on the
  merged head (klc-main-4051083):
  - the full oracle, `--coverage-exit` under the lock (g4, ~/.cache/kl-sh2-tmp/sh2c2c/g4/full.log):
    58,706 comparisons; tokens 7,887, ast 22,167, modules 5,628, merged 5,628, sigs 8,698 inputs,
    all equal (edge.KNOWN's printer entries as recorded); hir 8,698 inputs, 8,697 equal, 1 differs,
    the t89 mutant (main's); hir items 816,407 the same, 0 differ, **0 pending wrongly**, pending
    SH4b 1,511, c 0, d 92,716; 4,236 diagnostics compared, 0 differ; message sites none missing;
    ratchet c 0, d 11,471, 0 new;
  - a 1-in-16 `stages.py build --exe --bparts` sample: 317 programs × targets, IR 111 identical,
    executables 108 identical, 0 differ, B parts 0 differ, klk failed 0; "klc refuses, klk builds"
    23 (NIT 3's);
  - `stages.py keepgoing`: 4 runs, 0 wrong (klk/main.kl: check d 460, reached d 223, lower sh4b 1);
  - `klc test klk/main.kl`: 23 passed.

## 19. SH2d1 as built (2026-12-12)

SH2d split (decided by Claude, for Graham to review): **SH2d1** is closures.rs with `renumber`,
iter_for.rs and sorts.rs; **SH2d2** is the rest of d: combinators.rs (`Option`'s and `Result`'s
combinators, `fetch_update`), collect.rs (`collect`, `partition`, `unzip`, `not_double_ended` for
`rev` and `next_back`), `copied` and `cloned`, IB17's note, `shown_j`, the design's rows 6 and 8
(not `contexts`) and tables in id order. Built on `sh2d` from sh2 f97f1bc: SH2d-1 f6eb657,
SH2d-2 814a0be, SH2d-3 825b412, SH2d-4 79d0cf0, in check.kl's own `impl Ck` blocks (a struct's
methods can't be defined in another module: OPEN_ITEMS §1h item 46).

- **SH2d-1, closures:** the closure made (`closure_expr`: parameter hints and types, the
  parameter-count and view-return messages, the result probe), its body, captures and their modes,
  its kind, the mixed view/owner and view-state messages, the >64-byte warning; result inference
  through `return`, `?`, `Ok`/`Some`/`None` (`ret_infer`, `Partial`); calls of closures and of
  `Fn`-bounded values (`callable`, `call_callable`, `call_closure`, `call_trait`); closure
  arguments in `infer` (rank 3, typed from their parameter's bound once its `Args` are known);
  `loop_target`'s closure messages; a closure parameter's refutable pattern; "this closure is
  never called"; the closure arms of `printable`, comparison, formatting, field access and
  `two_closures`; `renumber` (ids `CLOSURE_BASE + k` while checking, then functions + handlers +
  k, rewritten across the expression arena and the closure table).
- **SH2d-2:** `for x in it` over an iterator (`iterator_loop`, `for_in_span`).
- **SH2d-3:** `into_iter` on a `[dyn]T` or `box []T`; `iter`, `iter_mut` and `bytes`
  (`views_method`, with R1's d gates: `is_pva`, `w2_elem`, `held_target`).
- **SH2d-4:** the sorts and `retain` (`slice_method`).
- **Decisions for Graham** (decided by Claude, for Graham to review):
  - the split above;
  - the closures of a function, top-level variable or handler klk leaves pending are listed
    `pending d` by the source walk, as before; those made in a function that pends later are
    dropped and their structs are no closures. A closure met in a variable or a handler pends d;
  - **a closure after one listed pending is left pending d too**: klc numbers only the closures
    it makes, and one it refuses before making isn't counted, so the ids after a listed one
    aren't sure (a closure is always d's, so this never pends wrongly);
  - a trait object in a closure's context (`dyn_closure_hint`, `&f` for a `*dyn Fn`, a `dyn`
    callee) pends SH4b; a `shared` receiver of a sort pends SH4b, as `dyn_method`'s does;
  - a sort of `str` elements or of elements holding views pends c: JD36's exemption is in
    `targs_ok`'s storable check, plainargs' (R1's c);
  - `Partial::Bad` holds interned symbols, so a `Partial` copies;
  - the sequence methods sit at klk's `D_METHODS` site (after the traits' methods and
    `dyn_method`); the names SH2d2 ports still pend d there.
- **Frames:** `expr` 2,840 B (2,792 at the base), `closure_expr` 2,824 B. (At an intermediate
  build `closure_expr` was inlined into `expr`, 5,416 B a level, and cm12000 segfaulted on 64 MB;
  it is called through `CkOutlined`. At 81c4883 a direct call gives the same frames, the review's
  MINOR 3, but at SH2d1-fix-2 a direct call was inlined again: see below.) cm12000, cm8000 and the SH2c2a review's deep probes give what the base
  gives (as12000, as14000, as16000, bc15000, bc16000, cm16000 and gc16000 fail on both).
- **Targeted runs** (pending d / c / SH4b, at f97f1bc then at SH2d-4; 0 differ throughout):
  tests/run 14,049 / 2,373 / 158 then 1,427 / 7,170 / 172; tests/fail 18,715 / 3,445 / 216 then
  1,555 / 10,269 / 241; klk's own source 395 / 89 / 0 then 41 / 104 / 0 (2,841 functions compared
  then 3,189). What pends c now was pending d before and gets further. What still pends d is
  mostly closures whose function pends for c; 57 functions in tests/run and tests/fail pend d
  themselves, for SH2d2's combinators, `collect`, `partition`, `copied`, `fetch_update` and `rev`.
- **The oracle at SH2d-4** (`--coverage-exit`, all forms; klk/tools/oracle.py with the prebuilt
  klk, under the machine's lock): 58,101 comparisons, all equal; hir 828,058 functions the same,
  0 differ, **0 pending wrongly**; pending SH4b 1,541, c 57,331, d 7,324 (at SH2c2-4: SH4b 1,423,
  c 19,489, d 89,915; at SH2d-2: SH4b 1,538, c 56,738, d 8,025); item diagnostics compared 3,301;
  message sites: none missing. `klc test klk/main.kl` 21 passed, `klc fmt --check klk` clean.
- **The SH2d1 built review** (~/.cache/kl-sh2d1-review/review.md: 0 BLOCKER, 1 MAJOR, 3 MINOR,
  4 NIT; approve after MAJOR 1), folded in as SH2d1-fix-1..3:
  - **MAJOR 1, stated (decided by Claude, for Graham to review):** a closure that holds a view
    isn't a storable type argument, so every generic call given one pends c in `targs_ok`
    (plainargs' R1 admission, SH2c2b's): klk makes the closure (captures, modes, kind, body)
    and then the function pends. Over tests/run, tests/fail and every review probe that is **556
    of the programs' own functions and 2,413 library ones** (the review's trace, `c@CLOSURE`):
    SH2d1's capture and kind code for the commonest closures (`v.iter().map(|x| x + s.len)`,
    `apply(|x| ...)` with a `var` captured, `sort_by` with a captured `String`) is compared only
    where the closure is called in place, until SH2c2b admits closures. Its mutants A
    (m/A_small8: a 9–16-byte `let` captured by view) and C (m/C_kind_assigns: a write through a
    capture no longer `FnMut`) passed everything but the review's probes. **SH2c2c's built review
    reruns mutants A and C (~/.cache/kl-sh2d1-review/m/A_small8, m/C_kind_assigns) with hirform's
    BUILT = 'c'.**
  - **MINOR 2 / MAJOR 1:** the review's eleven probes are edge files (edge.py's `SH2D1_REVIEW`),
    so the gate keeps sh2d1_caps's `pair_copy` (mutant A), sh2d1_iter_fail (H), sh2d1_ret_known
    (J), sh2d1_viewkind and the rest.
  - **MINOR 1 (decided by Claude, for Graham to review):** hirform compares a program's own
    closure (matched by name, no digest) without the id in its header line, the only place the
    id shows, and klk's numbering rule leaves pending d only the built-in closures after an
    unsure id (their digest covers the id). The review counted 901 closure bodies excused by the
    rule: 54 of the programs' own, now compared, and 849 library ones (847 of them
    `$slice.sort.{closure#0}`), still pending d.
  - **MINOR 3, measured again and kept (decided by Claude, for Graham to review):** at SH2d2-3
    a direct call gave the same frames as the field (`expr` 2,824 B, `closure_expr` 2,824 B) and
    the same results on cm8000, cm12000, cm14000, chain6000, deep6000, m8000, nm8000, as11500,
    bc14000 and the review's call_max, block_max and fnmut_max (as12000, bc15000 and cm16000 fail
    both ways, as at the base). But with SH2d1-fix-2's other changes (the numbering rule, NIT 4's
    walk) LLVM inlined the direct call again: `expr` 5,496 B a level and cm12000 segfaulted on
    64 MB. Whether it inlines changes from build to build, so `CkOutlined.closure` stays, as a
    guard; its comment says why. SH2d2's `recv_hint` field is gone (`combinator_hint`, 216 B,
    is called directly, outside the recursion).
  - **NIT 1:** a klc bug (a closure's "can't infer" lost after an earlier function's error),
    recorded in OPEN_ITEMS' klc fix list. **NIT 2:** §1h item 46 corrected (an extension trait or
    free functions in another module meet Kl's ban on module cycles). **NIT 3:** the result
    probe's HIR is kept in klk's arenas: a closure with a `return` and no result type is checked
    twice, exponential in nesting in klc and klk alike, and klk's arenas reach 2.6x klc's memory
    at 18–19 levels (1.1 GB against 0.44 GB at 18); only pathological input, not truncated.
    **NIT 4:** the source walk visits a `for` range's `step_by(k)` and an array repeat's count.

### 19.1 SH2d2 as built (2026-12-12)

On `sh2d` after SH2d1 (81c4883), in check.kl's own `impl Ck` blocks and free functions, plus one
arm of dumphir.kl:

- **SH2d2-1, combinators.rs:** `combinator` (`map`, `and_then`, `ok_or_else`, `unwrap_or_else`,
  `map_or`, `filter`, `is_some_and`, `zip`, ... of `Option` and `Result`: each built as klc builds
  it, a `match` over the receiver with the function in a hidden local), `combinator_receiver_hint`
  (a `Some(..)`/`Ok(..)`/`None` receiver typed from the call's expected type), `fn_params_of`,
  `fn_result_of`, `call_fn_hir`, `closure_shape`.
- **SH2d2-2, collect.rs:** `collect_untyped`, `collect_target_ok` (with `hidden_prelude_note`),
  `collect` and `partition` as trait calls; `copied` and `cloned` (`views_method`'s last branch,
  with plainargs' `drop_code`).
- **SH2d2-3:** `unzip_call` (at the `D_METHODS` site and a range's), `not_double_ended` (`rev`,
  `next_back`, `nth_back`, `rfind`, `rfold`), `fetch_update`, `shown_j` (and so `settle`'s message
  for J's names), IB17's note. dumphir.kl prints an `Atomic`'s operation and orders as klc's
  `{:?}` (`fetch_update`'s are the first klk builds).
- **Decisions for Graham** (decided by Claude, for Graham to review):
  - a `collect`/`partition`/`unzip` whose types hold a view still pends c (plainargs' admission);
    the others go through `trait_call_on` with `collect`'s checks before `generic_args`;
  - at the `D_METHODS` site, after `seq_method` and `slice_method`: `unzip_call`,
    `not_double_ended`, `fetch_update` (klc's order); a name none of them takes falls through to the
    field's message, as in klc, instead of pending d. `nth_back`, `rfind` and `rfold` reach
    `not_double_ended` there too;
  - `fetch_update` on a `shared` place reads the place again at each use, so it builds a fresh
    copy of the place's expression (`place_copy`) instead of naming one arena node twice;
  - `shown_j` is a free function of check.kl (jlib.rs's), not of jlib.kl;
  - **deferred to SH2d3:** the design's rows 6 and 8 (`linux_library_uses`, `operation_edges`,
    `generic::expansion`; `main_wrapper`, `test_wrapper`, `tests`, `lazy`, `name_dyn_enums`, the
    `Program` fields) and tables in id order: hook B's and the tables' forms, which the oracle
    doesn't compare while hirform's BUILT is 'b2'. They don't change what hook A compares.
- **What still pends d:** closures in a top-level variable or a handler (SH2d1's rule: the source
  walk lists them), and closures after one listed pending.
- **Frames** (corrected after the SH2d2 review's NIT 1; klk at 43d88b5, after the merge):
  `combinator` 8,072 B, on the expression recursion only where a combinator's argument holds
  another combinator call (`a.map(|x| b.map(...))`; the review's `and_then`/`map_or` nested up to
  200 closures deep are equal on 8 MB); `expr` 160 B (main's 184 B; `closure_expr`, 2,824 B, is
  kept out of it by `CkOutlined.closure`), `path_call_on` 3,320 B (main's 2,888), `trait_call_on`
  3,208 B, `combinator_hint` 216 B (called directly). cm12000 passes on 64 MB, and the SH3d1
  review's 27 deep probes compare equal (0 differ).
- **Targeted runs at SH2d2-3** (0 differ throughout): tests/run 1,013 files, 104,881 functions the
  same; tests/fail 1,437 files, 145,381 the same; examples, tests/hw, tests/klctest, tests/checked
  and lib 95 files, 9,841 the same; klk's own source and cm12000 3,335 the same. Functions (not
  closures) pending d in tests/run and tests/fail: 57 at SH2d1, 5 now (three programs' closures in
  top-level variables); in klk's own source none.

### 19.2 The merge of main d1669b5 and the gate (2026-12-14)

- **Merge** ce3ee6e (main d1669b5: SH2c2a+b, SH3e1/e2, KF3; klc ~/.cache/kl-batch-tmp/
  klc-main-4051083). Conflicts: `CkOutlined`'s fields and Ck's initialiser (both sides'), the
  function setup (`closure_base` and the local bounds), the `D_METHODS` site (SH2d's methods, not
  on an `{error}` receiver, main's rule), edge.py's review tables, OPEN_ITEMS §1h 45/46 and the
  klc-bug list; SH2d's sections are §19 here (main's §17 is SH2c2b's; the coordinator renumbers).
  Main's `lib_fn(fid)`, `hidden_prelude_note` and `trim_both` kept; SH2d's `lib_fn(key)` is
  `lib_fn_key`, its copies of the other two dropped. Main's check.kl isn't `klc fmt`-clean under
  klc-main-4051083 (a `?`-message block near `From<..>`, 45 lines); left as it is.
- **Pending ratchet** (b649751, `oracle.py --pend-only --write-pend-baseline`): own functions
  pending d 11,387 -> 1,146, pending c 86 -> 673 (587 new c members, 0 gone): functions that
  pended d at a closure, an iterator method or a combinator now get as far as c's admissions
  (most of them a closure or iterator holding a view as a type argument: MAJOR 1's set). Of the
  inputs with more pending d than the old baseline, two are SH2d1's new edge files and three
  KF3's new tests (lt2w_template_itermut_dyn, _dyn_struct, lt2w_w4_tuple_item), which main's
  klk pends more of (2, 2 and 7 against 1, 1 and 6).
- **Frames** (main's klk -> sh2d): `expr` 184 -> 160 B, `expr_rest` 2,712 -> 2,760, `infer`
  1,416 -> 1,880, `call` 1,656 -> 1,768, `path_call_on` 2,888 -> 3,320, `field_access` 3,720 ->
  4,488. cm8000, cm12000, the SH3d1 review's 27 probes and the chain_*_16384 edge files pass.
- **The full gate** (`--coverage-exit`, all forms, under the machine's lock, klk from b649751):
  58,632 comparisons; tokens, ast, modules, merged and sigs all equal (only edge.KNOWN's
  printer entries differ, as recorded); hir 8,674 inputs, 8,669 equal, **5 differ**; hir items
  893,966 functions the same, **0 differ, 0 pending wrongly**, pending SH4b 1,599, c 4,694, d
  6,675 (at SH2d-4, before the merge: SH4b 1,541, c 57,331, d 7,324); 4,522 diagnostics compared;
  message sites none missing; ratchet 0 new c, 0 more d; `klc test klk/main.kl` 22 passed. The five: four are KF3-2's message
  (tests/fail/unsafe_fn_generic_value.kl, the probes sh2c2a_unsafe_value (twice) and
  k2_unsafe_generic_infer), which klk doesn't mirror yet (SH2c2c's, OPEN_ITEMS' KF3 entry); one is
  a mutant (tests_fail_lts_dyn_param_free_kl_i0_t89: a parse error leaves `let k = shw(&s);` a
  top-level variable, `s` unknown; klc's global is `{error}`, klk pends it SH4b at the call of a
  function whose signature holds `*const dyn`, before its arguments), which main's klk gives too:
  the mutant sample changed with the new edge files.
- **Unobserved at b2: SH2d2's own view paths** (the SH2d2 built review's MINOR 1). `copied_call`
  builds `$iter.Copied`/`Cloned<I>` around a receiver whose items are `*const T`, so every success
  pends c at `targs_ok`'s storable check, and `trait_call_on` pends c on every `collect`,
  `partition` and `unzip` whose types hold a view (each `v.iter()` form): with BUILT = 'b2' those
  pends pass. In the review's probes that is 8 own functions of sh2d2_rev_copied (every
  `copied`/`cloned` success, `cloned_not_clone`, `rev_enumerate`, `rev_ok_slice`) and 4 of
  sh2d2_collect (`c_slice`, `c_filter`, `c_generic`, `u_generic`); in the ratchet's inputs, the
  587 new c keys. The review's "copen" build (c's view admissions accepted, ~/.cache/
  kl-sh2d2-review/m/copen, scripts/mkmut.py `copen`) compares 542 of the 587 equal to klc, 14
  differ only by c's own refusals (tests/fail), 23 pend at another c site and 8 SH4b; mutants M08
  (`copied` checks `Clone`) and M12 (the drop-code refusal off) change no compared function at b2
  (M08 is stopped by the ratchet only through lt2_f_cp1; M12 passes the whole gate). Fail-closed,
  a coverage gap. The review's ten probes are now edge files (edge.py `SH2D2_REVIEW`, its MINOR
  2) and the ratchet's baseline holds their pends (14 lines added, 0 removed: c 673 -> 686, d
  1,146 -> 1,147), so M08's and M12's new c pends (`copied_not_copy`, `via_own`) now fail the
  ratchet. **Handed on:** the SH2c2c+SH2d merge gate (BUILT = 'c') reruns M08 and M12
  (~/.cache/kl-sh2d2-review/m/) with SH2d1's mutants A and C, and compares these paths.
- **Left (SH2d3, decided by Claude, for Graham to review):** the design's rows 6 and 8
  (`linux_library_uses`, `operation_edges`, `generic::expansion`; `lazy`, `name_dyn_enums`, the
  `Program` fields at hook B; `main_wrapper` and `test_wrapper` are SH3e's bridge's already) and
  tables in id order: hirform compares neither hook B nor the tables yet. Closures in top-level
  variables and handlers still pend d. SH2's exit (the design's SH2d row: hook A, hook B and the
  tables equal, diagnostics by R3/R4, the whole-list rule) isn't met until SH2d3, which is owed
  before SH5 (whose refusals the whole-list rule judges), not before SH4 (the SH2d2 review's
  check 7).

### 19.3 The merge of main b415c6d (SH2c2c) and the gate at BUILT = 'c' (2026-12-14)

- **Merge** a6594ac (main b415c6d: SH2c2c, SH4b1+2), as the SH2c2c review's section 7 resolves
  it: `CkOutlined` keeps both sides' fields (`closure` stays: the cm12000 guard of §19.1);
  `printable` and `f.write` keep main's `missing_bound` and SH2d's `closure_bound`; `clone_call`
  keeps main's `ImplBound`/`BoundInst` arms; `call_value` takes `call_callable` with `q_callee`'s
  span and name (`<T as Tr<F>>.C.f(...)`); `collect` keeps `views_collect` (SH5's flag,
  `collect_would_oblige`) beside `collect_ok`, and main's `collect_builds` and its duplicate
  `nth_back`/`rfind`/`rfold` pend go (SH2d2's `not_double_ended` has them).
- **The review's section 7 and MINORs (decided by Claude, for Graham to review):**
  - `slice_method`: no c pend for `str` or view-holding elements; `slice_str` around
    `generic_args` for `elem == str` only (sorts.rs 106; not `lts_elem`, unlike `truncate`), and
    the call keeps `generic_args`' id (`take_call`, not a new `call_id`), so the exemption
    reaches `exempt_calls` (MINOR 4). The same id slip in `seq_method`'s `iter`/`iter_mut` and
    `unzip_call`: both now take klc's `targs_ok_at` form (`targs_ok_lib`, `take_call`), and
    `unzip` checks R3′ on its result (`admitted_result_ok`, collect.rs 57).
  - MINOR 4 (`admitting` refusing calls klc accepts without a record): `exempt_calls` also names
    `pending_arg`'s calls (a `()` result, a view closure: J's obligations, never an admission)
    and the closure calls klc builds without `targs_ok` (`call_closure`,
    `call_closure_through`, `trait_call_with`); pipeline.kl's scan skips closure-held type
    arguments (plainargs.rs admits a plain view only, `is_pva`; a closure-held one is V-a's
    obligation, which `bridge sh5-obligations` refuses). The review's `str` sort, j1, it1 and
    adm1 now refuse `sh5-obligations` only (the library's closures: `sort_by_key`'s, and
    `collect_option`'s and `collect_result`'s `map_while`), not `sh5-admitted`. A sort of an
    `[dyn]i64` refused `check d (3)` at main; it now refuses `sh5-obligations (1)`.
  - MINOR 5: `admitted_result_ok` shows J's names with `shown_j` (jlib.rs); its three `$` pends
    are gone.
  - MINOR 1: the review's three for-sh2d files are edge files (edge.py `SH2C2C_FOR_SH2D`):
    equal.
  - MINOR 3, SH2d1's mutants A and C: tests/run/closures_capture_pair.kl (a 16-byte capture is a
    copy) and tests/fail/closures_view_kind.kl (a view closure that writes is `FnMut`).
- **driver.rs's `move_notes`** (29328ea): the gate's mutant
  tests_run_closures_shadow_bool_kl_i7_b11 lost klc's note "`move` is an ordinary name in this
  file" (main's klk too): klk's `check` now adds it last, as klc's driver does.
- **`stages.py keepgoing`:** klk/main.kl has no pending function now (only `bridge
  sh5-obligations`), so no stand-in and no `lower` count; the rule owes one only where `check`
  or `reached` pends.
- **Mutants at BUILT = 'c'** (rebuilt on the merged tree, ~/.cache/kl-sh2d-tmp/muts/mk.py): A
  (copy limit 8) dies on closures_capture_pair, sh2d1_caps and sh2d2_comb_ok; C (`assigns` for
  `writes`) on closures_view_kind and sh2d1_viewkind; M08 (`copied` checks `Clone`) on
  lt2_f_cp1 and sh2d2_rev_copied; M12 (the drop-code refusal off) on sh2d2_copied_drop. All four
  die in the hir form, not only in the ratchet.
- **The gate** (klc-main-4051083, BUILT = 'c'):
  - first full run (a6594ac, full11): 58,823 comparisons; tokens, ast, modules, merged, sigs all
    equal (edge.KNOWN's printer entries as recorded); hir 8,716 inputs, 8,713 equal, 3 differ,
    all mutants and all main's too (main's klk g4 gives the same): two globals pend SH4b at a
    dyn-signature call (the t89 family: tests_fail_lt2u_b08_core08_box_dyn_of_owner_kl_6_d93,
    tests_run_dyn_coerce_kl_11_s204) and the `move` note (fixed at 29328ea); hir items 911,278
    the same, 0 differ, **0 pending wrongly**, pending SH4b 1,681, d 382; ratchet 0 new c, 0
    inputs with more d (own functions pending d 149 against main's baseline 11,471);
  - at 29328ea (`move_notes` only): its mutant and the 56 other inputs that name `move` or hold
    the note are equal (quick.py); the full rerun under the lock, which also rewrites the
    ratchet's baseline (still main's: c 0, d 11,471), was not run (the lock queue); owed before
    or with the merge;
  - `stages.py build --exe --bparts --every 16` (a6594ac): 317 programs × targets, IR
    byte-identical 123 (main's 111), differ 0, B parts differ 0, klk failed 0; executables 119
    identical (main's 108), 0 differ; refused first by `bridge sh5-obligations` 57, `check SH4b`
    23, `bridge sh5-f8` 7, `drops sh5-own` 5, `check global-SH4b` 5, `check global-d` 1; "klc
    refuses, klk builds" 25, all tests/fail (§18's NIT 3, main's 23);
  - `stages.py keepgoing`: 4 runs, 0 wrong; `klc test klk/main.kl`: 23 passed.

## 20. SH3a0 as built (2026-12-09)

(SH3's sections are numbered from 20, SH2's from 10, so that the two streams don't collide.)

Branch `sh3` from cd0097a. Design ~/.cache/kl-sh3-tmp/sh3-design.md with its Revision 1 and the
Revision 1 check (~/.cache/kl-sh3-review/review.md: 0 BLOCKER, 0 MAJOR, 3 MINOR, 2 NIT, all folded).
SH3a0 is klc's change alone, plus the harness; no klk code.

- **klc, hidden, no behaviour change:** `klc dump-hir --raw --at B|C|D [--test] [--target T]
  [--mmio M] [--lib] FILE` (src/dump_hir.rs), a raw mode of SH2a0's printer (`Canon::raw`), not a
  second printer. Hook B is SH2a0's; hook C is new, after `drops::apply`; hook D is new, at the end
  of `check`, after `unique_symbols` (what `lower::lower` is given). Each prints the whole `Program`:
  - functions, traits, structs, enums and type parameters by id (`F4`, `R2`, `S3`, `E5`/`T5`, `P7`);
  - the fields SH2a0 left out: each block's, arm's and parameter's drops (`(L3 temp false (end PLAN
    exits [x2:PLAN]))`, plans as `-`, `W`, `(parts ...)`, `(box ...)`, `(variants ...)`), the
    assignments' and temporaries' plans, an arm's `rest`, `inst`, `sym`, call ids (`c12`);
  - every table whole: structs (a closure's `ClosureDef` and captures whole), enums, type
    parameters, traits and impls, the marks, and the containers' interning tables
    (`struct-tables`, `enum-tables`, read through new `Structs::tables`/`Enums::tables`, which
    destructure them: SH2a0's built review, NIT A);
  - the `Program`'s fields with maps sorted (`reached`, `impl_fns`, `lazy`, `drop_hidden`,
    `index_calls`, `may_grow`, `vtables`, the F8 records, `last_call_id`, `type_spans`, `own_instances`;
    `texts` as base, length and FNV, the header's files); `admitted` whole with `lt2x_now` (new
    `Admitted::lt2x_now`, the non-caching answer, shared with `lt2x` and hook B: NIT B);
  - at B, after the program, the inputs borrow.rs's builder took for each function it built (a
    hidden hook in `Builder::build`, recording only between hooks B and C of a dump at B):
    `inputs F<id> gate G active A dynamic [...] dyn_exprs [...] nonstatic [...] r9 [...] f8_fn F`
    (the gate is `lt2x || str_collect || a str-holder local`, the Revision 1 check's R1-b);
    `all_static` per parameter is in each function's `regions` line.
  Left out, named: SH5's records (`verdicts`, `view_verdicts`, `lt_leaves`, `t_outlives`,
  `inst_regions`' regions). A header gives the target, mmio, flags and the source files; exit
  status 1 when the hook isn't reached. The plain and `--sigs` dumps print as before. The stage
  oracles are the release klc's dumps: a debug klc fills debug-only records (`admitted.exempt`,
  check/generic.rs), so its dumps differ there.
- **Layouts (the SH2a1 built review's MAJOR 2, asked of SH3a0):** `dump-hir --layouts` prints klc's
  own layouts, from types.rs's `size_align`, `field_offsets`, `c_layout`, `payload_layout` and
  `record_offsets` with nothing recomputed: per struct and enum in id order, `layout NAME size N
  align N offsets [...]` (a union's or bitfield struct's `bits [...]` too; a tagged enum's
  `payload SIZE ALIGN variants [[...] ...]`; a template `generic`), after the tables at hooks A and
  B (B: those made since A, the instances), and in `--sigs` once `layouts_ready`. The raw dumps
  always print them, whatever `size_align` answers, the largest sizes included.
- **The plain and `--sigs` dumps** print as at cd0097a but for the `site` lines of check.rs, whose
  line numbers hooks C and D shift by 5 (a sample of 1,218 dumps: equal with `site` lines left out).
- **The harness, klk/tools/stages.py:** `sweep` (the raw dump at B, C and D on the corpus, run
  twice), `f8r9` (R1-c's count) and `ir` (R3's IR comparison: strings and locations resolved,
  `@kl.WHAT.N` masked but not `@kl.sink.N` (the check's NIT a), types by name, the rest as
  sub-multisets; `--identity`).
- **Checks:**
  - cmp.py against main cd0097a: 3,026 programs, 17,982 builds, all identical: 0 newly refused,
    0 IR differences, 0 diagnostics differences; run output: the same 11 noise programs as SH2a0.
  - Both suites (release and debug): 406 unit tests and 15,801 suite checks passed. The five
    kits (board, checked, native, bare metal, bare metal checked) build.
  - Determinism and panics: every program of the corpus (tests/, examples, lib/*.kl with `--test`,
    klk/main.kl), each target: 4,879 programs × targets, 14,637 dumps, each run twice with the
    release klc: 0 differences, 0 bad exits or stderr; B reached 4,291, C 3,500, D 3,410
    (1.9 GB of dumps). The debug klc on every 7th: 2,091 dumps, 0 panics.
- **R1-c (the Revision 1 check):** at hook B, klk/main.kl (836 functions, 698 klk's own; x86_64 and
  klausscpu-linux, and with `--test`) and lib/*.kl with `--test` (14 reach B; atomic, c, cpu,
  iter, ops, os and prelude can't be compiled as the main file, and their functions are in every
  other dump): **0 `f8_fn` functions, 0 with R9 parameters**, `lt2x` false, `str_collect` false.
  Of the 762 functions the builder builds for klk/main.kl, one passes the hinfo gate: klc's library
  function `jlib.next_region` (a `[3]str` local), not klk's own code; none is `active`. So neither F8 nor R9 needs to move forward from SH5 for klk.
- **R1-a and R1-b** (SH3b's text): folded into the design ("Revision 1 check, folded"):
  `capture_vars` is kept; the gate is ported as written, pending(SH4b) where only `lt2x` opens it.
- **SH3a0-fix (the built review, ~/.cache/kl-sh3a0-review/review.md: 0 BLOCKER, 0 MAJOR, 1 MINOR,
  5 NIT):**
  - **MINOR 1, the diagnostics at C and D:** hooks C and D take the diagnostics' count. The plain
    dump's line is `phases names N A N B N C N D N`. The raw dump prints `at-hook diagnostics N`
    after `hook X`, then the diagnostics (as the plain dump prints them) and `phases B N C N D N`
    before its `diagnostics N errors E` line, so SH3c takes those pushed after C.
  - **NITs:** the release klc's dumps are the oracles (1); the layouts' text is neutral about the
    largest sizes (2); 14 libraries reach B, and the one gated function is `jlib.next_region` (3);
    stages.py's `ir` compares the header (triple, data layout, source file name) and the attribute
    groups, documents R3's same-kind helper blind spot, `limit()` sets the soft limit only (so it
    runs under `ulimit -v 4000000`), and `sweep --guide DIR` adds the guide's programs, with a
    `// flags: --target T` line's target honoured (4); this section is §20 (5).
  - Checks of the fix: cmp.py against cd0097a 0/0/0 (17,982 builds identical; the same 11 noise
    programs); both suites pass (406 and 15,801; under a machine load of ~25 the debug suite twice
    timed out fail/lt2w_fr1_g07_deep_ro_filters.kl at its 30 s limit: the debug klc takes 19 s on
    it idle, as KF1's does, and it passed at load 2); the kits build; the raw sweep with the guide's
    programs, under `ulimit -v 4000000`: 6,011 programs × targets, 18,033 dumps run twice, 0
    differences, 0 bad exits or stderr.

## 21. SH3a1 as built (2026-12-09)

Branch `sh3` at ba6bfcb (SH3a0 merged). klk only; klc untouched.

- **klk/hirio.kl** (5,524 lines, 5,134 of code, against the design's 2,800: Kl's parsing is a
  call and a check per field, and the printer mirrors dump_hir.rs's line by line): klc's raw dump
  read into SH2's arenas (hir.kl's `Program` and `Hir`, types.kl's `Tys`), and klk's program
  printed in that format.
  - `read`: a cursor per line; types by their raw text (`S3`, `T5`, `E5`, `P7`, `*const dyn R2<P3;
    0=i64> + [R1<; >]`, ...) interned through `Tys`' own constructors; plans through `Hir`'s
    (`plan_parts`, `plan_box`, `plan_variants`); the tables into `Tys` (structs with their
    closures, enums, parameters, traits, impls, `table`/`multi` by `head_key`, the marks, the
    interning tables by types.kl's keys); functions, globals, associated values, registers,
    handlers, tests and the `Program`'s fields. What the program doesn't hold is kept beside it in
    `Dump`: the header (target, mmio, flags, files), the source texts' lengths and digests
    (`Program.texts` is read from the files: SH3a1-fix, below), `f8_on`, `inst_regions`' count,
    `proj-count`, and the lines after the program (the builder's inputs, the diagnostics, `phases`)
    as text.
  - `write`: the dump from the program. What klc derives is computed by klk's own code, so the round
    trip checks it too: `counts`, the layouts (types.kl's `size_align`, `field_offsets`, `c_layout`,
    `payload_layout`, `record_offsets`), `f8_fn` (hir.kl's), `lt2x_now`, each function's
    `sources`/`all_static`/`any_obj` (dumphir.kl's `regions_text`), and the projection lines (from
    the first `proj-count` parameters' `proj`, first of each key, as `proj_param` builds its
    index; klk's `proj_seen` stays 0 so that klk's index rebuilds itself).
  - `--scramble SEED` (R4): the dump is read twice. The first read counts each arena's entries
    and each list's length, and records each type's and plan's text; the second places
    expressions, statements, blocks, arms, patterns, strings, waits, drop plans and lists at the
    slots of a seeded permutation (splitmix64, Fisher-Yates) of reading order, and first interns
    the recorded types and plans in a seeded order. Struct, enum, function, local, parameter and
    trait ids stay pinned. `KLK_HIRIO_DIGEST` prints the arenas' order digested, to check that a
    seed moves them.
- **The CLI (main.kl):** `klk dump-hir --raw --from-dump X [--scramble SEED]`; the stage mode
  `klk stage drops|mono|lower --from-dump X [--scramble SEED]` reads the dump, checks its hook (B, C,
  D) and exits 3 ("not built yet") until SH3b, SH3c and SH3d. Its usage text is its own, and its
  functions are at the end of main.kl, away from SH2's edits there.
- **dumphir.kl:** `regions_text`, `reg_debug`, `head_debug`, `key_head_debug` and `opt_debug` made
  `pub` (one word each), for the printer.
- **Notes for the routing of hir.kl and types.kl:**
  - types.kl's interning keys `K_SINST`, `K_EINST`, `K_ENUM`, `K_RANGE` are private; hirio.kl
    repeats their values (1 to 4). Asked: make them `pub`.
  - hir.kl's `RegAccess` says `(hi, lo)`; klc's field is `(lowest bit, width)`. hirio keeps klc's
    pair in order (`.0` in `hi`, `.1` in `lo`). Asked: rename to `lo, width`.
  - Call ids: hirio keeps klc's (`c0` is none, as `Admitted::call` reads them).
  - `Program.lazy` has no length in the dump (klc prints the set ids): hirio sizes it as `funcs`.
- **Checks:**
  - The round trip (`stages.py roundtrip`, new: SH3a0's sweep's dumps, each read by klk and printed
    back, unscrambled and with `--scramble 1` and `--scramble 2`), the whole corpus and the guide's
    programs, under `ulimit -v 4000000`: 6,011 programs × targets, 18,033 dumps at B, C and D
    (hook reached 13,633, not 4,400): **all byte-equal, three ways each**; 0 klk failures.
  - R4: the seeds move the arenas. On klk/main.kl's dumps (x86_64; 7.8 MB at D, 137,858
    expressions, 83,224 list entries, 4,550 types) the digests of the expressions', lists' and
    types' order differ for each seed, and of the plans' where there is more than the three fixed
    ones; the output is the same. klk reads and prints the dump at D in 0.17 s (0.24 s scrambled),
    35 MB (55 MB).
  - klk's own unit tests (`klc test klk/main.kl`): 19 passed, four of them hirio.kl's (Debug
    strings, Rust's lossy UTF-8, the seeded permutations, types and plans read back);
    `klc fmt --check klk` clean.
  - klc untouched: no src/ or tests/ change, so cmp.py and the suites are as at ba6bfcb.
  - A trial merge with SH2's branch `sh2` (git merge-tree) has no conflicts: main.kl's additions
    are at its end and in `main`'s first lines, dumphir.kl's are the five `pub`s.
- **SH3a1-fix (the built review, ~/.cache/kl-sh3a1-review/review.md: 0 BLOCKER, 0 MAJOR, 6 MINOR,
  5 NIT; its cross-check of hirio's reading through SH2's own printer: 4,285 programs × targets
  equal):**
  - **MINOR 2, `Program.texts`:** mono's diagnostics read it (mono_traits.rs's `in_library`,
    `text_of`), so it is filled now, not in SH3c. The CLI reads each `file` of the header,
    relative paths from `--src-dir DIR` (where klc dumped; default `.`), klc's built-in libraries
    `lib/NAME.kl` from `--libdir DIR` too (default `lib`), and takes a file only if its length and
    FNV are the dump's: as it is, or with its regions blanked as klc loaded it (klk's own
    `jlib.blank`, each of the 8 ways). Anything else fails, exit 2, with each path tried. The
    `text` lines are printed from the texts read, so the round trip checks them.
  - **MINOR 3, the orders R4 left:** (1) the reader records every unit it interns, by kind and
    text: types, type lists, trait instances (with their bindings), the tables' keys (trait-table
    heads, struct and enum instances, ranges, `Option`/`Result`s, promoted enums) and plans; the
    second read interns them all first, in a seeded order. `KLK_HIRIO_DIGEST`'s `late` counts the
    `Tys` nodes the second read made in reading order: 0 on klk/main.kl's dumps at B, C and D
    (it was 1,692 of 3,962). (2) Every map and set is filled again in a seeded order after the
    second read: `Traits.table`/`multi`, `tuples`, `s_insts`, `s_reserved`, `s_lt2u`, `e_generic`,
    `e_insts`, `e_reserved`, `e_lt2u`, `j_only`, `promoted`, `impl_fns`, `index_calls`,
    `own_instances`, the F8 sets, `f8_locals` and every `admitted` set and map. (3) `Tys.closures`
    and `Program.regions` are placed by a permutation, as the HIR arenas are.
  - **MINOR 4, decision 8:** `Rd.payload` and `Pw.payload` only dispatch, one method per kind.
    klc's own nesting limit comes first: klc overflows its stack at about 11,500 terms of
    `1 + 1 + ...` and dumps 11,250, which klk reads and prints at B, C and D (and scrambled) on
    an 8 MB stack. klk/tools/stage-edge/deep6000.kl keeps 6,000 terms in the round trip.
  - **MINOR 5, constructs the corpus lacks:** klk/tools/stage-edge/ (in stages.py's corpus):
    `trait_args.kl`, trait instances of two and three type arguments, one with a binding (the
    review's p2.kl, extended), and `erased.kl` (the fix check's Fix-MINOR 1, below).
    `admitted.closure_structs` can't come from any dump: check.rs drains it into `closures` before
    hook B; a unit test reads and prints it (`admitted_closure_structs_read_back`). (This item
    first said `Type.Erased` couldn't either; it can: the fix check's Fix-MINOR 1, below.)
    Unexercised and harmless:
    `assoc N none`, `s_deferred`/`e_deferred` as `Some([..])`, `*raw dyn`, `f8_on true`, `exempt`
    (a debug klc's).
  - **NITs:** the numbered `strs1`..`strs12` are one shadowed `strs` (3); `RegWait.within_ms` holds
    klc's `scale`, the timeout's unit in ms (1 or 1000), not a time: said at hirio's reader (5;
    hir.kl's field comment is SH2's to change).
  - Checks of the fix: the round trip on the whole corpus, the guide's programs and stage-edge/,
    unscrambled and with seeds 1 and 2: 6,014 programs × targets, 18,042 dumps (hook reached
    13,642, not 4,400), all byte-equal three ways, each with its source files read and checked;
    `klc test klk/main.kl` 20 passed (5 hirio's); `klc fmt --check klk` clean.
  - **The fix check's Fix-MINOR 1:** `Type.Erased` *is* stored: types.rs's `view_targets` gives
    `[Type::Erased(dt)]` for a `*const`/`*mut dyn T`, and names/traits.rs keeps it in
    `TraitDef.view_targets` for a trait method with a view receiver whose result views a `dyn`;
    the raw dump carries it (`view_targets [erased dyn R9<; > + []]`). The review's probe is
    klk/tools/stage-edge/erased.kl; hirio already read and printed it (B, C, D, seeds none, 1, 2).
  - Waiting on SH2b1's merge: MINOR 1 (`RegAccess` as `(lo, width)`), MINOR 6 (the plain-printer
    cross-check in `stages.py roundtrip`), NIT 1 (`types.K_*`), NIT 2 (`lt2x_now` in hir.kl) and
    NIT 4 (one printer or two).

## 22. SH3d1 as built (2026-12-09)

Branch `sh3` from main 49c9607 (SH3a1 merged). klk only; klc untouched. The design's Revision 1
(R3, R7) as asked; hir.kl and types.kl used as they are on main, nothing added to them.

- **klk/lower.kl** (6,812 lines, 6,203 of code, after SH3d1-fix; the design said 4,600): lower.rs's core,
  float.rs and cdata.rs's constants, from klc's raw dump at D. `klk stage lower --from-dump X
  [--scramble SEED]` prints the module's IR on stdout.
  - The module frame: header, globals, function definitions, the type definitions (lazy names
    found by a byte trie over the text, then a worklist, SH3D8), declarations (libm's deduplicated
    as klc's), main's entry and the test runner (`--test` dumps).
  - Layouts (`LlLayouts`: explicit elements, the memo, alignments), functions, scopes, `scope_drop`
    and the drops by klc's plans, statements, places, every `ExprKind`, calls, arithmetic, casts,
    slices, `append`/`reserve`, `match` and its patterns, strings and panic locations, float.rs's
    operations, constants (cdata.rs's bytes).
  - The emission is SH3D6's: a line is written into the function's body, never formatted first;
    lower.rs's last-first `%vN` renaming (`splice`) for the comparison and order code.
  - **Helpers (R7):** eq/ord/cmp/clone/drop and print helpers are called by name, registered as
    klc does (same keys, print.rs's `print_key` included since SH3d1-fix, same numbering); their
    bodies are SH3d2's. Every `print` call site is d1's, not only scalars and `str`.
  - **Pending:** a function that needs what is d2's or SH4b's is left out whole and named on stderr,
    `pending F<id> REASON`: `d2-ffi` (a call of a C function; also `pending decl F<id>` for C
    declarations and `pending wrapper F<id>` for export wrappers, cabi's), `sh4b-dyn` (Unsize,
    DynCall), `sh4b-reg`, `sh4b-wait`, `sh4b-atomic`, `sh4b-critical`, `sh4b-intrinsic`,
    `sh4b-handler` (and `pending main sh4b-handler`: main's entry with handlers). Since
    SH3d1-fix also `pending shim SYM sh4b-dyn`, each vtable slot's shim (lower/dyn_.rs).
  - Recursion: `expr_inner` dispatches only, one method per kind (`ex_*`), and `binary` splits off
    its short-circuit and operator halves. Before, one level of `1 + 1 + ...` took about 3.2 KB of
    stack, and stage-edge/deep6000.kl overflowed klk's 8 MB; now it lowers. (SH3d1-fix, MINOR 2:
    the other recursions klc's nesting guard doesn't bound, below.)
- **hirio.kl:** the `Dump` keeps the `diag.Source` klc held (each file added in the dump's order,
  checked against its `base`), for panic locations.
- **stages.py** (SH3a0's harness, extended):
  - `lowershare` (R7): the expected pending share from klc's D, by tags (`fn_tags`). On the corpus
    3,409 programs × targets reach D; of 136,828 functions with a body d1 had to lower 97.6%.
  - `lower`: klk's IR against `klc build --emit-ll` by R3 (`ir`): types equal by name and klk's
    names a subset; globals, functions, declarations and attribute groups sub-multisets, after
    resolving `@.str`/`.strv`/`.loc` and masking `@kl.what.N`; the header equal. A pending REASON
    must be one of the function's tags. With nothing pending, every function of klc's but the
    helpers must be in klk's IR. The IR must be the same unscrambled and with each seed.
    (As built this checked only klk ⊆ klc; SH3d1-fix's `check_ir`, below, enforces R3.)
  - Test programs: `klc test` has no `--emit-ll`, so a stand-in clang (`KLC_CLANG`) keeps
    klc's `prog.ll`; on x86_64 with a `test fn` that is compared. Bare metal, klausscpu-linux
    (`klc test` refuses it) and files without tests: klk only, checked across the seeds.
- **Checks:**
  - `stages.py lower` on the whole corpus, the guide's programs and stage-edge/, unscrambled and
    with seeds 1 and 2: 6,016 programs × targets, hook D reached 4,186; **compared 4,163, differ 0**
    (1,005 byte-identical, counted, not then required: SH3d1-fix); 22 test programs klk only; 0 klk
    failures, 0 seed differences; 1 klc failure (tests/fail/lib_baremetal.kl, refused as it
    should be). Functions lowered 143,017; pending 2,563: d2-ffi 1,639, sh4b-dyn 433,
    sh4b-reg 186, sh4b-handler 140, sh4b-wait 57, sh4b-atomic 45, sh4b-intrinsic 32,
    sh4b-critical 31. No pending reason outside a function's tags.
  - klk on itself (klk/main.kl, x86_64 and klausscpu-linux): 0 differences; 2,202 functions, 24
    pending, all d2-ffi (none SH4b's). 9.3 MB of dump to 30 MB of IR in 0.26 s, 110 MB.
  - `klc test klk/main.kl`: 21 passed (one lower.kl's: names and constants); `klc fmt --check klk`
    clean.
- **Kl limits met** (worked around, for SH4's list; corrected by SH3d1-fix, MINOR 4):
  - no bindings in `|` patterns (OPEN_ITEMS §1h 24; such arms split, each commented);
  - `null` is a keyword (§1h 40), and `types`, `wide` can't name a local where the module is
    used (§1h 29);
  - `v.extend(view)` refused (§1h 39; `push_all`);
  - a big function's frame is the sum of its paths' locals (§1h 22), and LLVM inlines a method
    called once (no `noinline`, §1h 38): see MINOR 2 below.
  - (As built this list also said "a method returning a view of `self` blocks later `var` calls":
    not a limit. `-> str<'static>` says the view isn't of `self`, as Rust's `&'static str`;
    `align_of_addr` now returns one.)
- **Waiting:** SH3b (drops) for SH2b1's merge; SH3d2 (the helpers' bodies, print.rs, `c_call`,
  cabi, export wrappers, `--lib` init) next.

### SH3d1-fix (2026-12-09)

The built review (~/.cache/kl-sh3d1-review/review.md: 0 BLOCKER, 1 MAJOR, 4 MINOR, 3 NIT; no wrong IR
found), fixed on 2d83b92:

- **MAJOR 1, the gate:** stages.py's `check_ir` (both `lower` and `ir`) now also requires:
  - byte identity where nothing is pending and klc's IR has no helper body;
  - klk's functions, globals, declarations and type definitions each in klc's order (a
    subsequence of klc's list);
  - referential completeness: every type, symbol and attribute group klk's IR uses is defined or
    declared in it (a helper `@kl.what.N`, d2's, aside; also a function klk left out, which its
    `@main` may call);
  - every function klc defines and klk doesn't is a helper or named by a pending line: a pending
    function's symbol (from the dump: `func_symbol` of its name, or an instance's `sym`; a
    handler's also the dispatcher's `@kl_irq_body_N`/`@kl_every_body[.K]`), an export's C symbol
    (`pending wrapper`), `@main` (`pending main`), a shim (`pending shim SYM sh4b-dyn`, new: klk
    names every vtable slot's shim);
  - the side lines checked (NIT 3): a `pending decl F` is `Extern`, a `pending wrapper F`
    `Export`, `pending main` needs handlers, a shim needs vtables and `sh4b-dyn`; any other
    `pending` line fails; an x86_64 test program with a `test fn` whose IR isn't caught fails.
- **MINOR 1, the helpers' numbers:** compared, not masked: klk's numbers must map one to one to
  klc's over every function and global, and be klc's own wherever nothing is pending (only then
  do pending functions' registrations shift them). That found a klk bug: print helpers were keyed
  by the type, not print.rs's `print_key` (a `*const T` and a `*mut T` share one), so klk made a
  second helper where klc reuses one (print_values.kl, traits_review_b_print_view.kl: the
  review's "nested registration" NIT b was this). Fixed in lower.kl's `print_fn`.
- **MINOR 2, the stack:** the recursions klc's nesting guard doesn't bound now fit 6,000 levels on
  klk's 8 MB stack, as klc lowers them: stage-edge/chain6000.kl (a method chain), match6000.kl
  (`match` nested in arm bodies, flat patterns) and nmatch6000.kl (non-flat patterns), byte-identical
  unscrambled and scrambled; hirio's round trip on them equal three ways. Splitting alone didn't
  shrink the frames: LLVM inlines a method called once (§1h 38). The work off the recursions'
  paths is called through function values (`Lw.o`, `Outlined`), and a `match`'s state lives on
  the heap (`Fl.ms`). Frames per level (clang `-fstack-usage` on klk's IR): a method chain 1,072
  bytes (expr 392, ex_block 184, block 328, stmt 168; stmt was 744), a `match` 624 (expr 392,
  match_expr 232 with arm inlined; was 2,744), deep6000's 1,296 (expr, binary).
- **MINOR 4:** §22's limits corrected (above); OPEN_ITEMS §1h 38–40 added (no `noinline`,
  `v.extend(view)`, `null`); each workaround site commented.
- **NIT 1:** `d2-print` gone from `fn_tags`, the accepted reasons and lower.kl's doc. **NIT 2:**
  `klk stage` on a dump whose hook wasn't reached says so (exit 2), not a panic. **NIT 3:** above.
- **Mutants** (the review's mutate.py and its 15 mutants on this tree, the 1-in-7 sample): all
  fail the gate now: fnorder (387 programs differ), lazytype (132), decl (3), omit
  (36), helper (108), cast (43), gep (280), droporder (93), guard (8), srem (27), esclower (417),
  escbs (9), f64bit (18), pad2 (3); pad on the 7 layout programs (packed, repr, align: 1).
- **Checks:** `stages.py lower` on the whole corpus, the guide's programs and stage-edge/,
  unscrambled and with seeds 1 and 2: 6,019 programs × targets; compared 4,166, **differ 0** (3
  at first: bare metal's several `every` handlers are dispatched from `@kl_irq_body_0.K`, which the
  rule then didn't name; widened, the three rechecked on their kept IR);
  1,008 byte-identical (each one required where nothing is pending and klc has no helper
  body); helper numbers klc's own in 4,139, mapped one to one in 27 (all with something
  pending); 22 test programs klk only; 0 klk failures, 0 seed differences; klc build failed
  1 (tests/fail/lib_baremetal.kl, refused as it should be). Functions lowered 143,060; pending
  2,563 (as before: d2-ffi 1,639, sh4b-dyn 433, reg 186, handler 140, wait 57, atomic 45,
  intrinsic 32, critical 31). klk on itself: 0 differences (`stages.py ir --dump --err`), 2,202
  functions, 24 pending (d2-ffi), 0.37 s, 111 MB.
  `klc test klk/main.kl` 21 passed; `klc fmt --check klk` clean.

### SH3d1-follow (2026-12-10)

On main 22c80ac (SH3d1, SH2b1 and KF2 merged), commit 35f838d:

- **The globals' completeness (MINOR A):** `check_ir` now requires that every global klc writes
  and klk doesn't is used only by functions or globals klk also leaves out. A global that nothing
  uses (a root) must be written, unless `@llvm.used` while `main` or a handler is pending. The
  review's `@llvm.global_ctors` mutant (klk drops `--lib`'s constructor list) fails the gate:
  all 8 `--lib` programs differ ("klc's global @llvm.global_ctors is a root ... and klk doesn't
  write it").
- **stage-edge at KF2's limits:** klc now refuses a bare `=> match` nested past 510, so
  match6000.kl and nmatch6000.kl are gone. Their replacements:
  - match510.kl, nmatch509.kl and nmatch_blocks509.kl, at the limit. The last uses `=> { match`,
    which klc accepts as deep as its other guards allow.
  - chain16384.kl and deep16384.kl, KF2's method-chain height limit.
  - chain6000.kl and deep6000.kl, kept as checks on the default 8 MB stack.

  `stages.py lower` writes three programs just past the limit (`edge_refused`: match511,
  nmatch510, nmatch_blocks510). klc must refuse each with "nested too deeply", or the run fails.
- **klk's stack (recorded, not reduced):** on 8 MB, klk lowers a method chain of about 7,500
  and a `+` chain of about 6,000 (1,072 and 1,296 bytes a level). Fitting 16,384 levels in 8 MB
  would need about 500 bytes a level. klk's front end needs the same (§1h 21; the oracle runs klk
  with 64 MB). A `// stack: MB` line in a stage-edge program raises RLIMIT_STACK for its klk run
  (`klk_limit`); the 16,384 programs use 64.
- **SH3a1 NIT 2:** `Admitted.lt2x_now` is in hir.kl, and hirio's `wadmitted` calls it.
  **NIT 4 (partly):** hirio uses dumphir's `view_name`, `kind_name` and `sp` (now `pub`). Sharing
  `lossy` waits for SH2, which is moving it to dump.kl.
- **Checks:**
  - `stages.py lower`, on the whole corpus, the guide and stage-edge, unscrambled and with seeds 1
    and 2:
    - 6,049 programs × targets; compared 4,184, **differ 0**; 1,026 byte-identical;
    - helper numbers: klc's own in 4,157, mapped one to one in 27;
    - refused 3 of 3; klc build failed 1 (lib_baremetal, as before);
    - pending as before (2,563).
  - stage-edge alone: 9 compared, 8 byte-identical, 0 differ; round trip 27
    equal.
  - hirio's round trip: 18,138 dumps equal.

## 23. SH3d2 as built (2026-12-10)

Branch `sh3`, on SH3d1-follow (main 22c80ac). klk only; klc untouched.

- **klk/lower.kl** (9,216 lines, was 6,812): what SH3d1 left to SH3d2.
  - **The helpers' bodies**, made after the functions in lower.rs's order: the eq list, then
    the clone list, then print, drop, eq and clone again until all are empty. Each list is a
    stack, as klc's `pop`. Registering a helper (`eq_fn`, `cmp_fn`, `drop_fn`, `clone_fn`,
    `print_fn`) now also pushes it onto its list.
    - **Comparison:** `eq_helper` covers structs (a packed struct's fields through aligned
      copies, bitfields by value), tagged enums and sequences (one `memcmp` when the bytes are
      all there is). Also `ord_helper`, and traits.rs's `cmp_helper`, partial and total.
    - **Copying:** `clone_helper` covers the program's own `Clone`, boxes, slices, `[dyn]`,
      String, arrays, structs and tagged enums. It allocates with `heap_alloc`, aligned beyond
      8.
    - **Dropping:** `drop_helper` runs the program's own `Drop`, guarded by `gen_zero`, then
      drops each type's parts. Lists are dropped in a loop (`self_part`, `list_ways`,
      `type_reaches`, `list_drop_helper`, `list_step`). `dyn_drop` (a `box dyn Tr`, through
      its vtable) is here too, because it needs nothing of SH4b's.
  - **print.rs's helpers** cover values, pointers at the top of a `print` (the program's own
    `Display`) and sequences. Inside them: tuples, ranges, unions, structs (bitfields; packed
    fields copied), tagged enums, C-like enums' names, `os.Error` by its errno, function
    values, raw pointers and raw slices. `print_fn` takes print.rs's kind, and a sequence's key
    is `S:`.
  - **C interop:**
    - cabi.rs's `classify`:
      - x86_64 System V: eightbytes of class SSE or INTEGER, and the registers left;
      - KlaussCPU: `iN`, `[2 x i64]`, or a pointer to a copy;
      - extension attributes, and `vararg_ext`.
    - `extern fn` declarations, with `...` when variadic.
    - `c_call`:
      - `sret`;
      - direct parts through a `[2 x i64]` temporary;
      - byval and indirect copies;
      - a variadic function's promoted arguments;
      - a `-> !` C function followed by `llvm.trap` and `unreachable`.
    - The `export fn` wrappers, written after the functions and before the helpers. (`--lib`'s
      constructor was already SH3d1's.)
  - Gen gained `label`, `emit` and `start`, as klc's.
  - **Pending:** `d2-ffi` is gone. Only one helper body needs SH4b: printing a trait object
    (print.rs's `print_dyn`). A helper that does is left out and named `pending helper
    @kl.what.N sh4b-dyn`; the helpers it registers are still made.
- **stages.py:**
  - Byte identity is now required whenever nothing is pending, helper bodies or not.
  - `pending decl` and `pending wrapper` are errors; `pending helper SYM sh4b-dyn` is new (the
    program must have vtables).
  - A helper of klc's that klk lacks must be named pending, or used only by what klk also lacks
    (a pending function's helpers, which klk never registers). Referential completeness no
    longer excuses helpers.
  - Where something is pending, the helpers' order isn't compared. The order comes from a stack
    of registrations, and a pending function's registrations change it. The other functions'
    order still is.
  - `fn_tags` has no `d2-ffi`. The summary also counts the pending lines that aren't functions'.
- **Checks:**
  - `stages.py lower` on the whole corpus, the guide's programs and stage-edge/, unscrambled and
    with seeds 1 and 2:
    - 6,049 programs × targets; **compared 4,184, differ 0**;
    - **3,660 byte-identical**, up from 1,026. Identity is now required wherever nothing is
      pending; the other 524 each have something of SH4b's pending.
    - helper numbers: klc's own in 4,156, mapped one to one in 28;
    - 0 klk failures, 0 seed differences; 22 test programs klk only; past klc's nesting limit,
      refused 3 of 3; klc build failed 1 (lib_baremetal, as before).
  - Pending:
    - functions: 928, all SH4b's (dyn 433, reg 186, handler 140, wait 59, atomic 45,
      intrinsic 34, critical 31). The 1,639 `d2-ffi` functions are lowered now; a few of them
      showed SH4b work further in (wait +2, intrinsic +2).
    - other lines: helper 12, main 126, shim 143.
  - The first full run found two differences, both fixed:
    - a `-> !` C call must end its block with `unreachable` after the trap;
    - the helpers' order where something is pending (now not compared, above).
  - klk on itself (klk/main.kl, x86_64 and klausscpu-linux): **byte-identical**, nothing pending.
    3,111 functions; 11.6 MB of dump to 38.7 MB of IR in 0.32 s, 136 MB.
  - `klc test klk/main.kl` 21 passed; `klc fmt --check klk` clean.
- **Mutants:** ten of SH3d2's, in ~/.cache/kl-sh3-tmp/d1/mut/mutate.py, run on the 375 helper
  and C programs (every file whose path has ffi_, print_, equality, clone, drop, list, extern,
  c_library, cmp, order, sort or varargs). All ten fail the gate (programs that differ in brackets):
  - eqseq, `memcmp`'s result inverted (18);
  - ordsign, signed and unsigned swapped (3);
  - dropfree, a `[dyn]`'s block not freed (72);
  - clonecap, the capacity not set (12);
  - printbool, a bool sign-extended (8);
  - cext, x86_64's `i32` extended (16);
  - sse, no SSE eightbyte (2);
  - varext, variadic arguments not extended (4);
  - wrapoff, a wrapper's second part at offset 0 (5);
  - drain, clone helpers before eq helpers (6).
- **Kl limits met:** nothing new.
  - `text` and `os` can't name a local where those modules are used (§1h 29);
  - `null` is a keyword (§1h 40).
  - A function with two view parameters returns a view only with its lifetime named (Rust's
    elision rule, and Rust's answer): `trim_suffix<'a>(s: str<'a>, suffix: str) -> str<'a>`
    (the SH3d2 review's MINOR 3; it first returned a length).
- **Next:** SH3b (drops) is unblocked.

### SH3d2-fix (the built review, 2026-12-10)

The review (~/.cache/kl-sh3d2-review/review.md): 0 BLOCKER, 0 MAJOR, 3 MINOR, 2 NIT, no wrong IR.
Branch `sh3d2-fix` from 14ff4b1, merged into `sh3`.

- **MINOR 1, the gate trusted `pending helper` lines** (stages.py `check_ir`). A pending helper is
  now accepted only when:
  - it is a `@kl.print.N`. A drop helper is SH3d2's, so `pending helper @kl.drop.N` fails;
  - klk's IR maps its number to one of klc's helpers whose body reads a vtable slot (field 1 of
    a `{ ptr, ptr }`, then a call through a loaded pointer), or calls a helper accepted so.
  - An unmapped number is accepted only if nothing klk writes uses it. Any use would map it. Such
    a line excuses nothing, because `explained` goes by the map only (no fallback to the same
    number). This case is honest: in stage-edge's d2_dyn_mix, `@kl.print.2` is registered only
    by what is pending. Failing every unmapped number, as the review suggested, would have failed
    it.
- **MINOR 2:** the review's six probes are in klk/tools/stage-edge/ (`d2_abi_mix`, `d2_varargs`,
  `d2_helpers`, `d2_helpers2`, `d2_lists`, `d2_dyn_mix`). The review's mutants, run on the
  gate's own inputs (the probes and tests/run/dyn_print_nested.kl, x86_64-linux), all fail:
  - listuser (1 program), listrev (1), enumext (2), clonebox (1);
  - hpend, through the new rule, on the 59 tests/run and examples programs with `box dyn` or
    `*dyn` (15).
  - The base is clean.
- **MINOR 3:** `trim_suffix<'a>(s: str<'a>, suffix: str) -> str<'a>`: Rust's answer to the
  elision rule, as lower.rs's `trim_end_matches`. §23's note is corrected.
- **NIT 1:** lower.kl's module doc and stages.py's docstring say only a print helper is pending
  (`dyn_drop` is lowered).
- **NIT 2:** the helpers' order is relaxed only when a `pending F` or `pending helper` line
  exists. With only shims or `main` pending, it is compared.
- **Checks:** `stages.py lower` on the whole corpus, the guide's programs and stage-edge/,
  unscrambled and with seeds 1 and 2:
  - 6,067 programs × targets; **compared 4,202, differ 0, byte-identical 3,675**;
  - klc build failed 1 (lib_baremetal, as before); refused 3 of 3;
  - pending 934 functions, and other lines: helper 15, main 126, shim 143. The new probes add 6
    functions and 3 helper lines.

## 24. SH3b as built (2026-12-10)

Branch `sh3`, on SH3d2-fix. klk only; klc untouched.

- **What it covers:** klc's work from hook B to hook C (check.rs):
  - `hoist_lends`;
  - `number_exits`;
  - the keys of `fill_call_regions`;
  - each function's graph, analysis and decisions;
  - `apply`.
- **Files:** klk/hoist.kl (591 lines), klk/holders.kl (745) and klk/drops.kl (5,227) at 3a368c1.
  That is 6,563 lines against the design's ≈ 5,250. (After SH3b-fix: 591, 743 and 5,244, 6,578.)
- **`klk stage drops --from-dump B`** prints the dump at C. On stderr it prints each function's
  builder inputs (B's `inputs` line), and `pending F<id> R` for each function left to a later
  step.
- **klk/drops.kl:**
  - borrow.rs's `Builder`, its drop half:
    - paths;
    - frames (blocks, temporaries, `defer`, match arms and their rests);
    - places, moves and consumes;
    - every arm of `expr`, statements, `match`, the loops, calls with their parameters' view
      rules, and returns, breaks and continues through the frames;
    - the view events are left out. View variables are tokens (R2), so each arm that tests one
      is the arm klc takes. Diagnostics are left out too: a refused program never reaches C.
  - drops.rs: `analyse` (the state `mv`/`nh`/`made`, the worklist in reverse post-order, `dead`,
    `plan`, `split`, and the AD35 assertion), `decide`, `apply` and `number_exits`.
  - `active_fn` is ported whole, including `any_obj` and `boxed_views`, which the dump carries.
- **klk/holders.kl:** own.rs's `holder_info`/`StaticStrs` (`with_mode`, `str_binds`,
  `holder_stores`, `raw_of`, `why`, `why_holder`, `fixpoint`, `info`). Each `why` is a bool, since
  its text reaches nothing. The recheck mode, `r9_root` and `through_f8` are not ported: those
  functions are pending(SH5).
- **Pending (SH5):**
  - an F8 function (`sh5-f8`);
  - a function with R9 parameters (`sh5-r9`);
  - a function that calls, or is an instance of, an `Own` admission's key (`sh5-own`). The
    regions `fill_call_regions` computes are SH5's records, which the dump leaves out. klk sets
    only the dump's `inst_regions` count.
  - **`sh5-own` is a pending reason beyond Revision 1's R1** (which names only F8 and R9).
    *Decided by Claude, for Graham to review.* The reason: the regions come from
    `lt2u::inst_regions` (LT2u, in SH5's list), which SH3a0 left out of the dump by name, and
    own.rs's holders read `call_sources` through them for an `Own` call (holders.kl 581). The gap is
    real: on tests/fail/lt2_s07, klk's StaticStrs answer is `active false dynamic []` where klc's is
    `active true dynamic [0] ...`. The count: 179 of 349,883 builder runs on the corpus. Every
    such function where C is reached has klc's plans anyway (the gate now compares them).
  - A program with errors at B: klk prints "hook C not reached", as klc does.
- **The stack:** the arms of `expr_kind` (14) and `rest_kind` (38) are their own functions,
  called through a table (`Outlined`). Inlined, their frames summed to ≈ 3.8 KB per level, and
  stage-edge's chain6000 and deep6000 overflowed klk's 8 MB. The table is one call, not one per
  arm, because each call's result is a slot of the frame.
- **stages.py `drops`:**
  - For each program and target whose hook B is reached, klk's dump is compared with klc's at C:
    whole, unscrambled and with seeds 1 and 2 (the same bytes each time).
  - klk's `inputs` lines are compared with B's. The holders' fields are masked only for a
    function pending SH5.
  - Each pending reason is checked per function against B: `f8_fn`, the R9 list, and for
    `sh5-own` B's `admitted` line (the function calls an `own` call id's callee and type arguments,
    or an `own_values` function value, or is an instance of one; stages.py `own_users`).
  - Where something is pending, the dump is compared section by section: everything but the
    functions, then each function, the pending ones too (SH3b-fix). Only a pending function's
    holder fields in its inputs line are excused.
  - Where klc stops between B and C on errors of own.rs or borrow.rs (SH5's), only klk's run is
    checked, plus its inputs lines when the builder ran. The gate asserts klc's C dump there says
    "hook C not reached" with errors.
- **Checks:**
  - `stages.py drops` on the whole corpus, the guide's programs and stage-edge/:
    - 6,073 programs × targets. **5,230 reach B, differ 0.**
    - 4,015 dumps are byte-identical with nothing pending. 317 are equal section by section
      with something pending.
    - 54 have errors at B and are equal (C not reached). In 844, klc stops on own.rs or
      borrow.rs errors.
    - **349,292 builder-inputs lines are equal.** 591 have their holder fields masked. Most are
      trivial: 9,403 have the gate on, 255 `active true`, and only 75 a non-empty holder answer, so
      the holders port is checked on about 130 non-trivial functions (with the review probes).
    - Pending: sh5-f8 248, sh5-own 179, sh5-r9 164.
  - **klk on itself** (klk/main.kl): **byte-identical**, nothing pending. That covers 2,805
    functions, 11.9 MB of dump, in 0.30 s and 56 MB. So nothing of klk's own source is F8 or R9
    (Revision 1, R1).
  - **Checked klk** (`--checked --leak-check`):
    - on its own dump: equal, 0 allocations outstanding, 2.6 s, 471 MB;
    - through the gate on 1 in 11 of the corpus: differ 0 and no leak.
  - `klc test klk/main.kl`: 21 passed. `klc fmt --check klk`: clean.
- **Mutants** (~/.cache/kl-sh3-tmp/b/mutate.py), each run on 1 in 5 of the corpus:
  - caught on the corpus alone:
    - `nh` joined as a union (711);
    - exits numbered from 0 (711);
    - frames run first to last (855);
    - `has_drop` not in `dead` (20);
    - a scope temporary's `temp` flag (9);
    - no hoisting (5);
    - a box's plan made whole (3);
    - no `split` (2).
  - caught only with three new stage-edge probes:
    - mergekeep (differing plans not made whole), by sh3b_defer_merge;
    - nobound (no `Ev::Bound`), by sh3b_bound_empty;
    - loopstatic (`why`'s `loop`), by sh3b_loop_str_holder.
  - nomade is caught by the AD35 assertion, now ported.
  - **Survivor: tempwb.** It drops the rule that a write-back through a temporary's consume
    leaves the plan none. I found no program that reaches it: the shapes I tried are ones klc
    refuses (a use after a move).
- **Kl limits met:**
  - A struct with a view field must be marked `<'a>` (holders' `Ss`). That is a rule.
  - `&` of a struct literal needs a `var` first. Also a rule.
  - `str` has no `starts_with` method; `text.starts_with` does it (OPEN_ITEMS §1h 44).
  - A `[dyn]fn` field takes no array literal, so `Outlined` uses `[38]fn` and `[14]fn` (§1h 17,
    no `[dyn]` literal with elements).
  - No `noinline` (§1h 38). The table above is the answer, as lower.kl's.
- **Next:** SH3c (mono) is unblocked.

### SH3b's built review and its fixes (SH3b-fix, 2026-12-10)

The review (~/.cache/kl-sh3b-review/review.md): 0 BLOCKER, 0 MAJOR, 3 MINOR, 3 NIT; mergeable after the
fixes. Fixed on branch `sh3b-fix` from 3a368c1:

- **MINOR 1 (the gate excused what it could check):** stages.py `drops` now compares every pending
  function's section too (only its inputs line's holder fields stay masked), and checks `sh5-own`
  per function against B's `admitted` line (`own_users`), not per program.
- **MINOR 2 (thin behaviours):** the review's four probes are in stage-edge/
  (sh3b_rv_take, sh3b_rv_frames, sh3b_rv_temps, sh3b_rv_exits).
- **MINOR 3 (records):** `sh5-own` recorded above as a decision for Graham; OPEN_ITEMS §1h item 44
  (`starts_with`, answered by lib/text.kl) and a note on item 17 (the `[dyn]fn` table).
- **NIT 1:** `bind`'s view branch writes only for a `*mut` binding (borrow.rs 6861), not `[]mut`.
- **NIT 2:** the line counts above; `HolderInfo.pending` removed (never set); the gate asserts that
  klc's C, where it stops, says "hook C not reached" with errors.
- **NIT 3:** the inputs lines' triviality said above.
- **Checks:** `stages.py drops` on the corpus, the guide and stage-edge/: 6,085 programs × targets,
  **5,242 reach B, differ 0**; 4,027 byte-identical, 317 equal by sections with something pending,
  **481 pending functions' plans equal klc's**; 349,943 inputs lines equal, 591 masked; pending
  sh5-f8 248, sh5-own 179, sh5-r9 164, each checked per function. klk on itself byte-identical,
  nothing pending (0.35 s, 57 MB). `klc test klk/main.kl` 21 passed; `klc fmt --check klk` clean.
- **The review's mutants on stage-edge/ alone** (~/.cache/kl-sh3-tmp/bfix/mutate.py), unscrambled, 22 programs × target: the five
  the review found thin are now caught by the gate's own inputs: selfscope 1, outerfirst 1,
  exitspre 1, notake 1, breakdepth 3 (with deferlast 2). The others: nomove, stmttemp, norest and
  noletconsume 22 each, armpart 4, nomoveout, noborroww, joinmv and noarmempty 3 each. Not caught
  here: letfirst and hoistret (equivalent, the review's check 4) and hoistprint (caught by 6 corpus
  programs in the review).

## 25. SH3c as built (2026-12-10)

Branch `sh3`, on SH3b (3a368c1) with sh3b-fix merged. klk only; klc untouched.

- **What it covers:** klc's work from hook C to hook D (check.rs after `auto_drop_edges`):
  - mono.rs `instantiate`: roots, then the globals' initialisers, then the FIFO of instances;
    `calls_in` in post-order (R6): associated constants, trait calls, instances, helper `impl`s;
  - `instance_made` whole: the recursion budget (depth 128, 400,000 cost units, 8 per instance,
    the persistent map), the nesting depth (32) and name length (1,024), too-large locals and
    values, the "in the instance" notes and `chain`/`chain_from`;
  - copy, `subst_expr` and `normalize` (`Equal`/`Order` to plain comparisons, `LayoutOf` folded
    with its errors);
  - the names: `inst_name`, `instance_symbol`, closure and trait-method names;
  - mono_traits.rs: `resolve_method`, `resolve_trait_call` (Fn traits, `into`/`try_into`, the
    `impl_holds` klc-bug error), `builtin_op`, `fn_call`, `builtin_fn`, `need`, `helper_impls`,
    `drop_impls`, `lang_op` (sums from -0.0, products from 1.0), the ranges' `next`/`next_back`/
    `nth`, `try_from_int`;
  - `assoc_value` with its cycle and no-value errors;
  - drops.rs `dropped_types`, `reached`, the "can't work out a type" check, `unique_symbols`,
    KF1's `parts_too_large` (every laid-out type ≤ 1 TiB after mono) and `all_zero_warnings`.
- **Files:** klk/mono.kl (3,284 lines, against the design's ≈ 2,300 for mono.kl and monotraits.kl
  together). klk/main.kl's `stage mono`; dump.kl's `escaped` made public.
- **`klk stage mono --from-dump C`** prints the dump at D. On stderr it prints the diagnostics
  pushed after C (`diag LO HI error|warning msg`, with their notes and helps), then
  `pending F<id> R` for each function left with a later step's node, and `pending program R`.
- **The copier is iterative** (an explicit work stack), because stage-edge's chain16384 and
  deep16384 are 16,384 deep.
- **Pending:**
  - `sh4b-dyn`: an `Unsize`, a `DynCall`, a method through a `dyn` receiver (`dyn_forward`, its
    node left as a placeholder), a `dyn` closure call, a `dyn` value printed (`call_slot`). The
    function is named; the gate compares the rest by key (R5).
  - `sh3e-auto-edges`, **a pending reason the design doesn't name** (*retired by SH3c-fix*, below:
    its cap was unsafe). As built: `may_grow` gains the automatic drops' cycles after hook C (traits.rs
    `auto_drop_edges`, check.rs `expansion_auto`), from static edges the dump doesn't carry. In a
    program with a `Drop` of its own, klk stops making instances past C's count + 200,000 and pends.
    That is where klc's budget would stop a growing `Drop` (tests/fail/gtraits_drop_recursion ran
    klk out of memory without it). The gate accepts it only where klc's D has a budget error. The
    fix is SH3e's: port `auto_drop_edges`, or carry the edges in the dump.
- **Left out:**
  - SH4b: `dyn_nodes`, `dyn_forward`, vtables, `call_slot`, `name_dyn_enums`, the handler checks;
  - SH5: `lt2u_admitted`, the backstop, `unaccounted`, `check_instances`, `recursive_views`,
    `mixed_in`, the reach records, the view-adapter `collect` refusal;
  - debug only: `recheck`;
  - `const_panic` in `assoc_value` (SH2b2's constant folding). The gate counts its "the constant …
    divides by zero / index out of bounds" as a later step's refusal until SH2b2 merges.
  - `may_grow`'s recomputation with the automatic drops' edges (above). In 9 programs C's and D's
    `may_grow` differ, and the gate masks that line there.
- **KF2-1's `view_targets` memo:** mono doesn't reach `view_targets` (its view questions are SH5's
  `unaccounted` and SH4b's `dyn_nodes`). klk's mono on KF2-1's adapter-chain program: equal, 0.02 s.
- **stages.py `mono`:**
  - For each program and target whose hook C is reached, klk's dump is compared with klc's at D:
    whole, unscrambled and with seeds 1 and 2 (the same bytes each time).
  - klk's diagnostics must equal klc's from C's count to D's, or to the end where D isn't reached.
  - Where klc stops on a later step's error, klk's diagnostics must be a prefix of klc's mono ones.
    The ones klc only checks after every instance is made (sizes, lost types, zero warnings) are
    left out there.
  - Where klc's D has `own_instances` (SH5's `check_instances`), the gate masks LT2u's records:
    `own_instances`, `admitted`, `last_call_id`, and the call ids in those instances.
  - With `pending program sh4b-dyn`, klc must have a `dyn` feature at C or D. Functions are
    compared by key (template and type arguments, `F<id>` past C's count written as keys). Every
    key klk makes must be one of klc's, and every function not pending must be equal.
- **Checks:**
  - `stages.py mono` on the whole corpus, the guide's programs and stage-edge/:
    - 6,091 programs × targets. **4,350 reach C, differ 0.**
    - 4,012 dumps are byte-identical at D. 21 are equal at "hook D not reached".
    - 51 have equal diagnostics.
    - 99 have LT2u's records masked.
    - 79 are refused by a later step, with klk's diagnostics a prefix of klc's.
    - Pending sh4b-dyn 245. In those programs, **23,071 functions are equal by key** and 440 are
      pending. Pending sh3e-auto-edges 1.
  - **klk on itself** (klk/main.kl, 2,989 functions at C and 3,578 at D): **byte-identical** at D,
    0.30 s, 60 MB.
  - **Checked klk** (`--checked --leak-check`):
    - on its own dump: identical, 0 of 1,733,508 allocations outstanding, 1.2 s, 317 MB;
    - through the gate on 1 in 11: differ 0, 326 leak checks clean.
  - `klc test klk/main.kl`: 21 passed. `klc fmt --check klk`: clean.
- **Mutants** (~/.cache/kl-sh3-tmp/c/mutate.py), 26 of them, each on 1 in 5 of the corpus:
  - caught there:
    - instances in LIFO order (68);
    - no automatic drops' `impl`s (23);
    - no helper `impl`s (22);
    - a derived `impl` counted as the program's (13);
    - `try_from`'s low bound (8);
    - `..=` as `..` (7);
    - `into` not by rule (6);
    - no zero warnings (6);
    - no `normalize` of `==` (4);
    - no `unique_symbols` (2);
    - a trait method's linkage name (2);
    - `Clone` of a `Copy` type not by copy (2);
    - an empty sum from 0 (2);
    - `LayoutOf` folded as 0, no globals' calls, no budget, no `parts_too_large`, no nesting
      depth, a receiver taken as pure (1 each).
  - caught only by two new stage-edge probes:
    - assocmap (an associated constant's value not substituted) and orderint (a derived C-like
      enum's `<` left a call), by sh3c_assoc_generic;
    - shown (a trait method instance's shown name) and nolocalsize (a too-large local of an
      instance), by sh3c_large_local.
  - **Survivors:**
    - notests is equivalent: a test's runner calls it, so `reached` keeps it anyway.
    - nolost (the "can't work out a type" check, a klc-bug guard) is reached by no program
      klc accepts.
- **Kl limits met:** none new. These are already §1h items:
  - `for` over owners (10);
  - no `[dyn]` literal with elements (17);
  - `[]` as an argument (28);
  - a module's name as a local (29);
  - or-patterns that bind (34);
  - no `Option` method to change it in place (32; noted there: no `as_mut` either).
- **Follow-ups:**
  - `const_panic` once SH2b2 merges;
  - the automatic drops' edges at SH3e;
  - SH4b's `dyn` nodes, which the R5 comparison then retires.
- **Next:** SH3e (build.kl), which needs SH2's end.

### SH3c's built review and its fixes (SH3c-fix, 2026-12-10)

The review (~/.cache/kl-sh3c-review/review.md): 0 BLOCKER, 1 MAJOR, 2 MINOR, 3 NIT; mergeable once MAJOR 1
is fixed. The fixes are on branch `sh3c-fix`, from 984f142 with main d7a5bd8 merged in (SH2b2, SH3b).

- **MAJOR 1 (the sh3e cap counted instances, not cost: klk ran out of memory where klc stops at
  once).** I took the proper fix, so `sh3e-auto-edges` is retired:
  - **klc** (hidden, ≈ 20 lines): the raw dumps carry check.rs's static edges. The new line is
    `static_edges [(from, to, growing), ...]` after `may_grow`, at B, C and D.
    - src/dump_hir.rs `static_edges` records them; check.rs calls it once, after `static_edges` is
      made.
    - cmp.py against main d7a5bd8: 2,655 programs, 14,640 builds, **all identical**: 0 newly
      refused, 0 IR differences, 0 diagnostics differences. Run output differs in 2, the usual
      noise: tests/checked/paths.kl's addresses, and tests/lsp/escape_fixes.kl, which builds for
      running with neither.
    - The suite's raw-dump job also checks the new line.
  - **hir.kl/hirio.kl:** `Program.static_edges` (`GrowEdge`) is read and printed. The round trip
    on 1 in 2 of the corpus: 7,488 dumps equal, three seeds.
  - **mono.kl** (≈ 305 lines) ports klc's code and runs it in `run` before the instances, as
    check.rs does:
    - traits.rs `auto_drop_edges`, `parts_edges` and `trait_edges_of` for `Drop`;
    - generic.rs `params_of`, `may_grow_of` and `components` (Tarjan's algorithm without
      recursion, klc's numbering).
  - **Cost now:**
    - tests/fail/gtraits_drop_recursion: klk stops with klc's budget error in 0.33 s and 145 MB
      (it was 5.2 s and 1.07 GB with a 320 MB dump).
    - the review's 100-statement `Drop`: 0.04 s (it ran out of memory).
    - Both bigdrop programs (20 and 100 statements) are in stage-edge. The gate's `may_grow`
      mask is gone: all 9 programs whose `may_grow` changes after C are now byte-identical.
- **MINOR 1 (the R5 branch checked only klk's keys):** in `sh4b-dyn` programs the gate now also
  checks:
  - every key only klc has is reachable in klc's D from a vtable slot or a pending function,
    through calls, function values and the helper `impl`s of the types their bodies name
    (`dyn_made`). There are 114 such keys, all made through `dyn`.
  - every pending function equals klc's (348) or klc's body has a `dyn` node (92).
  - `reached` and the `impl-fn` table, by key (instance ids and instance structs/enums written as
    keys): equal in all 237 programs that reach D, but for what is made through `dyn`.
- **MINOR 2:** the review's eight probes are in stage-edge: sh3c_rv_order, depth128, depth129,
  nest32, nest33, large, large_value, offset.
- **`const_panic` (asked for with SH2b2 merged):**
  - mono.kl has check.kl's `fold_const` over the program, with klc's `ConstEnv` for
    `hir::Program` (`cconst`: a `let` constant's value, refused if mutable or extern).
  - Its helpers (`norm`, `const_int`, `f64_to_int`, `fold_f64`) are made `pub` in check.kl.
  - `const_panic` (own.rs's walk order) and `assoc_value`'s error are ported with its notes
    ("for `T`, this is `T.A`, which is 0", "its value for `T`", "worked out through ...").
  - ≈ 330 lines with the copied fold (≈ 250).
  - The gate counts these messages as SH3c's now. There is a new probe, sh3c_const_panic
    (division and remainder by 0, a chain).
- **NIT 1:** a later refusal's diagnostics must equal klc's mono ones (not a prefix).
- **NIT 2:** the seeds' stderr is compared with the leak line's counts dropped.
- **NIT 3:** the counts above are fixed (2,989 functions at C at 984f142).
- **Checks** (sh3c-fix with main merged):
  - `stages.py mono` on the corpus, the guide and stage-edge: 6,124 programs × targets.
    **4,383 reach C, differ 0** over three seeds:
    - D equal 4,024; equal "not reached" 44; diagnostics equal 77;
    - LT2u masked 102; refused later 78;
    - sh4b-dyn 245: 23,419 functions equal by key, tables equal in 237.
  - Samples, three seeds:
    - drops on 1 in 5: 874 reach B, differ 0;
    - lower on 1 in 5: 693 compared, 610 byte-identical, differ 0.
  - klk on itself (3,207 functions at C, 3,816 at D after SH2b2): byte-identical, 0.33 s, 68 MB.
  - Checked klk:
    - on its own dump: identical, 0 of 1,955,161 allocations outstanding, 1.1 s, 381 MB;
    - through the gate on 1 in 11 with seeds: differ 0, 327 leak checks clean.
  - `klc test klk/main.kl`: 21 passed. `klc fmt --check klk`: clean. klc's release suites: 406 unit tests and 15,868 suite checks passed.
- **The fix check** (~/.cache/kl-sh3c-review/review.md, "fix check"): 0 BLOCKER, 0 MAJOR, 1 MINOR,
  1 NIT; mergeable. Both were fixed on sh3 after the merge, in the gate only:
  - **MINOR F1:** `dyn_made` started at every pending function, which in most programs is `main`, so
    nearly every instance was excused. Mutant pendhelper2 (no helper `impl`s once anything is
    pending) passed. It now starts only at what klc's SH4b parts make:
    - each vtable's slots;
    - the functions a pending function's `dyn` nodes (`DynCall`, `Unsize` and their operands) name;
    - instances whose type arguments hold a trait object.
    pendhelper2 now fails on the fix check's probe, sh3c_fx_dynhelper (added to stage-edge), with
    3 instances klk lacks. The 196 programs that name `dyn` are all equal.
  - **NIT F1:** a helper `impl` is followed only when its type is, or is part of, the type of an
    expression in what was reached, not when its text appears anywhere in the body.

## 26. SH3e-1 as built: `klk build`, the pipeline joined (2026-12-12)

Branch `sh3`, after main 67f17d8 (SH2b2's follow-ups, SH2c1) was merged (e4f2061) and the SH3c fix
check's MINOR F1 and NIT F1 were fixed (§25, 1d0cf7c). klk only; klc untouched.

- **What it is:** `klk build [--target T] [--mmio M] [--libdir DIR] --emit-ll [-o OUT] FILE` runs klk's
  own passes end to end: the front end and the checker (SH1, SH2, as `klk dump-hir`), a **bridge** to
  hook B, then the drops (SH3b), mono (SH3c) and the lowering (SH3d), and writes the IR. klk/pipeline.kl
  (650 lines); main.kl dispatches `build`; drops.kl and lower.kl count their pending (`PENDED`), mono.kl has
  `static_may_grow` and the cap (E3). `--dump-at B|C|D` prints the raw dump at that hook instead
  (hirio's format, without klc's tail); `--keep-going` runs every stage past what is pending and
  reports how far the program gets (never IR). driver.rs's clang and lld steps (`build.kl`) and
  `cheader` are still SH3e's; without `--emit-ll` klk build says so.
- **The bridge** is check.rs's bookkeeping between hooks A and B (lines 440–515): the functions by
  id; the globals; `main`, and **`main_wrapper`** (`main$` for `fn main() -> Result`, ported, 16 of
  16 such programs identical); the **tests** list (a test returning a `Result` needs `test_wrapper`,
  not ported: refused); `lazy`; `drop_hidden`; the texts; `t_outlives`; `last_call_id`; the type
  spans; `f8`; the regions; and the expansive-cycle test's edges (`static_edges`) and `may_grow`
  (mono.kl's `may_grow_of`, through `mono.static_may_grow`).
- **Refusals** (exit 3, no IR, `klk build: pending STAGE REASON (N)` lines on stderr):
  - `check c|d|SH4b`: a function of the program's own that the checker left pending (its step), or
    a pending library function that mono reaches (an instance of one counts);
  - `check SH4b`: a function whose signature or locals hold an error type (a trait object in klk's
    checker), and handlers;
  - `check global-*`: a global the checker left pending;
  - `bridge assoc-values` (klk's checker doesn't check associated constants' values yet),
    `bridge sh5-f8` (f8walk.rs's records feed the drops: SH5), `bridge test-wrapper`,
    `bridge c-library`, `bridge expansion-error` (generic.rs's error, a growing cycle of decided edges;
    gone since SH2d3, §36: the checker reports klc's error);
  - `drops sh5-*`, `mono sh4b-dyn` and the like, `lower sh4b`: a stage's pending;
  - `mono sh2d-expansion`: more than 20,000 instances (below; since SH2d3 `mono cap-partial-edges`,
    under `--keep-going` past a refusal only, §36).
- **Decisions (decided by Claude, for Graham to review):**
  - **E1, a pending generic library function stands in, bodiless.** Every program loads the
    built-in libraries, and the checker leaves 8 of their functions pending today (`Iterator::sum`/
    `product`/`max`/`min`: c; `iter.sum_of` and three more: d), so a rule "anything pending refuses"
    would refuse every program. Instead such a function becomes a bodiless `Intrinsic` stand-in with
    its signature (as the trait stubs), and the program is refused if mono reaches it or an instance
    of it. Only a built-in library's **generic** function may stand in: klc builds the libraries, so
    they have no diagnostics to lose, and the instances a generic body makes are generic, which the
    lowering doesn't define. A non-generic one's are concrete, and the lowering defines every concrete
    type: the first full gate found tests/run/fixed_print_ties (fixed.kl's pending `try_from` makes
    `Option<fixed.Fixed>`, and klc's IR has its type definition), so a pending non-generic library
    function refuses. The B dump still differs (the generic instances the pending bodies made, and
    the ids after them); the IR doesn't (the gate). A function of the program's own that is pending
    refuses the program (its diagnostics are unknown).
  - **E2, klk build accepts a superset of what klc accepts until SH2d and SH5.** klc's checks between
    hooks A and B that only refuse (callonly/viewparams/`mixed_in`, `linux_library_uses`,
    `recursive_views`, `contexts`), the borrow and own checks (SH5), and the expansion edges klk's
    checker doesn't record yet (traits.rs `operation_edges`, SH2d's row 6) are not run, so klk build
    gives IR for some programs klc refuses (measured below: tests/fail programs and the guide's
    `fail` blocks, almost all SH5's view and move errors; two are `private_in_public`'s, an item pass
    klk's checker doesn't run yet: tests/fail/modules_private_type, traits_private). Its IR is
    compared only where klc builds.
  - **E3, mono's instance cap in klk build.** Without `operation_edges`, `may_grow` can miss a
    recursion klc's budget stops (tests/fail gtraits_budget, gtraits_recursion_branch ran klk for
    minutes). klk build caps mono at 20,000 instances and refuses past it (`mono sh2d-expansion`);
    klk itself makes far fewer. The cap goes when SH2d brings the edges. (`klk stage mono` has no cap.)
    (SH2d3, §36: the edges are klc's; the cap stays only under `--keep-going` past a refusal.)
  - **E4, no B-dump gate yet.** `--dump-at B` exists, but while library functions pend, every B dump
    differs from klc's in their bodies and the ids after them. The IR gate is the oracle now; B, C and
    D equality become the gate once nothing pends (SH3e's exit).
- **The gate:** `klk/tools/stages.py build --klk KLK [--guide DIR]`: `klc build --emit-ll` and
  `klk build --emit-ll` on the corpus (cmp.py's programs at their targets, the guide's); where both
  give IR it must be byte-identical; where klk refuses, the reasons are counted; klk must not fail
  where klc builds (one known failure listed in `BUILD_KNOWN`, below). `--test` and `--lib` programs
  are not klk build's.
- **Gate result** (`stages.py build`, full corpus and guide, all targets, 70631df; 6,127 programs ×
  targets, ≈ 20 minutes under the oracle lock):
  - **byte-identical IR: 2,119**; differ 0; klk failed 0 (1 known, below); timed out 0;
  - klk refused 2,099. By first reason: check d 1,031, check c 459, check SH4b 415, bridge sh5-f8
    105, check global-SH4b 42, lower sh4b 20, bridge assoc-values 18, check global-d 6, global-c 3;
  - klc refuses: both 1,330; klk builds 519 (E2: tests/fail 422, the guide's 97);
  - not klk build's (`--test`, `--lib`) 59.
  - The first full run (44bbb57) had 2,276 identical, 3 differ (fixed_print_ties on three targets,
    E1) and 2 failures (chain6000, deep6000: klk's checker on 8 MB of stack); both fixed in 70631df,
    which refuses the programs with a pending non-generic library function (157 fewer identical).
- **klk on itself** (klk/main.kl, 3,274 functions at hook A, x86_64-linux and klausscpu-linux alike):
  refused at the checker: 341 functions pending d and 81 pending c. With `--keep-going`: 123 d and 34 c
  of them (or their instances) are reached; the drops and mono leave nothing else pending; the
  lowering pends only the 122 reached stand-ins. So klk builds itself once SH2c2 and SH2d leave
  nothing pending, unless their bodies bring something new (dyn: SH4b); 0.9 s and 104 MB to there.
- **Known:** stage-edge's chain16384 (`// stack: 64`): klk's checker recurses past the 64 MB stack
  on the 16,384-long method chain (`klk dump-hir` too; with 256 MB, klk build's IR is byte-identical
  to klc's). The oracle's corpus doesn't hold it; for SH2. (The gate gives klk build 64 MB, klc's
  checking thread's, as the oracle does; chain6000 and deep6000 need more than 8 MB.)
- **Left for SH3e:** build.kl (clang/lld, runtime defines, temp dir, `-lm`, bare metal), cheader
  (`--lib`), `test_wrapper` and `klk test`, assoc values in the bridge once the checker checks them,
  and the B/C/D dump gate.

### SH3e1-fix (the built review, 2026-12-12)

The built review (~/.cache/kl-sh3e1-review/review.md): 0 BLOCKER, 1 MAJOR, 5 MINOR, 6 NIT, no wrong IR;
mergeable once MAJOR 1 is fixed and MINOR 3's probes are added. Branch `sh3e1-fix` from 5ebcca4.

- **MAJOR 1, `admitted`, fixed fail-closed.** klk's checker records no `Program.admitted` (plainargs.rs's
  admissions, which the drops and the holders read). It pends every call that would make one (`targs_ok`,
  R1's c), so the bridge's empty record was safe only by that side effect. The bridge now scans every
  checked body and global initialiser for a call or function value whose type arguments klc admits (a
  plain view or `()`, `storable_arg`) and refuses each as **`bridge sh5-admitted`**. It refuses nothing
  today (sample and stage-edge unchanged) and has a unit test (pipeline.kl).
  - **Decision (decided by Claude, for Graham to review): the checker records `admitted`, at SH2c2,
    rather than waiting for SH5.** The checker computes the answers, so the records move out of SH5's
    list and klk can build itself at SH4. That is now part of SH2c2's exit (above). Until then, every
    program with an admission is refused, klk's own source among them (14 admitted calls).
  - **What the bridge fills, and what it doesn't:** it fills `main`, `main$`, the tests, `lazy`,
    `drop_hidden`, the texts, `t_outlives`, `last_call_id`, the spans, `f8`, the regions,
    `static_edges` and `may_grow`. It does not fill `admitted` (refused, as above); the message-only
    fields `own_wheres`, `proj_stops`, `lost_at` and `index_calls`; or the SH5 records `lt_leaves`,
    `f8_forms`/`f8_written`/`f8_fns`/`f8_locals` (refused as `sh5-f8`) and `own_instances`.
  - The pipeline.kl header's claim that the unported A→B parts "only refuse" was wrong for `admitted`.
- **MINOR 1, fixed.** `dyn_made` (stages.py) takes a vtable slot's function as a root only if mono made
  it (a shim, or an instance made for the vtable). One of the program's own concrete functions is
  excused itself, because only the vtable reaches it, but what it names is not excused. The review's
  mutant slothelper now fails on sh3e1_dynhelper_slot. The correct klk passes it,
  sh3e1_dynhelper_both, sh3e1_dynhelper_slot_nodyn and sh3c_fx_dynhelper. The mono gate on 113 dyn
  programs of tests/run plus stage-edge: ok 113.
- **MINOR 2, fixed for full runs.** `BUILD_FLOOR` in stages.py holds the last accepted full run's floor:
  2,119 identical and 2,099 refused, plus the new probes. A full run (`--guide`, every job) with fewer
  identical or more refused fails. A sample can't be held to it.
- **MINOR 3, fixed.** The review's probes sh3e1_main_owner_err (`main$` frees an owner error) and
  sh3e1_global_pending (a global pending alone) are in stage-edge, with sh3e1_dynhelper_slot, _both
  and _slot_nodyn.
- **MINOR 4, fixed.** An `interrupt` handler that `interrupt_source` refuses (not bare metal, or an
  unknown source) is counted by the checker (`unported_irq`), and klk build refuses it as `check
  SH4b`. tests/fail/irq_linux is now refused by both. **E2 gains the machine diagnostics:** klc's
  checks of the machine (interrupt_source and the like) are SH4b's, and where klk's checker doesn't
  make them it must pend.
- **MINOR 5, fixed in the plan.** SH4's exit now includes `klk build klk/main.kl` IR == klc's. klk/main.kl
  is already in the build gate's corpus at x86_64-linux and klausscpu-linux (refused, counted).
- **E1's reason, corrected (NIT 3).** "The instances a generic body makes are generic" isn't true in
  general: a generic body can name `Option<i32>`. It holds for today's 8 stand-ins (sum, product, max,
  min, sum_of and the like). A new stand-in whose body names a concrete type the lowering defines
  would show in every program's IR, because every program loads the library, so the build gate would
  catch it at once.
- **NITs recorded for SH3e2.**
  - NIT 1: klk build doesn't print the checker's warnings. Done in SH3e2-4.
  - NIT 2: `--dump-at` prints no `text` lines. E4's B gate needs them.
  - NIT 3: `c_library` is dead. SH3e2-5 makes `--lib` live.
  - NIT 4: `sh5-f8` costs 24 programs (72 jobs) that are byte-identical without it. That is the cost of
    failing closed until SH5.
  - NIT 5: checked klk fails on three inputs that plain klk takes: lt2u_fr3_g10_option300_string and
    match_too_complex run out of memory at 4 GB, and deep16384 overflows the 64 MB stack. For SH4's
    checked builds.
  - NIT 6: the stages talk through globals (`drops.QUIET`/`PEND_WHY`/`PENDED`, `lower.PENDED`,
    `mono.BUILD_CAP`/`MADE`). They could return their pending reasons instead; this is for SH4's
    clean-up, and it isn't a Kl cost.
- **Gates (sh3e1-fix):**
  - `stages.py build`: stage-edge, the review's probes and irq_linux gave 23 identical, 0 differ, 0
    failed (1 known). A 1-in-10 sample gave 168 identical, 0 differ, 0 failed, and no `sh5-admitted`
    refusal.
  - `stages.py mono`: as for MINOR 1.
  - klk's unit tests: 22 passed.

## 27. SH3e2 as built: executables, tests, libraries, the pin (2026-12-12)

Branch `sh3e2`, from `sh3` 5ebcca4 (SH3e-1), after main e5502f2 was merged (OPEN_ITEMS only). klk
only; klc untouched. The commits are SH3e2-1 to SH3e2-5. They are ordered by what SH4 needs: the
build steps, the associated constants, the pin, then `klk test` and `--lib`.

- **SH3e2-1, build.kl** (driver.rs's build steps). `klk build` without `--emit-ll` makes the
  executable, as `klc build` does, for x86_64-linux, klausscpu-linux and klausscpu-none:
  - It writes the temporary directory (mkdtemp), prog.ll and klrt.c.
  - `clang_for`: `KLC_CLANG`/`clang` on the host, `KLC_KLAUSSCPU_CLANG`/klausscpu-runtime's
    `klausscpu-clang` for klausscpu-linux.
  - Hosted builds: the runtime defines, the program's C files (`c{k}-{stem}.o`), `-l`, `-lm` for f64,
    and `-static` on klausscpu-linux.
  - Bare metal: klausscpu-runtime's glue at -O2, `atomic.c` when needed, picolibc, ld.lld with
    klausscpu.ld, and compiler-rt's builtins (required with f64).
  - The error messages are klc's, with `klk:` for `klc:`.
  - klk build takes klc build's options: `-O0..3`, `--leak-check`, `-l`, C files and `--lib`, and the
    default output names. `--checked` and `-g` are refused (SH3f).
  - **Decision (decided by Claude, for Graham to review), E5:** klk finds its surroundings from its
    library directory, because Kl can't ask for its own path.
    - The host comes from `/proc/sys/kernel/arch` (else `uname -m`).
    - klc's `CARGO_MANIFEST_DIR` is the library directory's parent.
    - klausscpu-runtime and klausscpu-llvm are found next to that parent unless the environment
      variables name them. The environment variables are klc's.
  - **E6:** Kl's `Command` has no working directory, so the bare-metal glue is compiled one file at a
    time with explicit `-o` paths in the temporary directory; klc runs one clang in that directory.
    The objects and the ELF are byte-identical to klc's (the gate).
- **SH3e2-2, the associated constants' values.** The checker checks each `Traits.values` entry as
  check.rs's loop does: `expr_into` the constant's type with its trait's or impl's parameters and
  `Self`, then traits.rs `const_value_ok`, `const_panic`, and the "would own memory" error. A
  pending one is refused as `check assoc-STEP`. The bridge sets `assoc_values`, which removes the
  `bridge assoc-values` refusal. The targeted oracle (hir) on the 29 inputs declaring associated
  constants: 29 equal.
- **SH3e2-3, SH4's library pin** (OPEN_ITEMS §1h item 18; Graham 12-12: the pin now, `include_str`
  later).
  - klk/libpin.kl is made by klk/tools/libpin.py. It holds the FNV-1a digest and size of each
    library file klk reads (modules.kl's 19 library names, the prelude and lib/slice.kl) and of
    runtime/klrt.c.
  - `klk build --pinned` (or `KLK_PINNED=1`) checks every one before loading. On any difference it
    refuses (exit 2), naming the file.
  - SH4 runs stage 2 and stage 3 with `--pinned`. Both are built from the same klk source, so they
    hold the same pin, and each accepts only the library stage 1 compiled them against. The two can't
    read different library files without one of them refusing.
  - The gates run klk `--pinned` after `libpin.py --check`, so a library change on main without a
    new pin fails the gate at once.
  - **Decision (decided by Claude, for Graham to review), E7: the pin is of the contents, not a
    path.** A path baked in at build time can't be stable between the PC and the board, and the
    contents are what the fixed point needs. `--libdir` still says where the files are, and the pin
    says which files they must be. Without `--pinned`, klk reads whatever library it is given, for
    development.
  - **E8:** whoever changes lib/ or runtime/klrt.c reruns libpin.py. The same applies on main after
    a merge that touches them. It is a lock file, and the gate's check enforces it. `include_str`
    removes the need.
- **SH3e2-4, test_wrapper and `klk test`.**
  - The bridge builds check.rs's `test_wrapper` (`test$NAME` for a test returning a `Result`), so
    the `bridge test-wrapper` refusal is gone.
  - `klk test FILE [--target T] [--filter F] [--exact] [--timeout S] [--leak-check] [-- ARGS]` builds
    the test program (the checker's, mono's and the lowering's test mode) in a temporary directory.
    It runs each test as testrun.rs does: natively with `KLC_TEST=K`, bare metal on klausscc with the
    index typed on the UART. It prints klc test's lines and exit status. `--doc` is SH3f's.
  - klk build now prints the checker's warnings, as klc does.
  - **Decision (decided by Claude, for Graham to review), E9:** Kl's process library can't set an
    environment variable, limit time or make a process group. So a native test runs as
    `env KLC_TEST=K timeout -s KILL T PROGRAM` and a bare-metal one as `timeout -s KILL T klausscc …`
    (coreutils; busybox's timeout on the board takes the same options).
    - A timeout is exit 124 without the passed marker.
    - A test that is killed by a signal is reported with that signal, because timeout passes it on.
    - Differences from klc, all edge cases:
      - A test that itself exits 124 without passing reads as a timeout.
      - A background process a passing test leaves running is waited for (klc kills its group).
      - Output bytes that aren't UTF-8 are shown as they are (klc shows U+FFFD).
    - An `env`/`spawn` in lib/process.kl would remove the wrappers (OPEN_ITEMS §1h, below).
    - **Corrected at sh3e2-fix** (the review's MINOR 1): the PC's /usr/bin/timeout is uutils. GNU
      coreutils with `-s KILL` kills its own group, so the status is signal 9; busybox (the board's)
      execs the program, so its status is the signal too. Tests now run under `timeout -k 1 T` (TERM
      first, then KILL). Exit 124, or death by TERM or KILL, without the passed marker reads as "timed
      out after N s". Checked with GNU's timeout: klc's line.
- **SH3e2-5, `--lib`.** klk/cheader.kl ports cheader.rs: the prototypes, the structs they use, C's
  and C++'s keywords, packing, alignment, bitfields and `KL_NORETURN`. The checker runs in
  c_library mode, and the `bridge c-library` refusal is gone. build.kl makes libNAME.a with llvm-ar
  (`KLC_AR`, llvm_bin's, else `ar`) and writes NAME.h beside it; an existing header that klc or klk
  didn't write is never replaced. `--lib` for bare metal is refused, with klc's message.
- **The gates:**
  - `stages.py build --exe`: where the IR is identical, both compilers' executables (or, with
    `--lib`, the archive and the header) are compared byte for byte. The program's `// c:` files and
    `--leak-check` are included; `--checked` programs are compared at the IR only.
  - `stages.py build`: `--lib` programs are gated now. Files given on the command line are taken as
    the corpus takes them.
  - `stages.py test`: `klk test` against `klc test` (lines and exit status) on every program with a
    `test fn` (the corpus, tests/libtests and lib/), on x86_64-linux and klausscpu-none, with a
    short `--timeout`.
- **sh3e1-fix merged** (6ece423; §26's SH3e1-fix): `bridge sh5-admitted`, the slot roots of `dyn_made`,
  `BUILD_FLOOR` (which counts IR-identical jobs, so that `--exe` doesn't lower it), the stage-edge
  probes, and the unported interrupt handlers.
- **SH3e2-6: the texts and E4's partial B gate.** The bridge read the source texts from the checker's
  `Source` after the pipeline had taken it, so hook B had no `text` lines (the built review's NIT 2).
  They now come from the taken `Source`. `stages.py build --bparts` compares the bridge-made parts of
  hook B with klc's where the IR is identical: `main`, `lazy`, `drop_hidden`, the texts, `f8`,
  `t_outlives`, the type spans, `admitted` and the tests. `last_call_id`, `may_grow` and
  `static_edges` wait for SH2d and for nothing to pend. Results: 0 differ in 1 job in 25 (62
  identical), and 0 differ on the `main$`/`test$` programs (13).
- **SH3e2-7, the F8 flag** (also on sh3e1-fix as ec0afe3, merged here). The partial B gate found five
  jobs where klc's `f8` is true and klk's false: klc sets it while checking `&p` of an F8 form
  (check.rs `f8_addr_of`), and klk's checker didn't, so `bridge sh5-f8` didn't fire. Their IR was
  byte-identical anyway. It was a fail-open of MAJOR 1's kind, and the checker now sets it.
- **SH3e2-8, the exemptions.** klc exempts some plain-view calls from admission without a record (see
  the SH2c2 note in §15).
  - `bridge sh5-admitted`'s scan now skips the calls whose ids are in `Ck.exempt_calls`.
  - Today's checker pends all of these, so the set is empty. The checker that takes them (SH2c2)
    fills it at the same places.
  - The pipeline's unit test covers an exempt call.
- **The full sweeps** (under the oracle lock, klk at 6ece423, 2026-12-12):
  - **oracle** (all forms, 14,233 mutants): 58,125 comparisons, 3 differ. All 3 are probes of the
    SH2c2a review (~/.cache/kl-sh2c2a-review/probes/sh2c2a_targs, _tpath, _typath: "pending c, but
    its tags are none"). The sh3 checker gives them before SH3e2 too (the same 3 with sh3e1-fix's
    klk), so they are main's SH2c2a-fix's, not this branch's.
  - **`stages.py build --exe`** (corpus and guide, all targets, 6,145 jobs):
    - **byte-identical IR 2,132**, differ 0, klk failed 0 (known 1, chain16384);
    - **executables, archives and headers byte-identical 2,033**, differ 0; 33 that neither compiler
      links (escape_fixes and the guide's C examples without their C); 66 `--checked` jobs compared at
      the IR only;
    - klk refused 2,111. By first reason: check d 1,031, c 477, SH4b 415, bridge sh5-f8 105, global-SH4b
      42, lower sh4b 20, check assoc-c 9, global-d 6, global-c 6. `bridge assoc-values`,
      `test-wrapper` and `c-library` are gone, and no `sh5-admitted` is refused;
    - klc refuses: both 1,338; klk builds 515 (E2);
    - not klk build's: 48 (`--test` programs, which are `stages.py test`'s now);
    - floor: met (2,132 ≥ 2,119; 2,111 ≤ 2,114), and `BUILD_FLOOR` was raised to these numbers.
      SH3e2-7 later moved about 25 jobs from identical to refused (`sh5-f8`). No full run measured it
      before the budget's end: the queue on the oracle lock was over an hour long. So the floor
      allows 30 either way, to be tightened at the next full run.
  - **`stages.py test`**: 46 test programs × targets, 34 the same, 0 differ, 12 refused (check d 6, c
    4, SH4b 4).
  - klk's unit tests: 22 passed. `klc fmt --check klk`: clean.
### sh3e2-fix (the built review, 2026-12-12)

The review (~/.cache/kl-sh3e2-review/review.md): 0 BLOCKER, 0 MAJOR, 4 MINOR, 8 NIT, mergeable, no wrong
IR or executables. Branch `sh3e2-fix` from 28f9687.

- **MINOR 4, fixed.** `bridge sh5-admitted` also scans the associated constants' values: klc records
  `own_values` there. The probe sh3e2_assoc_fnref_view is in stage-edge; it is refused today as `check
  assoc-c`.
- **MINOR 2, fixed.** klc's usage errors, with klc's text (`klk:`) and exit 2: an unknown `--mmio`
  value (it built as mock); `klk test --exact` without `--filter`; a bare-metal test given `-- ARGS`.
- **MINOR 1, fixed.** `timeout -k 1` and the `timed_out` rule; E9's text is corrected (above).
- **MINOR 3, fixed.**
  - `stages.py build --exe` passes `-O0`..`-O3` and `-l` from `// flags:`.
  - The build gate first checks that `--pinned` refuses a copy of lib/ with one byte added to
    iter.kl, to slice.kl and to klrt.c, and takes the unchanged copy (`pin_refuses`).
  - The review's probes are in stage-edge: sh3e2_cfiles (two same-named C files, `-O1 -lm -l m`),
    sh3e2_opt_l (`-O0 -l m`), sh3e2_lib_mix, sh3e2_lib_generic, sh3e2_lib_é,
    sh3e2_assoc_fnref_view, and sh3e2_test_outcomes, _bare and _stdin.
  - **Uncovered until reads of associated constants stop pending (SH2c2):** SH3e2-2's bridging of
    `assoc_values` reaches no IR. Every corpus job with associated-constant values is refused.
- **NIT 1, fixed.** The `--lib` header guard walks UTF-8: one `_` per character that isn't ASCII
  alphanumeric, and `ß` becomes `SS`. Rust's other multi-letter uppercasings (ligatures) aren't done.
- **NIT 8, fixed.** stages.py's `exe()` no longer leaves klk's executable behind when klc's build
  fails.
- **Recorded:**
  - NIT 2: `--bparts` doesn't compare the `value` and `regions` lines; both are gated through the IR.
  - NIT 3: `BUILD_FLOOR` stays loosened by 30. The oracle lock's queue was over an hour long again;
    tighten it at the next full run.
  - NIT 4: `klk test` and every refusal end in `os.exit`, so a checked klk reports outstanding
    allocations there. For SH4's checked runs, gate `klk build`'s normal path.
  - NIT 5, E5's details: `KLC_HOST` isn't honoured. On the board, the clang-on-PATH test is `is_file`,
    where klc's is `is_executable`. `KLC_NO_I_LIBS`/`KLC_NO_J_LIBS` change what a `--pinned` klk reads.
  - NIT 6, E7 corrected: the pin is the tree's lib/, and stage 1 (klc) compiled klk against **klc's
    embedded** library, which may be older. SH4's fixedpoint script should first compare `klc dump-ast
    --modules --digest-builtin`'s `text FNV SIZE` lines with libpin.kl.
  - NIT 7: klc's own bug, `klc test --timeout 1e300` panics. klk refuses that value.
- **Gates (sh3e2-fix):**
  - the new probes: IR identical 19 and executables 19 (with the cfiles probe), 0 differ;
  - `stages.py test` on the test probes: 10 of 10 the same;
  - 1 job in 8 with `--exe --bparts`: IR identical 201, executables identical 194, 0 differ, 0 B parts
    differ;
  - the pin check refuses;
  - unit tests: 22 passed.
  - No full sweep was run, because of the lock's queue.

- **The last targeted gate** (head, after SH3e2-8; no full run before the budget's end):
  - `stages.py build --exe --bparts`, 1 job in 4 (1,254): IR identical 399, differ 0, B parts differ 0,
    executables identical 385, differ 0;
  - stage-edge and the SH3e1 review's probes: IR identical 59, executables 53, 0 differ;
  - `stages.py test`: 34 the same, 0 differ;
  - unit tests: 22 passed.
- **klk on itself** (`klk build --pinned klk/main.kl --keep-going`): refused at the checker, d 353 and
  c 82 (more code than at §26). Reached: d 133, c 35, lower sh4b 1. 0.8 s and 107 MB. `klk test
  klk/main.kl` is refused the same way. SH4 waits for SH2c2 (with `admitted`, §26's SH3e1-fix) and
  SH2d.
- **Left for SH3f and SH4:**
  - `--checked`, `-g` and `klk test --doc`;
  - the full B, C and D gates (once nothing pends);
  - `klk run`;
  - `include_str` in place of the pin;
  - the process library's `env`/`spawn` (§1h item 47, renumbered from 45 at the SH2c2b merge);
  - the board run of klk build (the board's clang, the bare-metal kit).

## 28. SH4b1 as built: the machine's lowering (2026-12-14)

Branch `sh4b`, from main d1669b5. klk only; klc untouched. The design is
~/.cache/kl-sh4-tmp/sh4-design.md Part 2 and its Revision 1 (§2.4 row SH4b1). This step gates on
klc's D dumps alone (the checker still refuses these programs as `check SH4b`).

- **klk/machine.kl** (new, ~240 lines): lower.rs's `handler_body_name`, `every_dispatcher` (both
  forms: bare metal's `@kl_irq_body_0` counting ticks, and the hosted tables for
  `kl_every_start_several`), `trampoline` (the `module asm` lines), the trampolines' declarations and
  `@llvm.used` (`trampolines`), and `start_handlers`. Debug information stays SH3f's.
- **lower.kl:**
  - handler bodies: `function` names a handler's function by `handler_body_name`, not internal,
    and writes a level-triggered source's acknowledge (a whole `reg_store`) before the body;
  - `lower` writes the trampolines after the globals, the dispatcher after the functions, and
    `start_handlers` in `@main`'s entry; `pending main` and `pending F sh4b-handler` are gone;
  - the expression arms: `RegRead`, `RegWrite`, `RegCompound` (`ex_reg`, then `reg_emit`),
    `RegWait` (`reg_wait`), `WaitShared` and `WaitPoll`, `IrqDisable` and `IrqRestore` (`critical`),
    `Atomic` (`ex_atomic`, then `atomic_emit`, `atomic_cas`, `atomic_bool_nand`), intrinsic calls
    (`intrinsic`, then `intrinsic_emit`), and `diverging`'s operands for these nodes;
  - `mmio_load`, `mmio_store`, `reg_value`, `reg_store`, `reg_base`, `shadow_lock`/`unlock`,
    `as_i64`, `int_bits` and `reg_name_const`, as lower.rs has them;
  - `lower` takes the mmio mode (`klk stage lower` from the dump's header, `klk build` from
    `--mmio` or the target's default).
- **Decisions (decided by Claude, for Graham to review):**
  - **B1, the mmio mode at bare metal is `direct` by target.** klc's raw dump header prints `mmio
    mock` for `Mmio::Direct` (dump_hir.rs prints only linux or mock), so `lower` takes `direct` from
    `--target klausscpu-none` and ignores the header there. klk build already refuses `--mmio` at bare
    metal, as klc does.
  - **B2, a `-> !` intrinsic is called as a function, as klc does** (`expr_inner`'s never-returning
    call arm has no intrinsic case). lib/cpu.kl and lib/atomic.kl declare none, so this is never
    reached.
  - **B3, stages.py: a pending handler excuses its body's symbol.** A handler is now lowered, so it
    pends only for another step's reason (a `dyn` in an `every` body: tests/run/dyn_every.kl). Its
    body's symbol (`@kl_irq_body_N[.K]` or `@kl_every_body[.K]`, from the dump's `handler` lines and
    target, `dump_info`'s `bodies`) is then excused, both where klk's trampolines, `@llvm.used` or
    `@main` use it and where klc defines it.
  - **B4, frames.** The checker's path (frames.py's `PATH`) is unchanged, since check.kl is
    untouched. On the lowering's recursion, `ex_call` grew from 248 to 280 B. That is one `Val`
    temporary for the intrinsic call made through `Outlined`; calling `intrinsic` directly cost 440 B,
    because LLVM inlined its argument loop. The new nodes' entry frames are on the path only at those
    nodes: `ex_wait` 552, `ex_reg` 160, `ex_atomic` 360 and `ex_irq` 264 B. Their emission is outlined:
    `reg_emit` 888, `atomic_emit` 3,544, `intrinsic_emit` 2,200 and `reg_wait` 2,136 B, which are
    leaves except `reg_wait`, whose `else` block recurses.
- **Left as they were (later steps'):** `dumphir.kl`'s `?` for `Atomic` and the bridge's
  `unported_irq` (SH4b4/5); `pending … sh4b-dyn`, `shim` and `helper` (SH4b2).
- **Gates** (klc-main-4051083):
  - `stages.py lower`, targeted runs on SH4b1's binary, 0 differ in each:
    - tests/hw: 34 compared, 32 byte-identical;
    - the 104 machine-using programs of tests/run and examples: 96 of 101;
    - stage-edge: 35 of 40.
    The rest pended only as sh4b-dyn.
  - The full run (corpus and guide) was made after SH4b2, on its binary, so it covers both steps
    (§29). The reg, wait, atomic, critical, intrinsic and handler pendings and `pending main` are 0
    there.
  - `stages.py build --exe` at tests/hw: 58 of 62 are still refused by the checker (check SH4b 55,
    check d 3). The 4 that build are identical as IR and as executables, so the machine's bare-metal
    output is gated by the lower gate's byte identity.
  - In a 1-in-16 build sample, the 2 programs that `lower sh4b` refused at main now build
    byte-identical (IR 106 → 108, executables 105). 0 differ, and "klc refuses, klk builds" stays at 22.
  - `klc test klk/main.kl`: 23 passed.

## 29. SH4b2 as built: `dyn` in mono and lowering (2026-12-14)

Same branch `sh4b`, after SH4b1. klk only; klc untouched. The design is §2.4 row SH4b2. Like SH4b1,
it gates on klc's C and D dumps alone; the checker still refuses `dyn` programs (SH4b3).

- **klk/dynobj.kl** (new): dynobj.rs's `Slot`, `slots` and `slot_map`. They are the parts mono and
  the lowering read. The rest of dynobj.rs is the checker's, SH4b3.
- **mono.kl** (mono_dyn.rs; mono_traits.rs's `dyn_forward` and `fn_call`'s `DynPtr` arm; check.rs's
  `name_dyn_enums`):
  - `dyn_nodes`, which runs after `helper_impls` on each node, as klc does;
  - `no_view_boxed` (invariant 3), with lt2u.rs `lib_template` and plainargs.rs `identity`'s library
    test;
  - `vtable`, `call_slot`, `fill`, `fn_slot` and `vtable_names`;
  - `dyn_forward` and `fn_call_dyn`;
  - the printed trait object's slot in `helper_impls`;
  - `name_dyn_enums` after `instantiate`;
  - `reached`'s vtable roots (`slot_funcs`);
  - the vtables' part of `unique_symbols` (`vtable_symbols`).
  - `pending program sh4b-dyn` is gone.
- **lower.kl** (lower/dyn_.rs, print.rs's `print_dyn` and `dyn_fmt_slot`, the `vt_todo` drain):
  - `unsize` and `dyn_call`, both outlined;
  - `vtable_ref`, `vtable_def`, `shim`, `slot_filled` and `print_dyn`;
  - klc's internal errors (`bugs`), printed with exit 70.
  - `pending shim`, `pending helper … sh4b-dyn` and `pending F sh4b-dyn` are gone. No `pending` of
    any kind is left in the lowering.
- **Kl limits met:** no `|` binding (§1h 24, `Forward`/`ForwardOnce`), `null` as a name (§1h 40),
  and a struct literal's address (`&IdPair { … }`, which must be bound first). All were known; none
  is new.
- **Frames:** the checker's are unchanged. In the lowering, `ex_unsize` is 160 B, and `unsize` (728)
  and `dyn_call` (1,816) are reached through `Outlined`. `dyn_call` recurses through its arguments,
  so a chain of `dyn` calls nested in arguments holds 1,816 B per level. Mono's walk is iterative.
- **stages.py mono:** mono_dyn.rs's `a \`box\` can't keep` (no note) is mono's own message now
  (`mono_msg`). lt2u.rs's message of the same words, which notes where an admitted instance is made,
  stays a later step's (SH5). The full run found 4 differences in tests/fail's lt2 box probes before
  this; the targeted rerun of the 7 box probes shows 0 differ.
- **Gates** (klc-main-4051083, the full runs under the lock, corpus and guide, unscrambled and
  seeds 1,2):
  - `stages.py lower`: 6,183 programs × targets, 4,283 compared, **4,283 byte-identical, 0 differ,
    0 pending of any kind**, 163,269 functions lowered. (§23 had 928 functions, 126 mains, 143 shims
    and 12 helpers pending.) The 1 klc build failure is tests/fail/lib_baremetal.kl, which klc
    refuses (`--lib` at bare metal).
  - `stages.py mono`: 6,180 programs × targets, ok 4,426, D equal 4,306. The 4 differences were the
    box probes above, now 0. No `pending program sh4b-dyn` is left; there were 245 jobs.
  - Targeted runs: all 77 `dyn` programs of tests/run, tests/hw and examples, lower 76/76 identical
    and mono 76 ok; stage-edge and tests/hw, mono 82 ok and lower 74/74 identical.
  - A 1-in-16 `build --exe --bparts` sample: 108 IR identical and 105 executables identical, 0
    differ. The checker still refuses `dyn` programs (SH4b3).
  - `klc test klk/main.kl`: 23 passed.

### sh4b-fix: the SH4b1+2 built review (2026-12-14)

The review (~/.cache/kl-sh4b12-review/review.md): BLOCKER 0, MAJOR 1, MINOR 3, NIT 1; approve after
MAJOR 1. Branch `sh4b-fix` from 99e7568; klk/lower.kl, pipeline.kl, main.kl, tools/stages.py and
stage-edge; check.kl unchanged (no hir oracle run).

- **MAJOR 1 (stand-ins lowered as cpu intrinsics):** the reviewer's preferred fix. The pipeline gives
  `lower.lower` the bridge's stand-ins by function id (`pend_ids`, an instance through `inst.tm`);
  `Lw.is_stand_in` is tested before anything else where a function is reached: `ex_call` and
  `ex_never` (before the extern and intrinsic routing) and a `FuncRef` pend the function
  (`pending("reached")`); a constant's `FuncRef` and a vtable slot whose target is a stand-in
  (`Direct`, `ByValue`, `CopyThen`, `NoRecv`, `OnceRef`: no shim made) say `pending ... reached`
  and give `null`; the module loop says `pending F<id> reached` for each reached stand-in instead of
  skipping it as `Intrinsic`. `klk stage lower` (from a dump) has none. The trait stubs (check.kl's
  `stub`, `Intrinsic` as klc's) are not stand-ins and are untouched.
  - **The keep-going gate, `stages.py keepgoing --klk K`:** `klk build --keep-going --emit-ll` on
    klk/main.kl (x86_64-linux) and stage-edge/sh4b_kg_standin.kl (all three targets: pending
    callees `wait(Pair)`, `delay(i64)`, `stop(Pair) -> !`, `wait` as a fn value, an `impl`'s method
    in a vtable) must exit 3 with a `lower` count, write no IR and never fail inside klk. Fixed klk:
    4 runs, 0 wrong (klk/main.kl: `check d (438), reached d (212), lower sh4b (1)`, main's counts
    plus the lowering's). 99e7568's klk: 4 wrong, each exit 70 ("an aggregate used as a scalar").
- **MINORs 1 and 2:** the review's probes are stage-edge files at their targets:
  sh4b_m1_irq_many (`// targets: baremetal`), sh4b_m2_wait_atomic, sh4b_d1_slots, sh4b_d2_closures,
  sh4b_d5_dyn_names and the module sh4b_d6_vt_collide/ (19 jobs). `stages.py lower` and `mono` given
  files now run them at their targets (`jobs_of`, as `build`'s), not x86_64-linux alone.
- **MINOR 3 (2.4 KB of stack per `dyn` receiver link):** answered by SH4-3's in-process stack raise
  (branch `sh4`); not changed here.
- **NIT 1:** `cache_op` moved above `const_int`'s doc comment.
- **Gates** (klc-main-4051083):
  - targeted `stages.py lower` on tests/hw, the dyn- and machine-using programs of tests/run and
    examples, and all of stage-edge (668 files, 1,869 programs × targets): 1,839 compared,
    **1,839 byte-identical, 0 differ, 0 pending**, 26,876 functions lowered;
  - `stages.py mono` on the same: ok 1,863, **differ 0**, C not reached 6; D equal 1,839;
  - a 1-in-16 `build --exe --bparts` sample: 317 programs × targets, IR 107 identical, executables
    104 identical, B parts 0 differ, klk failed 0; "klc refuses, klk builds" 22 as before;
  - `stages.py keepgoing`: 4 runs, 0 wrong;
  - `klc test klk/main.kl`: 23 passed. (`klc fmt --check klk` lists check.kl, unchanged here.)
- **The fix check's MINOR (the probe's paths pended one another):** sh4b_kg_standin's `main` took
  `wait` as a value first, which pended `main` before its calls were lowered, so the probe passed
  without `ex_call`'s check. Each path now has a caller of its own reached from `main`
  (`call_aggregate`, `call_scalar`, `call_never`, `as_value`, `through_dyn`). Scratch builds: without
  `ex_call`'s check the probe fails at all three targets (exit 70) and klk/main.kl too; without
  `ex_never`'s or the `FuncRef`'s check it still passes, since those paths only leave an undefined
  symbol in IR that is never written (the review's paths 3 and 4). The probe's lower and mono jobs:
  3 byte-identical, mono ok 3, D equal 3; `stages.py keepgoing` 4 runs, 0 wrong.

## 30. SH4-1 and SH4-3 as built: `--trust` and klk's stack (2026-12-14)

Branch `sh4` (worktree kl-sh4), from sh4b 99e7568, while SH4b1/2 are reviewed. klk and the tools
only; klc untouched. The design is ~/.cache/kl-sh4-tmp/sh4-design.md §1.3, §1.5, §1.9 and Revision 1
(MAJOR 1, MINOR 5, NIT 3).

**SH4-1, `--trust`** (S4; Revision 1 MINOR 5):
- Without `--trust`, every form of `klk build` (`--emit-ll`, `--keep-going`, `--dump-at`, `--lib`,
  an executable, bare metal) and `klk test` exits 2 with one line and writes nothing:
  `klk build: klk doesn't check ownership, borrowing or lifetimes yet (SH5), so it can't tell a
  program is safe: build with --trust only programs klc accepts` (`klk test: ...` for test).
  With `--trust` nothing else changes. There is no environment variable. `dump-*` and `stage` take
  none. The refusal comes after the usage checks, so a usage error keeps klc's message and order.
  A `--trust` after `klk test`'s `--` is the program's argument, not klk's.
- pipeline.kl: `untrusted` and the flag in `run_cmd` (and USAGE); a unit test.
- stages.py `build` and `test` pass `--trust`. Before a run, `trust_refuses` checks that each of 8
  forms refuses without it (each also with `KLK_TRUST=1` in the environment), with exactly the
  line, nothing on stdout and no file written, and that `dump-hir` runs without it.
  No other script runs `klk build` or `klk test` yet (fixedpoint.sh is SH4-2's).

**SH4-3, the stack** (S1 as revised: in-process, no re-exec, no child):
- klk/stacklimit.kl (new): `raise` at the start of `main` sets the soft RLIMIT_STACK to
  min(hard, 128 MB), never lower, and returns the soft limit klk started with. `restore` gives it
  back once the compiling is done, before clang and the tests run, so that a test sees the stack it
  would under `klc test` (whose children get the shell's limit). Without `restore` a test ran on
  128 MB; stages.py `test` now checks this first (`stack_given_back`: a test asserting an 8 MB soft
  limit passes under `klk test`). Two `extern fn`s (getrlimit, setrlimit) and C's two-word
  `struct rlimit`; RLIMIT_STACK is 3 on x86-64 and klausscpu-linux (musl), whose IR declares both.
- `execv` of /proc/self/exe in place stays the documented fallback (stacklimit.kl's doc), for the
  board's table (SH4-5) if in-process growth fails there. Not built.
- stages.py: `build_limit` is gone, and so is `klk_limit` (the `// stack: MB` line for the stage
  runs from dumps): klk runs on the shell's 8 MB everywhere. stage-edge's chain16384 and
  deep16384 lose their `// stack: 64` lines (their comments say why; their line count is kept).
  `BUILD_KNOWN` is empty: chain16384 builds, byte-identical.
- The oracle (oracle.py) still sets `--stack 64` as both the soft and the hard limit, so there klk
  stays at 64 MB and edge.py's KNOWN AST-printer entries (cm8000, cm12000, chain_*_16384 on 64 MB)
  stand. Changing it is a full-oracle change, left for SH4-6 (below).
- klk/tools/stackmin.sh (new; NIT 3): bisection of the least stack (soft and hard, `ulimit -s`, so
  klk's raise stops there) on which `klk build --trust --keep-going --emit-ll` doesn't die of a
  signal, plus one run at the default (soft 8 MB, hard unlimited), which must pass. Each run in its
  own session (`setsid -w`), `ulimit -c 0`, coredump_filter 0. `--gen DIR` writes the table's
  nesting inputs (byte-identical to the design's ~/.cache/kl-sh4-tmp/deep/), for the board run.
- **The PC stack table** (x86-64, klk-s2 = this branch's klk, `stackmin.sh`, to 64 KB; the design's
  §1.5 column is main's klk of 2026-12-12, which had bigger checker frames):

  | input | least stack (KB) | §1.5 | at the default (8 MB soft, hard unlimited) |
  |---|---|---|---|
  | klk/main.kl (keep-going; ends at exit 70, below) | 319 | 191 | passes |
  | call505 | 3,455 | 4,670 | passes |
  | binop505 / paren505 / block505 | 2,047 / 1,855 / 1,791 | 575–2,111 (the 505s) | pass |
  | ifexpr505 / match505 / type505 | 2,175 / 2,303 / 2,175 | | pass |
  | unary505 / not505 / elseif505 | 1,855 / 1,855 / 2,047 | | pass |
  | chain 1,000 / 2,000 / 4,000 | 2,111 / 4,031 / 7,806 | 4,542 / 9,021 / 17,851 | pass |
  | `+` 1,000 / 2,000 / 4,000 | 1,535 / 2,943 / 5,630 | 2,687 / 5,246 / 10,365 | pass |
  | stage-edge match510 / nmatch509 / nmatch_blocks509 | 2,303 / 2,303 / 3,903 | 1,215–2,175 | pass |
  | stage-edge chain6000 / deep6000 | 11,645 / 8,317 | 26,745 / 15,484 | pass |
  | stage-edge chain16384 / deep16384 | 31,416 / 22,458 | 72,814 / 42,101 | **pass** |

  Every input passes at the default limit: S1's gate. The worst input klc accepts, chain16384, needs
  31 MB, a 4.1× margin under 128 MB. A chain costs ~1.9 KB a link and a `+` term ~1.4 KB, so the
  parser's height limit (16,384) is reached long before 128 MB. The 512-bounded inputs need at most
  3.9 MB, so they fit even a plain 8 MB stack. On klausscpu, frames are x86's ±10% (§1.5); the
  board's table is SH4-5's.
- **klk on klk/main.kl with `--keep-going` exits 70** (`klk: lower: an aggregate used as a scalar`).
  This is SH4b1's, not this step's, and it was sent to the SH4b1/2 review. The bridge marks a
  pending function's stand-in `Intrinsic`, and SH4b1's lowering now takes a call to one
  (`collect.collect`, pending `check d`) for one of lib/cpu.kl's intrinsics. Only `--keep-going`
  lowers with stand-ins. On main's klk the same run ends at exit 3 (`lower sh4b (1)`). The table's
  319 KB is the stack up to that point.
- **Not done (optional at SH4-3):** klk's MAX_HEIGHT doesn't follow the stack it got. With a hard
  limit under what an input needs, klk dies with a bare SIGSEGV instead of klc's "too long"
  message. At 128 MB nothing klc accepts gets there (above).
- **Frames:** frames.py on klk-s2 against SH4-1's klk: the same in every function. The checking
  path is unchanged.
- **Gates** (klc-main-4051083; klk built at the shell's 8 MB soft limit, which the gates now run
  klk on):
  - `klc test klk/main.kl`: 24 passed (23 and SH4-1's).
  - stages.py `build --exe --bparts --every 16`: 316 jobs, 108 IR identical and 105 executables
    identical, 0 differ, 0 B parts differ, klk failed 0 (SH4b2's sample: the same). The `--trust`
    check passes. The same at SH4-1's commit.
  - `build --exe --bparts` on all of stage-edge: 81 IR identical, 75 executables identical, 0
    differ, klk failed 0, known 0 (chain16384 and deep16384 identical as IR and executables at
    8 MB).
  - stage-edge `lower` 40/40 identical, 650 functions, 0 pending; `mono` ok 48, 0 differ;
    `drops` ok 48, 0 differ (no `// stack:` limit any more).
  - stages.py `test`: the trust and stack checks pass; 52 jobs, the same 40, 0 differ, refused 12
    (SH4b2's: the same).
  - `klc fmt --check`: the changed files are clean. (klk/check.kl isn't, as on sh4b before this.)
- **Decided by Claude, for Graham to review:**
  - **T1:** the `--trust` refusal comes after the usage checks, so a usage error keeps klc's
    message and exit; a `--trust` after `test --` is the program's.
  - **T2:** klk gives back the soft limit it started with before clang and the tests run.
    Otherwise a test runs on 128 MB under `klk test` and on 8 MB under `klc test`. stages.py
    checks it.
  - **T3:** `klk_limit` (the `// stack:` line for the stage runs) goes with `build_limit`, and so do
    the two `// stack: 64` lines. The oracle's `--stack 64` stays for now (it sets the hard limit
    too, so klk stays at 64 MB there). At SH4-6, set its default to 0 and retire edge.py's
    64 MB KNOWN entries after a full oracle run.
  - **T4:** MAX_HEIGHT stays fixed (the optional part not built; the reason is above).
  - **T5:** stackmin.sh carries the table's input generator (`--gen`), so the board run (SH4-5)
    makes the same inputs.

## 31. SH4b4 as built: the machine in bodies (2026-12-14)

Branch `sh4b4` (worktree kl-sh4), from sh4 c666bd4. klk only; klc untouched. The design is
~/.cache/kl-sh4-tmp/sh4-design.md §2.1 (the machine's rows for check.rs's registers and sites),
§2.3, §2.4 row SH4b4 and Revision 1.

- **check.kl, the machine's own `impl Ck` block** (at the end of the file; check.rs's "device
  registers" section, option.rs's `wait_option`, cdata.rs's `bitfield_no_view`):
  - registers: `device_name`, `find_reg`, `reg_path` (`RegPath.No/Bad/Reg(r, field)`),
    `check_linux`, `access`, `reg_name`, `reg_read`, `reg_write`, `discarded_value`,
    `write_value`, `trigger`; the register receiver's message (`no_temp_receiver`'s
    "register"); `Dev` used as a value;
  - `wait change` (`wait_change`, `wait_option`), `wait until` (`WaitShared`, `WaitPoll`, or
    `while !c {}`), `critical` (`{ let on = IrqDisable; defer IrqRestore(on); { body } }`, with its
    warning in a handler);
  - `atomic`, `ordering_const`, `atomic_orders`;
  - `shared_no_view`, `misaligned_no_view` (with `shared_var`/`misaligned_at`, which give the
    variable and the names; the old bool `shared_root`, `misaligned` and the pending
    `shared_or_packed` are gone), `bitfield_no_view`;
  - `warn_consuming`, after each statement and on each block's tail (skipped when no register of
    the program is `consuming`), with `Fs.warned_at`, truncated where a loop or labeled block is
    checked again (as klc truncates it).
- **klk/regcheck.kl** (new): check.rs's free functions `consuming_reads`, `most_per_reg` (the last
  of equal ways, as Rust's `max_by_key`; a unit test), `interrupt_only`, `has_view`,
  `reads_c_global`.
- **The sites:** `stmt_inner`'s `wait until`, `assign`'s register write, `expr_rest`'s `wait
  change` and `critical`, `name`'s device, `type_base`'s and `field`'s register read, `slice`
  (both messages, and the slice goes on, as klc's), `addr_of`, `path_call`'s `.trigger()`,
  `path_call_on`'s atomics, `receiver_place` (`shared`/packed receivers and the register's
  message), `dyn_method`'s `shared` receiver. `operands_diverge` gains `RegWait`.
- **Through `MachOutlined`** (`Ck.mo`, its own table beside `CkOutlined`, so that SH2c2c's edits
  of `CkOutlined`'s one-line initializer don't meet these): every entry called from a frame on the
  recursive path. `Dev.reg.trigger()`, `Dev.reg.field.trigger()` and `Dev.reg.field.m(...)` go
  through `device_call` when a device's name is at the root of the receiver (`device_base`).
- **`linux_library_uses` is SH4b5's:** `check_linux` records a library's use of a register Linux
  refuses in `Ck.linux_lib`, as klc records `g.linux_lib`; until SH4b5 the bridge refuses such a
  program (`check SH4b`).
- **The bridge** passes the devices' registers to the `Program` (`p.regs`); without them SH4b1's
  lowering indexed an empty table (32 of tests/hw's 62 jobs panicked in lower.kl).
- **dumphir.kl** prints `Atomic` (`OP [ORDER, ORDER]`) and the register nodes (`regN
  Some((lo, width)) TY`, `RegWait`'s `within MS {block}`) as klc's `dump-hir` does; its `?` is gone.
- **Pending:** every SH4b4 `pending("SH4b")` site is gone. The 24 left in check.kl are `dyn`'s
  (SH4b3); the bridge's `n_handlers`, `unported_irq` and `linux_lib` refusals are SH4b5's.
- **Frames** (frames.py, klk-912e099 against c666bd4's klk): on the checking path `addr_of` 5,272 →
  5,080 and `expr` 184 → 160 B; `call` 1,656 → 1,672, `block` 184 → 200, `name` 5,544 → 5,560,
  `field` 2,248 → 2,280, `path_call_on` 2,888 → 2,920 and `stmt_inner` 1,784 → 1,976 → 1,816 B
  (the arrow: before §1h item 49's remedy). The rest of the path is unchanged. The growth is the
  outlined calls themselves (`block`'s is the statement's `warn_consuming`, measured without it at
  184 B). The stack it costs, by stackmin.sh against §30's table: chain16384 31,416 → 31,160 KB,
  deep16384 22,458 → 21,946 KB, call505 3,455 and block505 1,791 KB unchanged: no input needs more.
- **Gates** (klc-main-4051083):
  - The hir and sigs oracle on tests/hw, examples and the 95 other machine-using files (tests/run,
    tests/fail, tools, tests/shim/doc/debug, the libraries; 317 inputs with their probes and
    mutants): 0 differ in both, 0 pending wrongly; SH4b 160 pending, all `dyn`'s.
  - The full oracle under the lock (klk-912e099): tokens, ast, modules, merged and sigs 0 differ;
    hir 8,688 of 8,698 equal, 816,566 functions the same, 0 differ. The 10 inputs that differ, the
    5 functions pending wrongly and the ratchet's 4 inputs with more pending d (KF3's
    lt2w_template_itermut_dyn*, lt2w_w4_tuple_item: in no baseline yet) are the same with
    c666bd4's klk, input by input: KF3-2's `unsafe fn` as a value (SH2c2c mirrors it), and the
    sh2c2c and sh2d2 reviews' probes on this machine. None is SH4b4's.
  - tests/hw `stages.py build --exe`: 62 jobs, IR and executables byte-identical 36 (4 before), 0
    differ, klk failed 0; refused 26: check SH4b 22 (each a handler or `dyn`: SH4b5's and SH4b3's),
    check d 4. With examples and the machine-using tests/run programs, 218 jobs: 103 identical, 0
    differ, klc refuses and klk builds 0; refused 109 (check SH4b 98: 75 with a handler or `dyn`,
    the other 4 the `linux_lib` refusal at klausscpu-linux, which klc refuses too).
  - stage-edge `build --exe`: 81 IR and 75 executables identical, 0 differ, as §30 (and as
    c666bd4's klk, including its 3 "klc refuses, klk builds", which are older).
  - `klc test klk/main.kl`: 25 passed (`most_per_reg`'s test added). `klc fmt --check`: the
    changed files are clean (check.kl's one old block, as before).
- **Decided by Claude, for Graham to review:**
  - **M1:** the machine's entries have their own table, `MachOutlined` (`Ck.mo`), beside
    `CkOutlined`, so that the concurrent SH2c2c's edits of `CkOutlined` merge without conflict.
  - **M2:** until SH4b5's `linux_library_uses`, a klausscpu-linux program with a library use of a
    register Linux refuses is refused whole (`check SH4b`), even when it never calls that function.
  - **M3:** entries on the recursive path return a plain `i64` (-1: not this case; `-1 - x`:
    diverges), not an `Option` or a tuple (§1h item 49).
  - **M4:** `Dev.reg.field.trigger()` and `Dev.reg.field.m()` go through `device_call` (a device's
    name at the root of a receiver, two fields deep), so the field's value isn't read first.
  - **M5:** frames.py's "no growth" is met as the stack table measures it, not per function: six
    path functions grow by 16 to 32 B, `addr_of` and `expr` shrink, and no input needs more stack.

### SH4b4-gap (b2b9479)

912e099 built tests/fail/wait_no_handler.kl, which klc refuses: `contexts` says a `wait until` on a
`shared` variable never ends in a program with no handler, and `contexts` was SH4b5's. b2b9479
refused any `WaitShared` until SH4b5 (a run of the tests/fail programs with handlers, `wait until`
or `critical` found it; §31's gates had built only the programs klc accepts). SH4b5a replaced it.

## 32. SH4b5 as built: handlers and the program's rules (2026-12-14)

- **The handlers** (check.kl, `handler_items` in its own `impl Ck` block after the machine's):
  check.rs's handler part of `check`, message for message: a library for C's refusal
  (`pass c_library handlers`), `interrupt_source`, `every_period` (`EVERY_MAX_MS` 42,949), two
  handlers for one source, the names (`irq.Dev.name`, `every`, `every.N`) and `handler_body`
  (`Fs.handler` set, so SH4b4's handler rules apply). A body whose source is wrong is still
  checked, as klc does. The handlers go to `Program.handlers` (the bridge's refusals of handlers
  go). A handler whose body is pending is a pending function, as before, and its item's label
  gets ` pending` (its diagnostics were taken out).
- **Hook A** prints klc's `handler` lines; hirform.py compares them all, and each handler's item
  diagnostics (`handler interrupt D.s`, `handler every N u`, `pass c_library handlers`) unless klk's
  is pending. oracle.py's hir line counts them.
- **contexts.kl** (new): check.rs's `Facts` (the walk: calls, calls inside `critical`, the
  program's `impl`s an operation may run, `user_fns`, a trait method's `impl`, heap uses, globals
  read and written, waits on shared variables, INT_MASK writes) and `contexts` (waits that can
  never end, INT_MASK in a handler, the heap in a handler with the chain into klc's library,
  globals a handler and the main program share without `shared`). The pipeline runs it after the
  checker when the checker found no error, as klc does, and its errors are printed with the
  checker's. After mono.rs: `handler_drops`, `handler_auto_drops` (drops.rs's `emitted`, and the
  `Drop`s automatic drops run) and `handler_lang_calls`, then printed as klc prints them.
- **`linux_library_uses`** (SH4b5c, after the merge below): not ported at first (H3); see §32.1.
- **Gates** (klc-main-4051083, klk da83321):
  - hir and sigs oracle on every file with a handler, `wait until`, `critical` or a `device`
    (731 inputs with probes and mutants): 0 differ, 0 pending wrongly, 173 handlers compared, 0
    differ; SH4b 36 pending, all `dyn`'s.
  - The full oracle under the lock (da83321's klk): tokens, ast, modules, merged and sigs 0
    differ; hir 816,796 functions the same, 0 differ, 253 handlers compared, 0 differ; SH4b
    pending 818 (1,062 at SH4b4). The 10 inputs that differ and the 5 functions pending wrongly
    are §31's, main's (none SH4b5's). The ratchet: 7 inputs' handlers went from pending SH4b to
    pending d (a closure or a generic trait call in the body: checked now, so pending with the
    body's own step), and their counts in pend_baseline.txt are raised by 1 each, with a note;
    KF3's lt2w files (§31) are left for main.
  - tests/hw `build --exe`: 62 jobs, IR and executables identical 52 (36 at SH4b4), 0 differ,
    refused 10 (d 8, SH4b 2: `dyn`). §31's 230-job set (machine programs, the tests/fail ones
    among them, and examples): identical 131 (73 at SH4b4, same set), 0 differ, klc refuses and
    klk builds 0 (1 at 912e099: the gap above); refused SH4b 3, `dyn`. tests/run, examples and
    tests/hw: every SH4b refusal left is a file with `dyn` (§32.1 has the corrected count).
  - The handler programs of tests/fail (`every`, `interrupt`, `wait until`, `critical`): klk's
    stderr and exit equal klc's, byte for byte, in 28; the other 7 have `dyn` and are refused.
    (Corrected in §32.1: my script passed a `// targets:` name such as `baremetal` to both
    compilers as it was, so a few of the 28 were the same usage error.)
  - Every tests/fail file (1,518), klk's exit against c666bd4's: none that klc refuses is built
    now (3 more build, all at x86_64-linux, where klc builds them too).
  - A 1-in-4 sample of the corpus (`stages.py build --every 4`, 1,262 jobs): 0 differ, 0 klk
    failed.
  - Frames (frames.py against SH4b4's): no function on the checking path changes; `check`
    24,200 → 26,056 B and `run_cmd` 84,664 → 92,776 B (each entered once). Stack (stackmin.sh):
    unchanged from §31. `klc test klk/main.kl`: 25 passed.
- **Decided by Claude, for Graham to review:**
  - **H1:** a pending function the rules would need to see refuses the program (fail closed):
    with handlers, any function the program or a handler reaches; with `wait until` written in
    the program's own files, any reached; with `critical` written as well, any pending function
    of the program's. (klc's `contexts` sees every body; klk's pending ones have none.)
  - **H2:** `contexts`'s and the after-mono rules' errors print with the checker's warnings, as
    one list, as klc does; mono's own warnings print where klk printed them before. (Corrected
    by sh4b4-fix, §32.2: klc's list also holds mono's diagnostics and borrow.rs's escape
    warnings; klk now joins mono's, and the escape warnings are SH5's.)
  - **H3:** `linux_library_uses` waited for SH2c2c (its six recording sites are in `name` and the
    call paths); ported in SH4b5c (§32.1).
  - **H4:** the walks are free functions over `(*const Hir, *Tys, *const Cx, *Facts)`, not a
    struct of views (no struct in klk holds a writable view yet).

### 32.1 The merge of main b415c6d, and SH4b5c (2026-12-14)

- **The merge** (8e59019; sh4b-fix and SH2c2c): check.kl's `CkOutlined` is SH2c2c's, with
  `mo`, `linux_lib`, `handlers_out` and `linux_calls` beside it; `path_call` loses `path_pend`
  (SH2c2c-15) and keeps SH4b4's `device_base`/`device_call`; the machine and handler blocks come
  before SH2c2c's `lt2_set`. pend_baseline.txt is main's (sh2c2c 594d37d, which has KF3's lt2w
  files), with SH4b5's 7 handler inputs raised by 1. sh4b-fix's `stages.py keepgoing` called
  `build_limit` (gone with SH4-3) and `klk build` without `--trust` (SH4-1): fixed (7ce7bc2).
- **SH4b5c** (d391f6d): check.kl records `linux_calls` where check.rs does (a function as a value
  in `name` and `method_value`; `assoc_call`, `method_call`, `named_call`, `generic_fn_call`), by
  one method, `linux_call`, under Linux's MMIO only; contexts.kl's `linux_library_uses` runs
  before `contexts`, as klc's, and the bridge's linux_lib refusal (§31's M2) goes. tests/fail's
  hw_linux_whitelist, random_linux and uart_linux at klausscpu-linux: klc's stderr and exit, byte
  for byte. Every program that uses `uart`, `random`, `board`, `timer`, `vga`, `sd` or `eth`
  (tests/run, tests/hw, examples, tests/fail; 84) at klausscpu-linux: klk's stderr and exit equal
  klc's, and its IR where klc builds, but for 6 refused for `d`.
- **Decided by Claude, for Graham to review:**
  - **H5:** (fail closed, as H1) a pending function of the program's, or of a library module
    that uses a register Linux refuses, refuses a program with a `linux_lib` record: its calls
    aren't recorded, so the taint can't be followed through it.
- **Corrections to §32's gates:** the scans of §32 passed `// targets:` names (`x86`,
  `baremetal`) to the compilers unmapped. Redone with stages.py's mapping on the merged head:
  the handler programs of tests/fail, every target: 23 the same as klc's, byte for byte, and 7
  refused, all `dyn`; every SH4b refusal in tests/run, examples, tests/hw and tests/doc (68
  jobs) is a file with `dyn`.
- **Gates of the merged head** (7ce7bc2's klk = d391f6d's; klc-main-4051083):
  - The full oracle at BUILT='c', `--coverage-exit`, under the lock: tokens, ast, modules,
    merged, sigs 0 differ; hir 8,697 of 8,698 inputs equal, 817,086 functions the same, 0 differ,
    0 pending wrongly, 253 handlers compared, 0 differ; nothing not reached. The one input that
    differs is the known t89 mutant (tests_fail_lts_dyn_param_free_kl_i0_t89: a `dyn` global,
    SH4b3's), which alone makes the exit 1. The ratchet: c 0, d 11,478 against the baseline's
    11,478: 0 newly pending, 0 inputs with more.
  - `stages.py keepgoing`: 4 runs, 0 wrong.
  - tests/hw `build --exe`: 52 of 62 identical (IR and executables), 0 differ, refused d 8,
    SH4b 2 (`dyn`). The 230-job machine set: 131 identical (128 executables, 3 IR only), 0
    differ, klc refuses and klk builds 0; refused SH4b 3 (`dyn`).
  - Every tests/fail program (1,532 jobs, every target): klk builds 434 that klc refuses, each of
    them built by main b415c6d's klk too (SH5's checks); against main's klk, the only programs
    klk builds now and main's didn't are hw_linux_whitelist, random_linux and uart_linux at
    x86_64-linux, which klc builds too.
  - A 1-in-16 `build --exe --bparts` sample (317 jobs): 125 IR identical, 121 executables, 0
    differ, 0 B parts differ, 0 klk failed; klc refuses and klk builds 23, all tests/fail (SH5's,
    as above).
  - `klc test klk/main.kl`: 25 passed. Frames against the bare merge (8e59019): `name`,
    `method_call`, `named_call` and `generic_fn_call` +16 B each (the `linux_call`), nothing else
    on the checking path. stackmin: chain16384 18,619 KB, deep16384 22,714 KB, call505 3,199 KB,
    block505 1,791 KB, the same as the bare merge's (the change from §31's numbers is main's).

### 32.2 sh4b4-fix: the SH4b4/5 built review (2026-12-14)

The review (an Opus pass over b415c6d..d026cf1) approved the code: nothing fails open, and every
message and HIR is klc's. It found 0 BLOCKER, 1 MAJOR, 4 MINOR and 3 NIT.

- **MAJOR 1, a standing refusal gate: `stages.py fail`.**
  - **The jobs:** every tests/fail file at its own targets (its `// targets:` line, else all
    three; a `// flags: --target T` line, that one), not x86 alone as `build` sweeps them, and
    the review's probes, now in klk/tools/fail-probes. klc and klk each run `build --emit-ll`.
  - **The rules:** klk's exit must be klc's. Where both exit 0 or 1, its stderr must be klc's
    byte for byte, warnings included. Exit 3 is allowed only with a `klk build: pending` line.
    A `// klk-stderr: TEXT` line in a file names text klk must print, for a fail-closed rule
    whose exit can't show that it fired.
  - **The ratchet:** klk/tools/fail_baseline.txt lists today's differences, each with its reason:
    - `builds`: klc refuses, klk builds;
    - `stderr@D`: other bytes, where D is a digest of klk's stderr (the first 12 hex digits of
      its SHA-256), so a stderr that changes while the exits stay the same is a new entry;
    - `pends`: klk exits 3 where klc exits 0 or 1;
    - `exit:C/K`: any other pair.

    A job of a kind not listed for it fails the gate. Entries no longer seen fail a full sweep,
    with a message to remove them; a sweep of FILEs only reports them. `--write-baseline`
    rewrites the file and keeps the reasons it had.
  - **Today:** 4,465 jobs in about 20 s:
    - 1,217 the same;
    - 1,289 `builds` (SH5's checks; 3 are mono's, SH2d's);
    - 132 `stderr`:
      - 81 where klk leaves a function pending and drops its errors (exit 1 on the rest);
      - 27 for lt2u.rs's view rules (SH5);
      - 9 for mono's limits (SH2d);
      - 5 for borrow.rs's warnings (SH5, MINOR 5);
      - 6 where klk's note on associated-type depth (gtraits_where_deep_*) has older words than
        klc's;
      - 4 for klk's own name in the `--lib` at bare metal message;
    - 1,824 `pends`;
    - 3 `exit:1/101`: gtraits_budget_cost, where klk runs out of memory under the gate's 4 GB.
      Given 12 GB it pends mono `sh2d-expansion`, so it is SH2d's.

    None is in SH4b4/5's area. The review counted 129 of 1,225 on other jobs: tests/fail at
    every target, and both-exit-1 pairs only.
  - **Found by the gate:** `klk build --emit-ll` printed no warnings (klc prints them before it
    writes the IR). Fixed, with MINOR 5.
  - **The probes:** the review's 32, but c06 and l03 are now in tests/fail. They are joined by
    fo1a, fo1b, fo3, fo4, fo5 and hw_warn from its scratch, and fo6 (new: a library generic
    reached inside `critical`; klc builds it, klk pends). m02 had `box 4u32`, a syntax error,
    so klc stopped before any atomic was checked. It is now `box (4 as u32)`, and klc gives its
    11 errors.
  - **Mutants**, the review's specs applied to this branch. The gate kills:
    - `ctxoff` (`contexts` off, the review's 19): 49 new, 6 wrong;
    - `ctxused` 7 new, `ctxcrit` 3, `hdrops` 9, `hautoby` 3, `hlang` 5, `linuxname` 4, and
      `consume` 1 (m12's warnings);
    - `h1open` (H1 never refuses): 15 wrong (the fo files' pinned counts), 3 new.

    It doesn't kill two:
    - `intonly` differs only in IR, and `stages.py build` now catches it on
      tests/run/wait_until_views;
    - `linuxfv` is equivalent today, as the review found.
- **MINOR 2, H1 is now structural.**
  - `waits` means: a checked function's facts have a wait on a `shared` variable, or a pending
    function's body (an AST `wait until` statement inside its block's span) has a `wait until`.
    It no longer comes from the text.
  - Where the program waits, a pending function is refused when either:
    - the calls made inside any `critical` reach it (a dead function's `critical` counts, as in
      klc's rule; the checked functions' calls are complete, so a pending function is a leaf
      and is itself refused); or
    - its own body has a `critical`.
  - No library is exempt. The reached rule (with handlers, or with waits) is unchanged.
  - Results: fo1a (`wait` and `until` on two lines) is now refused by H1, as fo1b is. fo3, fo4
    and fo5 were refused by H1 before too: a pending function of the program's own, with
    `critical` written. Each fo file's `// klk-stderr:` line pins H1's count, which is one
    more than with H1 off (the `h1open` mutant).
  - **The coupling with the bridge:** the bridge refuses every pending function except the four
    `$iter` generics. So today H1 changes only which refusal comes first. It must hold before
    the bridge tolerates more (SH5's later steps).
- **MINOR 3, H5 is now transitive.** Tainted modules are the modules of every tainted function
  (after the fixpoint over the library's recorded calls), closed over library imports: a module
  that imports a tainted one is tainted too. A tainted trait method taints every library module
  (any generic could reach it through a bound). A pending function refuses in a tainted module,
  or in the program's own. With the pinned library this changes nothing: only uart and random
  use registers Linux refuses, no library module imports them, and neither has a trait impl.
- **MINOR 4:** tests/run/consuming_shapes (m12) and wait_until_views (m13), with their IR in
  tests/ir.sums, and tests/fail/crit_dead (c06) and linux_lib_methods (l03, at
  klausscpu-linux). The `intonly` mutant now differs on wait_until_views in `stages.py build`.
- **MINOR 5:** klk's diagnostics are now one list, sorted by place as klc's: the checker's,
  then mono's (warnings and errors), then the after-mono rules'. Before, mono's printed first and
  apart, and on mono's errors the checker's warnings were lost. borrow.rs's escape warnings
  ("`buf` is dropped here, freeing the memory a raw pointer was made from") stay SH5's: they
  are borrow.rs's, over the drop half's escapes, and they are in the ratchet. H2's wording is
  corrected (§32).
- **NITs.** 6: stackmin.sh says "no core files" and why bash may still print "(core dumped)".
  7: a comment at `run_cmd` (`build.host()` may run `uname` with the raised limit).
  8: environmental (the installed klausscc lacks `--uart-in`), and left.
- **Seen, not changed:** klk/check.kl isn't `klc fmt`-clean (the `?` error message near line
  13,614), on main 3123591 as here. check.kl was left alone.
- **Decided by Claude, for Graham to review:**
  - **F1:** the ratchet holds `pends` and `exit:C/K` as well as `builds` and `stderr`. A job
    that newly pends fails the gate too, until the baseline is rewritten.
  - **F2:** entries no longer seen were at first only reported. After the fix check they fail a
    full sweep (a partial run still only reports them), and `stderr` entries carry klk's
    stderr's digest (the fix check's two gaps).
  - **F3:** the probes live in the repo (klk/tools/fail-probes), not in ~/.cache as the
    oracle's do, so the gate is the same on every machine. The fo files and m02 are adapted
    there.
  - **F4:** H1's rule and H5's import closure, as above.
- **Gates** (klk of fc051c6; klc-main-4051083):
  - `stages.py fail`: 4,465 jobs, 0 wrong, 0 new against the 3,248 entries (exit 0).
  - The targeted oracle (hir and sigs) on the machine inputs, the review's 795 and the four new
    tests: 1,024 inputs, 0 differ. 87,930 functions the same and 0 differ; 215 handlers
    compared, 0 inputs differ. The pending ratchet holds: 0 newly pending c, 0 inputs with
    more d. check.kl is unchanged, so the full oracle wasn't run.
  - `stages.py keepgoing`: 4 runs, 0 wrong.
  - The 1-in-16 `build --exe --bparts` sample (317 jobs):
    - IR: 124 identical, 0 differ; 0 B parts differ; 0 klk failed.
    - Executables: 118 identical, 0 differ; both builds fail on 2, where the IR is identical.
    - Refused: 94 by klk; of those klc refuses, 72 by both, and 24 klk builds (all tests/fail,
      SH5's).
  - `klc test klk/main.kl`: 25 passed.
  - `stages.py build` on the four new tests: 3 identical, 2 refused by both.

## 33. SH4-0 and SH4-2 as built: klk/main.kl through, and the fixed point (2026-12-14)

Branch `sh4-0` (from sh2d df3d6e8, with sh4b4 d026cf1 merged for `--trust`: 31badfb; the merge
moved `slice_method` and `fetch_update` to sh4b4's `shared_var`, and `slice_method` now refuses a
`shared` receiver with `shared_no_view`, as sorts.rs does, instead of pending SH4b).

- **SH4-0: what stopped klk/main.kl.** `klk build --trust --keep-going --emit-ll klk/main.kl`, at
  x86_64-linux and klausscpu-linux alike: nothing pending in the checker, drops, mono or lowering;
  only `bridge sh5-obligations (1)`. Its seven sources (a debug klk at every `would_oblige`): J's
  `pending_arg`, a view-capturing closure for an `Fn`-bounded parameter, in
  `names.Names::collect_devices` (twice, klk's own `device.collect`), `lower.Lw::struct_const`,
  `lower.Lw::module`, `dump.sorted`, `diag.Diags::render_all` (`sort_by`/`sort_by_key`) and the
  library's `$slice.sort_by_key` itself (so every program that loads lib/slice.kl's sorts).
- **The decision (decided by Claude, for Graham to review): under `--trust` the bridge doesn't
  refuse `sh5-obligations`** (8efed1f). The evidence:
  - klc reads the obligations and the call-only and view verdicts only to report errors:
    callonly.rs `check_obligations`, check.rs's and mono.rs's `mixed_in`, mono's debug-only
    `recheck` and `unaccounted` (errors); nothing in the drops, holders or lowering reads them, so a
    program klc accepted gets the same IR without them;
  - measured: a klk with the refusal off gives IR byte-identical to `klc build --emit-ll
    klk/main.kl` at both targets (66,476,024 and 66,476,357 bytes).
  `--trust` waives the checks that only refuse (§1.3 of the SH4 design); `sh5-admitted` and
  `sh5-f8` stay (the drops and holders read `admitted` and the f8 records). No path reaches the
  bridge without `--trust` (`klk build` and `klk test` exit 2 first), so for builds the refusal
  is in effect removed; the `trust` parameter stays, commented, so that a future path without
  `--trust` (SH5's checked builds) refuses by default (the built review's NIT 1). The review
  confirmed it independently: of the corpus's 1,227 jobs the bridge refused for obligations, the
  870 newly built klc-accepted ones give byte-identical IR (and B parts; full B and C dumps
  identical on 293 of 293 files). Rejected: porting callonly.rs and viewparams.rs now (~2,500 lines of
  Rust, SH5's), and rewriting klk's six sites (the library's own obligation would remain).
  `stages.py keepgoing` takes klk/main.kl's exit 0 with its IR, and only klk/main.kl's (NIT 3).
- **SH4-2: klk/tools/fixedpoint.sh** (7013fce and after): stages 0–3 and comparisons 1–3 (§1.2);
  `--quick` (comparison 1; the standing gate of every later klk step is `--quick --dumps`, per
  Revision 1 MINOR 2 and the built review's MINOR 3), `--klk
  K` (stage 1 given); `--checked`, `--O0`, `--test`, `--dumps` (`--all`); the library check
  (NIT 6: `dump-ast --modules --digest-builtin klk/main.kl` by klc and by klk1); time and peak RSS
  per stage. After the built review (MINOR 1, 2; NITs 2, 4): every stage's exit status counts
  (a failing stage fails the run, its stderr's last lines shown); `--out` must be new or empty, so
  no earlier run's file is ever compared, and `--test` uses klk2 only if this run built it; the
  checked variant fails without its leak line; `libpin.py --check` runs first; the outputs
  (~350 MB for `--quick`, over 1 GB for `--all`) are deleted at the end unless `--keep`, and the
  default `--out` is under ~/.cache, not the tmpfs /tmp. The library check stays after stage 1
  (before stage 2; first of all with `--klk`): only a klk reads lib/, and klk1 is the first.
  `stages.py fixedpoint-selftest` checks the script: with klk wrapped to add an IR line, to
  change a `marks` line in the dumps, or to exit 3 at `--dump-at`, `--quick [--dumps]` must fail;
  a non-empty `--out` is refused; the real klk holds, given (`--klk`) or built by klc in stage 1,
  and leaves `--out` empty. By construction the review's surviving script mutants 11–13 each fail
  a case (not run as mutants). The stage-1 case was added after the first `--all` gate on the
  rework printed `library: command not found` and held: the check was defined after its stage-1
  call, and its status went unchecked; both fixed (6 cases, 0 wrong).
- **The dumps (NIT 5): two real divergences found and fixed, two held out.** fp1's `--dumps`
  (klk1's `--dump-at B|C|D` of klk/main.kl against klc's `dump-hir --raw --at`) differed from
  line 1,942 on:
  - **`marks`' `j_lazy`/`promoted` (fixed):** klk's checker never set `Enums.j_ctx` while checking
    a function in milestone J's library regions (check.rs's loop sets it around `c.func`), so the
    `Option`/`Result` instances J's library bodies make first were marked promoted when a later
    use interned them (klk: `j_lazy` 23, `promoted` 15; klc: 53 and 1). Unseen until SH2d, while
    those bodies pended. It reaches the IR in general (lowering's type order, `order_key`, and its
    lazy types, `j_lazy`), but not klk/main.kl's: all 30 enums whose marks differed hold a type
    parameter (`Option<A>`, `Option<I.Item>`, `Result<A, E>`, …), which lowering skips. Other
    programs' IR did differ: the built review's probe
    (~/.cache/kl-sh40-review/probes/sh40r_jctx_position_only.kl, `position` the only maker of
    `Option<i64>`) differs at both targets with j_ctx off, as do 45 corpus jobs of its 35-file list
    (the jctx-off mutant); `sh5-obligations` had hidden them. Fix: `functions` sets
    `g.tys.j_ctx` from `in_j_region` around `self.func` (closures are checked inside it).
  - **`own_wheres` (fixed):** the bridge never filled `Program.own_wheres` (names' `own_wheres`,
    check.rs's `own_list`; klc: `Iterator.max`'s and `min`'s `where Self.Item: Ord`). Only
    borrow.rs's notes read it (SH5's), so no IR. Fix: the bridge builds it from the functions'
    local bounds and assumptions before `tys` moves.
  - **`static_edges` (held out, SH2d3's):** klk has names' expansion edges only (233), klc also the
    checker's call, trait and operation edges (3,534: generic.rs `call_edges`, traits.rs
    `trait_edges` and the operation edges, the design's row 6 `generic::expansion`). They feed the
    expansive-cycle refusal and `may_grow`, which is equal on klk/main.kl.
  - **klc's dump tail (held out, representation):** borrow.rs's builder `inputs` lines at B (SH5's)
    and the `diagnostics`/`rendered`/`phases` trailer, which klk's `--dump-at` doesn't print.
  `--dumps` is now byte for byte on everything else on klk/main.kl (a hard gate, decided by
  Claude, for Graham to review), and prints the held-out `static_edges` counts.
- **Corpus-wide, more records differ (the built review's MINOR 4).** On the other 745 x86 files
  klk builds, the cut differs in 27 (none in the IR: every such program's IR is identical):

  | record | files | read in klc by | owner |
  |---|---|---|---|
  | `may_grow` | 10 (gtraits_adapter_chain*, compose*, recursion_*, sh3c_rv_depth128/129) | mono's recursion budget | SH2d3 (the checker's expansion edges, as `static_edges`) |
  | `index_calls` | 7 | borrow.rs:6488 (two-phase index calls) | SH2d/SH5 |
  | `proj_stops` | 6 | check.rs:641's error note | the checker's (a refusal's text) |
  | `lost_at` | 2 | check.rs:635's error span | the checker's (a refusal's span) |
  | `target … lib` | 6 (`--lib` programs) | the dump header | klk's `--dump-at` printed `lib false`: fixed (3be957d; the six now the same) |

  `may_grow` is equal on klk/main.kl only. `stages.py dumps` (new) is the corpus sample of
  `--dumps`, informational: it counts the differing records by their first word against
  `DUMP_KNOWN` (the four above, with owners) and names any NEW one, so the next j_ctx-class
  divergence is found on the corpus, not by luck. It also leaves out programs klc refuses by the
  hook (`at-hook diagnostics` above 0, outside `--trust`'s contract): its first sample had one,
  tests/fail/lt2w_fr1_w29_r9_retype_arg.kl, whose error is check.rs's `r9_walk` (a refusal, not
  ported; klk then pends `sh5-r9`). On 32918de (`--every 2`, B): 1,335 programs, the same 894,
  differ 20 (`may_grow` 12, `proj_stops` 9, `index_calls` 6, `lost_at` 1; none NEW), klc refuses
  by the hook 9, not both dumped 412; the six `--lib` programs the same.
- **Why `stages.py build --bparts` didn't catch them:** its word list (`main`, `lazy`,
  `drop_hidden`, the texts, `f8`, `t_outlives`, `type_spans`, `admitted`, `tests`) held neither
  `marks` nor `own_wheres`, and the corpus's J-region enums are as klk/main.kl's, generic, so its
  byte-identical IR held. Both words are added (stages.py). The 1-in-16 sample with them
  (`--exe --bparts --every 16`, 317 programs × targets) then found a third divergence, which the
  old words could see but `sh5-obligations` had hidden (every program loading lib/slice.kl's
  sorts refused at the bridge before SH4-0):
  - **R9's closures (fixed, a3c7c3c):** klk's bridge left `Admitted.closure_structs` as the
    checker recorded them; check.rs turns them, once bodies are numbered, into `closures` (each
    closure body's R9 parameter locals), which the drops read (`Admitted.r9`). Seen on
    tests/run/r9h_reads_ok.kl (`closures []` against klc's 12). So the drops never saw R9's
    parameters and built the 12 closure bodies instead of pending `sh5-r9` (SH2d's marker for
    borrow.rs's R9 checks, which only refuse): the IR was identical, but by luck of a program
    klc accepts, not by the pending rule. klk/main.kl has no R9 closures. Fix: the bridge does
    check.rs's step before `last_call_id`; r9h_reads_ok.kl now pends `drops sh5-r9 (12)`, as the
    corpus's other R9 programs do.
  The sample on a3c7c3c: byte-identical IR 190, differ 0, B parts differ 0, klk refused 31
  (r9h_reads_ok.kl's `drops sh5-r9` the new one), failed 0; executables identical 185, differ 0;
  of klc's refusals klk now also refuses 55 (was 51) and builds 38 (was 42), the R9 closures now
  reaching the drops (54 of tests/fail's 57 `*r9*` programs pend `sh5-r9` at x86_64-linux).
- **The fixed point holds on the PC** (`fixedpoint.sh --all`, klc-main-4051083, from 8efed1f's
  tree):

  | stage | time | peak RSS |
  |---|---|---|
  | 0: klc's IR, x86_64 / klausscpu | 2.95 / 2.98 s | 435 MB |
  | 1: klc builds klk1 | 43.75 s | 560 MB |
  | 2: klk1's IR, x86_64 / klausscpu | 2.07 / 1.72 s | 216 MB |
  | 2: klk1 builds klk2 | 47.35 s | 561 MB |
  | 3: klk2's IR, x86_64 / klausscpu | 1.33 / 1.36 s | 215 MB |

  Comparison 1 (s2 == klc's IR, both targets), 2 (klk2 == klk1) and 3 (s3 == s2 at both targets,
  klk3 == klk2): all byte-identical. The checked stage 1 (`--checked --leak-check`): IR identical at
  both targets, no check failure, 0 allocations outstanding (13,857,246 and 13,857,294 allocated,
  all freed). The -O0 stage 1: IR identical at both targets. `klk2 test --trust klk/main.kl` prints
  what `klc test klk/main.kl` prints.
- **fp4, on a3c7c3c (the fixes above): `fixedpoint: holds`, every gate hard, `--dumps` too.**
  Stage 0 3.07 / 4.47 s, 435 MB; klk1 61.5 s, 562 MB; s2 1.27 / 1.81 s, 215 / 217 MB; klk2 39.1 s,
  561 MB; s3 1.68 / 1.25 s, 215 / 217 MB; klk3 37.8 s. Comparisons 1–3 identical; checked: IR
  identical at both targets, 0 outstanding (13,889,133 and 13,889,181 allocated, all freed; the
  checked klk peaks at 3.47 GB); -O0 identical; test identical; dumps B, C, D identical with
  `static_edges` (klc 3,534, klk 233) and klc's tail held out. klk's `--dump-at` peaks at 117 MB.
- **The rework's gate (on this commit's tree; klc-main-4051083):** `fixedpoint.sh --all` holds
  (library check passed; comparisons 1–3, checked with 0 outstanding, -O0, test and dumps all
  identical; klk1 38.9 s, s2 215/216 MB, klk3 50.9 s; its ~/.cache output directory removed at
  the end); `stages.py fixedpoint-selftest` 6 cases, 0 wrong; `stages.py keepgoing` 4 runs,
  0 wrong; `klc test klk/main.kl` 25 passed. check.kl is unchanged since 0f91446.
- **For SH4-4/S3 (the built review's MINOR 5): the approved S3 trigger has fired.** klk's peak
  RSS on its own source is 215–222 MB with `--emit-ll` (klc's 435 MB), against the PC target of
  ≤ 115 MB and Revision 1's "(A) … if the PC proxy exceeds 130 MB" (MAJOR 2): missed by ~1.9×.
  The split (the review's measurement) inverts MAJOR 2's premise that the peak is the front end:
  `--dump-at B|C|D` peaks at 117–120 MB, so the front end and mono stay near 120 MB, and lowering
  with the IR built as one ~66 MB `String` (`lower.lower` → `write_out`, its last doubling copy
  ~64 → ~128 MB live at once) adds ~100 MB. On the board (121 MB RAM, 256 MB swap) stage 3 at
  ~220 MB means ≥ 100 MB in swap. The review recommends streaming the IR function by function
  first (likely to ~120 MB), then measuring. **Not decided here: S3 goes back to Graham at SH4-4,
  before SH4-5.** (The checked klk's 3.47 GB is the PC variant's only, within fixedpoint.sh's
  8 GB `ulimit -v`.)

## 34. SH4b3 as built: `dyn` in names and the checker (2026-12-14)

Branch `sh4b3` from main b415c6d. klk only; klc untouched. The design is
~/.cache/kl-sh4-tmp/sh4-design.md Part 2 (§2.1's trait-object table, §2.3, §2.4 row SH4b3, Revision 1
MINOR 3 and the Revision 1 check's NIT (b)).

- **klk/dynobj.kl** gets only what types.kl lacked (MINOR 3's list): `refused_prelude`, `all_traits`,
  `trait_refusal` (with `Refusal` and `trait_shown`), `mentions`, `unbound` (`Unbound`),
  `methods_named` (`Named`) and `not_dispatchable`; `has_slot` is public. types.kl's `dyn_closed`,
  `dyn_binding`, `dyn_has_trait` and `dyn_fn_kind`, and the plainargs `DynPtr` arms (SH2c2b's), were
  already there and are used as they are.
- **names.kl** (names/dyntrait.rs): `resolve_dyn` resolves a `*dyn`/`box dyn` type in type
  resolution (the `Ptr(Object)` and `Box(Object)` arms make `Type.DynPtr`), with `super_after`,
  `has_assoc`, `early_trait`, `early_fn_dyn` (the `Fn*` sugar) and `check_dyn`; the checks that
  need every header (object safety, unbound associated types) are queued in `dyn_pending` and run by
  `dyn_later`, which collect.kl calls where it set `headers_ready`. `Pend.Dyn` is gone from types.kl,
  dumphir.kl and check.kl, and with it the checker's `sig_has_dyn`/`type_has_dyn` refusal.
- **check.kl** (check/dyn_.rs and the dyn sites): one `impl Ck` block of its own, before `owner_of`,
  reached through a fn-pointer table `DynOutlined` (`Ck.dy`, beside `CkOutlined`), with the position
  state `DynPos` (`Ck.dpos`: `outer_pos`, `let_static`, `dyn_cast`). The table's entries take no
  `Dest` or `Diag` by value and answer in an `i64` (-1 for none), and the tests that decide whether
  anything converts are inside them, so the callers on the recursive path hold no new temporaries:
  `fit_dyn` (the rest of `fit` where a trait object is wanted), `to_dyn_at` and `block_branch`
  (`if_expr`, `match_expr`, `array_lit`; given the AST id, not the span), `dyn_mismatch`, `deref_dyn`,
  `no_fields` (inside `field_access`'s fallback arm), `cast_dyn`, `method_call` (`path_call_on`),
  `path_call` (`trait_path_call_with`), `name_dyn` (`name_call`'s not-a-function path, both the local
  and the global), `value_dyn` (`call_value`'s error arm), `free_dyn`, `clone_dyn`, `unify_dyn` and
  `expr_into` (LT2x's position saved around `expr`). The rest is direct: `iterates` (iter_for.rs's
  `*dyn`/`box dyn Iterator`), `view_of_ty`'s `box dyn` arm, `box_new`'s view rules, `extend_temps`'
  `Unsize` arm, the body's tail. The dyn view rules (`box_holds_view`, `copied_views`,
  `viewed_names`, `boxed_view_ok`) are ported up to their answers and type effects; their region
  records (`obj`, `obj_ret`) stay SH5's, as MINOR 3 says. closures.rs's two errors (an `FnOnce` trait
  object, or a read-only `Fn*` one, called through a view) are `call_dyn_fn`'s; any other call of a
  `dyn Fn*` pends d, as a closure call does.
- **MINOR 3's added sites:** gtraits.rs's dyn parts (the `Iterator`/`FnOnce` bindings through a
  trait object, `dyn_fn_kind`) and ops.rs's `box dyn` `Clone` arm were in types.kl already; of
  iter_for.rs's 4, `iterates`' `DynPtr` arm is ported, the `iter_mut` note on trait objects was
  there already, and the read-only `*dyn Iterator` error and the `next` slot's call are inside
  `iterator_loop`, which pends d as before.
- **The pending sites:** every `pending("SH4b")` left in check.kl is the machine's (devices,
  `shared`/packed places, `atomic`, `wait_until`, `critical`, register reads, handlers); none is dyn.
  pipeline.kl's stand-in reason for a function whose signature or locals hold an error type is now
  `check error-type` (fail closed), not `check SH4b`.
- **Frames** (frames.py, base b415c6d → sh4b3): the recursive path's are equal or smaller: `binary`
  1,176 → 1,144, `call` 904 → 808, `field_access` 3,720 → 3,672, the rest unchanged; `fit` 248 → 200,
  `mismatch` 936 → 920, `deref` 296 → 280, `cast` 2,824 → 2,776 (off the PATH list). `pipeline.run_cmd`
  85,928 → 86,264 and `bridge` 70,888 → 71,096 (not recursive). deep.sh's chains: all 0, as base.
  In names.kl, `Names.resolve_in` (recursive over written types) grew 4,024 → 4,184 B; after the
  review, 4,072 (its trait object arms call `dyn_type`); at 4 KB a level that is ~2,000 levels on
  8 MB, and every nest_*_512 input passes.
- **Kl limits met** (all known): no `|` binding, `for x in arr` doesn't move, `use m.{X};`, a local
  can't be named like a module, borrow conflicts (fields copied out first), `match` on a pointer
  needs `*`.
- **Gates** (klc-main-4051083; klk built from 395881f):
  - **The full oracle** under the lock, `--coverage-exit`: 58,706 comparisons, every form equal
    (tokens 7,887, ast 22,167, modules and merged 5,628, sigs and hir 8,698), 0 differ. hir items:
    817,182 functions the same, **0 differ, 0 pending wrongly**; pending SH4b 702, d 92,750; 4,360
    diagnostics compared, 0 differ. sigs: 6,424 diagnostics compared, 0 excused. Message sites: 0
    missing in every gated file. Its exit (1) was the ratchet alone: 10 inputs with more pending d,
    each a function pending SH4b on b415c6d and d now (its body calls a closure or a `dyn Fn*`,
    klc's tag d; checked one by one against b415c6d's klk). The baseline is rewritten from 395881f
    (`--pend-only --write-pend-baseline`, under the lock).
  - **The dyn share of SH4b is 0:** on the 195 programs of tests/run and tests/fail that name `dyn`,
    18,025 functions the same and 0 differ; the 5 still pending SH4b are handlers' `every`
    functions (dyn_every, dyn_handlers*: the machine's). Every `pending("SH4b")` left is a machine
    site (above). tests/fail's dyn error texts: sigs 64 diagnostics and hir 56 compared on those
    programs, all equal. names/dyntrait.rs's 7 message sites: 4 reached by the corpus, and the other
    3 (`has no associated type`, a closure's parameter and result) equal on 7 probes
    (~/.cache/kl-sh4-tmp/sh4b3/probes).
  - **`admitted` at hook B** (`klk build --dump-at B` against `klc dump-hir --raw --at B`): of the
    73 `dyn` programs in tests/run, 48 reach B and all 48 `admitted` lines are equal; 23 are refused
    (check d 14, bridge sh5-f8 7, sh5-obligations 1, a handler's SH4b 1) and 2 are module files (no
    `main`). Of tests/fail's `dyn` programs that klk now builds, 43 of 43 equal.
  - `stages.py build --exe --bparts --every 16`: 317 programs × targets, IR byte-identical 125
    (was 111), executables 122 (was 108), 0 differ, B parts 0 differ, klk failed 0; refused, first
    reason: check d 71, check SH4b 16 (was 28 + 3 `global-SH4b`), bridge sh5-f8 5, drops sh5-own 3,
    sh5-obligations 1.
  - `stages.py keepgoing`: 4 runs, 0 wrong. `klc test klk/main.kl`: 23 passed.
  - **klc refuses, klk builds:** 26 in the sample (was 23). Over all of tests/fail's `dyn` programs,
    43 now build in klk that klc refuses; every one is refused by a check klk hasn't ported (borrow.rs,
    lt2u.rs's views in boxes, f8walk.rs's provided methods: SH5's), not by the checker. Before
    SH4b3 they were refused as `check SH4b`. **One class isn't SH5's** (the review's MINOR 1): an
    expansive cycle through a dyn coercion (a generic function coercing `W<T>` to a trait object
    whose `impl` calls back with `W<T>`, never called): klc refuses it ("`Tr` gives `T` the type
    `W<T>` on a path that comes back to it"), base klk pended it SH4b, and klk now builds it, because
    klk makes no `trait_edges` (§17). Called, it is refused at mono ("nested too deeply"), so nothing
    unsound is built. Its owner is SH2d3's edges (the step that ports `trait_edges`); the direct-call
    form of the class built before SH4b3 too.
- **Decided by Claude, for Graham to review:**
  - **`Dest.ty` carries the position** the dyn view rules need (`boxed_view_ok`): for `Var`,
    LT2x's `VarAt` (`VAR_GLOBAL` 0, `VAR_NEW_LOCAL` 1, `var_local(id)` 2 + id); for `Arg`, the
    callee and the argument's index (`arg_callee(f, k)` = 1 + f·65,536 + k, 0 for none). klc's
    `Dest` carries these as enums; klk's `Dest` had one spare `i64`.
  - **The supers' order:** `resolve_dyn` sorts a trait object's supertraits by (trait id, the args'
    node id); klc sorts by the `Debug` text of the args. The order can't be observed today (the
    review's NIT 3: a second instance of one trait can't be bound, and the mutant reversing it
    survives every form); if a later step makes one bindable, it must be checked again.
  - **The stand-in reason `check error-type`** (pipeline.kl) replaces `check SH4b` for a function
    whose signature or locals hold an error type: it still refuses (fail closed), and no longer
    names a step that is done.
  - **A call of a `dyn Fn*`** pends d (closures.rs's `call_callable`), except closures.rs's two
    errors, which are given. Ten functions move from SH4b to d (above). *(Superseded by the merge of
    SH2d, below: these calls are checked now.)*
  - **`trait_edges`** of a trait object (the expansive-cycle test's edges) stay later, as everywhere
    in klk's checker; `move_fix_of` (the `move` quick fix) is not ported (klk has no fixes).
  - **dyntrait.rs and dynobj.rs are not added to the oracle's `SIGS_FILES`** (the coverage gate):
    3 of dyntrait.rs's 7 sites need probes the corpus lacks. sigs.py's `PORTED` has both, so their
    diagnostics are compared.
  - The design's MINOR 2 gate (`fixedpoint.sh --quick`) isn't on main yet (branch `sh4`), so it
    wasn't run.

### sh4b3 after main 3123591 (SH2d), and the built review's fixes (2026-12-14)

Main 3123591 (SH2d: closures, iterators, combinators) merged into sh4b3 (e0a7b0d), then the review's
(~/.cache/kl-sh4b3-review/review.md: approve after MAJOR 1) fixes (9208f62).

- **The merge:** `CkOutlined` keeps SH2d's `closure` field; `DynOutlined` and `DynPos` stay apart.
  `mismatch` runs `two_closures`, then `dyn_mismatch` (klc's order). `name_call` and `call_value` are
  main's: `callable` covers the trait objects of `Fn` traits, so `name_dyn`, `value_dyn`,
  `callable_dyn` and `call_dyn_fn` are gone. With closures ported, the dyn parts that pended d or
  SH4b are ported and compared now:
  - `call_callable_with`'s trait object arms (`call_dyn`, outlined: a `box dyn F` as `F`, through a
    view its `call`/`call_mut` slot, the two errors; a view of a `box dyn F` calls the box);
  - `dyn_closure_hint`: a closure where a `box dyn Fn..` is expected (`closure_dyn`, from
    `expr_rest`), and under `box` (`box_value`; no outer hint reaches inside a `box`, as klc);
  - `addr_of`'s view-closure exception (YD33: `&c` where a `*dyn` is expected);
  - iter_for.rs's `*dyn Iterator` loop (`next_dyn`, the `next` slot) and its read-only error;
  - `boxed_view_ok` against the closure frames (an assigned local is a closure's own; a closure's
    result is `'static`), and a closure body's `outer_pos` is false.
  - `range_method` goes through `DynOutlined` (not dyn's: after the merge LLVM inlined it into
    `path_call_on`, 3,400 → 4,248 B).
- **The review's fixes:**
  - **MAJOR 1:** `Names.dyn_traits_in` is iterative (a worklist in klc's preorder) and has no depth
    cap, as klc's. for-later/sh4b3_cycle_deep_arg.kl (a trait object 70 deep in a supertrait's
    argument) is refused with klc's message; it is an edge file now.
  - **MINOR 1, NITs 1 and 3:** in the text above (the expansive-cycle class, `resolve_in`'s frame,
    the supertrait order).
  - **NIT 2:** `Dest.ty`'s doc comment gives the position encodings.
  - **NIT 4:** sh4b3_match_late_dyn, sh4b3_late_check, sh4b3_path_other and sh4b3_holders_enc are
    edge files (klk/tools/edge.py `SH4B3_REVIEW`), with the deep cycle.
- **Frames** (frames.py, main 3123591 → 9208f62): the recursive path's are equal or smaller
  (`binary` 1,176 → 1,144, `addr_of` 5,288 → 5,256, `field_access` 4,488 → 4,456, `match_expr`
  1,320 → 1,288); off it `call_callable` 1,704 → 1,608, `box_new` and `call_value` equal,
  `path_call_on`, `trait_path_call_with` and `unify` +16 B. deep.sh's chains: all 0, as main.
- **Gates** (klc-main-4051083; klk from 9208f62):
  - **The full oracle** under the lock, `--coverage-exit`: exit 0. 59,073 comparisons, every form
    equal (tokens 7,973, ast 22,246, modules and merged 5,651, sigs and hir 8,776), 0 differ. hir:
    918,462 functions the same, **0 differ, 0 pending wrongly**; pending SH4b 766 (machine sites),
    d 124; 5,499 diagnostics compared, 0 differ. sigs: 6,336 diagnostics, 0 excused. Message sites:
    0 missing. **Ratchet:** 0 newly pending c, 0 inputs with more pending d (own d 67 against main's
    baseline 149), so the baseline is main's, unchanged: the SH4b → d moves of 480aa8f are checked
    functions now.
  - On the 195 dyn programs and the review's 19 probes: 21,567 functions the same; the 5 pending
    SH4b are the handlers' `every` functions; no d.
  - **`admitted` at hook B:** 57 of tests/run's 73 dyn programs reach B (was 48), all 57 equal;
    14 refused (bridge sh5-f8 7, sh5-obligations 6, a handler's SH4b 1), 2 module files. tests/fail's
    43 that klk builds: 43 equal.
  - `stages.py build --exe --bparts --every 16`: IR byte-identical 138, executables 134, 0 differ,
    B parts 0 differ, klk failed 0; refused first: sh5-obligations 57, check SH4b 13, sh5-f8 7,
    sh5-own 5, global-d 1. (Main's klk on the same sample: IR 123, executables 119, check SH4b 23 +
    global-SH4b 5; "both fail" 1 in both.) "klc refuses, klk builds" 30 (main 25).
  - `stages.py keepgoing`: 4 runs, 0 wrong. `klc test klk/main.kl`: 23 passed.

## 35. integ-sh4: SH4b3 with SH4b4/5 and SH4-0/2 (2026-12-14)

Branch `integ-sh4` from 25c70a9 (main 3123591 merged into sh4-0 01b2b33, with sh4b4 d026cf1), then
sh4b4-fix 73363a1 (af0b603) and sh4b3 97ad76b (0077b4e). Decided by Claude, for Graham to review:
- **check.kl:** `Ck` keeps all three outlined tables (`o`, `mo: MachOutlined`, `dy: DynOutlined`)
  and `dpos`; named_call keeps SH4b5's `linux_call` and passes SH4b3's `arg_callee(fid, 0)`. The
  recursive path's frames did not grow (frames.py against 25c70a9's klk: binary 1176 → 1144,
  addr_of 5080 → 5064, field_access 4488 → 4456, match_expr 1320 → 1288, stmt 584 → 568, the rest
  equal).
- **stages.py keepgoing:** `stage-edge/sh4b_kg_standin.kl` pends nothing once SH4b3 checks its
  `dyn` caller (its `collect`s are SH2d's). A stand-in probe that builds with nothing pending now
  passes only if its IR is klc's, byte for byte (`--klc`); one that builds with anything pending
  stays wrong.
- **fail-probes fo1a, fo1b, fo3, fo4, fo5:** their `// klk-stderr: … pending check d (N)` lines
  were stale since SH2d (nothing pends; klk prints klc's error, `same`). They are removed.
- **fail_baseline.txt** rewritten (3248 → 2765 entries). Against the same run with 25c70a9's klk,
  SH4b3 changes 324 jobs (108 files): 55 files `pends` → `builds` (tagged `[SH5: a check not
  ported; SH4b3 checks it now]`), 4 `pends` → other stderr (dyn_callonly, dyn_generic,
  dyn_generic_keep: SH5b's callonly.rs obligations, so mono's "klc bug: a `box` holds a view";
  lt2u_fr1_t12_enum_cons: lt2u.rs's), 42 `pends` → the same as klc and 7 `stderr` → the same.
  The rest of the rewrite (pends gone) is SH2d's.
- **Gates** (klk from 0077b4e; klk's source is unchanged after it; klc-main-4051083): full oracle
  `--coverage-exit`, exit 0: 59,064 comparisons, 0 differ; hir 919,986 functions the same, 0 pending
  wrongly, 138 pending (d); the pend baseline rewritten: 0 lines added, 45 removed (SH4b3's dyn d
  pends). `stages.py fail`: 4468 jobs, 0 new, 0 no longer seen, 0 wrong. `fixedpoint.sh --quick
  --dumps` and `--all` hold (comparisons 1–3, --checked with 0 allocations outstanding, -O0, test,
  dumps B/C/D). `build --exe --bparts --every 16`: IR 206 and executables 201 identical, 0 differ,
  B parts 0 differ. keepgoing: 4 runs, 0 wrong. `klc test klk/main.kl`: 25 passed.

## 36. SH4b6 as built: the join (2026-12-14)

Branch `sh4b6` from main 4dd627d. The design's last row (sh4-design.md §2.2, §2.4): pipeline's SH4b
refusals go, `--bparts` gets the machine's and the trait objects' words, a full `build --exe`, and
BUILD_FLOOR raised. Decided by Claude, for Graham to review:
- **What was left of SH4b's refusals, and which way each went.** Nothing in klk pended SH4b any
  more (SH4b3 and sh4b4-fix took the last of the checker's; the integ-sh4 oracle: hir pending d
  138, SH4b 0). So:
  - *removed (dead):* lower.kl's `hpend` and `pending helper` (no setter since SH4b2); mono.kl's
    per-function `pend` (`sh4b-dyn`), `pend_fns` and `pend_seen` (no caller since SH4b2), and
    main.kl's `pending F<id>` lines for `stage mono`;
  - *kept, generic, relabelled:* the lowering's refusal is now `lower stand-in` (was `lower
    sh4b`): only `klk build`'s stand-ins (functions the checker left pending d or b2, reached)
    pend there, and that path must stay. `pending program` in mono stays for `sh2d-expansion`
    (klk build's instance cap). The bridge's `check STEP` and `check global-STEP` stay for d and
    b2. check.kl's `step_rank` still lists "SH4b" (a rank, with no emitter); it was left so that
    check.kl, and with it the full oracle, is untouched;
  - *fail-closed asserts:* stages.py's `lower` and `mono` gates (from klc's dumps) now fail on
    any `pending` line. The IR must be klc's byte for byte, with no pending rules. Mono's by-key
    comparison for `sh4b-dyn` (`keyed`, `keyed_name`, `canon_ids`, `mono_tables`, `paren_at`,
    `dyn_made`, `DYN_FEATURE`) is removed. The pending-line rules stay only in `stages.py ir
    --dump --err`, an offline tool.
- **`--bparts`** now also compares hook B's `reg`, `handler` and `vtable` lines (the coordinator's
  "regs, handlers, vtables"; those are the dump's words). At B, `vtable` lines are empty on both
  sides, because klc makes the tables in mono. They are compared at D by `stages.py mono`, and in
  the IR by `build`. The word is there so that a B vtable could never go unseen.
- **keepgoing:** stage-edge/sh4b_kg_standin.kl pends nothing since SH4b3, so keepgoing no longer
  exercised a stand-in. A new probe, stage-edge/sh4b6_kg_standin_d.kl, has the same shapes: named
  like intrinsics, an aggregate, never returning, a value, a vtable slot. Each calls `K`, a
  top-level variable whose value is a closure, which klk's checker leaves pending d
  (`closure_expr`). It gives exit 3 with `check global-d (1), check d (5), reached d (4), lower
  stand-in (1)` on all three targets.
- **The t89 family** (the oracle mutants where klk pended a global SH4b at a dyn-signature call:
  tests_fail_lts_dyn_param_free_kl_i0_t89, tests_fail_lt2u_b08_core08_box_dyn_of_owner_kl_6_d93,
  tests_run_dyn_coerce_kl_11_s204) are equal since SH4b3, with nothing pending. The mutant sample
  no longer draws them, so d93 and s204 were regenerated from their names. t89 is an insertion
  that needs the old sample's random state, so it is written by its shape: a top-level `let k =
  shw(&s);` with `s` unknown, `shw` taking `*const dyn Show`. All three are edge files now
  (edge.py `SH4B6_T89`), equal at the hir form (277 functions the same).
- **Gates** (klk from 194b74c; klk's source is unchanged after it; klc-main-4051083):
  - `stages.py build --exe --bparts --guide`, every job: 6,208 jobs, IR byte-identical 4,009,
    **differ 0, B parts differ 0** (with the new words), klk failed 0. Executables: 3,903
    identical, 0 differ, both fail 37, IR only (--checked) 69. Refused 285, first reason:
    sh5-f8 129, sh5-own 96, sh5-r9 45, check d 9, check global-d 6. **check SH4b, global-SH4b,
    lower sh4b and mono sh4b-dyn: 0.** "klc refuses, klk builds" 787 (SH5's).
    BUILD_FLOOR: 2,102 / 2,141 → 4,009 identical, 285 + 3 refused (the new keepgoing probe's
    three jobs, added after the run read its corpus).
  - `stages.py lower --guide`: 4,311 compared, all byte-identical, 0 differ, 164,619 functions
    lowered, **0 pending**. 1 klc build failure (tests/fail/lib_baremetal.kl, refused as it should
    be, as before).
  - `stages.py mono --guide`: ok 4,458, 0 differ, no pending (D equal 4,334).
  - `stages.py fail`: 4,468 jobs, 0 new, 0 no longer seen, 0 wrong.
  - `fixedpoint.sh --quick --dumps`: holds. keepgoing: 7 runs, 0 wrong. `klc test klk/main.kl`:
    25 passed.
  - No full oracle: check.kl is unchanged.

## 37. SH4-4 as built: klk's memory on its own source, 216 → 110 MiB (2026-12-14)

(Memory in this section is MiB: VmRSS/VmHWM's and `/usr/bin/time`'s KiB over 1024, which is also
what fixedpoint.sh prints as "MB"; the SH4 design's 130/115/90 thresholds are read in it. The
first version said MB: the SH4-4 review's NIT 2.)

Branch `sh4-4` (from sh4-0 01b2b33). The SH4 design's §1.6 and Revision 1 MAJOR 2 (S3): the PC proxy
was 215–222 MiB (§33), past option (A)'s 130 MiB trigger, so (A) before the board run. klc unchanged;
check.kl unchanged (no oracle owed).

- **Measured first** (`KLK_PHASES=1`, new: each phase's end, the clock and VmRSS/VmHWM on stderr;
  ~/.cache/kl-sh44-tmp/rss.sh for the timeline), `klk build --trust --pinned --emit-ll klk/main.kl`,
  x86_64-linux (klausscpu-linux within 1–2 MiB):

  | phase ends | ms | RSS | peak so far |
  |---|---|---|---|
  | read the sources | 0 | 4 MiB | 4 MiB |
  | parse (tokens, AST, sources) | 91 | 61 | 61 |
  | merge, collect | 151 | 67 | 67 |
  | check (the AST still held: ~41 MiB) | 340 | 111 | 111 |
  | bridge (transient +7) | 385 | 78 | 118 |
  | drops, mono | 794 | 79 | 118 |
  | lowering: the functions' text, `funcs` | +400 | 147 | 147 |
  | lowering: the module, `head + funcs` copied whole | +80 | 216 | **216** |
  | written | 1,293 | 54 | 216 |

  So the peak was the IR (`funcs`, ~60 MiB, then a second copy in the module's one `String`), and
  the front end's own peak 111–118 MiB, at the end of checking and in the bridge. Revision 1's
  premise (the front end is the peak) held while 37% of the bodies pended; now the IR is.
- **Lever 1, the IR streamed (lower.kl `lower_ir`, `Ir`; build.kl; pipeline.kl).** The functions'
  text goes to a spill file in ~1 MiB pieces (whole functions) as it is made; the lazy types' scan
  (`Trie.scan`) reads the file back a run of whole lines at a time (a type's name holds no line end,
  so the matches are klc's); `Ir.write_to` writes head, the file's bytes, tail. Where the spill
  goes and how it is cleaned up were reworked after the review (below, "SH4-4's review"): an
  unlinked file of its own name, in `--spill-dir`, else beside `-o FILE`, else `$TMPDIR`, else the
  current directory. `build.link` takes the `Ir` and asks it `uses_double`/`uses_atomics` (scanned
  per piece) instead of searching one string. `klk stage lower` keeps everything in memory
  (`lower`, as before). Peak 216 → 118 MiB.
- **Lever 2, the AST freed after checking** (pipeline.kl, before the handlers' rules and the
  bridge): nothing later reads `Names.tree` (indexing is bounds-checked, so a reader would panic;
  the corpus gates found none). It frees ~41 MiB before the bridge's records stack on it. Peak
  118 → 110 MiB, now the checker's own end (HIR, types and the AST together).
- **Not done (the target is met):** tokens and source copies after parsing (a few MiB: the sources
  are ~3 MiB, held in `Source` and again in `Program.texts`), each function's AST body dropped once
  checked (the arenas are shared lists; the reachable ~41 MiB would come off the 110), narrower ids
  and spans. Option (A)'s aim of ≤ 90 MiB needs the body-dropping one; the margin to the 115 MiB
  ceiling is 5 MiB at x86_64-linux and 3 MiB at klausscpu-linux, so SH4b's expected ~9% would pass
  it: the next lever, if then needed, is that one.

| (PC; same machine, same load) | before (01b2b33) | after |
|---|---|---|
| `klk build --emit-ll` klk/main.kl, x86_64-linux | 1.25 s, 216 MiB | 1.23 s, **110 MiB** |
| the same, klausscpu-linux | 1.22 s, 217 MiB | 1.22 s, **112 MiB** |
| `klk build` (clang -O2 included), x86_64-linux | 34.4 s, 216 MiB | 34.1 s, **111 MiB** (65 MiB held during clang) |
| klk's `--dump-at B/C/D` (fixedpoint.sh) | 117 MiB | 110 MiB |
| klc `build --emit-ll`, for scale | 3.0 s, 436 MiB | |

  Speed: unchanged within noise (the spill's write and read-back on the PC's page cache cost
  nothing measurable); klk to IR is ~2.4× faster than klc and uses a quarter of its memory.
- **Gate (sh4-4, this commit's tree, klc-main-4051083):**
  - `fixedpoint.sh --all`: holds. s2 111/112 MiB at x86_64/klausscpu, s3 the same; comparisons 1–3,
    checked (0 outstanding), -O0, test, dumps all identical.
  - `stages.py build --exe --bparts --every 16`: byte-identical IR 190, differ 0, B parts differ 0,
    refused 31, failed 0; executables identical 185, differ 0 (as 01b2b33's sample).
  - `stages.py lower --every 16`: 222 compared, byte-identical 222.
  - `stages.py test`: 52 the same, differ 0 (the link path through `Ir`, spilled to a temporary
    directory); keepgoing 4 runs, 0 wrong; `klc test klk/main.kl` 25 passed.
  - frames.py: the checking path's frames unchanged (`Ck.expr` … `Ck.stmt`).
  - `-o /dev/null`, `-o -` (identical to klc's IR) and an unwritable `-o` checked by hand; no
    spill left behind.
- **Found for SH4-5:** `klc build --target klausscpu-linux klk/main.kl` fails to link (ld.lld:
  "InputSection too large for range extension thunk", from KlaussCPU's clang), and klk's the same.
  §1.7's step 1 (klk cross-built for the board) needs that fixed in the klausscpu toolchain first;
  the IR at klausscpu-linux is unaffected (comparison 1 holds).

### SH4-4's review and its fixes (2026-12-14)

The built review (~/.cache/kl-sh44-review/review.md): 0 BLOCKER, 1 MAJOR, 2 MINOR, 2 NIT; approve
once MAJOR 1 is answered. It confirmed byte identity over the whole corpus (old klk against new:
exit codes, stderr and IR the same in 5,023 jobs), that nothing reads the freed AST, and the
memory. All five findings are fixed; the spill moved into a module of its own, klk/spill.kl.

- **MAJOR 1, the board's command spilled into RAM.** The planned stage 3 is `-o -` piped into
  `sha256sum`; `-o -` spilled to `$TMPDIR`, else /tmp, which is tmpfs on the board (the runtime's
  linux/initramfs/rcS), and as root `-o /dev/null` made `/dev/null.klk-funcs` on devtmpfs. §37's
  "on the board the SD card" held only for `-o FILE`. **Fixed:** the spill goes, in this order,
  1. to `--spill-dir DIR` (new; in klk's usage text; if it can't be used, klk stops, exit 1);
  2. else beside `-o FILE`, when OUT is, or will be, a regular file;
  3. else to `$TMPDIR` if set;
  4. else to the current directory.

  It never goes beside `-o -`, a device or a directory. The first place where a file can be made
  wins; if none can, klk stops naming each and pointing to `--spill-dir`. **SH4-5's board-run.sh
  must pass `--spill-dir` on the SD card**, e.g. `klk build --trust --emit-ll --target
  klausscpu-linux --spill-dir /data/klk-spill klk/main.kl -o - | sha256sum` (the directory made
  first). Running from a directory on /data with `TMPDIR` unset would also do, but say it
  explicitly. Still in RAM on the board: the link path (`klk build` without `--emit-ll`, `klk
  test`) writes the whole module to `prog.ll` in build.kl's temporary directory (`$TMPDIR`, else
  /tmp, as klc's driver) for clang. That is not stage 3's command, and a linking build there wants
  `TMPDIR=/data/...`.
- **MINOR 1, the spill's fixed name collided.** **Fixed:** the spill is
  `DIR/.klk-spill-PID-XXXXXX`, made by `mkostemps` (O_EXCL, mode 0600, O_CLOEXEC; the six random
  characters are retried on a clash, and its EEXIST after that is an error), so no file but klk's
  own is ever written or removed. The concurrent case needed the output's write too: `write_to`
  wrote the head and then *appended* the functions and the tail, so two runs interleaved
  (198 MB once). Now one descriptor (`os.create`, truncating) writes head, functions and tail in
  order, so two runs writing the same bytes at the same offsets leave one whole module, as klc's
  one write does. New klk/tools/spilltest.sh (`--klk KLK`) reproduces the reviewer's cases: two
  builds at once to one `-o`, 3 rounds, both exit 0 and the output is the reference's; a user's
  `u.ll.klk-funcs` is untouched. 184be92's klk fails both (20 MB and 56 MB outputs, both runs
  exiting 0, in 2 rounds of 3).
- **MINOR 2, a killed klk left its spill.** **Fixed:** the spill is unlinked right after
  `mkostemps`, and klk keeps only the descriptor: `write(2)` at its end, `pread(2)` to read it back
  (C library `extern fn`s in spill.kl, as stacklimit.kl's). Any exit, SIGPIPE, a timeout and
  SIGKILL included, leaves nothing, because the kernel frees the space when the descriptor closes.
  `copy_spill` also checks that it read back as many bytes as were written. **Not covered:**
  - a kill in the microseconds between `mkostemps` and `unlink` leaves one `.klk-spill-PID-XXXXXX`;
  - while klk runs, the unlinked file still takes its space (in a tmpfs, RAM), which is why
    MAJOR 1's location matters.

  spilltest.sh checks `-o - | head` (SIGPIPE) and a SIGKILL while spilling: nothing is left. It
  also checks each location in /proc/PID/fd while klk runs: `--spill-dir`, beside `-o FILE`,
  `$TMPDIR` for `-o -` and `-o /dev/null`, and the current directory.
- **NIT 1, lines over a read block.** **Fixed:** a block with no line end is carried whole into
  the next run (`cut == 0`: appended, `continue`), so a line of any length scans as one text would.
  Checked with a klk built with `SPILL_PIECE` = 64 bytes, so every function is a piece of its own
  and most lines are longer than a block:
  - klk/main.kl's IR is identical to the 1 MiB build's at both targets;
  - `stages.py build --every 16`: 190 identical, 0 differ, 0 failed.
- **NIT 2, units.** §37 says MiB now (the note at its top). Margin re-measured, `/usr/bin/time`,
  `--emit-ll -o FILE`, 2 runs each: x86_64-linux 114,792–114,848 KiB (112.1–112.2 MiB),
  klausscpu-linux 115,636–115,860 KiB (112.9–113.1 MiB). 184be92's klk on the same tree and
  machine: 114,568–114,812 and 115,540–115,780. So the change costs nothing, but the margin under
  115 MiB is ~3 MiB at x86_64 and ~2 MiB at klausscpu: thinner than the 5/3 above, which were a
  quieter machine.

**Gate (this commit's tree, klc-main-4051083):**
- `fixedpoint.sh --all`: holds. s2 112/111 MiB at x86_64/klausscpu, s3 111/112; comparisons 1–3,
  checked (0 outstanding), -O0, test, dumps (B/C/D 111 MiB) all identical.
  `stages.py fixedpoint-selftest`: 6 cases, 0 wrong.
- `stages.py build --exe --bparts --every 16`: byte-identical IR 190, differ 0, B parts differ 0,
  refused 31, failed 0; executables identical 185, differ 0.
- `stages.py test`: 52 the same, differ 0. `keepgoing`: 4 runs, 0 wrong. `klc test klk/main.kl`:
  25 passed.
- klk/main.kl's IR at both targets is identical to 184be92's klk's. The klk built from this
  commit's tree is byte-identical to the gated one.
- klk/tools/spilltest.sh: 13 checks, 0 failed (184be92's klk: 11 of them fail).
- By hand: `-o DIR` gives "can't write DIR: Is a directory"; `-o ro/x.ll` gives "Permission
  denied". An unwritable `$TMPDIR` falls back to the current directory. An unwritable current
  directory with `$TMPDIR` unset and `-o -` is a clear exit 1 pointing to `--spill-dir`. (Before,
  that case used /tmp. Now nothing goes to /tmp unasked.)

### After main 4dd627d: the peak again, and two more levers (2026-12-14)

The fix check approved 313c86c. Main 4dd627d (SH4b3, sh4b4-fix) was then merged in. This section
became §37, after main's §34 (SH4b3) and §35. The conflicts were pipeline.kl (main prints
`warnings` before `--emit-ll`'s IR, kept) and the plan.

- **The freed AST had a reader.** SH4b3's H1 (contexts.kl `ast_marks`, the handlers' rules) reads
  the AST after checking. The merged klk panicked at contexts.kl:745 (index out of bounds): the
  bounds-checked arenas caught it, as §37 said they would. The drop now comes after the handlers'
  rules, just before the bridge.
- **Over the ceiling after the merge.** `/usr/bin/time`, KiB, x86_64 / klausscpu:
  - `--emit-ll`: 119,196 / 119,628 (116.4 / 116.8 MiB);
  - `--dump-at D`: 118,608 / 119,532.

  The fix check had already measured 116,008 for klausscpu's `--dump-at D` before the merge. The
  peak is the end of checking: the whole AST, the HIR and the checker's records, with SH4b3 adding
  ~5 MiB to checking.
- **"Each function's AST body dropped once checked" can't be done as written.**
  - The AST is flat arenas of plain records (`ast.Expr`, `Stmt`, …), shared by every function, and
    they own no heap memory. A body is a range of ids inside the same lists, so there is nothing to
    free per function.
  - It would need per-function arenas in the parser and everything that indexes them. `madvise` of a
    checked body's pages would turn a stale read into silent zeros instead of a panic.
- **The lever taken instead: the AST's largest arena made smaller.**
  - At the end of checking `ast.exprs` is 351,412 × 104 B = 36.5 MB of the AST's ~44 MB (`hir.exprs`
    is 344,113 × 80 B).
  - `ExprKind.For`'s inline payload (label, pattern, `ForIter`, body: 88 B) made every `Expr` 104 B.
    It now has an arena of its own (`Ast.fors`, `ExprKind.For(i64)`: a `ForExpr` id), so `Expr` is
    64 B: −14 MB.
  - 8 sites changed: the parser, `Ast.clone_expr`, dump.kl, merge.kl, and check.kl ×3. `for_loop`
    takes the id and reads the fields itself, so `Ck.expr`'s frame is unchanged.
  - frames.py: the checking path's 12 frames are byte-for-byte the same as the merged klk's.
- **Then `--dump-at` was the peak (~116 MiB at D).** The ~20 MB dump String was copied as it grew.
  `hirio.write_to` now writes the dump to `-o` (or standard output) as it is made, flushing each MiB
  between functions; `--dump-at B/C/D` all use it (pipeline.kl `dump_out`).
  - The bytes are the same: 123 dumps (B/C/D of 40 programs and klk/main.kl) are identical to the
    in-memory writer's.
  - fixedpoint.sh's dumps are identical to klc's.

| (PC, `/usr/bin/time` %M, KiB) | merged, drop moved | after |
|---|---|---|
| `--emit-ll` x86_64-linux | 119,196 | 105,920–106,124 (103.4–103.6 MiB) |
| `--emit-ll` klausscpu-linux | 119,628 | 105,604–105,940 (103.1–103.5 MiB) |
| `--dump-at B / C / D`, x86_64-linux | – / – / 118,608 | 105,952 / 106,052 / 105,968 |
| `--dump-at B / C / D`, klausscpu-linux | – / – / 119,532 | 105,276 / 105,644 / 105,616 |

  Phases (`KLK_PHASES`, MiB): parse 64 → 48, collect 70 → 55, check 119 → 103 (still the peak).
  Freeing the AST after the handlers' rules now gives back 28 MiB. The margin under 115 MiB is
  ~11.5 MiB at both targets.
- **NIT 3 (the fix check): not done, recorded.** Two runs writing *different* modules to one `-o`
  at once can still interleave; klc's single truncating write has the same race. A temporary file
  in the output's directory renamed into place isn't cheap:
  - `mkostemps`'s mode 0600 must become 0666 & ~umask;
  - a rename replaces a symlink, or breaks a hard link, where klc writes through it;
  - devices need the old path;
  - a killed klk would leave the temporary beside the output. The unlink trick can't apply there,
    and O_TMPFILE with `linkat` is Linux-only, with per-arch flags.

  Same-module concurrency, the reviewer's case, is whole (spilltest.sh).

**Gate (2b86a7f's tree; klk 2b86a7f; klc-main-4051083):**
- `fixedpoint.sh --all`: holds. s2 102/104 MiB at x86_64/klausscpu, s3 the same; comparisons 1–3,
  checked (0 allocations outstanding), -O0, test and dumps B/C/D (101–102 MiB) all identical.
  `stages.py fixedpoint-selftest`: 6 cases, 0 wrong.
- `stages.py build --exe --bparts --every 16`: IR 206 and executables 201 identical, 0 differ;
  B parts 0 differ; refused 13, failed 0.
- `stages.py fail`: 4,468 jobs, wrong 0; against the baseline (2,765), 0 new, 0 no longer seen.
- `stages.py test`: 52 the same, 0 differ. `keepgoing --klc`: 4 runs, 0 wrong (the stand-in
  probe's IR is klc's). `klc test klk/main.kl`: 25 passed. spilltest.sh: 13 checks, 0 failed.
- **The full oracle** under the lock, `--coverage-exit`: exit 0. 59,064 comparisons, every form
  equal: tokens 7,977, ast 22,227 (the `for` arena: dump-ast unchanged), modules and merged 5,652,
  sigs and hir 8,778; 0 differ. hir: 919,986 functions the same, 0 differ, 0 pending wrongly,
  138 pending (d). Ratchet: own c 0, own d 59. Message sites: 0 missing.

**After main a79a8d0 (SH4b6, KF4; this section renumbered §37; klc-kf4; no conflict in klk's code,
check.kl untouched, so no oracle owed):** peak `--emit-ll` x86_64 105,140–106,096 KiB, klausscpu
105,892–106,164; `--dump-at D` 106,036 / 106,556 (≤ 104.1 MiB); klk/main.kl's IR is klc's at both
targets. `fixedpoint.sh --quick --dumps`: holds (s2 103/104 MiB, dumps B/C/D 102 MiB, identical).
`build --exe --bparts --every 16`: IR 206 and executables 201 identical, 0 differ, B parts 0.
`fail`: 4,468 jobs, 0 wrong, 0 new. `lower --every 16`: 221 compared, 221 identical. keepgoing
(`--klc`): 7 runs, 0 wrong. spilltest.sh: 0 failed. `klc test klk/main.kl`: 25 passed.

**The second fix check (d1028a0 approved; no new blocker or major):**
- **MINOR 3 (it was there before SH4-4): a failed write to standard output exited 0** (`-o -` and
  `--dump-at`; klc exits 101). `print` goes through stdio and ignores errors, which matters
  because SH4-5's board digests come from `-o - | sha256sum`.

  **Fixed:** every stdout write that is klk's output now goes through `spill.to_stdout`/`out`,
  which flushes stdio (`fflush(NULL)`) and then calls `write(2)` on fd 1, checked. That covers:
  - the IR (`Ir.write_to`/`copy_spill`);
  - the streamed dumps (`hirio.write_to`);
  - `dump-ast`, `dump-hir` and `stage` output;
  - the test report (testrun.kl);
  - the stdout "can't read" errors that mirror klc's.

  A failed write, or EPIPE when SIGPIPE is ignored, is exit 1 with "can't write standard output:
  …". With the default SIGPIPE disposition the signal ends klk (exit 141 in a shell). spilltest.sh
  gained 5 cases, all non-zero as expected:
  - `-o - > /dev/full` (exit 1, "No space left on device");
  - `--dump-at D > /dev/full` (exit 1);
  - `-o - | true` (141);
  - the same with SIGPIPE ignored, for `-o -` and for `--dump-at D` (exit 1, "Broken pipe").

  `dump-hir`, `dump-ast` and `klk test` to /dev/full also exit 1 (checked by hand).
- **NIT 4, recorded, not fixed:** `--keep-going` when mono hits its instance cap exits 70 (klk's
  internal error) instead of 3, and writes no IR. It should report the cap as a pending reason and
  exit 3, as the other stages' pends do.
- **Gate (2125a91, klc-kf4):** spilltest.sh 18 checks, 0 failed; `fixedpoint.sh --quick --dumps`
  holds (comparison 1, dumps B/C/D identical); `stages.py build --every 16`: IR 206 identical,
  0 differ, B parts 0; `test`: 52 the same; keepgoing (`--klc`): 7 runs, 0 wrong; `klc test
  klk/main.kl`: 25 passed.

## 38. SH2d3 as built: the expansion test and hook B's records (2026-12-14)

Branch `sh2d3` from main 8368c7a (1525d1e, a4a1593), then main 4dd627d (integ-sh4) merged
(37c8789) and the refusal gate's baseline (f51d65c). klk only; klc untouched. Scope: the SH2
design's rows 6 and 8, which SH2d deferred (§19.1, §19.3), the `static_edges` hold-out (§33) and
the SH4b3 review's MINOR 1.

- **klk/expand.kl** (new; free functions over `Names`, since check.kl's `Ck` can't take methods
  from another module, §1h 46): generic.rs `params_of`, `call_edges` (with `into`/`try_into` as
  `from`/`try_from`), `expansion` (the error, its closure-by-view help, once per place) and
  traits.rs `trait_edges`, `trait_edges_of`, `operation_edges` (own.rs's walk order) and
  `parts_edges`.
- **check.kl:** `call_edges`/`trait_edges` wrappers and `value_trait_edges` in their own
  `impl Ck` block at the end; one or two calls at each of klc's sites (`generic_fn_call`,
  `generic_fn_value`, `generic_fn_value_known`, `assoc_call`, `method_call`, `trait_call_on`,
  `trait_path_call_with`, `type_trait_call`, `bare_generic_trait_call`, `trait_fn_value`,
  `qualified_value`, `qualified_call`, `op_call`, `try_expr`, `slice_method`, `unzip_call`,
  `iter()`, the `[dyn]` helpers' `helper_call`), and `unsize_edges` in `unsize` (dyn_.rs: each
  slotted method's trait edges when the source type holds a parameter; after the merge, since
  SH4b3 brought `unsize`). Two `Ck` fields: `index_calls` (user_ops.rs's
  user `Index` calls) and `lost_at` (check.rs's, per named function checked).
- **pipeline.kl:** after `linux_library_uses`, `operation_edges` over the checked bodies in
  `ck.funcs` order and `expansion` into the diagnostics, before `contexts` (check.rs's order). The
  bridge's `expansion-error` pend and its `reaches` are gone. The bridge now also fills
  `index_calls`, `proj_stops` (names/traits.rs `proj_stop_texts`, over the program's `Tys`),
  `lost_at`, and runs check.rs's `name_dyn_enums` at hook B (mono.kl's runs after `instantiate`).
- **E3's cap (§26):** with klc's edges, `may_grow` and mono's budget are klc's, so `klk build`
  has no cap; it stays at 20,000 instances only under `--keep-going` past a refusal, where a
  pending function's edges are partial (`mono cap-partial-edges`, was `mono sh2d-expansion`).
- **The SH4b3 review's MINOR 1** (an expansive cycle through a `dyn` coercion that klk built) is
  fixed by `unsize_edges`: klk prints klc's error. It is klk/tools/fail-probes/sh2d3_expansive_dyn.kl,
  the same as klc at all three targets (main's klk builds it, so `stages.py fail` would fail).
- **The refusal gate's baseline** (`stages.py fail --write-baseline`): 51 entries gone, none added
  (2,765 → 2,714): the 17 tests/fail expansion and budget programs (`builds`, `pends` with the cap,
  `stderr` and gtraits_budget_cost's `exit:1/101`) now print klc's errors.
- **Tools:** fixedpoint.sh `--dumps` compares `static_edges` (only klc's tail is held out);
  stages.py `dump_cut` no longer strips it; `DUMP_KNOWN` is empty; bparts compares
  `static_edges`, `may_grow`, `index_calls`, `proj_stops` and `lost_at` too.
- **Rows 6 and 8, item by item:** `linux_library_uses`: SH4b5c's, nothing left. `operation_edges`,
  `generic::expansion`: here. `lazy`, `main_wrapper`, `test_wrapper`, `tests`, the handlers,
  `contexts`: the SH3e bridge's and SH4b5's already. `name_dyn_enums` at hook B and the hook-B
  `Program` fields (`index_calls`, `proj_stops`, `lost_at`, `static_edges`, `may_grow`): here.
  **Tables in id order** (decided by Claude, for Graham to review): no new hirform comparison;
  the raw B dump is the program's tables by id, and `stages.py dumps` and fixedpoint.sh compare
  it byte for byte (below).
- **Results before the merge (1525d1e; klc-main-4051083):**
  - `static_edges` and `may_grow` at B, every corpus program both dump at x86_64-linux: 1,850 the
    same, 0 differ (main: 466 differ in a 1-in-4 sample); klk/main.kl's 3,534 edges are klc's.
  - `stages.py dumps --every 1`: B 1,826 the same, **0 differ** (main 1,798 and 28: `proj_stops`
    15, `index_calls` 12, `lost_at` 4); C (1 in 2) 536 the same, 0 differ; D (1 in 2) 508 the
    same, 1 differ: tests/run/lt2_c14_user_sum.kl's `admitted`/`own_instances`/`last_call_id`
    (mono's call id for a user iterator's `next` in a `for`), the same with main's klk: mono's,
    not this step's.
  - `fixedpoint.sh --quick --dumps`: holds; dumps B, C and D identical with `static_edges`.
  - The 14 tests/fail recursion and budget programs: klk's exit and stderr are klc's (main:
    gtraits_budget_cost exited 101 out of memory, gtraits_budget built with a cap pend).
  - `stages.py build --every 16 --bparts --exe`: 190 IR identical, 0 differ, B parts 0 differ,
    185 executables identical. `stages.py keepgoing`: 4 runs, 0 wrong. `klc test klk/main.kl`:
    25 passed.
  - frames.py against main's klk: of PATH's functions only `index` grew (1,240 → 1,256);
    `op_call` 408 → 456, `try_expr` 4,072 → 4,088 and `trait_call_on` 3,192 → 3,176 (it shrank;
    this line first had the numbers reversed: the built review's NIT 1). `try_expr`,
    `qualified_expr` (1,720 → 1,768) and `assoc_call` (1,608 → 1,624) are on a recursive checking
    path too (`x???`, `A.f(A.f(...))`), which PATH left out; they are in it since the review.
- **The gate on the merged head (37c8789; klk built from it; klc-main-4051083):**
  - Full oracle `--coverage-exit` under the lock (the rest of klk unchanged; **no evidence for
    the edges**: see the review's MINOR 3 below): exit 0. 59,064 comparisons, every form equal
    but the 11 recorded AST-printer entries. hir 919,986 functions the same, 0 differ, 0 pending
    wrongly (138 pending d). sigs 910,689 functions, 0 pending. The ratchet holds: c 0, d 59, the
    baseline's (0 new c, 0 inputs with more d). The coverage of every message site is complete.
  - `static_edges` and `may_grow` at B: 1,991 programs the same, 0 differ (the `dyn` programs
    SH4b3 brought included).
  - `stages.py dumps --every 1`: B 1,966 the same, **0 differ**, 25 klc refuses by the hook, 682
    not both dumped. C (1 in 2): 573 the same, 0 differ. D (1 in 2): 545 the same, 1 differ,
    klk/tools/stage-edge/sh3e2_assoc_fnref_view.kl's `own_instances`, which main's klk shares
    (mono's, as lt2_c14_user_sum's above).
  - `fixedpoint.sh --quick --dumps`: holds; s2 identical at both targets; dumps B, C and D
    identical with `static_edges` compared.
  - `stages.py fail`: 4,468 jobs, the same 1,754, wrong 0; baseline 0 new, 51 gone (above).
  - `stages.py build --every 16 --bparts --exe`: 206 IR identical, 0 differ, B parts (now with
    the edges and the three records) 0 differ, 201 executables identical.
  - `stages.py keepgoing`: 4 runs, 0 wrong. `klc test klk/main.kl`: 25 passed.
  - frames.py against main's klk (integ-sh4's): PATH's functions equal but `index`
    1,240 → 1,256 (its user-`Index` record).
- **Decisions (decided by Claude, for Graham to review):**
  - the edges are recorded by free functions in a new module (expand.kl) behind thin `Ck`
    wrappers, so check.kl's existing functions gain one or two calls each;
  - a pending function's edges stay as far as it got (klc has no pending), so they are a subset
    of klc's: `expansion` can only report a cycle klc reports too; the program is refused for the
    pend anyway. (The built review's NIT 2: a built-in closure checked after one the walk marks
    unsure is set pending, `func = None, pend = "d"` (check.kl, the closures' walk), though it was
    checked: its call and trait edges stay, but its body isn't in `bodies`, so `operation_edges`
    misses its operation edges. Harmless for the same reason: the program pends ("check d") and
    is refused, and under `--keep-going` the 20,000 cap applies.)
  - E3's cap stays under `--keep-going` past a refusal (partial edges can hide a growing cycle
    from the budget), renamed `cap-partial-edges`;
  - tables in id order: covered by the raw dumps' byte comparison (above), no hirform change;
  - the two D differences are mono's call ids and own instances, present with main's klk: noted,
    not fixed here.

### SH2d3's built review and its fixes (2026-12-14)

The review (APPROVE; 0 BLOCKER, 0 MAJOR, 3 MINOR, 3 NIT) ran 17 mutants of the edge sites
against the repo's gates. The fixes are on sh2d3, after the merge of main 23b90b0 (this section
was §36 before it).

- **MINOR 1: six edge sites had no gate** (M01 `qualified_call`, M07 `qualified_value`, M08
  `?`'s `call_edges`, M12 `parts_edges`, M15 the once-per-span dedup survived every gate; M02,
  M09, M10, M13 and M16 showed only in the dumps' text). A dropped site that feeds `may_grow`
  is a fail-open: mono loops to the 600 s timeout. **Fixed:** the reviewer's 29 klc-refused
  probes are fail-probes (klk/tools/fail-probes/sh2d3r_*.kl: p01–p27, f_*), which `stages.py
  fail` compares at the three targets; a06 is tests/run/sh2d3_try_into_generic.kl (klc builds
  it, `// out: true`), so dumps B pins `?`'s edges. The mutants rebuilt from this head (scratch
  worktree, klc-sh2d3) against the repo gates: every one is killed now.
  `stages.py fail` on the probes: M01 (f_qualified: klk timed out at 600 s, wrong 3; p05: 3
  new), M02 (p03/p03b/p03c/p04: 12 new), M07 (f_qvalue: timed out, wrong 3), M09 (f_extend: 3
  new), M11 (39 new), M12 (p27: 3 new), M13 (f_unzip: 3 new), M15 (p25: 3 new). The strict
  `stages.py dumps --at B --every 1`: M02 (4 programs), M08 (sh2d3_try_into_generic: `?`'s
  edges; no refusal changes, as the reviewer found), M09 (1), M10 (31), M11 (1,959), M13 (2) and
  M16 (15) exit 1. (M10 and M16 change no refusal: the dumps are their gate.) The flooding
  mutants cost the fail gate its 600 s per-job timeout; they fail it all the same.
- **MINOR 2: `stages.py dumps` exited 0 on a difference.** **Fixed:** it exits 1 on a NEW
  record or a timeout. DUMP_KNOWN (every program) stays empty; DUMP_KNOWN_AT holds the two
  known D differences by program (lt2_c14_user_sum's mono call ids, sh3e2_assoc_fnref_view's
  own instances, both main's klk's too), so the strict gate passes at B, C and D.
- **MINOR 3: the oracle can't see the edges, and the dumps didn't carry `undecided`.** The
  oracle's hir form holds no edges and `dump-hir` doesn't run `operation_edges`/`expansion`,
  so the full oracle is no evidence for this step (corrected above). **Fixed:** the raw dumps'
  `static_edges` are `(from, to, growing, undecided)` in klc's (dump_hir.rs, hidden: only
  `dump-hir --raw` prints it; no IR or diagnostics change) and in klk's (hirio.kl writes and
  reads it; `GrowEdge.undecided`). The edges' gate is `stages.py dumps --at B` (strict) plus
  `stages.py fail` with the probes; the oracle covers the rest of klk. M11 (every bare-parameter
  edge decided), which left dumps B at 0 differ, now fails it on 1,959 programs.
- **NIT 1: frames.py's PATH** left out recursive frames that grew. **Fixed:** `qualified_expr`,
  `assoc_call` and `try_expr` are in PATH (`A.f(A.f(...))`, `<T as Tr>.f(...)`, `x???`);
  `qualified_call` is inlined into `qualified_expr` (no frame of its own); `op_call` runs after
  its operands are checked, so it's not on the path. The `trait_call_on` numbers above were
  reversed: against 4dd627d it is 3,192 → 3,176.
- **NIT 2: a checked closure the walk marks unsure loses its operation edges.** Recorded in
  Decision 2 (above): harmless, the program pends and is refused.
- **NIT 3: klc's own non-termination is unchanged; klk tracks it.** The reviewer's stress
  program (a chain of K generic functions, each making two instances of the next, closed by an
  undecided edge: klc's documented 2^K uncounted first pass): K=17, klc 89.8 s / 880 MB, klk
  27.3 s / 678 MB, the same error; K=19, both time out at 120 s (klc 619 MB, klk 387 MB). No
  input was found where klk loops or runs out of memory and klc stops. Recorded for E3.
- **The gate (the head with these fixes; klk built from it with klc-sh2d3, which is main's
  klc-kf4 plus the hidden `undecided`):**
  - klc: the release suite through the cargo slot: 406 unit and 15,925 suite tests passed; cmp.py (klc-kf4 against
    klc-sh2d3, main's tree, 3,053 programs, 18,114 builds): IR differs 0, diagnostics differ 0,
    run output differs 11, the 11 of KF4's own cmp.py run (tests/checked/paths.kl's timing,
    tests/lsp/escape_fixes.kl and nine guide programs that call C and don't link alone).
  - Full oracle `--coverage-exit` under the lock: exit 0. 59,363 comparisons, every form equal
    but the 11 recorded AST-printer entries; hir 926,625 functions the same, 0 differ, 0 pending
    wrongly (173 pending d); sigs 917,414 functions, 0 pending; the ratchet holds (c 0, d 59);
    every message site covered.
  - `stages.py dumps --every 1` (strict): B 1,967 the same, 0 differ (exit 0); C 1,151 the
    same, 0 differ (exit 0); D 1,091 the same, the 2 known (exit 0).
  - `stages.py fail`: 4,558 jobs, the same 1,844, wrong 0; against the baseline 0 new, 0 gone
    (the 29 probes all print klc's error at every target).
  - `fixedpoint.sh --quick --dumps`: holds; s2 identical at both targets; dumps B, C and D
    identical (`static_edges` with `undecided`).
  - `stages.py build --every 16 --bparts --exe`: 208 IR identical, 0 differ, B parts 0 differ,
    205 executables identical. `stages.py keepgoing --klc`: 7 runs, 0 wrong. `klc test
    klk/main.kl`: 25 passed. klk's peak on `build --trust --emit-ll` of klk/main.kl: 106,200 KiB
    (x86_64-linux), 107,708 KiB (klausscpu-linux).
  - frames.py: the recursive path (PATH, now with `qualified_expr` 1,768, `assoc_call` 1,624 and
    `try_expr` 4,088) unchanged by the fixes.

## 39. SH5b-1 as built: J's and V-a's checks (2026-12-14)

Branch `sh5b1` from main d9feff5 (3cb09d2, ae86bf1, 9b220b4), main 72d4d4e (SH2d3) merged
(6fdcc44), the refusal gate's baseline (87215dd). klk only; klc untouched. Scope: the A → B half
of the SH5 design's SH5b row (~/.cache/kl-sh5-tmp/sh5-design.md §4, Revision 1's R4 and check
change 1): klc's src/check/callonly.rs and src/check/viewparams.rs, the obligations recorded in
check.kl, and mono's two readers of the verdicts. The loans' TH part of SH5b is not in it.

- **The records (check.kl, names.kl, traits.kl; ≈ 150 lines, the one SH5 edit to check.kl):**
  `Names.obligations` (callonly.rs `Obligation`) and `Names.view_obligations` (viewparams.rs
  `ViewObligation`) replace SH2c2c's `would_oblige` flag. The pushes are klc's: `pending_arg`,
  `view_pending` (with `implicit_targs`/`implicit_note` from `implicit_call_ok`; none for a
  function value, `fn_value_of`, klc's `fn_value_targs`), `view_pending_j`, `rule_use` (also from
  traits.kl, an associated type's value), `collect_obligation` on every `collect` (none in a rule
  template, `rule_template`), and closures.rs's rollback (`closure_ret_probe` truncates
  `obligations` only, as klc). types.kl gains `rule_v`/`rule_e` (viewparams.rs `rule_parts`).
- **klk/callonly.kl (1,340 lines):** `analyse` (rules 1 and 2, the call-only and result-only
  verdicts over the bodies and their closures), `impls_keep`, `check_obligations` with
  `closure_helps` (no quick fixes: klk's `Diag` has none), `adapter_fn`, `written_after`.
- **klk/viewparams.kl (2,180 lines):** the `Model` (`impl_fns`, `owner_impls`, J's call-only
  pairs), the carrier classes, rules 1' and 2' (the walk), the judges (functions, `impl`s, owners,
  traits, E's rule functions), the greatest fixpoint, `met`/`why` and their conjunctions
  (`decl_any`, `override_params`, `self_any`, `tparam_any`, `head_impl`), `check_views` with its
  two diagnostics, the mixed rule (`mixed_in`) and `rule_instance_why`.
- **The verdicts on `Program`:** `Reason`, `Verdicts` and `ViewVerdicts` live in hir.kl (callonly.kl
  and viewparams.kl import hir.kl, so `Program` can't name theirs), and `Program.verdicts` /
  `view_verdicts` carry them to mono, as klc's `Program` does. The raw dumps leave them out, as
  klc's do (dump_hir.rs: SH5's records).
- **pipeline.kl `checked_parts`:** check.rs 406–428 in klc's order, right after the checker and
  before `linux_library_uses`: `analyse`, `impls_keep`, `check_views`, `check_obligations` (with
  V-a's rescued obligations and its reasons), then, when no error, the mixed rule on every
  non-generic checked function. The bridge's `sh5-obligations` refusal is gone.
- **mono.kl:** the mixed rule on the instances right after `instantiate` (mono.rs 212–222, the
  instance's shown name in the note), and `rule_instance_why` at the lang-trait call (mono_traits.rs
  225–236) with `at_program_call`/`in_library`; `Program.texts_lib` (filled by the pipeline from
  the modules' `builtin`) stands for klc's comparison of a text with its embedded library files.
- **Not ported, none of them refuses:** the language server's verdict lines (`closures_written`,
  `verdicts`, the hover), viewparams.rs's test hook `FORCE`, the quick fixes and `stmt_lo` (fix
  only), mono's debug `recheck`. mono.rs's `unaccounted` (786) reads the verdicts and is SH5e's.
- **Frames:** the two walks' `w_special` is called through the walk's own field (outlined), so a
  level of the walks costs `w_expr` (232 and 216 bytes) plus `w_special` (1,160 and 856); PATH's
  functions are unchanged. `Program` grew (two maps, an option and a list), so the frames that hold
  one by value did: `run_cmd` 113,944 → 118,856, `bridge` 72,344 → 74,920, `mono.run`
  33,272 → 35,080; `resolve_trait_call` (once per call, not recursive) 1,048 → 1,560.
- **Decisions (decided by Claude, for Graham to review):**
  1. **No pass with a pending function:** `checked_parts` does nothing when any checked function
     (closures included) pends. The program is refused anyway (exit 3), and a missing body could
     make a verdict, and so an error, klc doesn't.
  2. **`stmt_lo` isn't recorded** (it places klc's quick fix only); `ViewObligation` has no field
     for it.
  3. **`Model.owner_impls`' inherent `impl`s in a fixed order** (first seen over the functions);
     klc's map order is a `HashMap`'s. Only the first reason found can depend on it.
  4. **`closure_helps` with `all_written`:** viewparams.rs passes a predicate that is always true
     (no `let`-copy help); klk's flag says the same.
  5. **Size:** 3,950 lines against main (callonly.kl 1,340, viewparams.kl 2,180, the rest in
     check.kl, names.kl, hir.kl, mono.kl, pipeline.kl), past the ~2,500 the brief set for a report;
     the port is klc's code one for one, so it went on to the gate in one step.
- **The gate (6fdcc44 + the baseline; klk built with klc-sh2d3-56a5acc):**
  - `stages.py fail` (all of tests/fail and the probes): 4,558 jobs, the same 1,988, wrong 0;
    against the baseline 0 new, 144 gone (48 programs × 3 targets: closures_*, collect_*,
    dyn_callonly, dyn_generic*, op_views, vareview_*, viewadapters_*, viewparams_*), so the
    baseline is rewritten, 2,714 → 2,570. What stays of these programs is the borrow check's.
  - `fixedpoint.sh --quick --dumps`: holds; s2 identical at both targets; dumps B, C and D
    identical. klk on klk/main.kl: 107 MB (x86_64-linux), 108 MB (klausscpu-linux).
  - `stages.py build --every 16 --bparts --exe`: 208 IR identical, 0 differ, B parts 0 differ,
    205 executables identical. `stages.py keepgoing --klc`: 7 runs, 0 wrong. `klc test
    klk/main.kl`: 25 passed.
  - `stages.py build --every 1` (no false refusal by the mixed rule): 5,082 programs × targets,
    3,247 IR identical, 0 differ, B parts 0 differ, klk failed 0; klk refused 276 (first reasons
    sh5-f8 126, sh5-own 90, sh5-r9 42, check d 9, global-d 9: none of this step's); klc refuses
    and klk builds 637, all in tests/fail (the borrow check's).
  - Full oracle `--coverage-exit` under the lock (6fdcc44's klk): exit 0. 59,363 comparisons,
    every form equal but the 11 recorded AST-printer entries; hir 926,625 functions the same, 0
    differ, 0 pending wrongly (173 pending d); sigs 917,414 functions, 0 pending; the ratchet holds
    (c 0, d 59); every message site covered. The views form waits for SH5a0.
- **KF6 and the review's fixes (head f417f12; klk built with klc-kf6, ~/.cache/kl-sh5b1-tmp/klc-kf6
  from 01eef7e; klk-m2 is built from 5838458, whose klk sources equal f417f12's: only
  SELF_HOSTING_PLAN differs):**
  - **KF6** (OPEN_ITEMS "Fixed during self-hosting (KF6)"): klc's viewparams.rs `Model::new` visits
    the inherent `impl`s in first-seen order (Decision 3's order, now klk's and klc's).
  - **klc's release suite** (KF6's klc): 406 unit and 15,929 suite tests passed, 0 failed.
  - **cmp.py** (klc-sh2d3-56a5acc against klc-kf6): 3,057 programs, 18,126 builds, 18,125 identical;
    the one difference is the new tests/fail/viewparams_inherent_order.kl (main's klc names any of
    its three `impl`s; KF6's the first). IR 0 differ, 0 newly refused; run output the usual 11
    (paths.kl, escape_fixes and 9 C-linking guide programs). No other program's diagnostic changed.
  - **`stages.py fail`** (full): 4,570 jobs, the same 2,000, wrong 0; against the baseline (2,570)
    0 new, 0 gone.
  - **`stages.py build --every 16 --bparts --exe`** (klc-kf6, klk-m2): 318 programs × targets,
    byte-identical IR 206, differ 0, B parts differ 0, klk failed 0, timed out 0; klk refused 16
    (bridge sh5-f8 7, drops sh5-own 6, check sh5b-skipped 2, global-d 2, d 2, drops sh5-r9 1; some
    programs count under more than one); klc refuses and klk builds 37 (all tests/fail); executables
    identical 203, differ 0, klk failed 0, klc failed 0.
  - **`fixedpoint.sh --quick --dumps`** (klc-kf6): holds; s2 identical at both targets, dumps B, C
    and D identical.
  - **`stages.py keepgoing`**: 7 runs, 0 wrong. **`klc test klk/main.kl`**: 25 passed.
  - **frames.py** (klk-m2): J's and V-a's walks tracked: callonly `w_expr` 216 and `w_special` 856,
    viewparams `w_expr` 232 and `w_special` 1,160; check.kl's `try_expr` 4,088, `qualified_expr`
    1,768, `assoc_call` 1,624.
  - **stack** (stackmin, 8 MB soft limit): gchain6000 10,877 KB, gchain16384 29,368 KB, chain6000
    8,445 KB, all pass; unchanged from the review's.
  - **The review's NITs 1 and 2** (the fork's; recorded, no code change, both equivalent to klc):
    NIT 1: `stmt_lo` isn't recorded (Decision 2); it only feeds `closure_helps`' `.fix(...)`, and
    diag.rs `render()` never prints fixes. NIT 2: names.kl `rule_uses` `return`s from the whole hit
    loop where klc's per-hit `rule_use` returns for that hit (the conditions don't depend on the
    hit); check.kl `targs_ok` tests `slice_str` before the records (an SH2 order), and a `str` is
    never closure-held.

## 40. SH4-5 as built: the fixed point on the board (2026-12-14)

Branch `sh4-5` from main 4dd627d, with main a79a8d0 (KF4), 23b90b0 (SH4-4) and d9feff5 merged in.
This is the SH4 design's §1.7 and the SH4-5 row. **klk built by klk for klausscpu-linux runs on the
board's Linux and builds klk/main.kl to the PC's IR, byte for byte, at both targets.**

- **Tools.** Decided by Claude, for Graham to review: the design put packing in fixedpoint.sh
  `--board-pack`; it is in board-run.sh instead.
  - **klk/tools/board-run.sh (bash, PC side).**
    - KLK1 writes the stage-2 IR at both targets, and its sha256 are the expected digests. Unless
      `--klk-kc` is given, KLK1 also builds klk-kc.
    - It packs klk-kc, klk/*.kl, lib/, runtime/klrt.c, the digests and the stack inputs (`stackmin.sh
      --gen` and stage-edge's match510, nmatch509, nmatch_blocks509, chain6000, deep6000) with the
      PC's table, about 11 MB.
    - It copies the pack to /data/klk-run and runs stage 3 at each target, one ssh session per
      target, then the stack table, four inputs a session.
    - At the end it fetches the board's progress.log and removes /data/klk-run.
    - Every session holds both board locks (`flock -w`, BOARD_LOCK_WAIT, default 3 hours; 30
      minutes was too short while another session's kits ran). `--spill` passes klk-kc
      `--spill-dir` on /data. Nothing else on the board is written.
  - **klk/tools/board-stage3.sh (POSIX sh, busybox, board side).**
    - `stage3 T` runs under `ulimit -S -s 8192` and GNU time `-v`. It prints one line: the digest
      against the PC's, the wall time, the peak RSS, and swap in use (starting, and the peak sampled
      every 2 s; the board's /proc/vmstat has no `pswpin`).
    - `stack FILE...` runs each input at the default, at 1.15 × the PC's least stack (soft and hard)
      and at 0.85 ×, with `ulimit -c 0`.
    - The board has no `timeout`, so a sh watchdog stands in for it. Its first version left an
      orphaned `sleep` holding the session's stdout, and each stack session then lasted until that
      sleep ended. That is fixed, and the lingering sleeps were removed from the board.
- **Stage 2 on the PC** (`klc-kf4`, KF4's `-ffunction-sections`; no wrapper needed since KF4): klk1
  built klk-kc for klausscpu-linux, and it is byte-identical to klc's klk-kc (6,360,964 bytes).
- **Stage 3 on the board** (klk-kc from main 23b90b0 + this branch, `--spill-dir` on /data, the
  board's Linux 7.3.3 at 100 MHz, 121 MiB of RAM, 256 MiB of swap on the SD card):

  | target | digest (= the PC's s2) | board wall | board peak RSS | swap in use, start → peak | PC (klk1) |
  |---|---|---|---|---|---|
  | klausscpu-linux | b521731b…74ee, **identical** | 10 min 41 s | 84.7 MiB | 12.3 → 51.0 MiB | 1.45 s, 103 MiB |
  | x86_64-linux | 5c28090d…c321, **identical** | 10 min 42 s | 84.7 MiB | 12.4 → 56.2 MiB | 2.42 s, 103 MiB |

  Both are within the design's targets: under 30 minutes, and peak RSS ≤ 100 MB. The PC was loaded
  (load ~20). An earlier run, before SH4-4 (main 4dd627d's klk, no spill dir), was also identical
  at klausscpu-linux: 10 min 05 s and 89.9 MiB peak RSS (capped by RAM), with ~127 MiB more swap.
  So SH4-4 cut swap, not time.
- **The stack table on the board** (klk-kc, the same klk as the PC's klk1; least = stackmin.sh's
  on the PC, KB):

  | input | PC least | board: default (8 MB soft) | at 1.15 × | at 0.85 × |
  |---|---|---|---|---|
  | binop505 / block505 / call505 | 1,919 / 1,727 / 3,391 | pass (1–2 s) | pass | dies (SIGSEGV) |
  | elseif505 / ifexpr505 / match505 | 2,239 / 2,367 / 2,303 | pass (3–4 s) | pass | dies |
  | not505 / paren505 / unary505 / type505 | 1,791 / 1,727 / 1,791 / 2,239 | pass (2 s; type505 126 s) | pass | dies |
  | match510 / nmatch509 / nmatch_blocks509 | 2,303 / 2,303 / 3,839 | pass (5–10 s) | pass | dies |
  | chain 1,000 / 2,000 / 4,000 / 6,000 | 1,599 / 2,943 / 5,758 / 8,445 | pass (5–19 s) | pass | dies |
  | `+` 1,000 / 2,000 / 4,000 | 1,599 / 2,943 / 5,630 | pass (2–22 s) | pass | dies |
  | deep6000 | 8,254 | pass (71 s) | pass | dies (after 64 s) |

  Every input passes at the default and at 1.15 ×, and dies at 0.85 ×. So the board's least stack
  is within ±15% of the PC's for every input, as §1.5's frame comparison predicted (±10%).
  chain6000 and deep6000 need more than 8 MB and pass at the default only through S1's re-exec
  (klk raises its own soft limit). The 16,384 inputs were not run on the board; the PC's table
  covers them.
- **Not run:** `klk-kc test` on the board (optional in §1.7; it needs the board's clang), and
  linking stage 3 on the board (S2: the PC links).
- Logs (PC): ~/.cache/kl-sh45-tmp/run4 (stage 3), run5 (the stack table), run1 (before SH4-4).

## 41. SH5a0 as built: SH5's oracle (2026-12-14)

SH5's first step (SH5's design ~/.cache/kl-sh5-tmp/sh5-design.md §2, §4's SH5a0 row and Revision 1;
its review sh5-design-review.md). Branch `sh5a0` from sh2d3 3d8ac58. klc changes only in a hidden dump;
klk gains `klk check`, `klk stage own` and `klk build --dump-at X --sh5`, none of which judges anything
yet; the harness is klk/tools/sh5.py, whose forms are stages.py's `own`, `views` and `verdict`.

### 41.1 klc: `klc dump-hir --raw --at B|C|D --sh5` (hidden)

src/dump_hir/sh5.rs (≈ 650 lines) and one-line hooks: check.rs (the pass ranges between hooks A and D),
borrow.rs (`classes`, each graph, `fn-diags`, `final`, the `borrow`, `held_value_gates` and
`view_items` ranges, the labels `classes`/`pass1`/`pass2`/`flow`), own.rs (`own-diags`), lt2u.rs
(`fill_call_regions`' `inst-regions`) and mono.rs (`recursive_views_inst`, `backstop`, `unaccounted`,
`check_instances`, `mixed_inst`). Without `--sh5` every hook returns at once and the dumps are
byte-identical (§41.4). The section comes after the builder's `inputs` lines and before
`diagnostics`, in every raw dump (B, C, D) with the flag:

- `sh5-a diagnostics N`; the records at A (`obligation`, `view-obligation`, as pushed) and at B
  (`verdicts call_only|result_only`, `view_verdicts`, `lt_leaves`, `t_outlives`, sorted);
- `pass LABEL FROM TO` for every pass after hook A, each when it ends (`TO` `-`: open, `late`);
- at B the lines between hooks B and C, at C those between C and D: `classes [...]`, each graph
  (`cfg #K F<id> at LABEL xpart [..] flowing [..]`, `b N succ [..]`, one `ev` line per event with
  every field, the `Cfg`'s every field, `end-cfg`; a graph built again identical is one line, `... same`),
  `fn-diags F<id> N` (check_one's list before the dedup, each diagnostic with its `site`),
  `own-diags F<id> N`, `final xpart [..] flowing [..]`, `inst-regions F<g> [TARGS] REGIONS`;
- at D `inst-region` (all of `inst_regions`) and `own_instances`;
- `site I FILE:LINE` for each diagnostic of the list; `end-sh5`.

`KLC_SH5_TIMES` (only with `--sh5`) prints each hook's time on stderr (R6's measurement).

### 41.2 klk

- `klk check [--target T] [--mmio M] [--libdir DIR] [--pinned] [--lib] [--test] FILE`: the front end,
  the checker and the A → B passes klk has (`linux`, `expansion`, `contexts`), shared with
  `klk build` (pipeline.kl `front`). Exit 1 when klk found an error (rendered as klc renders it), else 3,
  "not judged". It never exits 0. `--diag-keys` (hidden) prints R3's skip tests on klk's data
  (`callonly`: `!would_oblige && !closures_written`, viewparams.rs's predicate ported; `r9_walk`:
  no `closure_structs`; `f8walk`: `!f8`; `lt2x`: the builder's gate is off, i.e. no boxed view,
  no region with an object, no `str_collect`, no str-holder local, and no `w_calls`), the pending
  reasons, the diagnostics with their keys (pass, `-`, span, kind) and the verdict.
- `klk stage own --from-dump B`: reads klc's dump at B (hirio keeps the section in the tail) and
  pends every function with a body on the graph, `pending F<id> sh5-a1` (exit 3).
- `klk build --trust --dump-at X --sh5`: klk's section first on stdout: its count at A, the ranges of
  `linux`, `expansion` and `contexts`, and every other record and pass pending on its group.
- `KLK_CHECK_PASSES` and the marks: `front` (pipeline.kl) counts the diagnostics after the checker,
  `linux_library_uses`, `expansion` and `contexts`; `klk build` and `klk check` share it, with the
  runtime's text read by `runtime_text`.

### 41.3 The harness (klk/tools/sh5.py, stages.py `own|views|verdict`)

- `sh5.py snapshot`: the probe corpus, ~/.cache/kl-sh5-corpus/probes/DIGEST/ (sha256, 16 hex digits),
  49,065 listed, 36,914 distinct, 82 with modules beside them (299 MB); the digest list is
  klk/tools/sh5-corpus.lst.
- `sh5.py cache --klc K --commit C [--twice]`: klc's side (R6), ~/.cache/kl-sh5-corpus/klc-C/:
  B always, C and D where reached, zstd, keyed by the input's digest and options; index.tsv.
- `sh5.py nosh5 --old K --new K`: the dumps unchanged.
- `sh5.py sites`: klk/tools/sh5-sites.txt, the site → group table (NIT 4: klc's file and
  function, the message's head).
- The forms: `own` (klk's `stage own` per function: pending checked against klc's tags), `views`
  (klk's section against klc's: count at A, ranges, records pending by group), `verdict` (`klk check
  --diag-keys`: R1's per-diagnostic classes, the program classes, R3's skip tests checked on
  klc's dump, the ranges and sites checked). Exit 4 on UNSOUND, 1 on a harness failure.

### 41.4 Gates

All on the head with klc ~/.cache/kl-sh5a0-tmp/klc-sh5a0-1e83198 (the klc of 1e83198; later commits
change klk and the harness only) and klk built from the head.

| gate | result |
|---|---|
| cmp.py against klc-main-4051083 | 3,052 programs, 18,105 builds: IR differs 0, diagnostics differ 0, refused by the new 0; run output differs 11, the same 11 as KF3's cmp (paths.kl's timing, escape_fixes.kl, 9 guide extracts of chapter 16 whose C isn't linked) |
| klc's release suite | 406 unit tests and 15,913 suite cases, 0 failed (heavy load: the lsp fuzz tests took 78 min) |
| dumps without `--sh5` (`sh5.py nosh5`, the repo and 1 probe in 20) | 6,922 jobs × B, C, D: 0 differ |
| `--sh5` deterministic (`sh5.py cache --twice`) | the repo's 6,208 jobs, and earlier a 1-in-40 sample of the corpus (1,079 jobs), each dumped twice: byte-identical |
| the cache (klc-1e83198) | 43,119 jobs (B only 24,959; B and C 332; B, C and D 17,827; none 1: klc panics, below), 18.34 GB raw, 2.80 GB zstd; klc's B dumps took 5,508 s in all |
| R6's time (klk/main.kl, heavy load) | B → C with `--sh5` 2.5–3.3 s; the whole dump 4.67 s without the flag, 6.07 s with; the B dump 44 MB, 3,802 graphs |
| `sh5.py sites` | 222 sites (base 102, lt1p 27, lt2u 26, lt2x 20, lt1 12, lt1x 8, j 7, vb 6, va 6, th 4, lt2 3, lt2w 1), all `new`; 51,357 diagnostics of SH5's passes |
| `stages.py own` | 43,116 jobs: 38,622 programs, 2,505,041 functions pending `a1`, 4,494 not reaching B; 0 failures |
| `stages.py views` | 43,064 programs (48 `--test` skipped, 3 unread, 1 bare-metal `--lib`): every record and SH5 pass pending on its group; `linux` and `expansion` equal everywhere; `contexts` 5 differ and the count at A 7 differ, the klk divergences below |
| `stages.py verdict` | 43,116 jobs: UNSOUND 0; 8,890 diagnostics equal, 4 text-differ (in sh5-known.txt), 25 missing in klk while klk pends (below); pending by group: base 28,531, th 17,883, lt1 2,698, lt2x 552, sh3 489, lt1p 447, va 435, j 295, lt2u 262, vb 112, lt2 106, lt1x 30, lt2w 6; programs: refused by both 4,309, not judged 38,804 (17,824 klc accepts), unread by both 3; R3's skip tests hold in callonly 32,472, f8walk 41,777, lt2x 40,993, r9_walk 42,446 jobs, each checked on klc's dump with no failure |
| `klc test klk/main.kl` | 25 passed |
| `fixedpoint.sh --quick --dumps` | holds: s2 == klc on both targets; dumps B, C, D identical |
| `stages.py fail` | 4,471 jobs, wrong 0; against the baseline 0 new, 0 no longer seen |

**Found on the way** (none is SH5's; each is listed by the forms, none excused):

- *klc panics* on kl-vb-built-review/verify2/p/r/r5.kl (loans.rs:679, an index into an empty
  `loans`; main 4051083 too): OPEN_ITEMS §1h, "For a later klc fix stream".
- *klk misses errors of its own passes* (25 diagnostics in 12 probes; klk exits 3, so not unsound
  yet, but SH5's first judging step would accept these programs):
  - the checker doesn't refuse a closure as a top-level `var`'s initial value ("a top-level
    variable's initial value must be a constant": w4, gi1, r, min, ld36_7 and the two fuzz
    crash_dyn_closures probes) nor the follow-on "`m` is a `var`, so its value isn't known when the
    program is compiled", nor min.kl's "unknown function `once`";
  - `contexts` doesn't follow a call through a closure or a `fn` value made in an `every` handler
    (h1, h2, h4, h5, h6 of kl-e-review/design and kl-closures-review: `format` reached through
    `let c = || f(); c()`, and h1's "must be `shared`").
  For a klk fix before SH5a2 (the SH2 and SH4b5 areas), with these probes as its tests. **Fixed
  by sh5a0-fix (§41.7).**
- *klk text differences* (sh5-known.txt): ph2.kl's `for` over a non-`FnOnce` `Map` (klk: "cannot
  iterate over ..."), hx2.kl's closure named `make.{closure#0}` (klc: `{closure@hx2.kl:2:31}`),
  z50.kl's type-argument help (`<B, F>` where klc says `<Self, B, F>`). ph2's and hx2's are fixed
  by sh5a0-fix; z50's is klc's quirk (§41.7).

### 41.5 Decisions (each decided by Claude, for Graham to review)

1. **The section's shape.** `own-diags` prints the diagnostics themselves rather than a `FROM TO`
   range (the design's), because `check_instances` runs own.rs on a list of its own (lt2u.rs), whose
   indices aren't the program's. borrow.rs keys temporaries, moves, assignments' old values and
   arms' remainders by address. These print as the expression's or arm's number in a pre-order
   walk of the body (`x7`, `a2`; `own::walk_block`), so the dump is deterministic and klk can make
   the same numbers.
2. **Pass ranges for every pass after hook A, not only SH5's.** The ranges also cover `debug` (a
   debug klc's checks), `mono` and `late` (SH3's and SH4b's passes after hook C), so the "every
   diagnostic in a range" rule (R1) covers the whole list; a diagnostic belongs to its innermost
   range. `late` is open-ended (`-`), because the passes after mono return early on errors.
   Every dump with the flag carries the records at A and B and all ranges, so that any one dump
   keys every diagnostic; the cfg lines stay with their hook's dump (B: B → C; C: C → D).
3. **`KLC_SH5_TIMES`.** An environment variable read only under `--sh5` prints each hook's time on
   stderr. It is hidden, and doesn't touch IR or diagnostics; it is how R6's B → C time is
   measured.
4. **The probe corpus.** Probes are keyed by a 16-hex-digit sha256 and copied one per directory. The
   82 probes that `use` a module beside them get that directory's .kl files and module
   directories. The committed list holds the digests only (≈ 630 KB); the digest → first path
   map stays in the corpus directory.
5. **The cache.**
   - C and D are dumped only where the B dump's `phases` line shows them reached.
   - Repo jobs are keyed by their files' contents and options, so a form skips (as stale) a program
     changed since the cache was made. klk/main.kl's key covers all of klk/*.kl, so it goes stale
     with any klk change.
   - The cache holds a copy of the klc that made it, and the determinism check (`--twice`) runs
     while it is built.
6. **`klk check` exits 1 on klk's own errors.** An error klk's checker finds is a refusal: such an
   error can only be over-refusing, never unsound. Every other program is "not judged" (3).
   `klk check` has the same flags as `klk build`, `--test` included, and the same default target.
7. **Group `a1` (the graph).** It is added to §2.4's pending groups, owned by SH5a1. Every function
   pends on it in SH5a0's own form. The group list now also names `base` (SH5a2: D, A, LH, with
   `mixed_in` and `recursive_views` moved there by Revision 1), `j`, `cc` and `e` (SH5b).
8. **The site table** (klk/tools/sh5-sites.txt) is made by `sh5.py sites` from the cache.
   - **Its key** is klc's `file:function` and the message's head: backquoted text made `_`, numbers
     `N`, the first 8 words.
   - **The group of a new line** comes from a heuristic and is marked `new` until a step's built
     review checks it. The heuristic uses the pass's group, else the milestone marks in the comments
     near the site, else in its function (attrib.py's patterns, latest group first), else `base`.
   - **Why a heuristic is enough for now:** no line is trusted yet. In SH5a0 every function pends on
     `a1` whatever its tags, so a wrong group can't excuse anything until SH5a2.
9. **Deferred.**
   - The seeded ownership mutants (§2.3) go to SH5a2, the first step where klk can refuse an
     ownership error, so mutants can tell a right refusal from a wrong one.
   - R2's pend injection (`KLK_SH5_FORCE_PEND`) goes to the first step with pend propagation
     (SH5c, `held_classes`). In SH5a0 nothing is judged to propagate from.
   - R3's skip tests whose predicate needs a later step's data (`held_classes`, xpart, flows,
     `backstop`/`unaccounted`, `check_instances`) are printed `unknown` until that step.
10. **`klk build --dump-at X --sh5`** prints klk's section before the dump. klc's is inside its dump.
    From SH5a1, hirio reads and places klk's.
11. **`Static` events are LT1's.** §2.4 grouped `Static` with LT2x, but it is LT1's (LD31: a view
    given to a `'static` position), and the LT2x skip test found it in LT2x-free programs.
12. **R3's lt2x test is the builder's whole gate**: no boxed view, no region with an object, no
    `str_collect`, no str-holder local and no `w_calls` (the design named `lt2x_now` only; the
    verdict's check on klc's dumps found `Confine` and `Static` events without it).
13. **KNOWN is gated both ways** (R1): a text-differ or extra not in klk/tools/sh5-known.txt is a
    failure, and on a full run so is an entry no longer seen. A klc error missing in a pass klk has
    while klk pends is counted and listed (`missing in klk`), not failed: it can't be unsound until
    klk judges, and the fix is outside SH5.
14. **Inputs klc can't read** (3 non-UTF-8 probes) count as "unread by both" when klk refuses
    them too; **a bare-metal `--lib`** is refused by `klk check` before its front end, as `klk
    build` and klc's driver refuse it.

### 41.6 SH5a0's built review and its fixes

The review (~/.cache/kl-sh5a0-review/review.md): 1 BLOCKER, 2 MAJOR, 6 MINOR, 4 NIT. MINOR 1
(klc panics on r5.kl) is KF5's, another stream. MINOR 6 (finding 2's 25 errors all sit inside
klk's SH2d closure pends) goes to sh5a0-fix. The rest is fixed on this branch:

- **BLOCKER 1, the forms dropped jobs.**
  - A repo job is now keyed by its path in the checkout (`rel_of`; the guide's programs are
    `guide/NAME`), not by an absolute path, so one cache serves every checkout.
  - The forms build the expected job set from the checkout itself (`form_jobs`): stages.py's
    corpus, the guide extracted afresh, and the probes, each re-hashed against its digest.
  - Each job is taken from the cache, or dumped fresh with the cache's klc where its files
    changed or are new. klk/main.kl is dumped fresh at every klk change, so it is always judged.
  - Any job not judged fails the run: a probe not cached, or a klc failure not in
    klk/tools/sh5-exempt.txt. That file lists r5.kl; a full run fails on an entry no longer
    failing.
  - A cache must carry its `complete` marker, which `sh5.py cache` writes after checking every
    expected job. `sh5.py reindex` converted klc-1e83198 into ~/.cache/kl-sh5-corpus/klc-1e83198-r2
    (hard links; 1,132 guide jobs rekeyed).
  - stages.py's corpus lists tests/doc/sample/main.kl twice; it is judged once.
- **MAJOR 1, the own form had no ratchet.** `pending_ok` now comes first there too.
- **MAJOR 2, any pending line excused a missing error.**
  - `klk check` now prints what its front end leaves pending: each pended item's extent
    (`pending-item LO HI STEP`), and `pending-pass linux|contexts STEP` where those passes skip a
    pended item. It also prints each SH5 pass it doesn't run: `pending-pass P sh5-G` (P's group,
    or `a1`), or `not-run` for `debug`, `mono` and `late`.
  - A klc diagnostic klk doesn't match is then pending only in three cases:
    - in klk's own passes: inside a pending item (checked to be one item of the program's
      text: `item_ok`), or in a pass that pends;
    - in an SH5 pass: when klk pends that pass on the diagnostic's group or on `a1`, and
      `pending_ok` holds;
    - after B: in passes klk check never reaches (`not-run`, `sh3` and `debug` only).
  - Anything else is UNSOUND for an error and a failure for a warning; a pass pended twice also
    fails.
  - R3's floors are in klk/tools/sh5-floors.txt, written by `verdict --write-floors` on a full
    run. Refused by both may not fall (4,309), accepted by both may not fall (0 today), and
    front-end pending may not rise (25).
- **MINOR 2, the views form now gates.** It fails on a count at A or an A→B range that differs,
  unless klk's front end pends there. It also fails on a klc pass klk neither runs nor pends,
  and on a pend klk's section doesn't have or that names another group; and it runs the ratchet.
- **MINOR 3, the skip tests now read more of klc's dump.** They check klc's `f8` line (f8walk),
  every builder's `inputs .. gate` (lt2x), and the call-only, result-only and view verdicts
  (callonly).
- **MINOR 4.** A KNOWN entry now carries the digest of klk's whole diagnostic (`ktext`), so it
  excuses only that text.
- **MINOR 5.** Probes are re-hashed when the forms run.
- **NITs.**
  - 1: `klk check --help`, and help on the forms' flags.
  - 2: the module doc notes that `fixes` aren't dumped.
  - 3: as §41.4 says, `--twice` covered the repo and about 1,800 probes plus the earlier 1-in-40
    sample; a full `--twice` pass over the probes is still not made.
  - 4: `sh5.py selftest` (`pass_of` on nested, empty and open ranges; `item_ok`).

**Mutants**, each run on 1 job in 10 (4,313 jobs). The un-mutated klk passes (exit 0):

| mutant | caught by | exit |
|---|---|---|
| verdict: klk accepts everything (`accept`) | UNSOUND 2,123 | 4 |
| `accept` with a coarse `pending check` line (`acceptpend`) | UNSOUND 2,123 | 4 |
| klk drops all its diagnostics (`drop`) | UNSOUND 797 | 4 |
| `drop` with a coarse pending line (`droppend`) | UNSOUND 797 | 4 |
| `drop` and `pending-pass linux/contexts` (`droppass`) | UNSOUND 786 (check's errors) | 4 |
| `drop` and a `pending-item` spanning everything (`dropitem`) | 4,313 failures: not one item | 1 |
| every diagnostic labelled `check` (`mislabel`) | UNSOUND 15 | 4 |
| SH5 passes pended on the wrong group (`wronggroup`) | 5,378 failures | 1 |
| own: `stage own` exits 0 silently (`ownsilent`) | UNSOUND 2,206 | 4 |
| own: functions pend on `lt2u` (`ownlt2u`) | 250,837 failures: not among tags | 1 |
| harness `BUILT = 'SH5a1'`, own form | 250,842 failures: a1 built | 1 |
| harness `BUILT = 'SH5a1'`, views form | 8,616 failures | 1 |

**Gates** (head of these fixes; klc ~/.cache/kl-sh5a0-tmp/klc-sh5a0-1e83198, klc unchanged):

| gate | result |
|---|---|
| forms over the whole corpus, run from a `git archive` copy of the head (not the build checkout), cache klc-1e83198-r2 | 43,122 expected; 3 listed twice; 1 exempt (r5.kl); 43,118 judged (43,116 from the cache, klk/main.kl's 2 fresh); 2 stale cache entries ignored |
| `stages.py own` | 38,624 programs, 2,512,639 functions pending `a1`; 0 failures, exit 0 |
| `stages.py views` | 43,066 programs; contexts differs in 5 and the count at A in 7, all where klk's front end pends (finding 2's 12 probes); exit 0 |
| `stages.py verdict --write-floors` | UNSOUND 0; 8,890 equal, 4 text-differ (KNOWN), 25 front-end pending (24 in a pending item, 1 in contexts' pending pass, all finding 2's); exit 0 |
| `klc test klk/main.kl` | 25 passed |
| `fixedpoint.sh --quick --dumps` | holds |
| `stages.py fail` | 4,471 jobs, wrong 0; 0 new, 0 no longer seen |

**Decisions** (each decided by Claude, for Graham to review):

15. **Decision 13's "missing in klk" is withdrawn.** A missing klc diagnostic is now pending only
    where klk says so for that diagnostic (MAJOR 2).
16. **A pending item is checked against the program's text, not klk's AST.** It must lie in one
    file, start at an item's name (after `fn`, `var`, `let`, `const`) or at `every`/`interrupt`,
    and contain no other item's start. A statement-level `let` also passes, so such a span can
    excuse only that statement. (*Superseded by §41.7, F1:* the span must be exactly one item.)
17. **The function in R1's keys** (MINOR 4) is deferred to SH5a2, where instances first share
    spans. Both sides still print `-`.
18. **§2.3's unit-test literals** (about 65 programs in lt*_tests.rs and the other unit-test
    files) are deferred to SH5a2, the first step that judges ownership. A probe's modules beside
    it are not in its digest (82 probes); that is deferred too (MINOR 5).

### 41.7 sh5a0-fix: klk's misses, the fix check, and main

Branch `sh5a0-fix`. It is the branch SH5a0 merges from. It merges sh5a0's review fixes (150d349),
main 33aa2b9 (SH2d3, SH4-4, SH4-5; SH5a0's section became §41 there) and main 132c2a1 (SH5b-1, KF5,
KF6).

**klk's misses (finding 2, MINOR 6).** klk pended every closure made in a top-level variable's value
or in a handler's body (`d`), so it missed klc's refusals there: 25 diagnostics in 12 probes.

- check.kl: `global` and `handler_body` now name their closures as klc does
  (`NAME.{closure#N}`, `closure_base`) and check them as functions. A pending global or handler
  drops the closures it made and lists the source's ones, as a pending function does.
- contexts.kl `fname_of`: a closure's body is shown as its closure (`{closure@FILE:L:C}`, klc's
  `fname`). This fixes hx2.kl's text.
- check.kl `iterates` now uses klc's `has_trait(inner, it, true)`, so `next`'s call reports the
  unmet bound. This fixes ph2.kl's text.
- 14 fail-probes (klk/tools/fail-probes/sh5f_*).
- sh5-known.txt keeps only z50.kl. That difference is a klc quirk where klk is right
  (`method_own`; OPEN_ITEMS §1h).
- tests/fail/lt3b_m5_closure_global.kl moves from "pends" to "builds" in stages.py's fail baseline.
  Its global's closure is checked now, and klc's error there is SH5's.

**The fix check of SH5a0's review fixes** (review.md, "Fix check": approve with F1–F3 and a gap):

- **F1, `item_ok`, decision 16 superseded.** A `pending-item` must now be exactly one item, on one of
  klk's steps (`b2`, `d`):
  - a function, from its name to its body's `}`;
  - a top-level `var` or `let` (outside every brace; indented in a fragment), or a `const`, from
    its name to its value's end, before the `;`;
  - a handler, from `every`/`interrupt` to its body's `}`.

  Brackets are counted past strings, chars and comments. `sh5.py selftest` holds the fix check's
  three cases (a local `let` to the function's end, two `fn`s on one line, a `var` over a
  `test fn`) and others.
- **F2.** `pending-pass linux|contexts STEP` excuses nothing unless its step is klk's and a valid
  pending item has that step. Those passes pend only when they meet a pending function.
- **F3, the ratchet (klk/tools/sh5-ratchet.txt), checked on every run, samples included.**
  - Every job both refuse is listed. A listed job that is no longer refused by both fails; only klk
    giving klc's error keeps a job there, never a new pend. A job newly refused by both must be
    listed.
  - Every klc diagnostic that klk's front end leaves pending is listed (job, pass, span, kind,
    step). Any other fails, and on a full run so does a listed one no longer seen. Today the list
    is empty: front-end pending is 0.
  - The views form takes a difference as pended only for a job the ratchet lists.
- **The short checkout.** The ratchet holds the corpus's job counts by top directory (examples,
  guide, klk, lib, tests) and the probes. A shortfall in any group fails every form, samples
  included; more jobs (new tests) are counted.
- **The cache's klc failures.** The forms take `--klc K`, the checkout's klc with `--sh5`. When it
  differs from the cache's klc, the jobs the cache's klc failed on are dumped again with it, so a
  klc fix needs no new cache. With cache klc-sh5a1-6000692 (KF5's klc), r5.kl is judged and
  sh5-exempt.txt is empty.

**Main 132c2a1, SH5b-1.** klk check now runs check.rs's parts between hooks A and B (callonly,
impls_keep, viewparams, obligations, mixed).
- `front` keeps nine marks, and `pass_at` keys the diagnostics by klc's passes. The views section
  gives those five passes' ranges.
- Where a function pends (`sh5b-skipped`), the five passes pend on their groups (`pending-pass P
  sh5-G`). The verdict form accepts that only with `pending check sh5b-skipped`.
- `skip callonly` is gone.
- own, borrow and the graph's passes still pend on `a1`, since BUILT is SH5a0 here. sh5a1 moved
  them to `base` (its BUILT is SH5a1), so whichever branch lands second resolves that.
- KF5's tests/fail/held_unknown_no_loan.kl is added to the fail baseline as "builds" (a loans
  error, SH5's).

**Mutants.** Each ran on 1 job in 10 (4,314 jobs) from a `git archive` copy, with cache
klc-sh5a1-6000692. The mutants wrap klk (~/.cache/kl-sh5a0fix-tmp/fc/wrap.py, from the fix check's
wrapper). The unmutated klk exits 0.

| mutant | caught by | exit |
|---|---|---|
| `pendown2`: klk's errors dropped, their items pended (only spans `item_ok` takes) | the ratchet: 2 jobs no longer refused by both, 6 front-end pends not listed | 1 |
| `pendown3`: the same with each item's exact span (what `item_ok` accepts) | the ratchet: refused by both 426 → 120 (each a failure), 533 front-end pends; UNSOUND 248 where it can't pend | 4 |
| `dropctx`: contexts' diagnostics dropped, `pending-pass contexts zzz` | 4,321 failures (not a klk step), UNSOUND 8 | 4 |
| `dropctx2`: the same with `pending-pass contexts d`, backed by a pending item | the ratchet: 15 front-end pends not listed | 1 |
| a checkout without tests/ and examples/ (verdict; own) | "the corpus is short: tests 0, 4,873; examples 0, 32" | 1; 1 |
| sh5-corpus.lst cut to 30,000 lines (views) | "the corpus is short: probes 29,998, 36,914" | 1 |

**Gates** on head 1477380 and later (klk from the head; klc ~/.cache/kl-sh5-corpus/klc-sh5a1-6000692/klc,
main 132c2a1's klc with sh5a0's hidden dump. Its sources match this branch's src/, so klc is
unchanged):

| gate | result |
|---|---|
| the forms over the whole corpus, from a `git archive` copy of the head, cache klc-sh5a1-6000692 | 43,133 expected, 3 listed twice, 43,130 judged (klk/main.kl's 2 fresh); no exemptions |
| `stages.py own` | 38,632 programs, 2,513,396 functions pending `a1`; exit 0 |
| `stages.py views` | 43,078 programs: the count at A and every pass (callonly, impls_keep, viewparams, obligations, mixed, linux, expansion, contexts) equal; exit 0 |
| `stages.py verdict` (after `--write-floors`) | UNSOUND 0; 9,207 equal, 1 text-differ (z50, KNOWN); front-end pending 0; refused by both 4,484, all listed and seen; exit 0 |
| `klc test klk/main.kl` | 25 passed |
| `fixedpoint.sh --quick --dumps` | holds |
| `stages.py fail` | 4,615 jobs, wrong 0; against the baseline 0 new, 0 no longer seen (after KF5's test was added) |
| `stages.py keepgoing` | 7 runs, 0 wrong |
| `oracle.sh --coverage-exit` (under the lock) | 59,657 comparisons; tokens, ast, modules, merged and sigs equal; hir 2 differ, both in another stream's review probes (~/.cache/kl-sh5b1-review/probes/d1_arraylen.kl, d1_generic_arraylen.kl: a closure in an array length, `.{closure#0}`, which klk doesn't make). The klk before this branch's changes gives the same; every message site reached or listed; pend ratchet 0 new. Exit 1 on those 2 alone |
| frames.py | the recursive path is unchanged but for SH5b-1's own `w_expr`/`w_special` (main's) |

Before main 132c2a1 (head 1ab67db, cache klc-sh5a1-47eeffa) the same forms passed: front-end
pending 25 → 0, refused by both 4,317, views all equal, ratchet checked.

**The second fix check** (review.md, "Second fix check": approve; MINOR G1 and a NIT):
- **G1.** A klk could drop SH5b-1's errors in a program that stays refused, by printing
  `pending check sh5b-skipped` and `pending-pass P sh5-G`. Two changes close it:
  - SH5b-1's pass pends are now accepted only with at least one valid `pending-item`. klk skips
    those passes only where a function pends, and that always comes with a pending item.
  - Each diagnostic they excuse goes into the ratchet's `front` list, as front-end pends do. The
    list is empty today.

  Results on 1 job in 10, from a `git archive` copy:
  - `sh5bkeep` (the fix check's mutant, which passed before): exit 4, 2,060 failures ("pending ...
    as sh5b-skipped with no pending item") and UNSOUND 7.
  - `sh5bkeep2` (the same, backed by an exact pending item): exit 1, caught by the ratchet ("not
    in sh5-ratchet.txt").
  - `sh5bpend`: exit 4.
  - The unmutated klk: exit 0.
- **NIT.** `--klc` is recorded: the report names the binary and its sha256, says whether it
  differs from the cache's klc, and lists each job dumped with it.

**Main 80b63db, d1fix** (closures in array lengths, `in_len`, `array_len_ck`):
- `closure_expr` makes a length's closure under `in_len`, as klc's `array_len` does
  (`.{closure#N}`).
- main's `global_closures` and the handlers' source walks are gone here: this branch checks
  those closures.
- A pending top-level variable's or handler's closures, its lengths' included, are dropped and
  listed by source as a pending function's are. So `walk_no_lens` is never set here.
- lt3b_m5_closure_global.kl's three "builds" entries in the fail baseline carry main's
  `[SH5: a check not ported]` tag.

Gates after the merge (head fc5beb6; the later commits change the plan only). klk was built from the
head; klc is klc-sh5a1-6000692's, unchanged.

| gate | result |
|---|---|
| `stages.py verdict` over the whole corpus, from a `git archive` copy | 43,130 jobs judged; UNSOUND 0; 9,207 equal, 1 text-differ (z50, KNOWN); front-end pending 0; refused by both 4,484, all listed and seen; exit 0 |
| `sh5bkeep` on the merged head | exit 4 |
| `fixedpoint.sh --quick --dumps` | holds |
| `stages.py fail` | 4,615 jobs, wrong 0; 0 new, 0 no longer seen |
| `oracle.sh --coverage-exit` (under the lock) | 59,933 comparisons, 0 differ (hir 8,979 equal, d1's probes included); every message site reached or listed; pend ratchet 0 new; exit 0 |

## 42. SH5f1 as built: f8walk, R9's walk and reads, recursive_views, early (2026-12-14)

The early, independent SH5 ports (SH5's design §4's "in parallel" note, rows 23 and 41, §2.4; Revision 1
R3, R4). Branch `sh5f1` from sh5a0 7fb0b63, merged with main 33aa2b9 and with sh5a0's harness fixes
150d349. klc is unchanged; klk gains three passes between hooks A and B and two records, the drops lose
the `sh5-r9` refusal, and the bridge loses `sh5-f8`.

### 42.1 What was ported

- **f8walk** (klk/f8walk.kl, ≈ 600 lines; check/f8walk.rs): `param_f8`, `ret_f8`, `origin`, the walk's
  contexts (`Ctx`), `storage`/`storage_place`, every refusal (the F8 view, the storage view, the written
  type, LD738's function-value gate, also over globals' and constants' values), the fixpoint over each
  function's `let`/assignment sources, and `f8_locals`/`f8_fns`. Errors sorted by span (stable) and
  deduplicated as `dedup_by`. Run after the bridge, over the bridge's program, when `p.f8`; the walk turns
  the types' `f8` flag on (klc's `defs` with `f8` set) and restores it.
- **The F8 records (R4)**: klk's checker records `f8_forms` (check.rs `f8_addr_of`) and `f8_written`
  (a `let` with a written F8 view type, LD723) in `Names`; the bridge copies them into the program. Both
  are kept off the recursive path: the form through the machine's table of outlined methods (`mo.f8_form`),
  the written type by a flag that `declare` reads (`let_written`; a call in `let_stmt` cost `stmt` 16 B).
- **R9's walk** (klk/r9walk.kl, ≈ 420 lines; plainargs.rs `r9_walk`, `R9w`, `r9_pat_through`,
  `pat_modes`, `writable_np`): each admitted closure's first refused use, with W4's texts (the tuple
  item's writable part, `Copy` reads). Run after the bridge when `admitted.closures` isn't empty (the
  closures were already numbered by the bridge, SH4-2).
- **R9's reads in the drops** (drops.kl `r9_read`, holders.kl `r9_root` and `why`): borrow.rs's
  `expr_kind` branch for a read in place through an R9 parameter (its index expressions built, a view
  read a new variable), and own.rs's `why` (a str read through one is never static). The holder
  placeholder is made only where the parameter has a view variable, as klc's. The drops no longer pend
  a function for having R9 parameters; one that moves an owner out of an R9 parameter (klc's R9H error,
  `r9_move`, which klk doesn't report) still pends `sh5-r9`. **For Graham to review:** SH5's design
  (§2.4's table) removes `sh5-r9` from `klk build` at SH5e, with R9H; this step removes it early and
  keeps only R9H's pend (the SH5f1 built review's NIT 5: sound, the pend's condition and its one entry
  point being klc's `r9_move`'s; the design's table should say SH5f1).
- **recursive_views** (klk/recviews.kl; lt2u.rs `recursive_views`, `reaches`), in the front end after
  `expansion` (so `klk check` runs it too). Where the checker left an item pending, the instances its body
  would make are unknown: the pass pends with it (`pending-pass recursive_views STEP`, which the verdict
  form accepts as it does `linux`'s and `contexts`'). The front end's marks are five.

`--sh5`'s section has `pass recursive_views`, `pass r9_walk` and `pass f8walk` ranges where klk ran
them, and pends r9_walk (`sh5-lt2`) and f8walk (`sh5-lt1p`) where the bridge left the program
incomplete (a pending function is a bodiless stand-in) or the front end refused. `klk check` stops at
hook B's front end and still pends both (`pending-pass r9_walk sh5-lt2`, `f8walk sh5-lt1p`).

### 42.2 Soundness: what still refuses F8 programs (decided by Claude, for Graham to review)

The bridge's `sh5-f8` refusal is gone. A program whose F8 views need loans' `flow`/`flow_case` is still
never built: the drops pend every function in `f8_fns` (`f8_fn`), which is every function where an F8
view may be (`origin`: an F8 position, an F8 form, or a call or value of a function with an F8 position).
klc's F8-specific behaviour after hook B is all inside such functions: borrow.rs runs each function's
builder under `with_f8` (`Defs::f8` = `f8_fn`), own.rs's F9 reads `f8_locals`/`f8_fn`, and the holders'
F8 forms are only in `origin` functions. Mono's `Defs { f8: prog.f8 }` is for `has_param` only. The
flowing set (F3, `Ev::Flow` at callers of flowing functions) is a view event: klk's drop half has no view
events, and the drops' plans don't read it. So a program with an F8 form or position builds only where
no function of it is in `f8_fns`; in the corpus every such program has one (`drops sh5-f8` 129, as
`bridge sh5-f8` was): the change moves the refusal, and `f8_fns` is checked equal to klc's.

### 42.3 Main 132c2a1 merged (KF5, SH5b-1, KF6)

Main's SH5b-1 runs J's and V-a's checks (`checked_parts`) after the checker inline in `run_cmd`;
sh5a0 had moved that code into `front()`. Merged: `front()` runs `checked_parts` right after hook A,
before `linux` (check.rs's order), only for `klk build`/`klk test` (`parts`); `klk check` still pends
them (`pending-pass callonly sh5-j` and the rest; their place in `klk check` and in the views form's
ranges is SH5b's). The marks are six (hook A, after the checked parts, then linux, expansion,
recursive_views, contexts), so `pass linux` starts after J's and V-a's diagnostics as klc's does; `klk
check --diag-keys` prints the five it printed. `would_oblige` is gone on main: `--diag-keys`' `skip
callonly` reads `obligations`/`view_obligations` instead. The bridge's `sh5-f8` (kept by main) stays
removed (§42.2). (Decided by Claude, for Graham to review.)

### 42.4 Gates

klc ~/.cache/kl-sh5f1-tmp/klc-sh5f1b (this branch's after the merge: sh5a0's klc with main's KF4,
SH2d3, KF5 and KF6); klk (klk13) built by it.

- **views form** (`stages.py views`, extended here: it also compares klk's B dump's `f8 ...` and `f8_fn`
  lines and the `admitted` line's `closures`/`closure_structs` with klc's, a failure where they
  differ), on the shared cache klc-sh5a1-6000692 (main 132c2a1 merged into sh5a1: KF5 and KF6 in;
  r5.kl's sh5-exempt entry removed, as sh5a1 did; `--klc-src` not needed, this tree's `src/` being
  6000692's): exit 0, 0 failures. 43,133 jobs expected, all judged (43,078 programs, 48 `--test`, 3
  unread, 1 bare-metal `--lib`, 3 listed twice); records `f8`, `f8_fn` and `closures` equal 38,554
  (every program both reach B), 0 differ; 4,524 where klk refuses before B (its pends; 4,357 before
  the merge, when 163 more were klc refusing before B in J's and V-a's passes, which klk now runs).
  Passes: `recursive_views`, `linux`, `expansion` equal 43,078; `r9_walk` and `f8walk` equal 38,554
  each, pending (lt2, lt1p) 4,524. (On the older cache klc-sh5a1-47eeffa, before KF5: one harness
  failure, its klc's panic on KF5's held_unknown_no_loan.kl; and before the merge, klk11 on
  klc-sh5f1, 0 failures on that cache and on klc-1e83198-r2.)
- **build** (`stages.py build --every 1 --guide`): 6,219 jobs; byte-identical IR 4,057, 0 differ, B
  parts 0 differ, klk failed 0; refused 243 (first reasons: drops sh5-f8 129, drops sh5-own 96,
  check sh5b-skipped 18). Before this step: 4,012 identical, 288 refused (sh5-r9 45 among them):
  the 45 are byte-identical; `sh5-f8` 129 now the drops' (was the bridge's). BUILD_FLOOR raised to
  4,057 / 243. *klc refuses, klk builds*: 746 after the merge (780 before it, 776 at this step's
  base), **decided by Claude, for Graham to review**: this step's +5 are programs `sh5-r9` refused
  only incidentally, whose klc errors are loans' (borrow.rs: lt2w_c12, lt2w_s08, lt2w_s13, lt2w_s19)
  or own.rs's str-store check (lt2_s17), checks `--trust` waives as for the others; −1 is
  recursive_views' refusal (lt2u_fr1_vs_generic_recursive). A program klc refuses for an R9H move
  still pends.
- **fail** (`stages.py fail`): 4,573 jobs, 0 wrong; against main's baseline (2,570) 24 new, 189 no
  longer seen. The 189: programs that pended `bridge sh5-f8` or `drops sh5-r9` and that klk now
  refuses as klc does (f8walk's and R9's walk's errors). The 24: the 5 programs above (15 jobs,
  `builds`), two (6 jobs, `stderr`: lt1p_s24, lt1pc_br_l03) where klk renders f8walk's error but not
  own.rs's second, and main's KF5 test held_unknown_no_loan (3 jobs, `builds`: loans.rs's, not in
  main's baseline). Baseline rewritten (2,405 entries), decided by Claude, for Graham to review.
- **verdict form**, on klc-sh5a1-6000692: exit 0, no UNSOUND, no harness failure; 43,130 programs;
  `klk check` refuses 4,322 programs klc refuses (4,309 in sh5a0's run of 43,116: recursive_views');
  diag equal 8,939, text-differ 4 (sh5a0's). (On klc-sh5a1-47eeffa it needed `--klc-src` at 47eeffa's
  `src/`: with this tree's, KF5's moved loans.rs lines map 4,037 cached sites to the wrong functions.)
- `fixedpoint.sh --quick --dumps`: holds (B, C, D identical). keepgoing: 7 runs, 0 wrong.
  `klc test klk/main.kl`: 25 passed.
- **frames.py**: the recursive checking path 29,768 B, as before (the records are off it, §42.1);
  J's and V-a's walks as main's.
- **Full oracle** `--coverage-exit` under the lock: 59,657 comparisons; tokens, ast, modules,
  merged, sigs equal (but the 11 recorded AST-printer entries); hir 933,471 functions, 0 pending
  wrongly, the ratchet holds (c 0, d 59), every message site covered; **2 differ, not this
  step's**: the SH5b-1 review's probes ~/.cache/kl-sh5b1-review/probes/d1_arraylen.kl and
  d1_generic_arraylen.kl (written after main's §39 oracle), a closure in an array length's
  constant expression that klc makes a function of and klk doesn't. main's klk (SH5b-1's) dumps
  the same HIR as this step's on them, and klc's dumps differ only in sh5a0's site lines, so main
  has the difference too. Exit 1 for them only. (Fixed on branch `d1fix`, from main aa68137: klk
  now makes an array length's closures as klc does.)

### 42.5 The built review's fixes (2026-12-15)

The SH5f1 built review (~/.cache/kl-sh5f1-review/review.md): APPROVE, 0 BLOCKER, 0 MAJOR, 3 MINOR,
5 NIT.

- **MINOR 1, the UNSOUND rule** (design §2.5.3) in `stages.py fail`: where klk builds a program klc
  refuses, the job is WRONG (never a baseline entry) when a fresh `--sh5` B dump of it by the form's
  klc shows the refusal in a pass `klk build` runs, or a record `klk build` must pend for. Both lists
  are in sh5.py, which each step extends: `KLK_BUILD_PASSES` (check; linux, contexts: SH4b5;
  expansion: SH2d3; callonly, impls_keep, viewparams, obligations, mixed: SH5b-1; recursive_views,
  r9_walk, f8walk: SH5f1) and `KLK_BUILD_PENDS` (`f8_fn` until SH5f: §42.2's guard). The second
  list is this step's addition to the review's fix (decided by Claude, for Graham to review): the
  review's mutant m07 (`f8_fns` only F8 positions) builds 42 jobs whose klc errors are the borrow
  check's F8 flow, unported, so the pass rule alone doesn't see them; with `f8_fn` all 42 are WRONG.
  Mutants m10 (r9_walk) and m13 (recursive_views): 6 and 3 WRONG. A fresh dump, not the cache's: the
  cache may be an older klc's (KF5's case, §42.4).
- **MINOR 2**: tests/fail/sh5f1_f8_swap_never.kl (probe f20, mutant m06), tests/run/sh5f1_f8_return.kl
  (f23, m17), tests/run/sh5f1_r9_str_holders.kl (b5, m12: the drops form sees it, the IR is the same).
- **MINOR 3**: the drops form is among the gates (below; the review's runs: the 14 corpus programs
  main pended `sh5-r9` for and tests/fail's R9H ones, 92 jobs × 3 seeds, 0 differ, 43 R9H functions
  pending `sh5-r9`; every 3rd corpus program, 1,696 jobs, 0 differ).
- **NITs**: 1 f8walk.kl `kids`' comment (inlined into `expr`); 2 `front()`'s and `views_section`'s
  docs; 3 `front()`'s recursive_views pend names the first pending item's step (commented); 4 the
  runtime's text read once (`front()` hands it back); 5 the `sh5-r9` decision marked in §42.1.

Gates (klk15, klc-sh5f1b):
- `stages.py fail`: 4,576 jobs, 0 wrong, 0 new, 0 no longer seen (every `builds` job's fresh dump
  checked: none in a ported pass, none with `f8_fn`). On the review's mutants' new builds: m07 42
  WRONG, m10 6, m13 3.
- views form (cache klc-sh5a1-6000692): exit 0, 43,140 jobs expected; records `f8`, `f8_fn`,
  `closures` equal 38,561; `r9_walk`, `f8walk` equal 38,561, `recursive_views` 43,085.
- drops form, every 3rd program, seeds 1, 2: 1,698 jobs, 0 differ (pending sh5-f8 83, sh5-own 58,
  sh5-r9 16); on the R9 programs (the review's r9files.txt, 49) and the two new tests/run files: 51
  jobs, 0 differ.
- `stages.py build --every 16`: 319 jobs, 206 byte-identical, 0 differ, B parts 0 differ, klk failed 0.
- `fixedpoint.sh --quick --dumps`: holds. `klc test klk/main.kl`: 25 passed.

### 42.6 Main 7d0cbc0 merged (SH5a0's harness, SH5a1's graph) (2026-12-15)

Main's drops.kl, holders.kl and graph.kl are kept whole: SH5a1's builder reads R9 parameters and F8
views itself (`r9_read`, `r9_move`, `with_f8`), and a function whose graph has an error pends
`sh5-graph-error`; sh5f1's drops-side R9 reads and the drops' `sh5-f8` pend go with its drops.kl.
r9walk.kl calls main's `holders.r9_root(p, r9, e)`. sh5f1's f8walk.kl fills the records the graph
reads (`f8_locals`, `f8_fns`), so main's bridge pend `sh5-f8` goes (§42.2's refusal moved to the
drops; now neither refuses). `front()` keeps main's shape (`checked_parts` in every caller, marks 1
to 5 its passes) and grows to 10 marks: `recursive_views` between `expansion` and `contexts`
(`klk check`'s keys and `marks` line, `pass_at`); `rt` hands the runtime's text back (NIT 4).
`views_section` prints main's graph records and sh5f1's r9_walk and f8walk ranges, after the
bridge (`ckd.skipped` saved before the bridge takes the parts). `SH5_PASS_PENDS` drops
`recursive_views` (klk check runs it); sh5.py's `KLK_CHECK_PASSES` gains it, and a pending
`recursive_views` is allowed with `linux` and `contexts` (main's same-step item rule kept).

**F8 programs build (decided by Claude, for Graham to review).** §42.2's guard (every `f8_fn` function
pends) existed because klk's graph didn't do F8. SH5a1's does (`with_f8`; its cfg form found every
graph equal, F8 functions included, from klc's records), and the views form checks klk's own F8
records equal to klc's (`f8`, `f8_fn`: 38,603 jobs). So an F8 program is now like any other: its
builder errors pend (`sh5-graph-error`), its loans' errors are SH5a2's, and `klk build --trust`
builds a program klc refuses only there. So `KLK_BUILD_PENDS` (`f8_fn`) goes: 60 tests/fail jobs
(F8 programs whose klc errors are the loans': "dropped here ... while a view of it is in use", the
`G` stores; none at an a1 site) are now `builds` baseline entries, and 6 `stderr@` (klk refuses in
f8walk; klc adds a loans' error).

**The a1 site rule (§43.6).** `sh5.py`: `KLK_BUILD_GROUPS = {'a1': 'SH5a1'}` on pass `borrow`
(`KLK_BUILD_GROUP_PASSES`). `ported_refusals` maps each error's site (`Light.sites`) through
`site_key` and the site table (the worktree's klc sources by default); a klc error in `borrow` at
an `a1` site makes a klk build of the job WRONG ("klk builds a program klc refuses at a site of
group a1, which klk build ports (SH5a1)").

The fail baseline, rewritten: 2,561 → 2,396 entries (gone: 174 `pends bridge sh5-f8`; 45 `builds`
and 12 `stderr@` that f8walk, r9_walk or recursive_views now refuse as klc does; new: the 66
above). The ratchet (`sh5-ratchet.txt`, `--write-floors`): 12 jobs newly refused by both (the
three lt2u_fr1 recursive-view tests and 9 probes: klk check runs recursive_views).

Gates (klk16 built by klc-sh5f1b; klc unchanged by the merge):
- `stages.py fail`: 4,621 jobs, 0 wrong; with the new baseline 0 new, 0 no longer seen.
- The a1 mutant (`drops.run`'s `sh5-graph-error` pend removed, klk built from a scratch copy) on
  the 53 tests/fail files that pend it: 159 jobs, 159 WRONG at an a1 site, 0 survive. The review's
  m07 (`f8_fns` only F8 positions) is no longer the fail form's (its 42 jobs build in unmutated klk
  too): the views form fails it, 28 record differences (`f8`, `f8_fn`) on its 14 jobs.
- views form (cache klc-sh5a1-6000692, whole corpus, `git archive` copy): exit 0; records `f8`,
  `f8_fn`, `closures`, `lt_leaves`, `t_outlives` equal 38,603; `r9_walk`, `f8walk` equal 38,603,
  `recursive_views` 43,086.
- drops form, every 3rd program, seeds 1, 2: 1,699 jobs, 0 differ (pending sh5-graph-error 39); on
  the R9 programs and the two new tests/run files: 51 jobs, 0 differ.
- verdict form (whole corpus, `git archive` copy, under the oracle lock): 43,138 programs judged; UNSOUND 0; 9,255 equal,
  1 text-differ (z50, KNOWN); front-end pending 0; 12 jobs newly refused by both (above), listed by
  `--write-floors` (a full run in the checkout under the lock: exit 0), then: from a `git archive` copy of d09fc8a under the lock:
  exit 0, refused by both 4,496, all listed and seen.
- full oracle, `--coverage-exit`, under the lock: 59,982 comparisons, 0 differ (hir items 941,770 the same); exit 0.
- `stages.py build --every 16`: 319 jobs, 220 byte-identical, 0 differ, B parts 0 differ, klk failed 0.
- `fixedpoint.sh --quick --dumps`: holds. `klc test klk/main.kl`: 25 passed.

## 43. SH5a1 as built: the graph (2026-12-14)

SH5's second step (SH5's design ~/.cache/kl-sh5-tmp/sh5-design.md §4's SH5a1 row and Revision 1):
borrow.rs's `Builder` whole in klk, and what it reads. Branch `sh5a1` from sh5a0 7fb0b63, with main
merged (72d4d4e, 33aa2b9) and SH5a0's review fixes (150d349; its §37.6 is §41.6 here). klc is
unchanged.

### 43.1 klk

- **klk/graph.kl** (≈ 9,500 lines): borrow.rs's `Builder` — view variables, all 38 event kinds, the
  `Cfg`'s fields, the builder's errors and helpers (`roots_of`, `held_path*`, `views_in`,
  `leaf_paths`, `sibling_paths`, `raw_sources_of`, the calls, `match` and its bindings, places).
  Events with many fields are rows of side tables (`hws`, `flows`, `eas`, `ows`, `dropx`), lists are
  `VL`s of one pool, strings indices into `strs`. Expressions dispatch through a table of functions
  (`expr_kind` → `o.ek[ek_index(kind)]`, `FALL` for borrow.rs's common end), which keeps the
  recursive path's frames small. `Bd.build(f)` sets `Defs::f8` around the build as `with_f8` does.
- **klk/holders.kl**: own.rs's `through_f8` and `r9_root` (and `ret_f8`, `param_f8`), so `why`
  judges reads through R9 parameters and F8 views.
- **klk/instreg.kl**: lt2u.rs's `fill_call_regions` and `inst_regions` (its own `params_in_of`,
  `classes_of`, `occurrences`), and `own_keys` (moved from drops.kl).
- **klk/cfgdump.kl**: sh5.rs's `cfg` printer (blocks, every event's line, the `Cfg`'s fields);
  expressions and arms numbered by the body's pre-order walk; diagnostics without `site` lines.
- **klk/ownstage.kl**: `klk stage own --given classes,runs --only cfg --from-dump B` replays klc's
  graphs: `fill_call_regions` (its `inst-regions` lines printed), then each `cfg` line of klc's
  section built with that line's xpart and flowing sets and klc's classes, its body printed.
- **hirio.kl** `sh5_records`: the section's `lt_leaves` and `t_outlives` records into the program
  (the own stage); `wty` and `wplan` are public.
- **The bridge's `lt_leaves`**: names.kl keeps `DeclLts`' leaves (`Names.lt_leaves`), and the
  bridge moves them into `Program.lt_leaves`. `klk build --dump-at B --sh5` prints `lt_leaves` and
  `t_outlives` in klc's format; they no longer pend.
- **drops.kl** reads graph.kl's graph (`Move`/`Init` of a path, a writable `Borrow`, `Drop`,
  `Consume`, `Empty`, `Bound`; `Escape`'s warnings are SH5a2's), and `run` calls
  `fill_call_regions`. Its `sh5-f8`, `sh5-r9` and `sh5-own` pends are gone. **cfg.kl (4,069 lines),
  the drop half's builder, is retired.**

### 43.2 The harness

- `stages.py own --only cfg` (sh5.py `own_cfg_one`): klk's replay against klc's section. Every
  graph klc built between B and C is compared line for line (`site` lines dropped; a `same` graph
  is the one it repeats), and `inst-regions` is compared whole. A pending run must name a group
  (`CFG_PENDS`), pass the ratchet and be among the function's tags.
- The views form compares klk's `lt_leaves` and `t_outlives` with klc's where klc reached B.
- The drops form fails on an `sh5-f8`/`sh5-r9`/`sh5-own` pend (the ratchet).
- **A new cache, klc-sh5a1-47eeffa** (klc of 47eeffa, main merged). SH2d3 added a field to
  `static_edges`, so klk's hirio on main can't read klc-1e83198's dumps (every job failed with
  "expected `, `"). It is now the shared cache.
- **A second cache, klc-sh5a1-6000692**, after the merge of main 132c2a1: KF5 (loans.rs) and KF6
  (viewparams.rs) change klc's dumps, and a form dumps a changed job with the cache's klc. KF5
  fixes r5.kl's panic, so its `sh5-exempt.txt` entry is gone.

### 43.3 Decisions (Claude's, for Graham to review)

1. **The classes klk is given at a run.** klc's dump gives each segment's classes after its
   runs, not the classes a run was built with. For a run, a candidate that has no run before it in
   the segment has its initial class (`Copy`, ⊤); one with a run before it has its final class.
   A candidate that runs both before and after (its class may have moved in between) is uncertain:
   a build that reads an uncertain candidate's class pends `interim-classes` (group vb, SH5c's
   classify, which computes the classes itself). On the corpus that is 15 runs of 2.5 million;
   on tests/run, one (viewstructs_skip_pair.kl, F1 at `classes`).
2. **The cfg form is its own form** (`own --only cfg`, with `--given classes,runs`). Without
   `--only cfg`, `stage own` pends every function with a body on `base` (SH5a2: own.rs, the moves
   and the loans), which the own form's ratchet accepts.
3. **`Escape`'s warnings are SH5a2's.** drops.kl reads the graph's events for the drops, and
   ignores `Escape` (klc warns from it in borrow.rs's loans, which SH5a2 ports).
4. **Fall-through and return.** borrow.rs's `expr_kind` arms end in `None`, which falls through to
   the common end: a view-typed value no arm made becomes static or untracked. `return None` returns
   none. klk spells these `FALL` and `NONE`. The Retype, Take, Slice and Atomic arms fall through, as
   klc's do. The other arms that end in `NONE` are of types that aren't views (unit, bool, integers,
   never), for which the common end also gives none.
5. **Frames.** Expressions dispatch through a table of functions, so `expr_kind`'s frame is small.
   A call's arguments are evaluated in `call_args_of`, which is inlined into `call_shared`
   (2.5 KB). The rest of a call's graph is `call_shared_rest` (7.9 KB), which is off the
   recursive path.
6. **Size.** graph.kl is 9,560 lines against the design's 5,400 for all of SH5a1, and
   cfgdump/ownstage/instreg add 1,553 more. Most of the difference comes from three things:
   - events with many fields are rows of side tables, and the printer reads them;
   - Kl has no tuple comparison and no or-pattern bindings, so those are written out;
   - borrow.rs's `Option`/`?` chains become explicit `match`es.
   cfg.kl (4,069 lines) is gone, so klk grows by about 7,000 lines.

### 43.4 The merge of main 132c2a1 (SH5b-1)

main's SH5b-1 runs check.rs's parts between hooks A and B (pipeline.kl `checked_parts`). sh5a1
has SH5a0's `front()`, so the merge moves `checked_parts` into `front()`, after hook A and before
the linux rule, as klc orders them.

- **Diagnostics.** `checked_parts`' diagnostics are marked by klc's passes (marks 1–5:
  `callonly`, `impls_keep`, `viewparams`, `obligations`, `mixed`):
  - `klk check --diag-keys` labels them with those names;
  - `--dump-at B --sh5` prints their `pass` ranges.
- **A pending function.** Where a function pends, `checked_parts` doesn't run (`sh5b-skipped`), and
  the five passes pend on their groups as before. The verdict form accepts that pend only with
  `sh5b-skipped`.
- **The graph's passes in klk check.** The graph is built, but `klk check` runs none of its passes
  until SH5a2. So `own`, `borrow`, `held_value_gates` and `hidden_names` pend on `base`, and
  `view_items` on `vb`. `a1` would now fail the ratchet. The verdict form's wildcard for the passes
  whose groups are their sites' is `base`.
- **The callonly skip test is gone.** klk runs callonly.

### 43.5 Gates (head after the merge of 132c2a1; klk built by klc-sh2d3-56a5acc, klc of the branch)

| gate | result |
|---|---|
| §4's exit: `own --only cfg` (cache klc-sh5a1-6000692, 43,130 jobs, every job judged) | 2,526,888 graphs equal, 0 differ; 861 `inst-regions` equal; 15 pending `interim-classes` (vb) |
| `own` (the ratchet) | 2,513,814 functions pending `base`; passes |
| `views` | `lt_leaves` and `t_outlives` equal on all 38,595 programs reaching B; SH5b-1's five passes equal on 43,023 (55 pend: klk's front end pends) |
| `verdict` | UNSOUND 0; refuse (klc refuses) 4,476; diagnostics equal 9,179, text-differ 4 (KNOWN); the rest pend on their groups |
| `drops` (byte-identical) | 4,471 ok, 0 differ, no `sh5-f8`/`sh5-r9`/`sh5-own` pend |
| `build --exe --bparts --every 16` | 212 byte-identical IR, 0 differ, B parts differ 0; refused: bridge sh5-f8 7, sh5b-skipped 2 |
| `keepgoing` | 7 runs, 0 wrong |
| `fail` | wrong 0; the baseline: SH5a1's own run removed 468 pends (447 build under `--trust`; klc refuses on SH5's checks); the merge removed 144 more (main's) and added 3 |
| `fixedpoint.sh --quick --dumps`, `fixedpoint-selftest` | holds; 6 cases, 0 wrong |
| `klc test klk/main.kl` | 25 passed |
| cmp.py: the branch's klc against main's klc-main-132c2a1 | 18,129 builds identical, IR 0, diagnostics 0 (11 known run differences: temporary names) |
| full oracle (under the lock) | 59,837 comparisons: every form equal except `hir` 2 differ, both SH5b-1 review probes (`d1_arraylen.kl`, `d1_generic_arraylen.kl`: an array length's closures), which main's klk at 132c2a1 also differs on (D1, being fixed on `d1fix`); pending ratchet holds |
| frames.py | a nested call costs `call_shared` 2.5 KB (it was 9.5 KB, before `call_shared_rest` was split out) |

### 43.6 SH5a1's built review and its fixes (2026-12-15)

The built review (~/.cache/kl-sh5a1-review/review.md; probes, mutants and scripts beside it): 0
BLOCKER, 1 MAJOR, 3 MINOR, 3 NIT. The graph itself was found faithful (every graph equal, the printer
whole, decisions 1–4 sound, the drops byte-identical); the builder's errors never reached `klk build`.

- **MAJOR 1: the builder's errors were ported, then thrown away.** Nothing read `Bd.errors` outside
  cfgdump.kl, so `klk build --trust` built 99 tests/fail programs (297 jobs) whose klc refusal is a
  builder error, 47 of them newly since SH5a1 (46 at `r9_move`, borrow.rs:3870, one at `mov_from`,
  3923; main's klk pended them `sh5-r9`). §43.5's "447 build under `--trust`; klc refuses on SH5's
  checks" was true of 102 of those 149 programs only.
  - **What klc does.** `check_one_in` puts the graph's errors first in the function's list, then
    runs the moves, the drops, the loans, `escape_warnings` and `overwrites` on the same graph; pass 2
    and the flow pass replace a function's list; `check_with` joins the lists and drops repeats by
    (span start, message); `held_value_gates`, `view_items` and `hidden_names` follow; and borrow.rs
    runs only where own.rs found no error. klc's stderr for such a program needs the moves and the
    loans, SH5a2's.
  - **So klk refuses by pending (the brief's minimum), not with klc's diagnostics.** `drops.run`
    pends a function whose graph carries an error (not a warning): `pending F<id>
    sh5-graph-error` (stage drops), `klk build: pending drops sh5-graph-error (N)`, exit 3. Nothing
    with a builder error is built. A builder warning alone (`raw_of_temp`, `free`'s `drop_warning`)
    refuses nothing; klk build doesn't print it yet (a `stderr@` entry, as before). SH5a2 turns the
    pend into klc's list (exit 1, klc's stderr).
  - `drops.run` builds without classes, xpart or flowing (Hunt 4); klc's list is from each
    function's last run. Where they could differ: the drops form (below) fails a
    `sh5-graph-error` pend in any program klc takes past C, and passes on the whole corpus; and on
    tests/fail the pends are the review's 99 programs plus one, `lt2u_s12_for_view_array.kl`,
    where klc refuses in own.rs (so its builder never runs) and klk's graph has an error: a pend
    of a refused program.
  - **The drops form** (stages.py `drops`) accepts `sh5-graph-error` only where klc stops before
    hook C; where klc reaches C it fails ("klk's graph has an error klc's hasn't").
  - **The site table.** The builder's sites are group `a1` (64 lines: `bind`, `expr_kind`,
    `match_expr`, `mov_from`, `place_value`, `r9_move`, `raw_of_temp`, `swap_views`, the two
    warnings included; `build` and `stmt_inner`'s internal errors never occur). borrow.rs's
    `confine_diag` (line 150) makes both the builder's error (`confine_at`, LT2x's dynamic
    holder, "...: it holds strs that aren't static") and the loans' (loans.rs 3014, "...: it
    holds" a loan), so a site line can't tell them apart: sh5.py's `site_key` keys the builder's by
    `borrow.rs:confine_at` (7 lines, the `confine_diag` heads, count 0 until a `sh5.py sites` run
    under the oracle lock recounts the table; the lock was held by a full oracle during this
    round). The verdict form counts them `diag pending a1 (klk: base)`: `klk check` still pends
    `borrow` on `base` (§43.4).
  - **`KLK_BUILD_PASSES` is not on this branch** (sh5f1's: the fail form calls a klk build of a
    program klc refuses in a pass klk build runs WRONG). **For the merge with sh5f1:** that list is
    per pass, and the builder's errors share pass `borrow` with the moves' and the loans', so
    `borrow` can't go in it. Add a site rule beside it: a klc error in pass `borrow` whose
    `site_key` group is `a1` makes a klk build of the job WRONG (sh5.py `ported_refusals`). Until
    then the ratchet catches it: such a job is `pends` in the baseline, and a build is a new entry.
  - **The baseline:** 300 jobs `builds` → `pends` (the 100 programs above, every one `pending drops
    sh5-graph-error`), and 3 `pends` for the new test (MINOR 1): 2,561 entries.
  - **The mutants that delete a builder refusal** (the review's M09, the match guard's move error,
    and M14, LT2x's dynamic confine), rebuilt on the fixes: `stages.py fail` now fails on both
    (§43.7).
- **MINOR 1: mutant survivors.** The review's probe p02 is tests/fail/sh5a1_r9_index_holder.kl
  (klc's error as its `// error:` line). Unmutated klk's graphs equal klc's on it (140 graphs, the
  cfg form), and klk build pends it (`sh5-graph-error`): `r9_root` descends through an index as
  klc's does (plainargs.rs 685), so M07's stop at an index is the mutant's, not the code's; nothing
  to fix but NIT 1. Recorded:
  - **M17** (`raw_of_temp`: an index operand not warned) survives: no reachable program found
    (the warning's 29 corpus cases never go through an index; `make()[0] as []raw u8` gets none
    from klc). A warning, not a refusal; a probe for whoever finds the form.
  - **M13** (instreg's `classes`: bound bindings ignored) is caught only by the full cfg form (6
    probe jobs); a 1-in-10 sample misses it, so a step touching instreg.kl runs the cfg form whole.
  - **M06** (holders' `through_f8` stops at a field) is equivalent: an F8 pointee reached through a
    field is a tuple, and own.rs's `why` already calls any tuple's field non-static (probes p03, p04
    give identical graphs).
- **MINOR 2: SH5a2 reads only the `Cfg`.** klc hands the later passes a `Cfg` (19 fields: `blocks`,
  `errors`, `sites`, `loop_sites`, `elem_sites`, `match_sites`, `call_sites`, `r5_sites`, `bases`,
  `temps`, `move_sites`, `rests`, `temp_locals`, `per_loan`, `lit_names`, `local_var`,
  `held_pairs`, `place_vars`, `any_flow`), all printed by sh5.rs's `cfg` and so by cfgdump.kl.
  klk's `Bd` has ~60 more builder-internal fields (`held_of`, `place_of`, `tv`, `local_vs`,
  `capture_vars`, `capture_held`, `view_roots`, `temp_vars`, `vars`, `lit_fields`, ...) whose final
  values no gate compares. **SH5a2's passes (the moves, the loans, `escape_warnings`,
  `overwrites`) must read only the fields cfgdump prints**, or extend cfgdump (and the cfg form)
  first. drops.kl reads only printed fields (`blocks`, `paths`, `temps`, `move_sites`,
  `temp_locals`, `rests`).
- **MINOR 3: frames.py** lists the graph's recursive path (`GRAPH`: `Bd.expr`, the `ek_*` arms,
  `Bd.call_shared`, `Bd.place_value`, `Bd.match_expr`, `Bd.bind` (inlined), `Bd.mov_from`,
  `Bd.block_of`, `Bd.stmt`). Measured by the review (`klk stage drops`' least stack, 500 nested
  levels; klc's nesting guard is 512): a nested call `g(g(...))` costs 2.9–3.0 KB a level more than
  main 132c2a1's klk (2,046–2,078 KB against 575 KB at 500 levels; decision 5's 2.5 KB was
  `call_shared` alone), a nested `match` 1.3 KB (767 against 447 KB at 250), a nested tuple 0.6
  KB, `if` and blocks ~0. stage-edge's chain/deep 6000 and 16384 need the stack main's klk needs
  (8 MB fails both, 16 MB passes the 6000s, 32 MB chain16384); stage drops: chain6000 6.6 → 6.9
  MB, deep6000 4.6 → 5.1, chain16384 17.8 → 18.3, deep16384 12.5 → 13.5. Nothing is near a limit
  (2.9 KB × 512 ≈ 1.5 MB).
- **NIT 1:** one `r9_root`, holders.kl's `pub fn r9_root(p, r9, e)`, shared by own.rs's `why`
  (holders.kl) and the builder (graph.kl), as klc's plainargs.rs has one.
- **NIT 2:** `Diag.fixes` are neither ported nor compared: sh5.rs's `diag_lines` drops them
  (`fixes: _`), and graph.kl's `drop_warning` lacks borrow.rs's two fixes (8060). diag.kl leaves
  fixes to SH6 (the language server).
- **NIT 3:** decision 1 over-pends a little (`class_read` is set for every call reaching the
  class lookup, a candidate or not; only an uncertain candidate's read pends). Left: sound.

### 43.7 Gates of the fixes (klk built by the branch's klc, target/release/klc)

| gate | result |
|---|---|
| `stages.py fail` | 4,576 jobs: the same 2,015, `builds` 2,060, `stderr` 21, `pends` 480, other 0; wrong 0. Against the old baseline: 303 new (`pends`: 300 + the new test's 3), 300 `builds` no longer seen; rewritten (2,561 entries), then 0 new, 0 no longer seen |
| the M09 and M14 mutants (rebuilt on the fixes, scratch worktrees removed) | `fail` exit 1 on both: M09 9 new `builds` (nested_guard, review2_gd3, review_holes, each at 3 targets); M14 51 new `builds` (17 programs, sh5a1_r9_index_holder.kl among them) |
| `own --only cfg --every 10` (cache klc-sh5a1-6000692) | 4,314 jobs: 252,675 graphs equal, 0 differ; 57 `inst-regions` equal; 1 pending `interim-classes`; exit 0. sh5a1_r9_index_holder.kl alone: 140 graphs equal |
| `drops` (the repo corpus) | 5,088 jobs: ok 4,472, differ 0, B not reached 616; 104 functions `pending sh5-graph-error`, every one where klc stops before C |
| `verdict --every 10` | 4,314 jobs: UNSOUND 0, exit 0; refuse (klc refuses) 416; diag equal 826; 58 `diag pending a1 (klk: base)` |
| `build --exe --bparts --every 16` | 318 jobs: 212 byte-identical IR, 0 differ, B parts differ 0; executables 209 identical; refused 8 (bridge sh5-f8 7, sh5b-skipped 1); klc refuses and klk builds 45 (tests/fail) |
| `keepgoing` | 7 runs, 0 wrong |
| `fixedpoint.sh --quick --dumps` | holds; B, C and D dumps identical |
| `klc test klk/main.kl` | 25 passed |
| the suite's `fail/sh5a1_r9_index_holder.kl` | passed |
| frames.py (the graph's path) | `Bd.expr` 440, `ek_calls` 712, `Bd.call_shared` 2,552, `Bd.place_value` 1,464, `Bd.match_expr` 2,008, `Bd.mov_from` 2,728, `Bd.block_of` 168, `Bd.stmt` 312 |

Not run this round: the full cfg form and the full oracle (the oracle lock was held by another
agent's full oracle), and `sh5.py sites` (it reads the whole cache, so it runs under the same lock;
its only change would be the confine lines' counts).

### 43.8 The merge of main b03c18e (SH5a0's harness: sh5a0-fix, d1fix) (2026-12-15)

main b03c18e has sh5a0-fix (02b13e0: SH5a0's full harness, §41.7), d1fix and the decisions digest.
Each side's intent is kept:

- **klk/pipeline.kl.** sh5a1's `views_section` (the `lt_leaves`/`t_outlives` records printed,
  not pended on `a1`) and its `SH5_PASS_PENDS` (`own`, `borrow`, `held_value_gates`,
  `hidden_names` on `base`, `view_items` on `vb`: §43.4). main's `front()`, marks and
  `checked_parts` were already sh5a1's. check.kl and contexts.kl (main's top-level variables' and
  handlers' closures, d1fix's `in_len`) merged without conflict.
- **klk/tools/sh5.py.** sh5a1's `BUILT = 'SH5a1'`, `site_key` and the `base` wildcard for passes
  whose groups are their sites. main's sh5a0-fix rules: `item_ok` exact spans, `pending-pass`
  backing for linux and contexts, `--klc`, and G1's `sh5b-skipped` rule. G1's check of the
  SH5b-1 passes now runs before the `KLK_CHECK_PASSES` arm, so sh5a1's copy of it there is
  removed. G1's ratchet list of skipped SH5b-1 diagnostics (`res['front']`) is fed from
  sh5a1's wildcard arm, where main fed it from its `a1` one.
- **The data files.** sh5-sites.txt is sh5a1's (main has no line that sh5a1 lacks); sh5-ratchet.txt,
  sh5-known.txt, sh5-floors.txt and sh5-exempt.txt are main's. **The ratchet is not regenerated:**
  `klk check` (the verdict form) doesn't run `drops.run`, so sh5a1's `sh5-graph-error` pends
  don't change what it refuses. The full verdict run finds the 4,484 refused-by-both jobs
  listed and seen, and front-end pending is 0. Its one "job more than sh5-ratchet.txt lists" is
  tests/fail/sh5a1_r9_index_holder.kl; the `jobs` counts are a floor.
- **fail_baseline.txt** rewritten (2,561 entries over 4,618 jobs, main's 42 sh5f_* fail probes
  `same`). Against sh5a1's baseline the only change is main's: `lt3b_m5_closure_global.kl`
  `pends` → `builds` (3 jobs; sh5a0-fix checks a top-level variable's closure, cce5ec8).
  Against main's, the changes are sh5a1's (§43.5, §43.6): `pends` → `builds` 303 (the
  `sh5-own`/`sh5-r9`/`sh5-f8` pends SH5a1 built), `builds` → `pends` 156 (`sh5-graph-error`),
  `pends` → `stderr` 6, 15 `pends` gone, 3 new for the new test.
- **sh5-sites.txt recounted** (`sh5.py sites`, under the lock): the builder's `confine_at` lines
  have 130 diagnostics (58, 12, 0, 21, 11, 24, 4), the loans' `confine_diag` lines 103 (they held
  233 between them before); `drop_report`, `step_inner` and viewparams' closure line grow by
  main's new tests. (The writer drops the `new` marks of the lines it keeps; they are put back,
  only the counts taken.)

| gate (head 135f709 plus the recount; klk built by the branch's klc) | result |
|---|---|
| `stages.py verdict` over the whole corpus, from a `git archive` copy, under the lock | 43,131 judged (43,134 expected, 3 listed twice); UNSOUND 0; 9,207 equal, 1 text-differ (z50, KNOWN); front-end pending 0; refused by both 4,484, all listed and seen; 639 `diag pending a1 (klk: base)`; exit 0 |
| `own --only cfg` over the whole corpus, same copy, under the lock | 2,527,032 graphs equal, 0 differ; 861 `inst-regions` equal; 15 pending `interim-classes` (each among its function's tags, with the builder's sites now `a1`); exit 0 |
| `drops` | 5,088 jobs: ok 4,472, differ 0, B not reached 616; 104 functions `pending sh5-graph-error`, all where klc stops before C |
| `stages.py fail` | 4,618 jobs, wrong 0; 0 new, 0 no longer seen |
| `fixedpoint.sh --quick --dumps` | holds |
| `keepgoing` | 7 runs, 0 wrong |
| `klc test klk/main.kl` | 25 passed |
| `oracle.sh --coverage-exit` (under the lock) | 59,909 comparisons, 0 differ (hir 8,977 equal); every message site reached or listed; pending ratchet 0 new; exit 0. Its note "klk/ isn't formatted" is both parents' (main's check.kl and fail probes; `klc fmt --check klk` fails at 6afeb18 and at b03c18e alike) |

## 44. SH5a2 as built: D, A and LH (2026-12-15)

SH5's third step (SH5's design §4's SH5a2 row, Revision 1): the base rules of the ownership and
borrow check. Branch `sh5a2` from sh5a1 6afeb18; klc is unchanged.

### 44.1 klk

- **klk/moves.kl** (1,265 lines): borrow.rs's `Moves` — the may/must sets (`may`'s first hit in
  `Path`'s order, `path_cmp`), the fixpoint in reverse post-order, every use's message with its
  notes and helps (a type parameter's bound and `own_where` notes); `overwrites`;
  `escape_warnings`; `path_text`/`path_ty`.
- **klk/loans.kl** (1,997 lines): loans.rs's base. It ports `State` and its join, liveness and the
  fixpoint. It ports `step_inner`'s base arms: Borrow (with LH's reservations and held loans), Copy,
  Clear, Param, Activate, Read, Write/LendHeld, Move, Call, Drop, Ret, Args (`apart`), Apart
  (`apart_swap`), and HeldUnknown (`NO_LOAN`, priority 4). It also ports `conflicts`, `conflict_at`,
  `report`, `drop_report`, `next_use`, `across_call` and `returned` (without regions). `run`
  mirrors KF5: an error about no loan carries `NO_LOAN`, and `hides` and the T6 cycle compare loans
  only when both are real.
  - A graph pends on its first later group (`pend_group`), in this order:
    - th: ElemAssign, Elems;
    - va: Captures;
    - vb: ParamHeld, Part, Made, Records, HeldWrite, Valid;
    - lt1: ParamPart, Static, a Param of a split type, or a Ret in a function with regions;
    - lt1x: Merge;
    - lt1p: Flow;
    - lt2x: Confine;
    - lt2w: a clamped Borrow.
  - It also pends vb where `struct_part_note` would note.
- **klk/holders.kl**: own.rs's `run` (`own_run`), with all of its texts: `why` and its call,
  result and holder texts, `stores_in`, `place_name`, `mark_target`. The view literals' walk under
  `active_basic` (LT2x's) pends lt2x, but only where it could matter: a raw-made str in a view
  literal, with `lt2x_now` and no dynamic holder.
- **klk/drops.kl**: the escapes (`Escape` events), for `escape_warnings`; `apply` is public.
- **klk/diag.kl**: `shown_diag`, `Diags.push`'s `$` fix, also used for own's diagnostics.
- **klk/ownstage.kl**:
  - `klk stage own --given classes,runs` (no `--only`) prints klc's `own-diags` per function and
    each run's `fn-diags`, given klc's classes and runs.
  - `check_with` is borrow.rs's `check_one_in` after the builder.
  - `run_checked` is check.rs between hooks B and C, in this order: hoist, exits,
    `fill_call_regions`, own.rs's run, the borrow check's pass 1 (`check_with` on each function,
    then the dedup by start and message), `held_value_gates` (its `+ 'a` and `'static` parts),
    and the drops applied. `hidden_names` is check.rs's.
- **klk check** runs `run_checked` on a program that the passes before B didn't refuse. Its
  diagnostics carry their passes (`own`, `borrow`, `held_value_gates`), and their texts are
  `hidden_names`' texts.
  - A function klk can't check yet is a `pending-item` on its group. The item is the function's (a
    closure's is the function it is in).
  - If the loans pend, the function's builder errors and moves diagnostics are kept: they come first
    in klc's list and don't read the loans (the SH5a1 built review's MAJOR).
  - If the graph isn't klc's, nothing of the function is kept. That is the case for a function
    that reads a held result's class (`class_read`, vb: `held_classes` is SH5c's `classify`).
  - A pass pends whole in these cases:
    - All three passes, on `front`, where the front end left something pending: a caller's graph
      would call a stand-in, and klc may stop on an error inside it.
    - All three passes, on lt1p, where the program has an F8 view, because its records are SH5f1's
      walk.
    - The borrow check and `held_value_gates`, on lt2, where the program has R9's closure structs:
      R9's walk, which klk pends, may refuse, and klc then skips the borrow check. The graph
      itself is klk's for R9 (SH5a1).
    - The borrow check and `held_value_gates`, on own.rs's pend group, where own.rs's run left a
      function pending: whether klc runs the borrow check isn't known then.
    - The borrow check and `held_value_gates`, on lt1x or lt1p, where a pending function has a
      `HeldWrite` or a `Flow`: klc's pass 2, flow passes and gates may run then.
  - Otherwise the xpart and flowing sets are empty: a store across parts is found only at a
    `HeldWrite`, and a flow only at a `Flow`, and both pend.
- **klk build --trust** runs `run_checked` too, with the R9 case run, since `--trust` says klc's
  walk accepted. Any error it finds refuses the program (exit 1, rendered as klc renders it). This
  includes a pending function's builder and moves errors, the SH5a1 review's 297 jobs among them.
  Its warnings (escape, overwrite) join klc's list before mono's. What klk leaves pending is
  trusted, so it is built.
  - On klk/main.kl, 1,402 functions pend: vb 1,384 (almost all `class_read`), lt1 11 and th 7.
    The check costs little: the build's time is within noise. The passes run after the peak
    (in `drops`, at 95.5 MiB) and add nothing to it. The peak itself rose, though, with klk's own
    source: 120.6 MiB at x86_64 and 119.6 MiB at klausscpu, against 116.1 and 115.6 at SH5a1
    (the built review's measurements, MINOR 2). Both are over §37's 115 MiB ceiling, which SH5a1
    first crossed; see 44.5.
- **graph.kl** names the `Cfg`, the fields cfgdump prints. moves.kl, loans.kl and ownstage.kl read
  only those, the inputs and the build's status (the SH5a1 review's MINOR 2). loans.kl's
  `var_local` is sized from `local_var` now, not from the builder's `vars`.

### 44.2 The harness

- **The own form** (`stages.py own`, sh5.py `own_one`) runs `klk stage own --given classes,runs` on
  klc's B dump. It compares, line for line with klc's `site` lines left out:
  - each function's `own-diags`;
  - each run's `fn-diags`;
  - for a run pending at the loans, klk's `pre-diags` (the builder's errors and the moves');
  - for a run whose graph reads a held class, `nocls-diags`: that graph built without the classes,
    as klk build and klk check build it.

  The last two must be the start of klc's list. The rest of klc's list must be from the loans,
  `escape_warnings` or `overwrites`: a site outside borrow.rs's `Builder` and `Moves` impls and
  `drop_warning`, read from klc's source (`late_site`). A pending function or run must name a
  group whose step isn't built (the ratchet), and the group must be among the function's tags.
  Two tags are new:
  - lt1 for a function with regions;
  - lt2x for every function where `admitted ... lt2x_now true` (own.rs reads `active_basic` then).

  klc's error where klk neither gives nor pends it is UNSOUND.
- **The verdict form.**
  - `own`, `borrow`, `held_value_gates` and `hidden_names` are klk check's passes
    (`KLK_CHECK_PASSES`).
  - A pass pend on them must name an unbuilt group, or `front` where klk's front end left
    something pending.
  - A `pending-item` on `sh5-G` passes the ratchet.
  - A `mixed` skipped with a pending function pends on `front` (its group, base, is built).
  - A whole-pass pend of `borrow` or `held_value_gates` made for a pending function's events
    (`run_checked`'s `later`) must name their group, read from klc's own pass-1 graphs: lt1x if
    one holds a HeldWrite, else lt1p if one holds a Flow (the built review's MINOR 3, mutant M22).
    Before, any unbuilt group passed. A check by klc's sites doesn't work here: R9's and F8's
    pends hold back diagnostics of every group, and a HeldWrite's held-back diagnostic can have an
    lt2x site.
  - The diagnostics both give must be in klc's order, program-wide (MINOR 3). The own form already
    compares each function's list in order.
- `BUILT = 'SH5a2'`.
- `mixed_inst` and `recursive_views_inst` are lt2u's (decision 2).
- sh5-sites.txt: own.rs:run's 8 heads are base (decision 1).
- `SH5_FAILS=FILE` writes every harness failure.
- **fail_baseline.txt**: 593 `builds` entries are gone, because klk refuses them now. 51 `stderr`
  entries are new: klk refuses but gives fewer diagnostics, the rest being in functions it pends.
  The first 21 were checked by hand; for each, the missing diagnostics are in a `pending-item`.
  Each `builds` entry is judged per diagnostic by the fail form itself (`builds_covered`, the
  built review's MINOR 1). klc's `--sh5` dump at B gives every error and its pass. Each error
  must lie in a function `klk check` pends on an unbuilt group, or in a pass it pends on one.
  After B, that is the pass's own group (sh5.py's PASSES or its site's). An entry that fails
  this is WRONG. A program's pending items alone prove nothing, because the prelude pends in
  every program.

### 44.3 Decisions (Claude's, for Graham to review)

1. **own.rs:run's eight message heads are base, not lt2x** (sh5-sites.txt). They come from
   `stores_in` (own.rs 502–568), from `run`'s walk of assignments (443–455) and from `place_name`
   (570ff), with no LT2x condition:
   - the field of a struct literal that isn't a view (519);
   - array literals and repeats (525, 528);
   - an enum variant that isn't a view (537);
   - LT1's `'static` parameter (555, LD31, ported here);
   - a `[dyn]str` append (561);
   - fields, elements, globals and pointees.

   Only `run`'s view-literal walk (459–474), under a dynamic holder or `active_basic`, is LT2x's.
   It shares two heads ("the field _", "a value of"), so it is split by condition: klk runs the
   dynamic-holder case and pends lt2x where `active_basic` could matter. X4's `local_stores` only
   removes errors.
2. **R3's move of `mixed_inst` and `recursive_views_inst` to SH5a2 is undone.** They are mono's
   (mono.rs 183, 230), and `klk check` stops at B, so they pend on lt2u, SH5h's mono form. They are
   not marked `not-run`, which the harness keeps for sh3 and debug passes. The checker's
   `recursive_views` is sh5f1's (recviews.kl). Until the merge it pends base, so the ratchet fails
   on it in the verdict and views forms: 43,130 failures in each, every one that pend, and nothing
   else.
3. **A held result's class.** `held_classes` is SH5c's `classify`, so klk builds graphs without
   classes. A function whose graph reads one (`class_read`) pends vb. Its builder's errors and its
   moves' diagnostics are reported all the same: on the whole corpus, built without classes, they
   are klc's list's start (`nocls-diags`), and the rest are loans'.
4. **`--trust` with SH5a2.** klk build refuses on what it finds and builds what it pends. Since
   klc accepted, the walks klk pends found nothing, and the borrow check runs where klk check pends
   it whole (R9's walk, own.rs's pend).
5. **Whole-pass pends name the cause's group, not each diagnostic's site group.** Their cause is
   a later step's mechanism (pass 2, the flow passes, R9's walk), not the diagnostic.
6. **`held_value_gates`' `+ 'a` and `'static` parts are ported.** They read only signatures. The
   xpart and flowing parts pend with the borrow check.
7. **For SH5f1's merge**, `KLK_BUILD_PASSES` gains `own`, `borrow` and `held_value_gates` (SH5a2).
   §43.6's rule makes a build WRONG for a klc error whose site group is ported, unless `klk check`
   pends it. That exception is a pending item, or a pass pended whole, as the verdict form checks.
   It is judged per diagnostic (inside the item's span), never per program: every program has
   pending prelude items (the built review's caveat).

### 44.4 Gates (head 129a2c2 and the harness after it; klk built by klc-sh2d3-56a5acc, klc of the branch)

| gate | result |
|---|---|
| §4's exit: `own` (cache klc-sh5a1-6000692, 43,130 jobs, every job judged) | own-diags 2,514,046 equal, 0 differ (6 pend lt2x); fn-diags 2,078,445 equal, 0 differ; pending: vb 338,184, th 95,831, lt1 14,137, va 366, lt1p 142, lt2x 30, lt1x 6; pre-diags 401,633 equal; nocls-diags 124,720 equal; UNSOUND 0; tags hold |
| `verdict` | UNSOUND 0; diagnostics equal 12,432 (9,179 at SH5a1), text-differ 4 (KNOWN); refuse (klc refuses) 6,103 (4,476); the ratchet's failures are the checker's `recursive_views` pending base (43,126 jobs, decision 2) and the floor `diag pending (front end)` 31 > 25 (the front end's `d` items, 30, and `contexts`, 1: none of SH5a2's) |
| `views` | the passes and records equal as at SH5a1; the ratchet's failures: `recursive_views` pending base (43,078), nothing else |
| `drops` (byte-identical) | 4,471 ok, 0 differ |
| `build --exe --bparts --every 16` | 212 byte-identical IR, 0 differ, B parts differ 0; executables 209 byte-identical, 0 differ |
| `test` | 52 programs, 0 differ |
| `keepgoing` | 7 runs, 0 wrong |
| `fail` | wrong 0; the baseline 2,558 → 2,011 entries: 593 `builds` gone (klk refuses), 51 `stderr` added and 5 gone (klk refuses with fewer of klc's diagnostics, the rest pending; none with more); each of the 1,767 `builds` left is `klk check` exit 3 with an SH5 pend |
| `fixedpoint.sh --quick --dumps`, `fixedpoint-selftest` | holds (s2 == klc at both targets; dumps B, C, D identical); 6 cases, 0 wrong |
| `klc test klk/main.kl` | 25 passed |
| klk/main.kl, `build --trust --emit-ll` | peak 120.6 MiB (x86_64), 119.6 MiB (klausscpu), against 116.1 and 115.6 at SH5a1. The rise is klk's own source, not the passes, and it is over the 115 MiB ceiling (44.5, MINOR 2). The time is within noise |
| full oracle (`oracle.py`, under the lock) | tokens, ast, modules, merged, sigs equal (0 differ); hir 8,968 equal, 2 differ: ~/.cache/kl-sh5b1-review/probes/d1_arraylen.kl and d1_generic_arraylen.kl, the front end's array-length closure that main's d1fix (80b63db) fixes, not yet in this branch; the pending ratchet holds (c 0, d 59); every message site reached or listed |
| frames.py | the checker's path unchanged; SH5a2's passes walk graphs and lists, not expressions recursively |

### 44.5 SH5a2's built review (~/.cache/kl-sh5a2-review/review.md): approve with fixes

The review found 0 BLOCKER, 1 MAJOR, 5 MINOR and 7 NIT. 27 mutants were run: 13 killed, 7
equivalent or unreachable at SH5a2, 7 real survivors (see below).

- **MAJOR 1, fixed.** The used-after-move error's note on another method's own `where` was looked
  up on the moved path's type. klc (borrow.rs:7528) looks it up on the type parameter. moves.kl
  now passes `Type.Param(pp)`. The review's two probes are tests/fail/sh5a2_ownwhere_tuple.kl
  (klc's note, which klk lacked) and sh5a2_ownwhere_compound.kl (no note, which klk added).
- **MINOR 1, fixed.** buildscheck.py proved nothing, because every program pends prelude items. The
  fail form now judges each `builds` entry per diagnostic (44.2). Decision 7's exception is
  judged the same way.
- **MINOR 2, recorded; the plan's text corrected (44.1).** klk/main.kl's peak is 120.6 MiB at
  x86_64 and 119.6 MiB at klausscpu (116.1 and 115.6 at SH5a1). That is over §37's 115 MiB
  ceiling. The cause is klk's own source growing (SH5a2 adds about 5,000 lines), not SH5a2's
  passes: they run after the peak, which is in the front end's check of the bigger main.kl, and the
  same klk on SH5a1's tree peaks as SH5a1's did. A memory step follows SH5a2's main merge. It is for
  Graham, as SH5 will add about another 10,000 lines.
- **MINOR 3, fixed.** The verdict form now checks two things (44.2):
  - the order of the diagnostics both give;
  - that a whole-pass pend made for a pending function's HeldWrite or Flow names lt1x or lt1p as
    klc's own graphs give it. This kills M22, checked with a stand-in klk that swaps the group.

  The group check found a bug in klk. `run_checked` took `later` from the first pending function
  with a HeldWrite or Flow, so a Flow in an earlier function hid a HeldWrite in a later one. It
  pended on lt1p where klc's graphs give lt1x (7 jobs in the every-10 sample). Any pending
  HeldWrite gives lt1x now. The always-failing `recursive_views` ratchet goes with the sh5f1
  merge.
- **MINOR 4, fixed.** The review's mv1, c1 and o1 probes are tests/fail/sh5a2_moved_part_read.kl
  (M24, unsound), sh5a2_global_view_calls.kl (M06) and sh5a2_diag_order.kl (M19, M20). tests/fail
  is in the own and verdict forms' corpus and in the fail form at all three targets.
- **MINOR 5, fixed.** moves.kl's `held_text` returned the bare name for a field projection on a
  holder that isn't a struct (a `*VS` view parameter). klc goes on with the local's type. It was
  latent: Held roots come only from vb or lt1, which pend.
- **NIT 1, fixed.** `LState.vid`'s none was -3, which equals `vid_phi(0, 1)`. It is `NO_VAL`
  (-2^62) now.
- **NIT 2, fixed (a comment).** The packing of loan keys and Vids assumes fewer than 2^24 paths,
  events and value variables per graph, far above a graph's sizes.
- **NIT 3, recorded.** klc's debug-only `HeldUnknown` note isn't ported. That is right against a
  release klc.
- **NIT 4, recorded.** A function whose loans pend, or that reads a held class, gets no escape or
  overwrite warnings from klk, so `klk build --trust`'s stderr can lack klc's warnings. It
  affects warnings only. They come with the loans when those groups are built.
- **NIT 5, recorded.** klc's dedup also sees the loans diagnostics of functions klk pends, so a
  later identical (start, message) could survive in klk (a closure against the function it is
  in). The key is `format(lo, " ", msg)`, which is unambiguous for real messages.
- **NIT 6, fixed (a comment).** `Ev.Activate`'s check is dead in both compilers: `check_it` is
  false at every emission. It is ported as it is.
- **NIT 7, recorded.** A pending function's item spans its closures, so in the verdict form a
  closure's diagnostic counts as pending. The own form compares the closure's own fn-diags and
  backstops it.
- **Surviving mutants.** The cycle rule of `hides` (M07) is unexercised at base: the known cycle
  programs pend vb. M23 (an own pend in klk check not pending borrow) has low impact. The rest
  are equivalent at SH5a2 (M01, M03, M08, M13, M15, M17, M21).
- **Gates after the fixes** (klk built from the fixes):

  | gate | result |
  |---|---|
  | own `--every 5` (8,628 jobs) | own-diags 505,504 and fn-diags 417,004 equal; 0 differ, 0 UNSOUND, 0 harness failures |
  | verdict `--every 10` (4,315 jobs) | 0 UNSOUND, the order and group checks hold; the only failures are `recursive_views` pending base (every job, until the sh5f1 merge) |
  | fail (4,588 jobs) | wrong 0, 0 new against the baseline. Each of the 1,767 `builds` entries is covered per diagnostic |
  | `klc test klk/main.kl` | 25 passed |

  The five new tests/fail programs are equal in the own and verdict forms, and klk's stderr on
  them is byte-identical to klc's.

### 44.6 Main merged (d175d8a: SH5a1's review fixes, d1fix, SH5f1)

- **`sh5-graph-error` gives way in builds.** `klk build` runs `run_checked`, which reports the
  builder's errors in klc's order (builder, moves, loans, escape, overwrite; deduplicated by start
  and message) and refuses on them. drops.kl's `sh5-graph-error` is left only in `klk stage
  drops`, the drops form's stage.
- **SH5f1's walks.**
  - `klk build` ran R9's walk and F8's walk after the bridge (SH5f1) and exited on their errors.
    Now an error of either skips only the borrow check, as in check.rs, and own.rs's errors join
    it in the refusal.
  - `klk check` runs both walks too (their keys are `r9_walk` and `f8walk`). Where the front end
    left something pending, they pend on `front`.
  - So `run_checked` no longer pends F8 programs whole on lt1p, nor the borrow check on lt2 for
    R9's closure structs.
- **F8 under the loans.** klc runs `check_one_in`, the drops' analysis with it, under `with_f8`.
  `run_checked` now does the same, with `f8_enter`/`f8_leave` around each function's analysis
  and checks.
  - Of the 60 F8 `builds` entries SH5f1 added, 15 are now `same`: klk refuses as klc does.
  - The other 45 (15 programs at 3 targets) are excused per diagnostic: klc's loans error lies in
    a function klk pends on vb (11 programs) or th (3), or in a borrow pass pended on lt1x (1,
    lt1pc_br_n02_t6_two_holders.kl).
- **`front()`'s 10 marks.** `recursive_views` is the front end's (recviews.kl). klk check's keys
  read `pass_at` up to `marks[9]`. The checker's pend on base (decision 2) is gone.
- **KLK_BUILD_PASSES and the sites.**
  - own, held_value_gates and hidden_names are added at SH5a2, and `base` is added to
    `KLK_BUILD_GROUPS` on pass borrow.
  - The fail form's `builds_covered` merges SH5f1's `ported_refusals` rule with the per-diagnostic
    check (44.5, MINOR 1). A klc error in a pass klk build runs, other than SH5a2's, or at an a1
    site, makes a build WRONG. Errors in SH5a2's passes, and at borrow's base sites, are excused
    only where `klk check` pends that diagnostic.
  - The a1-style mutant for base passes klc's "cannot append to" loans errors over. The fail form
    calls it WRONG on klk/tools/fail-probes/sh5a2_base_append.kl ("klc's error borrow 83 97
    'cannot append to `xs` ...' is in no item or pass klk pends").
- **The ratchet.** Regenerated by `verdict --write-floors` from a whole-corpus run under the lock.
  - Refused by both: 4,496 → 6,646 (+2,150).
  - Front-end pends listed: 0 → 47,005. These are the diagnostics in SH5a2's pending functions and
    passes, which main's `front` list now counts.
  - Floors: refuse (klc refuses) min 6,646; diag pending (front end) max 0. SH5a2's own pends
    aren't the front end's.
- **fail_baseline.txt** went from 2,396 to 1,825 entries:
  - 308 `builds` and 303 `pends` are gone. klk refuses the first. The second were klk exit 3
    pends: main's `sh5-graph-error` and the like.
  - 51 `stderr` entries were added and 11 removed. Each added one is "klk lacks N of klc's", the
    rest pending.
- **Gates after the merge** (klk built from the merge by klc-sh2d3-56a5acc, klc of the branch; the
  whole-corpus forms and the oracle under the lock):

  | gate | result |
  |---|---|
  | own, whole corpus (43,146 jobs) | own-diags 2,515,151, fn-diags 2,079,248, pre-diags 401,887 and nocls-diags 124,808 equal; 0 differ, 0 UNSOUND, 0 harness failures |
  | verdict, whole corpus | 0 UNSOUND, 0 harness failures; diagnostics equal 13,070; text-differ 1 (KNOWN); refuse (klc refuses) 6,646; front end 0; the ratchet as above |
  | views, whole corpus | 0 harness failures |
  | `build --exe --bparts --every 16` | IR 222 byte-identical, 0 differ, B parts 0; executables 219 byte-identical; klk refused 0 (F8 programs build now) |
  | `test`; `keepgoing`; `fixedpoint-selftest` | 52 programs, 0 differ; 7 runs, 0 wrong; 6 cases, 0 wrong |
  | `fixedpoint.sh --quick --dumps` | holds |
  | `fail` | 4,636 jobs, wrong 0; baseline 1,825 entries (sh5a2_base_append.kl, added after: its 3 jobs `same`) |
  | `klc test klk/main.kl` | 25 passed |
  | full oracle (under the lock) | every form equal, hir 8,988 of 8,988 included (d1fix's two probes are equal now); pending ratchet holds (c 0, d 0); exit 0 |
  | klk/main.kl peak, `build --trust --emit-ll` | 120.3 MiB (x86_64), 121.0 MiB (klausscpu), over the 115 MiB ceiling as before (44.5, MINOR 2) |

## 45. SHM1: klk's memory on its own source, 117 → 97 MiB (2026-12-15)

(MiB, as §37: `/usr/bin/time`'s KiB over 1024.) Branch `shm1` from main d175d8a. klc unchanged;
klk's outputs unchanged (below). Files: ast.kl, parser.kl, check.kl, contexts.kl, pipeline.kl,
lower.kl, spill.kl, and one-line readers in merge.kl, names.kl, dump.kl.

### 45.1 Measured first

klk/main.kl's peak (`klk build --trust --pinned --emit-ll`) had grown from §37's 103.5 MiB to
117.3 MiB on main, past the 115 MiB ceiling, with the source (+5.6% source → +8.6 MiB): the
front end's peak at the end of checking, the whole AST and the whole HIR held together.

- **What was held at the peak** (a temporary build that freed `ck`'s parts one by one after
  checking, each followed by `malloc_trim(0)`, the RSS given back; x86_64-linux, KiB): the AST
  37,600 (its expressions 24,656: 395,594 × 64 B; statements, patterns, types, blocks, ids
  ~12,000); the HIR 41,700 (expressions 30,396: 388,671 × 80 B; the rest 11,304); the sources
  6,484 (4.3 MB of text, line starts, `read_file`'s slack); `g.funcs` 5,080; `g.tys` 4,764;
  `ck.items` 2,484; `g.sy` 2,312; `ck.funcs` 2,260; `g.m` 1,840; `ck.regions` 1,140; the binary
  and the rest ~9,600.
- **99.3% of the AST's expressions are in function bodies** (392,770 of 395,594), and the
  checker checks the functions in the order they were parsed (`Ck.functions`, `g.m.items`). The
  passes after `check` (callonly, viewparams, expand, recviews, linux_library_uses) never read the
  AST; the handlers' rules read only `ast_marks` (the `wait until` and `critical` spans and each
  body's span).
- **With the front end's peak gone, the lowering was next** (113.7 MB): the globals' text
  (string constants, panic locations: 6.68 MB for 47,655 locations and 7,706 strings) was held
  to the end of the functions and then copied whole into the head.
- **glibc's dynamic mmap threshold** (not changed, a finding): run with
  `MALLOC_MMAP_THRESHOLD_=131072` (a fixed threshold) klk's peak is 89.4 MB instead of 102 MB,
  and after parsing 51.9 instead of 55.7. glibc raises its threshold to each large block freed,
  so later middle-sized blocks come from the heap, where their doublings leave holes. klk can't
  set it: `mallopt` is glibc's, and the board's static musl has none (Kl has no conditional
  compilation). Decision 3.

### 45.2 What changed

- **Lever 1, the AST's expressions given back as the bodies are checked (ast.kl `Exprs`).**
  `Ast.exprs` is no longer one `[dyn]Expr` but chunks of 2^16 expressions (4 MiB). The parser
  records each outermost function body's expression ids (`Exprs.body`: the block, `lo..hi`).
  `Ck.functions` releases a body when its function is done, checked or pending (`release`,
  after `closures_in_block` on the pending path). A full chunk all of whose bodies are released
  goes: the few expressions in it outside bodies (constants, array lengths, handlers' bodies,
  defaults) are copied into `kept` (a `HashMap` by id), and its pages are given back with
  `madvise(MADV_DONTNEED)` (spill.kl `give_back`) before the block is freed, so the memory
  returns whether the C library unmaps the block or keeps it in its heap. `Exprs.at(i)` reads a
  live chunk, else `kept`, else panics ("an expression of a function's body read after the body
  was checked"): a stale read is a crash, never stale data, as reading the freed AST after
  checking already was. If the bodies weren't recorded in order (never seen), nothing is
  released. Chunk size measured: 2^13 and 2^14 peaked 7–8 MB higher, 2^17 2–5 MB higher.
  The accesses are three methods (`at`, `set`, `push`; 32 sites, most of them check.kl's
  `ast_kind`/`ast_span`). Expressions the checker adds (`arg$i` names, `|()|` closures) go to
  the last chunk, which is never released.
- **Lever 2, the AST freed before the checker's later passes (pipeline.kl `front`,
  contexts.kl).** `check` notes the `critical` spans before releasing bodies (`Ast.crits`,
  `note_crits`); `contexts.ast_marks` now returns them, the `wait until` spans and the bodies'
  spans (`AstMarks`), and `front` drops the rest of the AST (statements, patterns, types: ~12
  MiB) right after `check`, before `checked_parts`, the expansion passes and the handlers'
  rules, which take the marks (`contexts(&ck, &am)`). (Before, run_cmd dropped it after them.)
  **So the AST is gone after `front` for every command that runs it, `klk check` included**
  (which never dropped it before), and for every pass between the checker and the handlers'
  rules: `checked_parts`, `linux_library_uses`, `expand`, `recviews`, SH5's walks and passes
  (SH5a2's ownstage, loans, moves included), `contexts`, then the bridge and the rest. A
  function body's expressions are gone earlier still, once the checker has checked that
  function (lever 1). **Later SH5 steps must read the HIR, or marks taken in `front` before the
  drop (as `ast_marks` is), never the AST**; a read of it panics (`Exprs.at`'s message, or an
  index out of bounds in the other arenas), only on programs big enough to give a chunk back
  unless the stress gate (§45.7) runs. (SHM1's review, MINOR 2; the same note is in `front`.)
- **Lever 3, the globals' text spilled (lower.kl `Ir`, SH4-4's spill file).** Between
  functions, when the globals' text passes a MiB, it goes to the spill file as a run of its own
  (`Ir.globals`; the functions' pieces are now runs too, `Ir.fruns`), and the rest at the end;
  `write_to` writes the head, the globals' runs, `mid` (what wasn't spilled, the trampolines),
  the functions' runs, the tail. Each run is whole definitions, so whole lines, and the lazy
  types' scan reads the whole file as before. Without a spill file (`klk stage lower`) it is
  moved into `mid`, never copied.

### 45.3 Before and after

klk/main.kl, `klk build --trust --pinned --emit-ll -o FILE`, `/usr/bin/time` %M, KiB (MiB), two
runs each; "main's source" is d175d8a's tree (`git archive`), the branch's has ~300 lines more:

| | main's klk (d175d8a) | shm1's klk |
|---|---|---|
| main's source, x86_64-linux | 119,184 / 120,020 (116.4 / 117.2) | 98,248 / 98,340 (95.9 / 96.0) |
| main's source, klausscpu-linux | 119,728 / 119,876 (116.9 / 117.1) | 99,924 / 99,084 (97.6 / 96.8) |
| the branch's source, x86_64-linux | 120,296 / 120,644 (117.5 / 117.8) | 99,992 / 100,012 (97.6 / 97.7) |
| the branch's source, klausscpu-linux | 119,496 / 120,780 (116.7 / 117.9) | 99,000 / 99,476 (96.7 / 97.1) |
| fixedpoint.sh's s2 (MB as it prints) | 109 / 109 (main 132c2a1's log) | 96 / 97 |
| `--dump-at B / C / D`, x86_64-linux | 108–109 MB | 95 / 96 / 95 MB |

`KLK_PHASES=1`, main's source, x86_64-linux (klausscpu-linux within 1 MiB), MiB, RSS at each
phase's end / the peak so far:

| phase ends | main's klk | shm1's klk |
|---|---|---|
| parse | 54 / 54 | 56 / 56 (the chunks: the arena's last 4 MiB reserved, `kept`) |
| collect | 62 / 62 | 64 / 64 |
| check | 115 / 115 | 94 / 97 |
| ast (the AST dropped) | 86 / **117** | 87 / 97 |
| bridge, drops, mono | 90, 92, 94 / 117 | 89, 91, 93 / 97 |
| lower | 78 / 117 | 65 / **97** (globals spilled) |

The peak is now the end of checking and the lowering, level (~97 MiB each). Time: unchanged
(main's source, 6 interleaved runs each, medians: x86_64-linux 1.665 s → 1.64 s wall, 1.64 →
1.62 s CPU; klausscpu-linux 1.675 → 1.675 s wall, 1.65 → 1.66 s CPU).

Margin under 115 MiB: ~18 MiB; under SH5's +4–5% source more (~10,000 lines, +5 MiB at the
past rate, less now that the AST's expressions don't stack on the HIR) the peak stays near
100–102 MiB.

### 45.4 Gates

klk built by klc-sh5-6000692 (main's src, lib and runtime); the forms that link at
klausscpu targets with the worktree's own release klc (same source; 6000692's binary looks for
clang beside a removed worktree). "main's klk" is d175d8a's, built the same way.

| gate | result |
|---|---|
| klk's outputs, main's klk against shm1's, on main's source and on the branch's | `--emit-ll` at both targets and `--dump-at B/C/D` at both: byte-identical (also `-o -`) |
| `fixedpoint.sh --quick --dumps` | holds: s2 identical to klc's at both targets (96/97 MB), dumps B/C/D identical |
| `fixedpoint.sh --quick --checked` | holds: s2c identical at both targets, leak check 0 outstanding (19,494,908 allocated and freed) |
| `stages.py build --exe --bparts --every 16` | 319 jobs: IR byte-identical 220, differ 0, B parts differ 0; executables 216 identical, 0 differ; klc refuses: both 47, klk builds 48. Output identical to main's klk's |
| `stages.py lower --every 16` | 222 compared, 222 byte-identical (the in-memory `mid`) |
| `stages.py dumps --at B/C/D` | B: 253 the same, 0 differ. C: 9 differ, D: 3 differ, all `own_instances` (LT2u's records), and main's klk prints the same, byte for byte: not this step's |
| `stages.py test` | 52 the same, 0 differ (as main's klk) |
| `stages.py keepgoing` | 7 runs, 0 wrong |
| `stages.py fail` | 4,621 jobs, wrong 0; against the baseline 0 new, 0 no longer seen |
| `stages.py own --every 10`, `own --only cfg --every 10`, `verdict --every 10` (cache klc-sh5a1-6000692) | exit 0; UNSOUND 0; cfg: 253,719 graphs equal, 0 differ; verdict: 785 diag equal; every count identical to main's klk's |
| `klc test klk/main.kl` | 25 passed |
| klk/tools/spilltest.sh | 18 checks, 0 failed |
| `oracle.sh --coverage-exit` (under the lock) | exit 0: 59,986 comparisons, 0 differ (tokens 8,182, ast 22,448, modules and merged 5,685, sigs and hir 8,993 equal; the AST printer's known 64 MB chains as recorded); hir items 941,859 functions the same, 0 differ, 0 pending wrongly; every message site reached or listed; pending ratchet 0 new. Its "klk/ isn't formatted" is main's check.kl (unformatted at d175d8a too; the files this step changes are formatted) |

### 45.5 Decisions for Graham

1. **The released AST is a rule for later code.** A function's body's expressions can't be
   read once the function is checked: a later pass of the checker that wants another
   function's body (a note quoting a callee's code, say) must read it before `release`, or the
   release must move. It is loud (a panic naming `Exprs.release`), and indexing `tree.exprs[i]`
   no longer compiles (`at(i)`), so new readers are seen. Accept?
2. **`madvise` in klk** (spill.kl `give_back`, `MADV_DONTNEED` on a chunk's whole pages just
   before it is freed): an `unsafe` C call, in glibc and musl alike. Without it the release
   gives back nothing when glibc's moving mmap threshold has put a chunk in its heap (measured: the
   peak 2–3 MB higher without it at 4 MiB chunks, 6 MB at 1 MiB ones). Accept?
3. **glibc's fragmentation, not taken:** a fixed mmap threshold would take ~13 MB more off the
   PC's peak (89 MB measured with `MALLOC_MMAP_THRESHOLD_=131072`). klk can't set it on its own
   without a glibc-only call, which the board's static musl link refuses (Kl has no per-target
   code). Options: nothing (the board's musl is unaffected anyway; the PC's peak is ~97 MiB);
   or set the variable in the scripts that measure (fixedpoint.sh), which would only hide it.
   Recommended: nothing.
4. **Not done, if more is ever needed:** the other AST arenas released the same way
   (statements 3.5 MiB, patterns, types and ids ~2 MiB each: ~9 MiB off the end of checking);
   the HIR's `Expr` from 80 to 64 bytes (RegAccess and `Slice` out of line: −6 MiB, but in the
   HIR's readers, sh5a2's files among them); the sources' 6.3 MiB (only diagnostics and the
   lowering's locations read them).

### 45.6 After main 928e34d (SH5a2) was merged in

- **The merge.** Only the plan conflicted (§44 and §45 both appended; §44 first). pipeline.kl
  merged by itself: the AST is still dropped in `front` after `contexts.ast_marks`, and sh5a2's
  `let g8 = ck.g.f8;` and ownstage run stay where sh5a2 put them.
- **No AST readers after the checker in sh5a2's code.** ownstage.kl, loans.kl, moves.kl,
  holders.kl, f8walk.kl, r9walk.kl, recviews.kl (and graph.kl, drops.kl) read the HIR
  (`p.hir.exprs`), never `tree.`; their only `ast.` uses are the types `ast.List` and
  `ast.BinOp`. Every reader of the expression arena compiles under `Exprs.at`, and a read of a
  released body would panic: none happens in any gate below.
- **Peak RSS, KiB (`/usr/bin/time -v`, two runs), main 928e34d's klk against the merged klk:**

  | source | target | main's klk | shm1's klk |
  |---|---|---|---|
  | main 928e34d's | x86_64-linux | 122,852 / 123,212 (120.0 / 120.3 MiB) | 101,688 / 101,548 (99.3 / 99.2) |
  | main 928e34d's | klausscpu-linux | 123,968 / 124,172 (121.1 / 121.3) | 102,656 / 102,700 (100.3 / 100.3) |
  | shm1's (merged) | x86_64-linux | 124,240 / 124,848 (121.3 / 121.9) | 103,540 / 102,820 (101.1 / 100.4) |
  | shm1's (merged) | klausscpu-linux | 124,700 / 124,668 (121.8 / 121.7) | 102,728 / 102,204 (100.3 / 99.8) |

  KLK_PHASES (main's source, x86_64-linux, MB, RSS / high-water): main's klk check 117/117,
  ast 88/**120**, lower 79/120; shm1's klk check 96/97, ast 89/97, mono 96/97, lower 67/**99**.
  sh5a2 added ~3 MiB to both, so the peak is ~100 MiB (≤ 105). Wall times are within the
  machine's noise (2.1–3.4 s for both klks; the PC was loaded).
- **Byte identity.** On main's source and on the merged source, both targets: `--emit-ll` and
  `--dump-at B/C/D` from main's klk and shm1's klk are byte-identical. The PC's stage-2 digests
  (shm1's klk on its own source): klausscpu-linux c1e70cbf…0f517d, x86_64-linux aa6808be…8d7423.
- **Gates** (the worktree's release klc, built from the merged src; each stages.py/sh5 form run
  with both klks, and every count is the same):

  | gate | result |
  |---|---|
  | `fixedpoint.sh --quick --dumps` | holds: s2 identical at both targets (100 / 99 MB), dumps B/C/D identical |
  | `fixedpoint.sh --quick --checked` | holds: s2c identical at both targets; leak check 0 outstanding (24,866,012 allocated and freed) |
  | `stages.py build --exe --bparts --every 16` | IR byte-identical 222, differ 0, B parts differ 0; executables 219 identical, 0 differ |
  | `stages.py fail` | 4,639 jobs, wrong 0; against the baseline 0 new, 0 no longer seen |
  | `own --every 10`, `own --only cfg --every 10`, `verdict --every 10` (cache klc-sh5a1-6000692) | exit 0, UNSOUND 0; own-diags 252,211 equal; graphs 253,486 equal; verdict diag 1,217 equal; identical to main's klk's |
  | `klc test klk/main.kl` | 25 passed |
  | `oracle.sh --coverage-exit` (under the lock) | exit 0: tokens 8,187, ast 22,439, modules and merged 5,680, sigs and hir 8,988 equal, 0 differ (the AST printer's known 64 MB chains as recorded); hir items 942,112 functions the same, 0 differ, 0 pending wrongly; every message site reached or listed |
- **Board (stage 3) not run.** The board check (board-run.sh `--spill` under both board locks)
  was refused by the session's permission classifier before it started; nothing touched the
  board. The `madvise` call (spill.kl `give_back`) is plain libc and musl has it, but whether
  it returns pages on the board, and the board's peak against SH4-5's 84.7 MiB, are still to
  be measured: `klk/tools/board-run.sh --klk1 KLK1 --spill` from the repository root.

### 45.7 The review's fixes (~/.cache/kl-shm1-review/review.md: 0 BLOCKER, 0 MAJOR, 2 MINOR, 3 NIT)

- **MINOR 1, gate coverage.** At the real chunk size (2^16 expressions) no corpus program gives
  a chunk back, so only klk/main.kl exercised the release, and it never reads a kept expression:
  the review's mutant M2 (drop no kept expression) passed every gate.
  - **The chunk size at run time:** the hidden `KLK_EXPR_SHIFT=N` (4 to 20; else 16), read once
    in `Exprs.new`. It changes no output: klk/main.kl's IR at both targets is byte-identical at
    N = 4 (16-expression chunks; 116 MiB, the kept map holding ~1% of every chunk).
  - **The stress gate, `stages.py chunks --klk K [--shift 4] [--every 16]`:** klk must report
    chunks gone at 2^N on tests/run/closures_every.kl (its `exprs:` line); then `build --exe
    --bparts --every 16`, `fail`, `test`, `keepgoing` and `dumps --at B|C|D` run once as they are
    and once with KLK_EXPR_SHIFT=N, and each must print the same bytes with the same exit.
    Decided by Claude, for Graham: an environment variable, not a klk build with another
    constant, so the gate needs no second klk build and the knob can't reach an output.
  - **The peak ratchet, in every fixedpoint.sh run:** stage 2's peak RSS at each target must be at
    most klk/tools/peak-ceiling.txt's, 112,640 KiB (110 MiB: today ~101 MiB, leaving the rest of
    SH5 room under 115); stage 2 now runs with KLK_PHASES=1, and its `exprs:` line must show a
    chunk gone ("chunks gone 0" fails: the review's M8/M10, a parser that records bodies out of
    order, turn the release off with no other sign).
  - **Checked:** M2 (no `kept.insert`) panics in the stress gate's first step (closures_every at
    16-expression chunks: "read after the body was checked") and passes fixedpoint as before;
    M10 (the parser records `lo - 1`) fails the ratchet's release check on klk/main.kl ("bodies
    given back 0 of 4343; chunks gone 0 of 7; the bodies are out of order") and the stress
    gate's first step. Both mutants were built and run, then removed.
  - **The review's padded probes** (probes/sw: 108 programs of ~600 KB, ~80k padding
    expressions each; probes/x: 4 MB) are too big for the corpus; they stay in
    ~/.cache/kl-shm1-review/probes with its sandwich.py. The stress gate covers what they
    found, on the corpus itself.
- **MINOR 2, documentation:** lever 2 above and `front`'s comment now say the AST is gone
  after `front` for `klk check` too and for every pass after the checker, and that later SH5
  steps must read the HIR or marks taken in `front`.
- **NIT 1:** `Exprs` counts bodies given back and chunks gone; with KLK_PHASES=1 `front` prints
  `exprs: 410759 in chunks of 65536; bodies given back 4342 of 4342; chunks gone 6 of 7` (klk's
  own source), and "; the bodies are out of order: nothing is given back" when `sorted` is off.
  The ratchet gates it.
- **NIT 2:** `Exprs.set` on a given-back chunk panics with `at`'s message.
- **NIT 3 (the board):** left for Graham (§45.6).
- **Gates** (head below; klk built by klc-sh5-6000692, the worktree's release klc for the forms):

  | gate | result |
  |---|---|
  | byte identity against 377a6f3's klk, klk/main.kl | `--emit-ll` at both targets and `--dump-at B/C/D` identical; also at KLK_EXPR_SHIFT=4 |
  | `fixedpoint.sh --quick --dumps`, with the ratchet | holds; s2 peaks 103,316 / 103,120 KiB (≤ 112,640); chunks gone 6 of 7 at both targets; dumps identical |
  | `stages.py chunks` (shift 4, every 16) | holds: closures_every at 16-expression chunks: bodies given back 50 of 50, chunks gone 34 of 36; build (IR, B parts, executables), fail, test, keepgoing, dumps B/C/D: the same bytes and exits at both sizes. (dumps C and D exit 1 at both sizes, 9 and 2 `own_instances` records: pre-existing, as in §45.4, main's klk prints them too) |
  | `stages.py fail` | 4,639 jobs, wrong 0; against the baseline 0 new, 0 no longer seen |
  | `klc test klk/main.kl` | 25 passed |

### 45.8 The ceiling raised to 118 MiB (2026-12-15)

SH5d (in flight) peaks at 109.5 MiB on the PC, at the 110 MiB ceiling, and the rest of SH5 adds
source. What the ceiling protects is the board: 121 MB of RAM, swapping to the SD card above
~100 MB (SH4 design §1.6). The one paired measurement (SH4-5, §40) had the PC at ~104 MiB and the
board at 84.7 MiB, about 0.8×, so 118 MiB on the PC is ~95 MiB on the board. Over it the board run
swaps (slower, outputs unchanged). Graham decided to raise the ceiling to 118 MiB (120,832 KiB)
rather than run a second memory step now; SHM2 (branch `shm2`, a WIP commit releasing the other AST
arenas, unfinished and untested) is parked. To revisit: the board run (SHM1's, still not done)
gives a second PC/board pair; levers left are §45.5's (other arenas ~9 MiB, source text ~6 MiB,
HIR `Expr` 80 → 64 bytes ~6 MiB).

### 45.9 The board run at main a8a2a73 (SHM1 on the board, 2026-12-15)

`klk/tools/board-run.sh --klk1 KLK1 --spill` (KLK1 built by klc from a8a2a73; Graham gave the board
for these runs on 12-15). The fixed point **holds** on the board at both targets:

| target | digest (= the PC's s2) | board wall | board peak RSS | swap in use, start → peak |
|---|---|---|---|---|
| klausscpu-linux | 119ddc06…4421, **identical** | 17 min 20 s | 83.5 MiB | 12.4 → 75.6 MiB |
| x86_64-linux | 2c83a2a0…fae, **identical** | 17 min 20 s | 83.6 MiB | 12.4 → 75.6 MiB |

Against SH4-5's run (§40: 10 min 41 s, 84.7 MiB, swap peak 51–56 MiB) with about the same PC peak
(~103 MiB then and now; SHM1's release offsets the source SH5a1–SH5h-1 added): the board's RSS is
capped by its RAM as before, but ~20 MiB more goes to swap and the wall time is +62%. So the PC
peak is not a good proxy for the board's swap, and the 0.8× ratio of §45.8 was RSS capped by RAM,
not a ratio. Not yet explained (klk takes the page size from `getpagesize()`, so the board's 64 KiB
pages are not the cause by themselves). Still under the design's 30 minutes. To look at when memory
work resumes: per-phase RSS on the board (KLK_PHASES=1 with klk-kc), whether `give_back`'s madvise
frees there, and SHM2 (parked, `shm2`).

### 45.10 The ceiling raised to 128 MiB (2026-12-18)

SH6h (§76) embeds the library and runtime in both programs (klk/libtext.kl), which adds about
2 MiB to stage 2's peak: 121,144 / 121,476 KiB against the 118 MiB ceiling, which main already came
within 0.9 MiB of. Graham's standing plan since §45.8 (the board self-compile is a one-off proof,
2026-12-16) is to raise the ceiling when a step crosses it rather than spend a step on memory, so
klk/tools/peak-ceiling.txt is now 131,072 KiB. At the measured board/PC ratio (~0.8) that is about
100 MiB on the board, where the self-compile swaps more and is slower but stays correct. The memory
options of §45.8 (SHM2's parked work, moving dumpide.kl into klc-tools) remain if it matters later.

## 46. SH5b-2: loans' TH half, and the rest of SH5b (2026-12-15)

Branch `sh5b2` from sh5a2 cec6f3a. SH5's design §4's SH5b row, its second half (SH5b-1, §39, did
callonly, viewparams and the obligations): loans.rs's milestone TH, and whatever else of the SH5b
groups (th, j, va, cc, e) klk still pends. At sh5a2 that is th (95,843 fn-diags pending in the
own form) and va (366: `Captures`, J's `apart_captures`).

### 46.1 Scope and approach

- **loans.kl, TH's state:** `State`'s `apart` (the facts), `eloans`, `taint` and `inh`, with
  their part of the join and of the fixpoint's cut to the live variables. A holder `(Var, path)`
  is interned per graph (a `Paths` of the loans' own); nothing iterates holders where the order
  could reach a message (the facts are sets, the families maps), so interning order is enough
  (R9). `taint`'s `(block, event)` pairs keep klc's order as `b * 2^24 + i`.
- **The events:** `th_vars`, `th_origin`, `th_dead` and `th_direct`; `step`'s kill of the dead
  variables' facts; `parts_step` whole (Copy, Clear, Param, Valid, Part, Borrow, Made,
  ElemAssign, and V-b's ParamHeld and J's ParamPart arms, which only pending graphs reach); `fire`;
  `run`'s report of the element assignments' errors where the tuple is used.
- **The checks:** `apart_elems`, `apart_captures`, `apart_elem_assign`, `leaf_store` (LT-S's store
  inside a leaf: TH's machinery, refused where it is made), with `holders_apart`, `children`,
  `own`, `own_at`, `valid`, `holders`, `type_at`, `proven`, `unproven`, `elem_pair_conflict`,
  `tuple_place`, `overlapping_sets`.
- **What stays pending:** `pend_group` no longer pends th (ElemAssign, Elems) or va (Captures).
  `Made`, `Valid` and `Part` are milestone TH's events (borrow.rs's `Ev` docs), whose V-b part is
  `origin`/`vbid`, read only by V-b's and LT1+'s arms (`held_write`, `store_back`, `store_is_flow`,
  `ret_class`), which pend: they no longer pend vb. A `Part` with a `narrow` (LT1b-2's narrowing
  of a split value) pends lt1. ParamHeld, Records, HeldWrite stay vb; ParamPart lt1 (§2.4).
- **The harness:** `BUILT = 'SH5b'`; the tags give `Made`, `Valid` and `Part` both th and vb, a
  `Part` with a narrow lt1; `KLK_BUILD_GROUPS` gains th, j and va (borrow's sites of loans.rs);
  stages.py's `builds_covered` excuses them as `base`'s, per diagnostic. sh5-sites.txt's
  `apart_elem_assign` line marked base goes to th.

### 46.2 Decisions (Claude's, for Graham to review)

1. **Made, Valid and Part (without a narrow) are TH's, not V-b's.** §2.4 tagged them vb; klc's
   own docs make them TH's, and their V-b data is read only in arms that pend. Without this a
   tuple literal (`Elems` then `Made`) would still pend, and TH's port would be untested.
2. **LT-S's `leaf_store` is ported here,** though LT-S is SH5d's row: it is `elem_pair_conflict`
   on an ElemAssign with `in_leaf`, nothing of LT1's.
3. **ParamPart stays lt1** (§2.4), though klc's comment calls it milestone J's: a closure body's
   capture, a parameter's loan with a field. Moving it is small; it isn't in this step.
4. **A pass klk pends whole isn't judged by its text** (the verdict form): where `borrow` pends
   on lt1x or lt1p (a pending graph with a `HeldWrite` or a `Flow`), klc's later passes (pass 2,
   the flow passes) replace pass 1's diagnostics, so klk's pass-1 text (without LT1+'s "went into
   ... (a store effect)" notes) isn't a text-differ for sh5-known.txt; counted apart.
5. **The views form's records at A and B** (`records-a`: the obligations as pushed; `verdicts
   call_only|result_only`, `view_verdicts`) were the last j/va pends: klk's `--sh5` section now
   prints them (pipeline.kl `records_a`, `verdict_records`), compared line for line, with klc's
   `stmt` field masked (klk doesn't keep `stmt_lo`, §39 decision 2). Where `checked_parts` is
   skipped (a function pends), they and the five passes pend on the front end.

### 46.3 As built

- **Size:** klk/loans.kl +2,313 lines (TH: State's facts, eloans, taint, inh with join and the
  live cut; th_dead, th_direct; parts_step's every arm; fire; apart_elems, apart_captures,
  apart_elem_assign, leaf_store and their helpers); pipeline.kl +136 (the records); sh5.py +56,
  stages.py +3.
- **Pends left:** none on th, j, va, cc or e in the own, verdict or views forms over the whole
  corpus. klk/main.kl under `klk check`: th 7 → 0 pending items, vb 1,444 → 1,371, lt1 11 → 12.
- **Mutants** (20 single-site, loans.kl's TH port; own form `--every 4`, verdict `--every 10`):
  17 killed (T01 has_fact never, T02 join's none_theirs, T03 the live cut (time-out: no
  convergence), T04 kill all holders at ElemAssign, T06 fire never, T07 no taint, T08
  elem_cleared never, T09 holders_apart unread, T10 elems' fresh pair, T11 pair skip's parents,
  T12 Made's elements, T13 valid's read-only rule, T14 captures' skip, T17 Copy's taint, T18
  tuple_place's parameter, T19 ElemAssign's eloans split, T20 Part's inh), several UNSOUND.
  3 survive and are equivalent (T05 and T15 also the whole corpus's own form): T05 (derive's `dies`: the facts it skips die
  with `src` at the same event), T15 (th_dead's kill: a TH-dead variable's facts and records are
  never read again, so keeping them changes nothing; corrected after the SH5b-2 review's NIT 1:
  klc's doc calls TH's liveness a superset of `liveness`'s, which it isn't, since `transfer`
  makes a view struct's live drop a read and `th_vars` doesn't, so the facts at a block's end
  can differ), T16 (children's
  incomplete family: `State::eloans` never holds one, klc's debug_assert).
- **A V-a fix the new records found:** viewparams.kl and callonly.kl read a type's parameters with
  `types.params_in` (types.rs's, through a dyn pointer's trait arguments), where klc's
  viewparams.rs and callonly.rs use generic.rs's `params_of` (not through them; klk's
  `expand.params_of`). In `fn feed<T>(s: *dyn Sink<T>, x: T)` klk gave T's V-a reason as "its
  parameter type `*dyn Sink<T>` holds `T` in another type", klc the body's use (probe c10.kl,
  the one `view_verdicts` record that differed). Five call sites changed.
- **Gates** (head after main 3f3077a merged; klk built with klc-sh2d3-56a5acc; the forms over the
  whole corpus under the lock):
  - own form: 43,143 jobs; fn-diags equal 2,372,784, own-diags equal 2,515,315, pre-diags
    108,515 and nocls-diags 124,866 equal; pending only vb 117,460, lt1 35,834, lt1p 956, lt1x
    522, lt2w 620, lt2x 198 (fn-diags), lt2x 6 (own-diags); 0 differ, 0 UNSOUND, 0 failures. (At
    sh5a2: th 95,843 and va 366 pending.) Run with the klk before the V-a fix below, which
    doesn't reach this form (it starts from klc's B dump); `--every 20` with the fixed klk: the
    same, 0 differ.
  - verdict form: diag equal 17,972, 0 UNSOUND, 0 failures; text-differ 1 (sh5-known.txt's) and
    49 in a pass pending whole (decision 4). `--write-floors`: refused by both 6,646 → 9,709
    (+3,063); front-end pends listed 47,005 → 42,054.
  - views form: every pass equal, `records-a` equal 43,091, `verdicts call_only|result_only` and
    `view_verdicts` equal 38,608 (4,483 klc doesn't reach B), lt_leaves and t_outlives equal;
    pending only f8walk lt1p and r9_walk lt2 (4,483, klk refuses before B); 0 failures.
  - `stages.py fail`: 4,639 jobs, the same 3,306, wrong 0; the baseline rewritten 1,825 → 1,333
    (504 `builds` gone: klk refuses as klc does; 21 stderr entries gone; 33 new stderr entries,
    programs klk now refuses with fewer of klc's errors, the rest in functions pending vb or lt1
    (those looked at: tuplehole_review, tuplehole_families, tuplehole_literal,
    closures_capture_aliases) or LT1+'s notes in a pass pending whole (lt1p_s02)); after the
    merge 0 new, 0 gone.
  - `build --exe --bparts --every 16`: 222 IR identical, 0 differ, B parts 0 differ, 219
    executables identical; `test` 52 the same; `keepgoing` 7 runs, 0 wrong;
    `fixedpoint-selftest` 6 cases, 0 wrong; `chunks` holds (its `dumps --at C|D` fail alike at
    both sizes, 9 and 2 `own_instances` records, as with sh5a2's klk: SH5h's).
  - `fixedpoint.sh --quick --dumps`: holds; s2 identical at both targets, dumps B, C, D
    identical; the peak ratchet: s2 102,604 KiB (x86_64-linux), 104,812 KiB (klausscpu-linux),
    ceiling 112,640. `klc test klk/main.kl`: 25 passed.
  - full oracle `--coverage-exit` under the lock: exit 0; sigs and hir 9,106 inputs equal; hir
    966,607 functions the same, 0 differ, 0 pending; every message site covered. (Its "klk/ isn't
    formatted" is main's: check.kl from SHM1, and two fail-probes that don't parse.)
  - klk on klk/main.kl (`build --trust --emit-ll`): 103,592 KiB peak, 2.3 s (x86_64-linux);
    105,316 KiB (klausscpu-linux).
- **Left for later:** main's klk/check.kl isn't `klc fmt`-clean (SHM1's; not touched here).

## 47. SH5h-1: mono's instance checks, early (2026-12-15)

SH5h's mono half, started early (SH5's design §4's "in parallel" note: h's `recursive_views` and
`Shapes` can start early). Branch `sh5h1` from main 3f3077a; klc is unchanged. Another builder is on
`sh5b2` (loans' TH half), so loans.kl isn't touched here.

### 47.1 What klc runs after `instantiate` (mono.rs 168–222), and what is ported now

In this order, each later one only where nothing before it refused (`has_errors`):

1. `recursive_views_inst`: lt2u.rs `recursive_views` on the types mono made. recviews.kl (SH5f1)
   reads `Names`; it gets a `Tys` form and runs in mono too. **Ported.**
2. `admitted_instances` and `lt2u_admitted`: mono's `reach` list (every instance made or reached,
   by whom, and whether by an admitted call), LT2's admitted set and LT2u's (G1's seeds, the reach
   fixpoint), and `own_ids`, the checked ones. No loans. **Ported** (the design gave the first to
   SH5e; decision 1).
3. `backstop` and `unaccounted` (LT2's refusals of a plain view given to a template outside the
   audited set, and to an instance no route accounts for). No loans. **Ported** (decision 1).
4. `check_instances` (lt2u.rs 1028–1125), on `own_ids`, after their regions (`inst_regions`, G3)
   and `own_instances`:
   - G4's marks; `Shapes` (G2a's `formable` on every local and node, G2e's views of views, G2b's
     device kinds, the closures' LD615/LD619, G6′'s function values, LT2w's `iter_mut()`);
     LD636 (an instance reached from klc's library may store only through a lone `var self`);
     G8's arm 2 (`set_call`: a call into LT2's set replays its admission, else refused; admitted
     calls get fresh call ids above `last_call_id`). None reads a loan. **Ported.**
   - Then own.rs's run and borrow.rs's `check_funcs` on the instances (G2c, G2d). These are SH5a2's
     ported passes (holders.kl `own_run`, ownstage.kl `check_with`), run on the instances with the
     same pends as run_checked's (below). **Ported as a driver; what reads loans' later groups pends.**
5. `mixed_inst` (V-a's `mixed_in` on the instances): ported at SH5b-1, but run before 1–4; it moves
   after them, guarded as klc's.

What waits for SH5h proper: `klk check` running mono at all (it stops at hook B; until then the
views and verdict forms keep these passes pending on lt2u, as now), trust mode's end, and every
instance check that pends below.

### 47.2 The instance check's pends (R5's list for this step)

An instance is checked as a function is in run_checked. These are pend points, never assumed
away:
- own.rs's run on an instance returns a group (lt2x's `active_basic`): `klk stage mono` stops the pass
  there (whether klc's borrow check runs isn't known) and prints
  `pending-pass check_instances sh5-G`; `klk build --trust` runs on, as run_checked does.
- an instance's graph pends (the builder), reads a held class (`class_read`, vb), or its loans pend
  on a group (`pend_group`, the loans' pends): `pending-item F<id> sh5-G`, its builder's and moves'
  errors kept (they come first in klc's list).
- program-wide, for the borrow part: klc seeds the instances' check with the last whole-program
  check's xpart and flowing sets (borrow.rs `check_funcs`). Those are non-empty only where some
  graph has a `HeldWrite` (xpart) or a `Flow` (flowing), each of which pends. So the borrow part
  pends whole on lt1x where any function's graph in the program has a `HeldWrite`, else on lt1p
  where one has a `Flow`, and on lt1p in any program with an F8 view (`p.f8`; own.rs's F9 and the
  builder's `with_f8`).

`klk stage mono`'s diagnostics are then: every pass before `check_instances` whole; the instance
check's diagnostics, which must be in klc's range (in order) but may be fewer where it pends; and,
where klc's range has no error, everything after it, as klc's.

### 47.3 The harness

- **The mono form, unmasked** (stages.py `mono`): `mask_sh5` is gone. `own_instances`,
  `inst_regions`' count, `admitted`, `last_call_id` and the fresh call ids are compared. klc's D dump
  is taken with `--sh5` (its section left out of the comparison) for its pass ranges. Every
  diagnostic in `mono`, `recursive_views_inst`, `backstop`, `unaccounted`, `check_instances` and
  `mixed_inst`, and `late`'s that mono.kl runs, is klk's to give. A klc error klk neither gives nor pends
  is UNSOUND (exit 4). A pend must name an unbuilt group (the ratchet). `--probes N` also runs the
  probe corpus (every Nth probe).
- **`klk stage mono`** runs `fill_call_regions` again on the C dump's program (the regions aren't in the dump; their count
  is, and must agree), so the instances' graphs have the admitted calls' regions.
- **`klk build --dump-at C|D`** prints `inst_regions`' count (it printed 0): the 9 and 2
  `own_instances` differences of §45.4 were this, and `own_instances` never being computed.
- sh5.py: `backstop` and `unaccounted` (and mono.rs:backstop's site) move from lt2 to lt2u
  (decision 1).

### 47.4 Decisions (Claude's, for Graham to review)

1. **SH5e's mono half moves here** (the coordinator's call, 2026-12-15): `reach`,
   `admitted_instances`, `lt2u_admitted`, `backstop` and `unaccounted`. `own_instances` needs the
   first three. The other two sit between `recursive_views_inst` and `check_instances`, and
   `check_instances` runs only if they refuse nothing. Without them the mono form couldn't be
   unmasked soundly. SH5e is left with R9's closures only.
2. **The instances' borrow check pends program-wide** on a `HeldWrite` or `Flow` in any graph, or an
   F8 program, rather than reading klc's whole-program xpart and flowing sets: klk has neither
   until SH5d and SH5f, and the over-approximation pends only.
3. **`klk check` still stops at hook B.** Running mono in it is SH5h proper.

### 47.5 As built

- **klk** (Kl lines, net of moves): instcheck.kl (new, ~800: `Shapes`, `set_call`, LD636, G4's
  marks, `identity`, the own.rs/borrow.rs driver with §47.2's pends); mono.kl (+~520: `reach`,
  `cur_admitted`, `admitted_instances`, `lt2u_admitted`, `backstop`, `unaccounted`,
  `check_instances`, the pass ranges, in klc's order with its `has_errors` guards; `mixed_inst`
  moved after them and guarded); check.kl (plainargs' LT2 helpers moved from `Ck` to free `pa_*`
  functions on a `Tys`, so mono and instcheck call them: a move, ~±280); recviews.kl (`Tys` form,
  `recursive_views_in`); types.kl (`formable`, `holds_marked`); hirio.kl (`sh5_records` also reads
  J's and V-a's verdicts from the `--sh5` section: `unaccounted` and `mixed_inst` read them);
  main.kl and pipeline.kl (the C/D `inst_regions` count; stage mono reads the `--sh5` records and
  makes the regions again).
- **`klk stage mono`** prints `mono-pass NAME FROM TO` for each of mono's five passes (klc's
  `--sh5` ranges) and its pends; with `--trust` (`klk build`) the whole-program graphs aren't built
  (they only decide `klk stage mono`'s program-wide pend).
- **sh5.py**: the five passes are `KLK_BUILD_PASSES` (SH5h-1): a klc refusal in `recursive_views_inst`,
  `backstop`, `unaccounted` or `mixed_inst` is one `klk build` must give (`stages.py fail`);
  `check_instances` is excused per diagnostic where `klk check` pends it (`BUILD_PER_DIAG`, as
  SH5a2's passes), since `klk check` still pends it whole on lt2u. `pipeline.kl`'s
  `SH5_PASS_PENDS` pends `backstop` and `unaccounted` on lt2u.
- **Found on the way:** `klk stage mono` read no verdicts (J's, V-a's) and told no text as klc's
  library (`texts_lib` empty), so `unaccounted` refused what J's verdicts account for
  (tests/run/lt2_g09_any_ref_closure.kl) and E's `collect` refusal stayed in the library's line
  (tests/fail/collect_*_fail.kl, five of them, and a probe): the masked form hid both. Fixed
  (hirio.kl `sh5_records`, `load_texts`).

### 47.6 Gates

klk built from c67e1d2 (the later commits add tests only).
- **mono form**, whole corpus under the lock (`--probes 1`): 42,015 programs x targets (36,914
  probes without seeds, the repo's with seeds 1, 2): ok 17,392, **differ 0, UNSOUND 0**, C not
  reached 24,623. Diagnostics equal in mono 75, recursive_views_inst 3, backstop 11,
  check_instances 104, mixed_inst 16, late 260; `own_instances` compared in 185; D equal 17,065.
  The instance check pends (klc's range compared as a subsequence) in 214 jobs: klc accepts there
  165, refuses 38 (klk gives part of it in 11); pends by group: vb 135, lt1x 71, lt1 47, lt1p 20,
  th 14, lt2x 2.
- **own / views / verdict**, whole corpus under the lock (43,145 jobs): all pass, 0 differ (own: own-diags equal 2,515,376, fn-diags equal 2,079,421; views: every pass equal;
  verdict: diag equal 13,070, mono's passes pending on lt2u 223 (`klk check` stops at B), the one
  KNOWN text-differ (z50), ratchet held: 6,646 refused by both, 47,005 front-end pends). The first
  verdict run failed on the new test's site (a check_instances message whose head names its file):
  added to sh5-sites.txt, rerun clean.
- **dumps** at B / C / D: 258 / 165 / 149 the same, 0 differ (C had 9 differ, D 2: §45.4).
- **fail**: 4,639 jobs, wrong 0; the baseline loses 123 `builds` entries (41 programs x 3
  targets that klk build now refuses as klc does, in mono's passes); 0 new.
- **build --exe --bparts --every 16**: 319 jobs, IR byte-identical 222, differ 0, B parts differ
  0; executables identical 219, differ 0. **test** 52 the same; **keepgoing** 7 runs, 0 wrong;
  **chunks** holds; **klc test klk/main.kl** 25 passed.
- **fixedpoint.sh --quick --dumps**: holds; s2 identical at both targets; dumps B/C/D identical;
  peak 101,084 / 103,932 KiB (x86_64 / klausscpu-linux), ceiling 112,640.
- **oracle.sh --coverage-exit** under the lock: exit 0; tokens, ast, modules, merged, sigs, hir all 0 differ (hir items 967,690
  the same); every site reached or listed. (`klk/ isn't formatted` is main's too: the four
  fail-probes klc fmt can't parse; main's check.kl was also unformatted, this branch's isn't.)
- **Mutants** (17, each a build of klk): killed by the mono form 13 (Shapes' AddrOf and `box`
  refusals, `set_call`'s refusal, LD636, the fresh ids, the `has_errors` guard before
  check_instances, backstop, recursive_views_inst, the `own` filter, `reach`, `iter_mut`, the
  verdicts' reading; the told-once dedupe by the new tests/fail/sh5h1_shapes_told_once.kl).
  Survivors, each explained: own.rs's errors stopping the borrow part (m06), the program-wide
  lt1x/lt1p pend (m07), own.rs's group pend (m13): in every corpus job where they would matter the
  instance's borrow part pends anyway (its graph or loans on vb/th/lt1), so nothing differs until
  loans' later groups are ported. m06 can't be killed at all while decision 2 stands: own.rs's
  only refusal is a store, whose `HeldWrite`/`Flow` pends the borrow part program-wide (lt1p), so
  a klk that went on would print nothing more. tests/fail/sh5h1_own_stops_borrow.kl (the review's
  base-only m06c) pins nothing today; it is the test for when lt1x and lt1p are built.
  `unaccounted` skipped (m10), first a survivor (klc's `unaccounted` refuses in no corpus job, and
  no program can reach it: it is the backstop's default behind J, V-a, J-b, LT-S, LT2 and LT2u's
  routes, plan §38.37.16), is now killed by the review fix's doctored dump (§47.7).

### 47.7 The built review's fixes (2026-12-15)

The review (0 BLOCKER, 1 MAJOR, 5 MINOR, 4 NIT) found the port faithful line by line and decision 2
sound. Fixed on `sh5h1`, all in the harness and tests (klk's sources are unchanged):
- **MAJOR 1**: the mono form let klk drop a `Shapes`, `set_call` or LD636 refusal whenever anything
  pended (a mutant without set_call's drop-code refusal passed). klk pends only after those found
  nothing, so a klc check_instances error at lt2u.rs's `check_instances` site (the `--sh5` dump's
  `site` record) that klk lacks beside a pend is now UNSOUND; the review's mutant R03 is caught
  (UNSOUND on tests/fail/sh5h1_set_call_drop_code.kl, its probe s11).
- **MINOR 1**: the pend excuse is per instance: a klc error klk lacks is excused only where it lies
  in a function klk pended (`pending-item F<id>`, by its span in klk's D dump); a borrow.rs one
  also where the pass pended whole (`pending-pass`), never an own.rs one (own.rs's run pends per
  instance). An UNSOUND job now counts as differing too.
- **MINOR 2**: §47.6's m06 wording corrected (above).
- **MINOR 3**: `unaccounted`'s refusal is pinned by the mono form's start: tests/run/lt2_g09's C
  dump with J's verdicts emptied must make `klk stage mono` refuse in `unaccounted` with klc's text
  (stages.py `routes_refuse`); it kills m10. backstop needs no doctored dump: the corpus reaches it
  (11 jobs) and its mutants died.
- **MINOR 4, 5**: the review's probes, each agreeing with klc in the fail gate and the mono form, in
  tests/fail: sh5h1_set_call_drop_code (s11), sh5h1_defer_told_once (x06, kills R10),
  sh5h1_for_ref_view_of_view (a04, kills R12), sh5h1_fn_value_static (a05),
  sh5h1_alloc_view (a06), sh5h1_iter_of_view_of_view (a10, kills R05), sh5h1_reason_once (s08,
  kills R01); two of their messages' heads added to sh5-sites.txt.
- **NIT 1, recorded, not done**: klc's whole-program xpart and flowing sets (the instances' seeds,
  exactly LAST_XPART and LAST_FLOWING) are in the `--sh5` section's `final` line, but only in a B
  dump (recorded between hooks B and C); `klk stage mono` reads a C dump, so using them would need
  a second klc dump per job and the form to splice it in. Not cheap: decision 2's program-wide pend
  stays (it over-pends in 28 of the review's 31 such jobs; sound). SH5h proper, with klk's own
  sets once SH5d and SH5f build them, narrows it.
- **NIT 2**: the form compares klk's `mono-pass` ranges with klc's: all of them, and where klk
  pends the instance check, those before it and its start.
- **NIT 3**: in the m10 wording (above). **NIT 4** (R07, R15 unreached) is noted as coverage.

Gates after the fixes (klk built from the same sources): the mono form over the whole corpus
under the lock, 42,023 jobs, **differ 0, UNSOUND 0** (its `routes` check holds; the instance
check pends in 215 jobs: klc accepts there 165, refuses 38, klk gives part of it in 12); R03 now
UNSOUND on sh5h1_set_call_drop_code, m10 fails `routes`, R10 differs on sh5h1_defer_told_once;
fail 4,666 jobs, wrong 0, 0 new; dumps B / C / D 257 / 165 / 146 the same, 0 differ;
fixedpoint `--quick --dumps` holds (peak 101,540 / 105,120 KiB); `klc test klk/main.kl` 25
passed; the verdict form, full, under the lock: exit 0 (diag equal 13,071, 6,647 refused by both:
sh5h1_fn_value_static is refused by `klk check` too, so it joins sh5-ratchet.txt's list).

### 47.8 Merged with main 662c841 (SH5b-2)

Merge only. The instance driver calls ownstage `check_one`, whose loans pend through main's
`pend_group`, so the instances' check now reaches TH's arms as functions' does: the mono form's
th pends went 14 → 0 (lt1 48 → 94, vb 136 → 104: instances now get further, to later groups).
sh5.py's merged tables keep both: `BUILT = 'SH5b'`, th, j and va in `KLK_BUILD_GROUPS`, the mono
passes in `KLK_BUILD_PASSES` and `BUILD_PER_DIAG`. The fail baseline (main's, 1,333 entries) loses
the same 123 `builds` entries as before (1,210). The ratchet needed no rewrite: refused by both
9,710 (main's 9,709 and sh5h1_fn_value_static).

Gates: the mono form, whole corpus under the lock, 42,023 jobs, differ 0, UNSOUND 0; the verdict
form, full, under the lock, exit 0 (diag equal 17,973; the ratchet held); own `--every 5`
(8,632 jobs) exit 0; fail wrong 0, 0 new; dumps B / C / D 257 / 165 / 146, 0 differ; chunks
holds; build `--exe --bparts --every 16`: IR differ 0, executables differ 0; fixedpoint `--quick
--dumps` holds (peak 105,136 / 106,508 KiB, ceiling 112,640); `klc test klk/main.kl` 25 passed;
the oracle `--coverage-exit` under the lock: exit 0, every form 0 differ, every site reached or
listed (`klk/ isn't formatted`: only the four fail-probes, as on main).

## 48. SH5c: V-b1 and VBH, the held classes (2026-12-15)

Branch `sh5c` from sh5b2 728df54 (§47 is SH5h-1's, on its own branch). SH5's design §4's SH5c
row: what klk still pends on vb. At sh5b2 that is a graph with a `ParamHeld`, `Records` or
`HeldWrite` (`pend_group`), a conflict where `struct_part_note` would note, every function whose
graph reads a held result's class (`class_read`: klk had no `held_classes`; 1,371 items on
klk/main.kl) and the `view_items` pass.

### 48.1 Scope and approach

- **loans.kl, V-b's state:** `State`'s `origin` and `vbid` (their join, the live cut,
  `origin_step`, `whole_origin`), the view parameters' held loans (`ParamHeld`, not split: a
  split one is LT1b-2's and pends lt1 by its `Param`), `held_write` with `store_back`,
  `store_is_flow` for a store's `Flow`, `struct_part_note`'s note and help, and `classify` /
  `ret_class`.
- **Two later decisions `held_write` consults, ported as decisions only:** LT1x's `cross_part`
  (its refusal notes are part of V-b's error text; an accepted store sets `cross`) and LT1+'s
  `flow_case` (pure: regions, labels, roots). What they decide stays pending where it
  matters: an accepted cross-part store makes klc run pass 2 (the borrow check and the gates
  pend whole on lt1x); an accepted flow applies `flow()` (SH5f's: the function pends lt1p
  where the store's `Flow` applies). Without them every V-b refusal would pend, since every
  refused store reaches `cross_part` and is followed by a `Flow`.
- **borrow.rs's `held_candidates`, `held_classes` and `view_items`** (in ownstage.kl, beside
  `run_checked`): the worklist as klc's, callees first; each candidate's graph built with the
  classes then, its loans `classify`d.
- **R2's pending propagation:** a candidate whose run pends (its graph's later events, or a
  later group met while classifying) has no class (never the start value); a candidate whose
  run reads one has none either (`pending-by` the root); a function whose pass-1 graph reads
  one pends on the root's group, and `view_items` pends whole where it would read one.
- **klk check and klk build** compute the classes before pass 1 and build every graph with
  them; `class_read` no longer pends. `view_items` runs after `held_value_gates` (its key).
- **The harness:** the own form runs `klk stage own --given runs` (no `classes`): klk replays
  klc's `held_classes` runs in klc's order with its own `classify`, prints its `classes` line,
  and also its own worklist's (`classes-klk`), both compared with klc's; the cfg form's
  `interim-classes` pend goes (the class between two runs is klk's own now). `BUILT = 'SH5c'`;
  `KLK_BUILD_GROUPS` gains vb.

### 48.2 Decisions (Claude's, for Graham to review)

1. **`cross_part` and `flow_case` are ported now as decisions** (LT1x's and LT1+'s, SH5d's
   and SH5f's rows), so that V-b's refusals are judged; their effects (pass 2, `flow()`) stay
   pending.
2. **`Records` is LT1b-2's** (a split result's records, R3, `seed`): it pends lt1, not vb; the
   tags give it both.
3. **A candidate with two held view parameters and no regions:** klc's `ret_class` takes
   `held_loans.values().next()`, a `HashMap`'s first, which is no fixed order. klk takes the
   first `ParamHeld` of the graph. *Superseded by KF7* (§48.4, the built review's MAJOR 1): klc
   judged such a candidate child or place at random; both now take the source parameter's
   entry.
4. **A split view parameter's `ParamHeld` is LT1b-2's too** (`split_loans`, its placeholders
   and records): klk pends it lt1, and the harness tags every `ParamHeld` lt1 as well as vb
   (the event line doesn't tell a split one), as decision 2 does for `Records`.
5. **The verdict form's later-group rule** (which group a whole-pended borrow pass names): with
   V-b judged, a function with a `HeldWrite` no longer pends by itself, so klc's pass-1 events
   no longer decide it alone: a nonempty final xpart (klc ran pass 2) needs lt1x; otherwise
   lt1x is accepted where a pass-1 graph holds a `HeldWrite` and lt1p where one holds a `Flow`.

### 48.3 As built

- **Kl:** loans.kl +1,610 net (V-b state and join, `origin_step`, `held_write`, `store_back`,
  `store_is_flow`, `cross_part`, `flow_case` and their helpers, `struct_part_note`, `classify`,
  `ret_class`, `pend_of` with `classify_pend`); ownstage.kl +560 (`held_candidates`,
  `held_classes`, `class_run`, `view_items`, `run_checked`'s classes and `cross`, the own
  stage's replay of klc's classes runs); graph.kl `class_used`; hir.kl `raw_regions_of`;
  pipeline.kl `view_items`' key and build diagnostics; main.kl `--given runs`.
  `pend_group(b)` keeps its interface (SH5h-1's).
- **klk/main.kl:** 12 pending items, all lt1; no pass pends vb or lt1x/lt1p whole (sh5b2:
  1,371 vb items).
- **Fail baseline:** 585 entries gone (klk now refuses as klc does), 9 new: partial refusals
  where klk lacks a diagnostic still pending (lt1's returned-regions error, lt1p's store-effect
  notes, LT3b's tuple error); wrong 0.
- **Peak ratchet:** s2 105,752 KiB (x86_64-linux), 106,700 KiB (klausscpu-linux), ceiling
  112,640.
- **Forms over the whole corpus** (43,146 jobs): the own form (`--given runs`): fn-diags
  equal 2,406,607, own-diags equal 2,515,560; classes equal 12,492 (both the replay's and klk's
  own worklist's), pending lt1 34,568 (R2: most are LT1b-2's two-lifetime structs and their
  readers); fn-diags pending lt1 118,121, lt1p 2,377, lt1x 687, lt2w 632, lt2x 198; no vb;
  0 differ, 0 UNSOUND, 0 failures. Verdict: diag equal 53,429, text-differ 1 (z50, known);
  refused by both 9,709 → 20,210; the front end's vb pends (40,775) gone, 5,319 now lt1's;
  0 UNSOUND. Views: all equal. `verdict --write-floors` then a confirming full verdict run:
  0 failures (refused by both 20,214 with the new probes). The full oracle `--coverage-exit`:
  60,714 comparisons, 0 differ (rc 0).
- **Mutants** (V01–V23, own `--every 4` and verdict `--every 10`): 17 killed by the gates, V01
  by the new probe tests/run/viewstructs_sh5c_literal_class.kl. Survivors, judged equivalent in
  reachable programs: V06 (`store_back` without the loans' subset test: a value with an exact
  origin at the part carries only `via`'s loans), V12 (`ret_class`'s origin read without the
  held vid: a returned view's origin is the held value's or none), V16 (no trait-impl edges
  among the candidates: a graph reads a class only for a direct call, so the edges only order
  the worklist), V17 and V23 (an unknown class read as ⊤: every reader of an lt1-pending
  candidate seen has lt1 events of its own, so it pends anyway). *Corrected by the built
  review* (§48.4, its MINOR 1): only V06 and V16 are equivalent. V12's reason is wrong for a
  phi: a returned view's origin can be a phi of two of the held value's parts (`let x = if c
  { self.a } else { self.b }; x.t`), whose vid is the phi's, not the held value's; read as
  exact, the class gains a part, and a store of the result into a struct holding a writable
  view becomes a store back that klc refuses (UNSOUND). V17's and V23's reason holds for a
  two-lifetime candidate, whose readers narrow at the call, but not for a one-lifetime
  candidate that pends lt1 because of its body (a two-lifetime result's records, a narrowed
  part inside it): its readers have no lt1 event of their own, and klc's refusal in them
  would be lost. V23 was already killed by the fail gate
  (tests/fail/lifetimes_two_s03_bound_routes_both.kl), which the mutant runs didn't use.
- **The SH5b-2 review's MINOR 1:** its mutants K05, K06, K10 and K22, applied to sh5c, survive
  the sampled forms but each dies at the fail gate by a new tests/fail probe
  (sh5c_k05_made_common_facts, sh5c_k06_inexact_part_facts, sh5c_k10_leaf_fact_held_before,
  sh5c_k22_closure_readonly_pair: klk's stderr differs from klc's under the mutant). NIT 1
  (§46's T15 reason) is corrected; NIT 2 (linear scans) left for later.

### 48.4 The built review and its fixes

The Opus built review (~/.cache/kl-sh5c-review/review.md, of 0fc40db): approve after MAJOR 1;
BLOCKER 0, MAJOR 1, MINOR 2, NIT 4.

- **MAJOR 1, KF7 (a klc bug, fixed in klc under Graham's rule; OPEN_ITEMS record at the
  merge).** *klc's held class was nondeterministic.* `held_classes` passed `classify` the source
  parameter only for a signature routed by its lifetimes (`regions_of(f)` Some); with an
  elided one, `ret_class` took `held_loans.values().next()`, the first entry of a std `HashMap`
  (`RandomState`, a new order each process). Every view parameter whose target is a view
  struct (and every R9 view of a plain view) has an entry, so a free function with one source
  and a second such parameter was judged held child or place at random: the review's
  faithB/p/d3a.kl built or was refused from run to run (8 runs: 0 0 0 1 1 1 0 0), and d3b.kl
  (the parameters swapped) too; klk (decision 3) took the first `ParamHeld`, which matched only
  one of klc's outcomes (on d3b, the non-source's entry: place).
  - **The rule chosen: the source parameter's entry, always.** The class is E6's (§38.4.1;
    VB28, §37.4.3): "the body returns only views of what `p`'s `S` holds", `p` the parameter E2
    or E5 picks, the one source (`held_candidates` requires `sources_of(f) == [k]`). The caller
    reads it against that argument's held loans (borrow.rs's `call_result`: `from == [v]`, `h`
    the held set lent with `v`), so judging it against any other parameter's entry answers a
    different question; that it could only err towards place (the result's loans aren't in the
    other's set) made it conservative, not right. A join over all entries would lower a class
    for loans the caller never reads against, and a refusal on ambiguity would refuse programs
    E6 defines. With no entry for the source (an F8-static source, LD532), the class is place,
    as with regions. Deterministic, and never accepts what the source's own judgement refuses.
  - **The fix** (branch `kf7` from main 82f0907): `held_classes` passes
    `f.params[sources_of(f)[0]]` unconditionally; `classify`/`ret_class` take the source's local
    (`usize`, no `Option`) and read `held_loans.get(&src)` only. Tests:
    tests/run/kf7_held_class_source.kl (d3a's and d3b's `pick` in both orders: held child, so
    `p.at` may be written while the results live; main's klc refused it in 5 of 12 runs) and
    tests/fail/kf7_held_class_source.kl (the child still conflicts with a write of what `p`
    holds).
  - **klk:** `held_classes` takes the source from `sources_of` with or without regions, and
    `ret_class` the source's `ParamHeld` only (decision 3 superseded).
  - **The corpus's dumps don't change** (KF7 keeps loans.rs's and borrow.rs's line numbers, which
    the dumps' message sites name): every job whose cached B dump has a `held_classes` run
    (8,303 of 43,130; one `ParamHeld` per run in all but 5, which have regions or are methods)
    was dumped again at B with `--sh5` by main's klc and by KF7's: 8,302 identical, so the
    cache stands. The one difference, probes/475391d0333e9c8e/fx2.kl, varies with main's klc
    as well (7:5 over 12 runs): another `HashMap` order, `held_classes`' `callees` iterated to
    fill `callers`, which orders the worklist's reruns (the `cfg # .. at classes` runs, not
    the classes, a fixpoint). Not a verdict; recorded for a later KF (a `BTreeMap`), which
    would change such dumps' run order.
  - **KF7's checks** (kf7 d32dbe5 against main 82f0907's klc, src/ the same as sh5c 0fc40db's):
    d3a.kl and d3b.kl build in 10 of 10 runs each and print `4 2` (main's klc: 0 or 1 at
    random); the release suite through the cargo slot, 406 unit and 15,980 suite tests passed,
    0 failed (run on e3b1179, which differs from d32dbe5 only in comments and their lines);
    cmp.py over kf7's tree and the guide: 3,078 programs, 18,207 builds, 18,201 identical, the
    only difference tests/run/kf7_held_class_source.kl's 6 builds (main's klc refused it in
    that run), 0 newly refused, IR 0 differ, run output the usual 11. **No program's verdict
    changes** apart from the new test (the corpus: the dumps above).
- **MINOR 1 (three "equivalent" survivors were not; tests owed).** The review's probes are now
  tests (klc refuses each; `klc fmt --check` clean): tests/fail/sh5c_v12_phi_origin_class.kl
  (V12: the store-back class from a phi origin), sh5c_v17_unknown_class_chain.kl (V17: a
  reader of a candidate pending lt1 by its body), sh5c_v23_unknown_class_reader.kl (V23, the
  same read by `run_checked`), sh5c_r03_loop_made_origin.kl (R03: `origin_step`'s per-event
  Vbf-22 retain, the stale origin an `At`). §48.3's V12/V17/V23 sentences are corrected there.
  **R15** (the worklist not running callers again) is killed by one corpus program only
  (probes/f8687653ca5eeeae/rec1.kl, the own form's `classes-klk`): a second program with
  recursive candidates whose classes need a caller rerun is owed beside it.
- **MINOR 2 (`flow_case` ungated): tests owed by SH5f.** `flow_case` is ported as a decision
  (decision 1); its refusals turn into lt1p pends that every gate excuses while lt1p is
  unbuilt, so the review's R11 (arm (d), a self-flow into a target holding a writable view, not
  refused) survives every gate, and its probes r11_selfflow.kl/r11_param.kl are refused by an
  earlier arm. **SH5f owes a refused/accepted test pair for each of `flow_case`'s arms (b)
  (a parameter root's placeholders outliving the place), (c) (a writable value from inside
  the target), (d) (a self-flow into a target holding a writable view), (e) (a parameter root
  outside a plain function) and (f) (a whole self-store of a view struct or owner), and must
  kill R11 before it unpends lt1p.** Likewise R16 (`view_items` reading an unknown class as
  known) is redundant with the pending method's own pend.
- **NITs:** 2 fixed (`phi_block(NOVID)` is -1 now: `x >= NOVID`). 1 recorded: tagging every
  `ParamHeld`/`Records` lt1 makes the own form blind to an lt1 over-pend at a view-struct
  parameter (the verdict ratchet and the fail gate catch R24); an exact tag needs the
  function's `Param` split type from the dump. 3 recorded, not trivial: `struct_part_note`'s help
  scan takes every byte ≥ 128 as an identifier byte where klc uses Unicode `is_alphanumeric`
  (exact needs Unicode tables; unreachable, Kl identifiers being ASCII), and klk's `l < 0`
  guard klc lacks is defensive. 4 recorded: `raw_regions_of` unwraps `inst_regions.get(&k)`
  (klc's `inst_regions_of` is an Option), the same contract as `regions_of`.
- **The harness (sh5.py):** a form's fresh dump of a job the cache doesn't hold (a new test, or
  one changed since) used the cache's klc, so KF7's new test was judged by a klc that refuses it
  at random: the first whole-corpus verdict run read it as UNSOUND 3 (klc's random refusal,
  "cannot assign to `p.at`"). With `--klc` differing from the cache's, such jobs are now dumped
  with `--klc` (as the jobs the cache's klc failed on were since KF5). The cache stands: KF7
  changes no cached dump (above). Run the forms with `--klc target/release/klc` from now on.
- **The gates after the fixes** (sh5c with KF7; klk built from these sources by
  klc-sh2d3-56a5acc; outputs ~/.cache/kl-kf7-tmp/gates/):
  - own form `--every 5 --klc`: 8,633 jobs, rc 0 (fn-diags equal 479,281, own-diags equal
    501,081, classes equal 2,742 both lines, pending lt1 6,934; 0 differ, 0 UNSOUND);
  - verdict form `--every 10 --klc`: 4,317 jobs, rc 0 (diag equal 5,595, 0 UNSOUND);
  - `stages.py fail`: 4,666 jobs, wrong 0; baseline 757 → 763 (the V17/V23 tests build in
    klk while lt1 pends: `builds` entries, which the verdict form's pend check guards);
  - `stages.py build --exe --bparts --every 16`: 320, byte-identical IR 222, differ 0;
    executables 218 identical, 0 differ;
  - `fixedpoint.sh --quick --dumps`: holds (peak s2 105,252 KiB x86_64-linux, 105,420 KiB
    klausscpu-linux; ceiling 112,640);
  - `klc test klk/main.kl`: 25 passed, 0 failed;
  - the full oracle `--coverage-exit` (under the lock): 60,902 comparisons, 0 differ, rc 0
    (hir 977,606 functions the same, 0 pending wrongly);
  - the whole verdict form under the lock: `--write-floors --klc` (43,158 jobs, rc 0: diag
    equal 53,438, 0 UNSOUND; refused by both 20,214 → 20,217, the new tests kf7_held_class_source,
    sh5c_r03 and sh5c_v12; sh5c_v17/v23's lt1 pends listed as `front`, so a klk that stops
    pending them fails the ratchet), then a confirming whole run: rc 0.

## 49. SH5d: loans' regions and xpart (LT-S, LT1, LT1b-2, LT1x, OWNFIX) (2026-12-15)

Branch `sh5d` from sh5c 0fc40db. SH5's design §4's SH5d row: what klk still pends on lt1 and
lt1x. At sh5c that is `pend_of`'s lt1 (a narrowed `Part`, `Records`, `ParamPart`, a check's
`Static`, a split `Param`, a check's `Ret` in a function routed by regions) and lt1x (`Merge`), a
split view parameter's `ParamHeld`, and `run_checked`'s whole pend on lt1x wherever klc may run
pass 2 (a `cross` store, or a pending graph with a `HeldWrite`).

### 49.1 Scope and approach

- **loans.kl, the regions (LT1, OWNFIX):** `placeholder`; `static_arg` (`Ev::Static`, LD31);
  `returned_lt` and `returned_by` (a return in a function routed by its lifetimes, LD113; a split
  result's per lifetime, R4).
- **loans.kl, the split values (LT1b-2):** `split_loans` (a split view parameter's `ParamHeld`, a
  split by-value `Param`), `seeded`, `seed`, `reseed`, `rec`; a narrowed `Part` (R2); a call's
  split result's `Records` (R3). `ParamPart`'s arm (J's loan; it pended lt1 by §46.2 decision 3).
- **loans.kl, LT1x:** `merge` (`Ev::Merge`), with `reseed`.
- **ownstage.kl, `check_with`'s xpart:** pass 1's `cross` set; R2's closure over
  `direct_callees` (each with its witness, as klc's `Xpart`); `xpart_gates` (R3) and
  `xpart_what`; pass 2 on the callers of an xpart function, built with the set, its diagnostics and
  drops' plan replacing pass 1's; the gates before the dedup; `held_value_gates`' xpart part (its
  flowing part stays empty or pends lt1p, SH5f's).
- **R2 for an unknown `cross`:** a function whose pass-1 run pends (lt1p, lt2x, lt2w, a builder's
  pend) and whose graph has a `HeldWrite` may be xpart. Where such a root is referenced (a call
  or a function value, in a body or a global's or constant's value), the borrow pass, its gates
  and `held_value_gates` pend whole on the root's group; else nothing reads its membership and
  only its item pends. A pending graph with a `Flow` still pends them whole on lt1p (SH5f).
- **The own stage without `--given runs`:** klk replays only the order of klc's `held_classes`
  runs (decision 1), then runs pass 1 on every function with a body, computes xpart, runs pass 2
  on its callers and prints `final xpart [..]`. Where it can't tell what klc runs next (an unknown
  cross read, or the flow passes where a flow is unknown, SH5f's) it prints `runs-pending G by
  F<root>` and stops; sh5.py takes klc's runs from there as pending G (R2: G among the root's
  tags, its step not built).
- **The harness:** `BUILT = 'SH5d'`; `KLK_BUILD_GROUPS` gains lt1 and lt1x; the own form runs
  `stage own` without `--given`, compares klk's `final xpart` with klc's (where nothing pends),
  and accepts `runs-pending`; the verdict form's later-group rule: a whole `borrow` pend on lt1p
  needs a pass-1 graph with a `Flow`, on another group a pass-1 graph with a `HeldWrite` whose
  function carries it.
- **The instance driver** (SH5h-1's, after main's merge): seeded as klc's `check_funcs` is, with
  klk's final xpart set and the instances of its templates; it pends program-wide only where the
  whole program's xpart or flowing set is unknown.

### 49.2 Decisions (Claude's, for Graham to review)

1. **The classes runs keep klc's order in the own form.** klc's `held_classes` queues callers
   from a `HashMap`, so the order of its runs is no fact of the program. klk's classes are its own
   (`classify`), and its own worklist's are compared too (`classes-klk`, SH5c).
2. **An unknown cross pends the borrow pass whole only where it can be read** (the root is
   referenced). Unreferenced, the xpart set reaches no graph, gate or instance.
3. **The flow passes stay SH5f's:** klk stops its runs at `runs-pending lt1p` where a flow is
   unknown, and the borrow pass pends whole on lt1p as before.
4. **The mono form seeds `klk stage mono` with klc's whole-program xpart** (`--xpart`, klc's
   `final xpart [..] flowing [..]` line at B, read by the form from klc's B dump): a C dump doesn't
   hold the set, and building graphs again on a C program (hoisted, its drops applied) isn't
   klc's. `klk build` seeds the instance check with `run_checked`'s own set; the own form
   compares that set with klc's on every program where nothing pends.

### 49.3 As built

- **Size:** loans.kl +735 −39, ownstage.kl +717 −56, instcheck.kl +258 −47, main.kl +40 −34,
  mono.kl +12, pipeline.kl +6 (about 1,770 Kl lines added); sh5.py +101, stages.py +9. Unit tests:
  ownstage's `xpart_closes_under_direct_calls`, instcheck's `seed_reads_klcs_final_line`.
- **No lt1 or lt1x pend is left:** `pend_of` keeps lt1p (a `Flow` that stores), lt2x (a checked
  `Confine`) and lt2w (a clamp). klk/main.kl has no pending item (12 lt1 at sh5c).
- **The instance driver** (instcheck.kl `own_borrow`) runs as borrow.rs `check_funcs` does:
  `held_classes` over the program with its instances (SH5c's, so the vb pend on a class read is
  gone too), pass 1 with `check_run`, the xpart set seeded with the whole program's and with every
  instance whose template is in it, R2's closure over the instances' direct calls, `xpart_gates`
  and pass 2. It pends program-wide only on a referenced unknown cross (as `run_checked` does),
  on any flowing function, or on an instance graph with a `Flow` (lt1p, SH5f's). Its xpart work
  shows nowhere in the corpus (a merge drops records only, and `Shapes` refuses a function
  value or a capturing closure given a plain view before the gates would), but it does in
  tests/fail: sh5d_i1_instance_cross_closure's closure captures nothing and calls `g`, xpart
  only as the instance `g<str>`, and its instance gate is reached (§49.4; corrected after the
  review's MAJOR 2).
- **Merges:** with main 82f0907 (SH5h-1, SH5b-2, SHM1; `SH5_PASS_PENDS` without sh5c's
  `view_items`), sh5c fa61df5 (its review's fixes, KF7) and main a8a2a73 (the 118 MiB ceiling).
- **The fail baseline:** 1,210 → 382 entries. 882 `builds` entries are gone: klk now refuses as klc.
  54 entries are new partials, each a program klc refuses through LT1+'s flows (SH5f's), where klk
  at B pends lt1p and, under `--trust`, its instance check refuses with another message. The
  6 sh5c `builds` entries for v17 and v23 are gone too. tests/fail/sh5d_xpart_chain_fn_value.kl
  is new.
- **Gates** (sh5d-m after both merges, klc rebuilt with KF7, klk built from it; the forms with
  `--klc`, whole corpus under the lock):
  - Own form without `--given`: 43,168 jobs, exit 0, 0 differ, 0 failures, with no lt1/lt1x
    pend. fn-diags equal 2,526,724, pending lt1p 2,518 / lt2w 638 / lt2x 201 (sh5c: lt1 118,121,
    lt1x 687). Classes equal 47,078; final xpart equal 37,559.
  - Verdict `--write-floors`, then a confirming run with exit 0. Refused by both 20,217 → 24,313;
    the ratchet's front-end pending entries 6,600 → 916. Diag pending in items lt1p 370, lt2w 255,
    lt2x 139; the pass pends whole on lt1p in 151 jobs.
  - Views: exit 0, everything equal.
  - Mono (`--probes 1`): 42,039 jobs, ok 17,405, differ 0, UNSOUND 0. The instance check pends
    lt1p 49, lt2x 2.
  - Fail: 4,696 jobs, wrong 0, 0 new.
  - Build `--exe --bparts --every 16`: IR differ 0, executables differ 0.
  - Test 52 the same. Keepgoing 0 wrong. Fixedpoint-selftest 0 wrong. Chunks holds.
  - `fixedpoint.sh --quick --dumps` holds: peak 109,844 / 109,660 KiB (ceiling 120,832); dumps
    B/C/D identical.
  - `klc test klk/main.kl`: 27 passed.
  - The oracle `--coverage-exit`: exit 0, every form 0 differ.
- **Mutants** (27 of the port, 5 of the instance driver), judged by the own form `--every 4/8`,
  the verdict form `--every 10`, the whole-corpus own form (D02, D06), `SH5_KEYS` lists of the
  jobs with the event concerned (Merge 599, Static 22, ParamPart 5,120) and probes.
  - **Killed, 17:** D01, D03, D04, D05, D07, D09, D13, D14, D15, D16, D18, D19, D20, D21, D24
    and D27 by the forms (UNSOUND, differ, or a crash). D25 (`xpart_what`'s chain) by the new
    tests/fail probe.
  - **Not killed, about equivalent today:**
    - D22, D23 and D26 (R2's unknown cross not pended): a graph with an unknown cross has a
      `Flow` too, so the borrow pass and the runs pend whole on lt1p anyway. (They stay
      masked after SH5f-2: §49.4, the review's MINOR 1.)
    - I01–I05 (the instance driver's xpart): see above. (I05 is killed by
      sh5d_i1_instance_cross_closure: §49.4.)
  - **Not killed, no job reaches the difference:**
    - D02, D06 (`seed`'s empty entries; a narrowed part's own entries).
    - D08 (`reseed`'s other loans).
    - D10, D11 (the merge's Λ closure and `above`). (D11 is killed by sh5d_d11_merge_above:
      §49.4.)
    - D12 (`static_placeholder`'s child).
    - D17 (`ParamPart`'s writability).
    Probes tried for D12, D10/D11 and D22/D23 didn't separate them.

### 49.4 The built review's fixes (~/.cache/kl-sh5d-review/review.md: 0 BLOCKER, 2 MAJOR, 3 MINOR, 3 NIT)

- **MAJOR 1: R2's whole pend took the known xpart functions' checks from `klk build --trust`.**
  Where a referenced function's `cross` was unknown, `run_checked` (and the instance driver,
  `own_borrow`) skipped R2's closure, `xpart_gates`, pass 2, and `held_value_gates`' closed set
  for every function, and left `c.xpart` (the instance check's seed) unclosed. Fixed as SH5f-2's
  decision 6 (§51.3): with `trust` they run on the set klk knows, whatever `whole_x` is; `klk
  check` keeps its whole pend. The unknown function itself stays out of the set
  (p/r12_global_fnvalue: a global holds the lt2w-pending `u`; klc refuses, `--trust` builds:
  within the invariant, `u`'s membership waits on a run that pends on a check not ported).
  **Why running on the known set can't refuse what klc accepts** (checked against klc's source):
  1. *The set.* Pass 1 is klc's on every function whose run doesn't pend (R1's `cross` is
     ported), so klk's pass-1 set K is within klc's (`local`, borrow.rs 305–320). R2's closure
     (327–337) is the least set closed under `direct_callees`, monotone in its seed: close(K) ⊆
     close(X).
  2. *The graphs.* The builder reads the set only at a call (borrow.rs 6370): `Ev::Merge` after
     a call of an xpart callee (a flowing callee takes `Flow`, whose transfer runs `merge` too).
     klk's pass-2 graphs have a subset of klc's merges, and klk reruns a subset of klc's pass-2
     functions (the callers of close(K)).
  3. *A merge only weakens the state* (loans.rs 1333–1378). It changes no loan set, `taint`,
     `inh`, origin or value; `kill_holders` (318–335) drops `apart` facts and `eloans` entries (a
     missing entry reads its longest prefix's, else the whole set: `rec`); `reseed` (926–932)
     then writes a split parameter's leaf k as (set − {l0, l1}) ∪ {lk}. Without the merge that
     leaf's record is within the set and never holds the other lifetime's placeholder: a store
     into a leaf of lifetime k holds only lifetime k's loans (LD267's (c′), loans.rs 2083–2098),
     and a flow reseeds its U itself (1497–1500). So with a merge every record holds at least
     the loans it holds without, and the facts are fewer: a conflict found without the merge is
     found with it.
  4. *Pass 2 replaces pass 1* (borrow.rs 344–355): a function klc reruns and klk doesn't keeps
     pass 1's run in klk, the one without merges, which by 3 refuses no more.
  5. *The gates* (`xpart_gates`, 533–; `held_value_gates`, 496–) fire at a function value or a
     non-plain function's call of a member: every member of close(K) is one of klc's, so each
     gate klk gives klc gives at the same span. Its text names `xpart_what`'s witness chain,
     which may name another callee where klc's least witness is a function klk doesn't know:
     only the text can differ, under a pend `klk check` reports whole.
  So under `--trust` klk refuses only where klc refuses. p/a1–a4 (tests/fail sh5d_a1–a4) now
  give klc's errors byte for byte; a1 and a2 are rooted at lt1p (a setter), so after the merge
  with SH5f-2 only a3 and a4 (lt2w roots) keep testing this.
- **MAJOR 2: three probes in tests/fail.** sh5d_d11_merge_above (kills D11: a loan *above* one
  of Λ's meets it), sh5d_i1_instance_cross_closure (kills I05: the instance check's gate on a
  closure calling `g`, xpart only as `g<str>`; until SH5f-2's flows run in instances klk lacks
  its first, LT1+ error: a `stderr@` entry) and sh5d_d17_parampart_write (kills the review's R11,
  ParamPart's field projection). §49.3's sentence on the instance driver is corrected.
- **MINOR 1: D22, D23 and D26 stay masked after SH5f-2.** klc emits a store's `Flow` after
  every `HeldWrite` (borrow.rs 3309/3311, 3519/3522, 3601/3604, 3718/3720; graph.kl alike), so an
  unknown cross is an unknown flow too, and SH5f-2's R2 for `flows` covers the same functions
  with the same `referenced`. They are equivalent, not killable later (§53).
- **MINOR 2: D08 becomes reachable at the merge with SH5f-2** (flows into a split parameter's
  held value: LT1p-10's m01/m05/m10–m12): rerun there with a mutant of `flow`'s `reseed` (§53).
- **MINOR 3: decision 4's gap.** Nothing compares the set `klk build` seeds the instance check
  with (`c.xpart`), or the instance check's own xpart set, with klc's: the mono form seeds `stage
  mono` with klc's B line, the own form compares klk's whole-program set only where nothing pends,
  and klc's D dump has no instance `final xpart` line. The review's mutant R14 (`c.xpart = []`)
  changes no signature on 438 related programs. Likely equivalent for programs klc accepts at
  whole program (a template's xpart use is judged there first). Not built: a `final xpart` line
  of the seed under `klk build --dump-at C`, which a form could compare with klc's B line.
- **NIT 1, fixed:** the instance driver's `cross` overwrites a seeded witness (`xp_set_w`), as
  klc's `xpart.insert(i, None)` over the seed (borrow.rs 320). Unobservable today.
- **NIT 2:** the verdict form checks a whole `borrow`/`held_value_gates` pend against klc's graphs
  only on lt1p; one on lt2w or lt2x (from `whole_x`) passes as the root's own pend, unchecked for a
  pass-1 `HeldWrite` in the root. Recorded.
- **NIT 3: decision 2's rationale.** An instance's call through a trait bound resolves after mono
  (`vs_impl_fn`) to an impl method nothing referenced before, so an instance can read an
  unreferenced function's membership. Decision 2 holds because that function is a trait method,
  and klc never lets one be xpart: R1's `held_write` refuses a cross store in a trait's method
  ("… isn't in Kl yet in a trait's method", p/b0_trait_known_cross), and R3's `xpart_gates`
  refuses a trait method calling an xpart function. The decision rests on those two refusals.
- **Quick gates** (klk built from the fixes by the branch's klc): own `--every 10` 0 differ (its one
  harness failure was klk/main.kl's dump taken while ownstage.kl's comment was being edited);
  verdict `--every 10` 0 UNSOUND, its one failure the ratchet's line for the new
  sh5d_a1 (front-end pending lt1p, written by the next `--write-floors`); fail 4,717 jobs, wrong 0,
  3 new (sh5d_i1's `stderr@` at each target, added to the baseline); the probes a1–a4, d11, d17
  give klc's stderr under `--trust`, i1 its second error.

## 50. SH5g: LT2x and LT2w, the last of the loans' rule groups (2026-12-15)

Branch `sh5g` from sh5c 0fc40db, built beside SH5d (§49, branch `sh5d`), which the design orders
before it. SH5's design §4's SH5g row: what klk still pends on lt2x and lt2w. At sh5c that is
`pend_of`'s lt2x (a check's `Confine`) and lt2w (a check's clamped `Borrow`), and own.rs's run,
which pends lt2x where `active_basic`'s view-literal walk could matter (a raw-made str in a view
literal, `lt2x_now`, no dynamic holder). The rest of the row is in klk already: `active`
(`active_fn`), `raw_sources_of`, the `Static`/`Confine` events and the clamp flags are the
builder's (SH5a1, graph.kl), and `Static`'s check, `static_arg`, is LT1's (§41.5 decision 11),
SH5d's.

### 50.1 Scope and approach

- **klk/lt2x.kl (new):** own.rs's `active_basic` (T1–T3 without the holders' T4) over a
  `Program`, and `confine_diag` with the loan's words (`what`), klc's borrow.rs:145.
- **holders.kl, own.rs's run:** the view-literal walk under a dynamic holder or `active_basic`
  (LD587), in place of the lt2x pend.
- **loans.kl, at marked hook points only** (SH5d edits the same file):
  - `confine` (X7, LD557): a holder used outside the allow-list holds no loan but copies of a
    `'static` placeholder; its message names what the loan is. `Ev::Confine`'s arm in the step.
  - LT2w's clamp (LD675, LD678): a clamped borrow's check, and a write through a loan in
    `clamped_ro`, is a read conflicting only with writable loans (`conflicts`). The loans'
    read-only marking (`clamped_ro`) is SH5a2's already.
  - `pend_of` drops `Confine` and the clamped `Borrow`.
- **The harness:** `BUILT` becomes a set of built steps (SH5g is built before SH5d/e/f);
  `KLK_BUILD_GROUPS` gains lt2x and lt2w; klk check's `skip lt2x` (R3's test) goes, as SH5b-1's
  `skip callonly` went.

### 50.2 What depends on SH5d, and what doesn't

- `confine`'s exemption, a loan that is a copy of a `'static` placeholder, needs loans.rs's
  `placeholder`, SH5d's (sh5d has `static_placeholder`, shared with `static_arg`). Only a function
  routed by its regions (`regions_of`) can have one. In any other function the exemption is
  false and `confine` is checked whole. In a function with regions, a loan the exemption would
  have to judge (a parameter's own loan, unprojected) pends **lt1** (every function with regions
  carries the lt1 tag); every other loan is judged. At the merge with sh5d the pend becomes a
  call of `static_placeholder`.
- Nothing else in LT2x or LT2w reads SH5d's or SH5f's data: `confine` and the clamp read the
  loans' state only. Where a graph also has LT1/LT1x/LT1+ events, it still pends on those first
  (`pend_of`'s order), so SH5g's arms are judged only where SH5c's state is klc's.

### 50.3 Decisions (Claude's, for Graham to review)

1. **SH5g is built before SH5d, in parallel** (the coordinator's call, against the design's
   sequential order): the ratchet takes a set of built steps, and a pend on a group whose step
   isn't in the set passes as before.
2. **`confine`'s placeholder case pends lt1 on sh5g alone** (50.2), never accepted unchecked.
3. **`active_basic` is a free function beside graph.kl's `Bd.active_fn`**, not a refactor of it
   (graph.kl is shared with SH5d); both are T1–T3 on the same walk, and the own and cfg forms
   compare each (own-diags, the B dump's `inputs .. active`).

### 50.4 As built

- **Kl:** klk/lt2x.kl (62 lines: `active_basic`, `confine_diag` with the loan's words);
  loans.kl +75/−24 at four marked hooks (the `clamp` field and its setting around a `Borrow`'s
  check; `conflicts`' clamped branch; the `Confine` arm; a new `impl Loans` section with
  `confine`) and `pend_of` without lt2x/lt2w; holders.kl's view-literal walk asks
  `active_basic` (+3/−5); pipeline.kl's `skip lt2x` goes. About 150 Kl lines: the design's 600
  (700 by R8) counted `active`, `raw_sources`, the events and the clamp flags, which SH5a1's
  graph already has, and `static_arg`, which is LT1's (§41.5 decision 11) and SH5d's.
- **The harness:** `ALSO_BUILT = {'SH5g'}` and `step_built` (the ratchet and the whole-pass
  rule in sh5.py, `unbuilt` in stages.py); `KLK_BUILD_GROUPS` gains lt2x and lt2w (judged per
  diagnostic, `KLK_BUILD_PER_DIAG`); `SH5_KEYS=FILE` restricts a form to the listed cache keys,
  for development only (a run with it never checks the floors, KNOWN or the exemptions).
- **The placeholder pend (50.2) measured:** on the 1,716 jobs whose klc B dump has a `Confine`,
  a clamped `Borrow`, `lt2x_now` or a builder's gate, 11 functions pend lt1 for it (a variant
  naming it lt2x fails the ratchet on exactly 11); klc refuses each of them, and judged without
  the exemption (mutant G16) klk refuses them too: at the merge with sh5d they become
  refused by both.
- **Gates** (klk built by klc-sh2d3-56a5acc; the branch's klc, src/ unchanged since 6000692;
  the whole-corpus forms and the oracle under the lock):

  | gate | result |
  |---|---|
  | own, whole corpus (43,151 jobs) | own-diags 2,515,823 and fn-diags 2,407,677 equal (sh5c: 2,515,560, 2,406,607); fn-diags pending lt1 118,134 (+13: 50.2's pend), lt1p 2,383, lt1x 687; lt2x and lt2w 0 (sh5c: 198 and 632); classes as at sh5c; 0 differ, 0 UNSOUND, 0 failures |
  | verdict, whole corpus | 0 UNSOUND; diag equal 53,798 (53,429); diag pending in items lt1 5,446, lt1p 286; lt2x and lt2w 0 (sh5c: 136 and 256); the only failures were the ratchet's (248 newly refused by both, 28 front-end pends now another group's, 392 no longer seen) |
  | `verdict --write-floors`, then a confirming full run | refused by both 20,214 → 20,462; the confirming run: 0 failures |
  | views, whole corpus | 0 failures |
  | fail | 4,657 jobs, wrong 0; baseline 757 → 643 entries (114 `builds` gone: klk refuses as klc does) |
  | `build --exe --bparts --every 16` | IR 219 byte-identical, 0 differ, B parts 0; executables 214 byte-identical |
  | test; keepgoing; fixedpoint-selftest; chunks | 52 programs, 0 differ; 7 runs, 0 wrong; 6 cases, 0 wrong; holds (dumps C/D: the known own_instances records, the same at both sizes) |
  | mono | 29 differ, every one `mixed_inst` (mono's `mixed_in`, lt2u), the same 29 with sh5c's klk: not SH5g's (main's SH5h-1 has the mono form unmasked) |
  | `fixedpoint.sh --quick --dumps` | holds; dumps B, C, D identical; peak s2 106,444 KiB (x86_64-linux), 107,228 KiB (klausscpu-linux), ceiling 112,640 |
  | `klc test klk/main.kl` | 25 passed |
  | full oracle `--coverage-exit` (under the lock) | 60,780 comparisons, 0 differ; sigs and hir 9,188 of 9,188 equal; every message site reached or listed; rc 0 |

- **Mutants** (~/.cache/kl-sh5g-tmp/mut/: G01-G17, the own and verdict forms over the 1,716
  jobs above; the review's R01-R12, ~/.cache/kl-sh5g-review/): killed by the forms G01, G02,
  G04, G05, G07, G08, G11, G14, G15 (UNSOUND or fn-diags differ); killed by tests/fail through
  the fail form: G03 (sh5g_g03_held_placeholder_confine: a held placeholder's words, with `p`
  the second parameter so that a name from the local's index alone differs: R04), G12 and G13
  (sh5g_g12_g13_active_basic: the walk only in an active function; T3), and G10
  (sh5g_clamped_conflict and sh5g_clamped_conflict_ro: the clamped branch is reachable with a
  visible error, through a read-only view, LD675 and LD678; only the corpus lacked it; the
  review's MINOR 1, which corrects the builder's "never errs"). Equivalent: G06 (every loan
  reported: `hides` keeps the first at the same span and priority), G09 (the read-only set
  keeping reserved loans: `conflict_at` doesn't count a reserved, unheld loan as writing for a
  read), R12 (the same), R08 (`active_basic` without the `lt2x_now` gate: T1 implies
  `boxed_views` is non-empty, T2 and T3 imply an `any_obj`, each `lt2x_now`), R02 (`confine`
  also pending a projected placeholder loan: only a closure's capture has one, and closures
  have no regions; so the `proj.len == 0` guard is reachable only through closure captures), R05
  (the clamp never reset after the Borrow's check: a later `acc >= 0` access through a
  read-only, non-`clamped_ro` via is a write through a `*const`, which the types refuse first),
  R11 (`Confine` also checked in classify's runs: classify's errors are discarded; at most an
  extra lt1 pend, the safe direction). G17 (a clamped borrow through a writable loan made a
  read): equivalent in effect. A writable via of a clamped borrow is held by an argument of the
  `w_call`; every such argument is checked first at the call, by `Lend` (or `LendHeld`) as a
  write, against a superset of the clamped borrow's live set, and every adapter in `W_SET` takes
  `Self` by value or as `var self`; so any conflict the write would report is already told, on
  the same loan, and hides the later one (review probes b1-b5, c1-c4, d1-d3). G16 (50.2's case
  judged without the exemption) is **not killable on the corpus**: it over-refuses, and klc
  refuses all 11 corpus functions, so the exemption's accept side has no program there until
  tests/run/sh5g_static_placeholder.kl and sh5g_static_placeholder_beside.kl (the review's
  s1 and s2, which klc accepts and klk pends lt1 on until SH5d): **at the merge with SH5d they
  must turn into builds** (klk builds them, as klc does; without `static_placeholder` in
  `confine` they would be refused: G16).

## 51. SH5f-2: LT1+'s flow (lt1p) (2026-12-15)

Branch `sh5f2` from sh5g 6abc73e, built beside SH5d (§49, branch `sh5d`). SH5's design §4's SH5f
row, after SH5f1 (§42: f8walk and the F8 records): loans' `flow`, `flow_case`'s effects (SH5c
ported it as a decision, §48.2 decision 1), the flow passes and `flowing_gates`. At sh5g lt1p
pends in four places: `pend_of` (a call's `Flow`), the step (a store's `Flow` where it applies),
`run_checked`'s whole pend (a pending graph with a `Flow`), and the B section's `pending pass
f8walk sh5-lt1p` (where the front end left the program incomplete).

### 51.1 Scope and approach

- **loans.kl, one new section and marked hooks** (SH5d edits the same file): `flow` (F2, F5:
  the write closure, `U`, the join of what flows, the merge, LD507's and F5's refusals, the
  `flows` flag, `flowed`), the step's `Flow` arm, and T6's notes in `run` (where an error's
  loan went by a flow; LD726's `for` loop text). `pend_of` drops lt1p.
- **What flow reads of SH5d's:** LT1x's `merge` (Λ, the forgotten records) and LT1b-2's
  `reseed`. `merge` is pure state over SH5a2's and SH5b-2's records: ported here as
  `flow_merge`, a copy of sh5d's `merge` without `reseed`, which is a no-op on this branch
  (`seeded` is empty: every split value pends lt1). At the merge with sh5d it becomes a call of
  `merge`. The labels (`placeholder_labels`, `target_labels`, `outlive_all`) are SH5c's.
- **ownstage.kl, `run_checked`:** pass 1 records each function's `flows`; then the flow
  passes (F3, LD506): the direct callers of the fresh flowing functions, checked again with
  the set (in order, the set growing within a round, as klc's), their diagnostics and drops'
  plans replacing pass 1's, until none is fresh; then F6's `flowing_gates` (klk/flow.kl) with
  the gates before the dedup, and `held_value_gates`' flowing part. Where klc runs pass 2 (an
  accepted cross store, or a pending graph with a `HeldWrite`) the borrow pass still pends
  whole on lt1x (SH5d's), flow passes included.
- **R2 for an unknown `flows`:** a function whose run pends (any group) and whose graph has a
  `Flow` may flow. Where such a root is referenced (a direct call or a function value, in a
  body or a global's or constant's value), the borrow pass and `held_value_gates` pend whole on
  the root's group (as SH5d does for an unknown cross); unreferenced, only its item pends.
- **The B section:** f8walk not run because the front end left the program incomplete pends
  on `front`, not lt1p.
- **The harness:** `ALSO_BUILT` gains SH5f; `KLK_BUILD_GROUPS` gains lt1p (per diagnostic,
  `KLK_BUILD_PER_DIAG`).
- **Tests:** `flow_case`'s arms (b)–(f), especially (d) (the SH5c review's MINOR 2, mutant
  R11), by tests/fail and tests/run probes that reach each arm now that the flow it accepts is
  applied.

### 51.2 What depends on SH5d, and what doesn't

- **Independent, ported:** `flow` and its refusals (the labels are SH5c's), T6's notes, the flow
  passes, F6's gates. A call's `Flow` (pass 1's `own_flow` calls, LT2u's instances given their
  own regions, included) and a store's are judged wherever the graph pends on nothing else.
- **Read of SH5d's, copied:** `merge`, as `flow_merge` (51.1); `reseed` is a no-op here.
  `direct_callees` and `referenced` (klk/flow.kl) are copies of sh5d's ownstage.kl ones.
- **Left to SH5d, pending lt1/lt1x, never accepted:** where klc runs pass 2 (an accepted cross
  store, a pending graph with a `HeldWrite`) the borrow pass pends whole on lt1x as before;
  where a function pends (on lt1 mostly: a returned view of a function routed by its regions, a
  split value) and its graph has a `Flow`, its `flows` is unknown: R2's whole pend on its group
  where it is referenced (51.1), its own item otherwise. So flow_case's (e) (a parameter root
  in a closure or a trait's method) is judged only where the function doesn't pend: the closure
  probes pend lt1 (their enclosing function is routed by its regions), and lt1p_c01's trait
  method decides it.

### 51.3 Decisions (Claude's, for Graham to review)

1. **`merge` copied, not shared** (`flow_merge`): sh5d has `merge` in loans.kl; the copy keeps
   the two branches apart until the merge, where it becomes a call of `merge` (with `reseed`).
   At that merge `reseed` is needed at **two** sites, as in klc (loans.rs 1497–1500): in
   `merge`'s gone loop and in `flow`'s U loop, after `kill_holders` (its comment says so); both
   are no-ops on sh5f2, where `seeded` is never filled (a split parameter pends lt1), and live
   once SH5d unpends LT1p-10 (m01/m05/m10–m12). (The SH5f2 review's NIT 1.)
2. **R2 for `flows` as SH5d's for `cross`:** whole pend on the root's group where the root is
   referenced; unreferenced, klk's `final-flowing` line marks it `?` and the verdict form leaves
   it out (12 jobs in the corpus: closures called by a library adapter, split parameters).
3. **The verdict form compares the final flowing set** (`final-flowing`, by the functions'
   extents), not only the diagnostics it decides. A limit: two functions with one extent (a
   `main_wrapper` or `test_wrapper` reuses its function's span) can't be told apart; neither
   can flow today. Name plus extent would close it (the review's NIT 2).
4. **f8walk's pend moves to `front`** where the front end left the program incomplete, and
   isn't printed after a front-end refusal (klc returns before hook B and doesn't run it).
5. **No `klc test` unit test of the flow passes:** R2's tests are the probes (tests/fail
   sh5f2_f17, a caller of an unknown flowing function) and the verdict form's final set.
6. **`klk build --trust` runs the flow passes and F6's gates under a whole-pass pend** (the
   review's MINOR 1; `klk check` keeps its pends). Under lt1x (klc may run LT1x's pass 2) and
   under R2 (an unknown referenced function) they run on what klk knows: pass 1's results with
   no merge, and the flowing set klk found. That can't refuse what klc accepts: a merge only
   forgets facts (`kill_holders`: `apart`'s pairs known not to conflict, `eloans`' element
   loans), which leaves klc's check more conservative, never less; klk's flowing set is within
   klc's, and a flow only adds loans; F6's gates run in klk only where pass 1 found a flowing
   function, so klc runs them too, over a superset. Before, such a program built: tests/fail
   sh5f2_m1a (a freed text printed) and sh5f2_m1b (R2's early return lost F6).

### 51.4 As built

- **Kl:** loans.kl +454/−14 (the flow section: `flow`, `flowed_put`/`flowed_at`, `flowed_diag`,
  `flow_merge`, `flow_holds`; the step's `Flow` arm, `pend_of`, `run`'s T6 hook, two fields);
  klk/flow.kl 125 (`direct_callees`, `referenced`, `flowing_gates`, `flowing_value`);
  ownstage.kl +202/−47 (`run_checked` per function, `FnRun`/`check_run` as sh5d's, `flows` from
  `check_with_xf`, `flow_passes`, `held_value_gates`' flowing part); pipeline.kl +21/−2
  (`final-flowing`, f8walk's pend). About 780 Kl lines.
- **The harness:** `ALSO_BUILT = {'SH5g', 'SH5f'}`; `KLK_BUILD_GROUPS` gains lt1p (per
  diagnostic); the verdict form compares `final-flowing` with klc's `final .. flowing`.

### 51.5 Gates (sh5f2, klc built at 6000692's src)

| gate | result |
|---|---|
| `sh5.py own`, whole corpus (lock) | 43,170 jobs; fn-diags equal 2,411,136, own-diags equal 2,516,961, pending lt1 118,153 / lt1x 687, **no lt1p**; 0 differ, exit 0 |
| `sh5.py verdict --write-floors`, then a confirming run (lock) | UNSOUND 0; refused by both **20,462 → 20,833**; final flowing equal 32,507 (1,168 nonempty), 12 left unknown (R2, unread); diag pending lt1 5,443 (+1 in borrow's pass: the F17 probe), lt1x 364, no lt1p; 1 text-differ (z50, KNOWN); exit 0 |
| `sh5.py views` | f8walk equal 38,635; exit 0 (after 51.3 item 4) |
| `stages.py fail` | 4,678 jobs, wrong 0; baseline 643 → 439 (207 now refused as klc does, 3 the F17 probe's) |
| `stages.py build --exe --bparts --every 16`, test, keepgoing, fpself, chunks | IR 222 identical; exe 218 identical; test 52, keepgoing 7, fpself 6: 0 wrong |
| `klc test klk/main.kl` | 25 passed |
| `fixedpoint.sh --quick --dumps` | holds, dumps B/C/D identical; peak 108,012 KiB (x86_64-linux), 107,796 (klausscpu-linux); ceiling 112,640 |
| `oracle.sh --coverage-exit` (lock) | 25 passed; tokens 8,419, ast 22,683, modules/merged 5,701, sigs/hir 9,223 inputs: 0 differ; message sites: 0 missing; exit 0 |

Mutants (25): killed by the forms 20 (C01–C04, F01–F04, F06–F09, F11–F16, F18, F19:
UNSOUND or a differ), by tests/fail probes R11 (sh5f2_r11) and F17 (sh5f2_f17), 22 in all (C02, C04 also by probes).
Survive the builder's gates: F05, F10 and F20. After the review: F05 is killed by
tests/fail/sh5f2_f05_merge_after_flow (the review's p/f05d: a holder sharing a loan with the
flowing call's target, outside U), and the review's K21 (`flow_merge` without `above`) by
sh5f2_k21_merge_ancestor; F10 (U's records not forgotten) is likely equivalent here (a member of
U outside the merge's gone set would need a holder keeping a loan that overlaps the lent place
without sharing one, which conflicts with the writable lend unless dead); F20 (the unknown-root
refusal) is unreachable, as klc's comment says and the review's four probes confirm.

After the review's fixes (decision 6; four probes): own and verdict over the 8,068 flow jobs
(`SH5_KEYS`): 0 fails, final flowing equal 2,436 (1,165 nonempty), 12 `?`; `stages.py fail`
4,690 jobs, wrong 0, baseline unchanged (439); build `--exe --bparts --every 16` IR 223
identical, exe 220 identical, differ 0; `fixedpoint.sh --quick --dumps` holds, dumps identical,
peak 106,912 KiB (x86_64-linux), 108,516 (klausscpu-linux); `klc test klk/main.kl` 25 passed.
The whole-corpus forms are rerun at the merge.

## 53. SH5d and SH5f-2 integrated (2026-12-15)

Branch `sh5d-m`: SH5d (§49) with its built review's fixes (§49.4, 0430562), then sh5f2 b69743c
merged (34e465a): SH5g (§50) and SH5f-2 (§51) with its review's fixes. src/ is unchanged by
both (klc at KF7's, the branch's target/release/klc). With this, every loans group of SH5's
design up to SH5g is klk's: lt1, lt1x (SH5d), lt1p (SH5f-2), lt2x, lt2w (SH5g).

### 53.1 What merged, and the overlaps

- **loans.kl.** `pend_of` pends nothing now (its hook stays, `pend_group`/`classify_pend`).
  `confine`'s placeholder case, which pended lt1 on sh5g (§50.2), is `static_placeholder`, klc's
  test (loans.rs 2994–3004): tests/run/sh5g_static_placeholder and _beside build, as §50.4 said
  they must. `flow_merge` is gone: `flow` calls `merge` (with its `reseed`) and re-seeds U after
  `kill_holders`, both sites of loans.rs 1497–1500 (the SH5f-2 review's NIT 1).
- **ownstage.kl, `run_checked`:** one per-function driver in `check_with`'s order (borrow.rs
  296–404): pass 1 (cross, flows, the unknown crosses and flows); R2 for a cross (`whole_x`);
  R2's closure, `xpart_gates`, pass 2 with the xpart set and pass 1's flowing set (growing: a
  function found to flow in pass 2 is fresh, as klc's); then `flow_passes` with the xpart set
  (rounds, R2 for flows, F6's gates after R3's); `held_value_gates` with the xpart part before the
  flowing one (`else if`, borrow.rs 512–515). Both trust fixes hold: §49.4 and §51.3 decision 6.
  `FnRun`/`check_run` are SH5f-2's (`flows`), `pub` for the instance driver.
- **flow.kl:** its copies of `direct_callees` and `referenced` (identical bodies) go;
  ownstage.kl's are the one copy.
- **The own stage without `--given runs` (`own_runs`):** after pass 2 and `final xpart`, the
  flow passes as klc's (runs labelled `flow`, `cfg_at("flow")`), and R2 for flows
  (`runs-pending` on the root's group where a referenced function's `flows` isn't known; checked
  before pass 2 too, whose graphs read the flowing set: conservative).
- **The instance driver (`own_borrow`)** keeps SH5d's xpart passes; SH5f-2's flow passes aren't
  ported there (decision 2). It pends the pass on lt1p only where an instance is found to flow
  or its run pended with a `Flow` (before: any instance graph with a `Flow`; a store's `Flow` is
  the step's now, judged). `klk build` seeds its `flowing` from `run_checked`'s set.
- **The harness:** `BUILT = 'SH5d'`, `ALSO_BUILT = {'SH5g', 'SH5f'}`; `KLK_BUILD_GROUPS` and
  `KLK_BUILD_PER_DIAG` the union of both; the verdict form keeps SH5d's later-group rule and
  gains SH5f-2's final-flowing comparison. stages.py mono's `unbuilt` stays ordered by `BUILT`
  alone (lt1p is unbuilt in the instance check, decision 2). The fail baseline, floors and
  ratchet were regenerated (53.3).

### 53.2 Decisions (Claude's, for Graham to review)

1. **SH5d's R2 for an unknown cross is kept beside SH5f-2's for flows, as a guard** (the SH5d
   review's MINOR 1: every `HeldWrite` comes with a store's `Flow`, so the flows' R2 covers the
   same functions). In the merged tree both have no root at all: nothing pends at the loans
   (`pend_of` is empty and `Loans.pend` is never set), the builder never pends (`Bd.pending` is
   only reset), so no held class is unknown either, and a pass-1 run can't pend. D22, D23 and
   D26, rebuilt on the merged tree, give the same `klk check` and `klk build --trust` output as
   the head on the review's p/d22, p/d23, p/r12, p/a3, p/a4 and on sh5f2_f17 and sh5f2_m1b:
   equivalent. The code stays, as do the MAJOR 1 trust paths (§49.4): a later pend (a new rule
   group) would make them live again. sh5d_a1–a4 are judged by `klk check` outright now (no
   pend): they test the refusals themselves.
2. **The instance check's flow passes stay unported** (instcheck.kl `own_borrow`): SH5f-2 was
   built before SH5h-1's instance driver reached its branch. It pends the instance check on lt1p
   wherever an instance flows or may (never accepts unchecked); `klk build --trust` runs it with
   the step's flows but without F3's reruns and F6's gates on instances, which only drops
   loans and refusals: within the invariant (an unported check). The mono form keeps lt1p
   unbuilt for the instance check (stages.py, `unbuilt` by `BUILT` alone). Porting it means
   `flow_passes` over the instances with the seed's flowing set (borrow.rs `check_funcs`,
   LD522: the whole program's and every instance of a flowing template; pass 1 with none).
3. **`own_runs` checks R2 for flows before pass 2 as well as after it:** pass 2's graphs read
   the flowing set (a `Flow` in place of a `Merge` at a flowing callee), so a referenced
   function whose `flows` isn't known leaves them unknown too. Conservative; unreachable today
   (decision 1).

### 53.3 Gates (head 34e465a with the floors below; klk built from it by the branch's klc, KF7's src/; the forms with `--klc`; own, verdict, views, mono and the oracle one after another under `~/.cache/kl-oracle-full.lock`)

| gate | result |
|---|---|
| `sh5.py own`, whole corpus (43,204 jobs) | exit 0, 0 differ, 0 failures; fn-diags equal 2,532,080 and **nothing pending** (sh5d-m: lt1p 2,518, lt2w 638, lt2x 201); own-diags equal 2,519,025; classes equal 47,092; final xpart equal 38,172 |
| `sh5.py verdict --write-floors`, then a confirming run | 0 UNSOUND; refused by both **24,313 → 25,001**; the ratchet's front-end pending entries 916 → 0; diag pending lt2u 234 and sh3 489 (SH5h's and klk check's stop at B), no SH5d–SH5g group; final flowing equal 36,901 (1,270 nonempty), none left unknown; 1 text-differ (z50, KNOWN); the confirming run exit 0 |
| `sh5.py views` | exit 0; f8walk equal 38,666; everything equal |
| `stages.py mono --probes 1` | 42,072 jobs: ok 17,418, differ 0, UNSOUND 0; the instance check pends lt1p in 27 (sh5d-m: lt1p 49, lt2x 2; decision 2) |
| `stages.py fail` | 4,759 jobs, wrong 0, the same 4,755; the baseline **385 → 4** entries: every `builds` and partial gone (lt1p's, lt2x/lt2w's and SH5d's 54 partials: klk now refuses as klc does, byte for byte); the 4 left are klk's own name in the bare-metal `--lib` refusal |
| `stages.py build --exe --bparts --every 16` | IR 220 byte-identical, 0 differ, B parts 0; executables 217 byte-identical |
| test; keepgoing; fixedpoint-selftest; chunks | 52 the same; 7 runs, 0 wrong; 6 cases, 0 wrong; holds |
| `fixedpoint.sh --quick --dumps` | holds; s2 identical to klc's at both targets; dumps B/C/D identical; peak 108,988 KiB (x86_64-linux), 108,492 (klausscpu-linux), ceiling 120,832 |
| `klc test klk/main.kl` | 27 passed |
| `oracle.sh --coverage-exit` | exit 0: tokens 8,447, ast 22,704, modules and merged 5,733, sigs and hir 9,255 equal, 0 differ (the AST printer's known chains); hir items 983,668 functions the same; message sites 0 missing. Its "klk/ isn't formatted" is klk/tools/fail-probes' (unchanged; every klk/*.kl is formatted) |
| `sh5.py own --only cfg` (the graph form), whole corpus, under the lock (at the review fixes, 53.6) | exit 0: 43,210 jobs; graphs equal 2,532,388, 0 differ, 0 failures; classes equal 47,092; final xpart equal 38,178; inst-regions equal 873. The only gate on `own_runs`' flow passes (the integration review's MINOR 2: M9 survives the own form's fn-diags) |

After the integration review's fixes (53.6; head 9b461f7 + the plan, klk rebuilt by the branch's
klc): `stages.py fail` 4,777 jobs, wrong 0, the same 4,773, baseline still 4; `stages.py test` 52
the same; `klc test klk/main.kl` 27 passed; own `--every 10 --klc` exit 0 (fn-diags equal 251,967,
own-diags 250,944); verdict `--every 10 --klc` exit 0 (diag equal 6,267, 0 UNSOUND, refused by both
listed and seen 2,512); the whole verdict form (no `--write-floors`) under the lock exit 0: 43,210 jobs, 0 UNSOUND, refused by both 25,007 listed and seen (the six new ones with them), final flowing equal 36,901, the one KNOWN text-differ (z50); the graph form above.

### 53.4 Mutants on the merged tree (~/.cache/kl-sh5d-m-tmp/mut)

| id | change | result |
|---|---|---|
| D08 | `reseed`: the other loans left out | **killed** (reachable now, the SH5d review's MINOR 2): the fail form, 18 WRONG (klc refuses, klk builds) on lt1p_fv_m01, m05, m08, m10, m11, m12 at each target |
| FR1 | `flow`'s U loop without `reseed` | **killed by the new tests/fail/sh5d_fr1_flow_reseed** (klk names `p.x` and `p.{x, y}` for klc's `*t` and `t[..]`); nothing else in tests/fail or tests/run separates it |
| D09 | `merge` without `reseed` | killed: klk refuses tests/run/lifetimes_two_w18_m3_peek_in_parser, which klc accepts |
| D22, D23, D26 | R2's unknown cross not pended; `referenced` without function values; `own_runs` not pending it | equivalent: R2 has no root in the merged tree (53.2 decision 1); the same output as the head on the review's probes |

### 53.5 Refused by both, and the pends left

- Refused by both: 25,001 jobs (sh5d-m 24,313; sh5f2 20,833).
- Left pending anywhere: the instance check's flow passes (lt1p, 27 mono jobs, 53.2 decision 2);
  own.rs's run on lt2u (SH5h's: verdict diag pending lt2u 234); `klk check`'s stop at B (sh3,
  489); r9_walk on lt2 (SH5e's: views, 4,483 where klk refuses before B). Nothing pends at the
  loans or the builder. The MINORs and NITs §49.4 records (decision 4's unjudged instance seed,
  the verdict form's lt1p-only check of a whole pend) stand.

### 53.6 The integration review's fixes (~/.cache/kl-sh5int-review/review.md: 0 BLOCKER, 1 MAJOR, 2 MINOR, 3 NIT; approve with fixes)

The review found the code correct; its fixes are gates. No klk code changed.

- **MAJOR 1, MINOR 1, NIT 2: the review's probes p1, p2, p3, p4, p5, p9 are in tests/fail** as
  `sh5int_*.kl`, each with klc's errors as `// error:` lines (p1 also a `// no-error:` for F6's
  message, which klc's `else if` leaves out). They separate the merged driver from the wrong
  orders no corpus job tells apart (only 25 jobs have both a non-empty final xpart set and a
  flowing set). Each mutant, rebuilt from 9b461f7 (~/.cache/kl-sh5int-fix, trees removed), now
  fails `stages.py fail` on the new files:

  | id | change | killed by |
  |---|---|---|
  | M1 | `run_checked`'s flow passes without the xpart set | sh5int_p4: WRONG at 3 targets (klc refuses, klk builds) |
  | M5 | `held_value_gates`: `else if` → `if` | sh5int_p1: klk has F6's error too, 3 targets |
  | M6 | F6's gates before R3's | sh5int_p2: the same errors in another order, 3 targets |
  | M13 | no flow passes where an xpart function is | sh5int_p9: WRONG at 3 targets (a use after free built); p2 and p5 lack F6's error |
  | M4 | `held_value_gates` without the flowing set | sh5int_p3: WRONG at 3 targets |

  The six are refused by both: sh5-ratchet.txt lists them (refused by both 25,001 → 25,007) and
  its `tests` jobs 4,944 → 4,950 (by hand, as `--write-floors` would; the full verdict run in
  53.3 confirms it).
- **MINOR 2:** the graph form, whole corpus, is in 53.3's gates (clean).
- **NIT 1 (recorded, not changed): `own_runs` computes `refs` only when pass 1 found an
  unknown** (`unk` or `unk_f`). An unknown `flows` first found in pass 2 or a flow rerun would be
  checked by `own_unk_flow` against an empty set and its `runs-pending` missed; `run_checked`'s
  `flow_passes` computes `refs` where it needs them. Unreachable today (53.2 decision 1: nothing
  can pend a run); when a later group makes R2 live, compute `refs` whenever `unk_f` is non-empty
  at each `own_unk_flow` call. Left alone here so the merge's klk stays the one gated above.
- **NIT 3 (recorded, not changed): `seed.flowing` in `klk build` is never read.** pipeline.kl sets
  `seed.flowing = cd.flowing.len > 0`, but `own_borrow` (instcheck.kl) reads it only without
  `trust`, and `klk build` always passes `trust`. So 53.1's "`klk build` seeds its `flowing`
  from `run_checked`'s set" has no effect on a build today; the flag is read only by `klk stage
  mono` (no trust, its seed parsed from the dump's `flowing [..]`), where the instance check pends
  lt1p on it (decision 2). Harmless.
- **The merge of main e281864** (§45.9, the board run at a8a2a73) into sh5d-m merged cleanly.

## 54. SH5e: R9's closures, and the lt2 group closed (2026-12-15)

Branch `sh5e` from main 4387178. SH5's design §4's SH5e row as narrowed by §47.4 decision 1 (its
mono half, `reach`, `admitted_instances`, `lt2u_admitted`, `backstop` and `unaccounted`, went to
SH5h-1): R9's `closures` (check.rs 544–565, from `closure_structs`) and `r9_walk`
(plainargs.rs 691–891). Exit: nothing pends on lt2, and `sh5-r9` is gone from `klk build`.

### 54.1 What was already ported, and by whom

Read against klc before writing anything, every piece of R9 is in klk already:

| klc | klk | step |
|---|---|---|
| plainargs.rs `r9_args` (LD239: a literal closure recorded in `closure_structs`, else "not yet: give `m` a closure written here") | check.kl `r9_args`, `lt2_r9` | SH2c2 |
| check.rs 544–560: `closure_structs` numbered into `admitted.closures` by body, parameters at R9's indexes | pipeline.kl `bridge` (after `name_dyn_enums`) | SH4-2 |
| plainargs.rs `r9_walk`, `R9w`, `r9_stmt`, `r9_pat_through`, `pat_modes`, `r9_expr`, `writable_np` and W4's texts; check.rs 561–565's guard | klk/r9walk.kl; run after the bridge in `klk build` and `klk check` | SH5f1 (§42.1) |
| plainargs.rs `r9_root` | holders.kl `r9_root` (shared by own.rs's `why` and the builder) | SH5a1 |
| borrow.rs's R9 reads and R9H's `r9_move` (sites `a1`), own.rs's `why` | graph.kl `r9_read`, `r9_move`, `r9_place_text`; holders.kl | SH5a1 |
| `ide::note`'s hover line (check.rs 551–557) | not ported: the tools' (SH6, design decision 4) | — |

`sh5-r9` left `klk build` at SH5f1 (the drops' early pend, §42.1) and SH5a1 (R9H, the builder's
error; §42.6): no klk source names it now (drops.kl's comment only). The views form compares the
`admitted` line's `closures` and `closure_structs` and `pass r9_walk`'s range on every job both
reach B. So SH5e's design estimate (~600 Kl lines, made before SH5f1 ran early) is spent already;
what is left is the pend and the ratchet.

### 54.2 What this step changes

- **pipeline.kl `views_section`** (`klk build --dump-at B --sh5`): where klk didn't run r9_walk it
  printed `pending pass r9_walk sh5-lt2`, also after the front end's refusal (4,483 views-form jobs,
  §53.5). As SH5f-2 did for f8walk (§51.3 decision 4): after a front-end refusal nothing is
  printed (check.rs returns before hook B on an error, line 485, and never runs r9_walk: klc's
  dump has no `pass r9_walk` either); where the bridge left the program incomplete it pends on
  `front`. `klk check` already pends it on `front` only (`whole`).
- **sh5.py:** `BUILT = 'SH5e'` (lt2 built: the ratchet fails any lt2 pend); `ALSO_BUILT` keeps SH5f
  and SH5g, so stages.py mono's `unbuilt` (BUILT alone) still holds the instance check's lt1p
  unbuilt (§53.2 decision 2). `KLK_BUILD_GROUPS` gains `lt2` (today R9's sites are r9_walk's, a
  pass `klk build` runs, and R9H's are a1's; the entry holds a later lt2 site in `borrow` to the
  build rule). sh5-sites.txt's two lt2 lines (r9_walk's) lose `new`: checked here.

### 54.3 Decisions (Claude's, for Graham to review)

1. **No new port:** SH5e is the pend and the ratchet (54.1). The existing port is re-checked
   against klc line by line (r9walk.kl, the bridge's numbering, `r9_args`) and by mutants (54.5).
2. **After a front-end refusal r9_walk isn't printed at all** rather than pended: klc doesn't run
   it there, and an over-refusal by klk's front end already fails the views form in its own pass's
   count, and `klc's pass r9_walk: klk neither runs nor pends it` catches the rest.

### 54.4 As built

- **Kl:** pipeline.kl +11/−5 (`views_section`'s r9_walk arm and its doc). No other klk source
  changed. **Harness:** sh5.py `BUILT = 'SH5e'`, `KLK_BUILD_GROUPS` gains lt2 (+9/−3);
  sh5-sites.txt's lt2 lines checked. **Tests:** tests/fail/sh5e_r9_for_by_address.kl (r9_walk's
  `ForEachRef` arm, which no corpus job reached) and sh5e_r9_match_binds_by_view.kl
  (`r9_pat_through`, reached only by the probe corpus), both refused by both.
- **Pends left at lt2: none.** The views form's 4,483 `pending pass r9_walk sh5-lt2` are gone (no
  line, as klc's dump has none); no corpus job leaves klk's front end pending, so `front` isn't
  printed either. `sh5-r9` is in no klk source (54.1).

### 54.5 Gates (head 406a297 + the floors; klk built from it by the branch's klc, KF7's src/; the forms with `--klc`; views, own, verdict, mono, the graph form and the oracle one after another under `~/.cache/kl-oracle-full.lock`)

| gate | result |
|---|---|
| `sh5.py views`, whole corpus | exit 0; 43,155 programs; `pass r9_walk` equal 38,672, records `closures` equal 38,672, klk refuses before B 4,483 (no pend: §53.5's 4,483 lt2 pends gone); every pass equal, nothing pending |
| `sh5.py own`, whole corpus | exit 0; fn-diags equal 2,532,388, own-diags 2,519,463, classes 47,092, final xpart 38,178; nothing pending, 0 differ |
| `sh5.py verdict --write-floors`, then a confirming run | 0 UNSOUND; refused by both 25,007 → **25,009** (the two new tests); diag equal 60,130; pending lt2u 234, sh3 489 (SH5h's), front end 0; `skip r9_walk` holds 42,533, false 672; 1 text-differ (z50, KNOWN); the confirming run exit 0 |
| `stages.py mono --probes 1` | 42,080 jobs: ok 17,418, differ 0, UNSOUND 0; the instance check pends lt1p in 27 (as §53.3) |
| `sh5.py own --only cfg` (the graph form) | exit 0; graphs equal 2,532,388, classes 47,092, final xpart 38,178, inst-regions 873 |
| `stages.py fail` | 4,783 jobs, wrong 0, the same 4,779; baseline (4) 0 new, 0 no longer seen |
| `stages.py build --exe --bparts --every 16` | 323 jobs: IR byte-identical 223, differ 0, B parts 0; executables 220, differ 0 |
| test; keepgoing; fixedpoint-selftest; chunks | 52 the same; 7 runs, 0 wrong; 6 cases, 0 wrong; holds |
| `fixedpoint.sh --quick --dumps` | holds; s2 identical at both targets; dumps B/C/D identical; peak 109,256 KiB (x86_64-linux), 109,328 (klausscpu-linux), ceiling 120,832 |
| `klc test klk/main.kl` | 27 passed |
| `oracle.sh --coverage-exit` (lock) | exit 0: tokens 8,455, ast 22,699, modules and merged 5,731, sigs and hir 9,253 equal, 0 differ (the AST printer's known chains); hir items 983,436 functions the same; message sites 0 missing. "klk/ isn't formatted" is klk/tools/fail-probes' only, as on main |

### 54.6 Mutants (~/.cache/kl-sh5e-tmp/mut: mutants.py, build.sh, gate.sh)

Each a build of klk from the branch with one change, judged by the views and verdict forms on the
636 corpus jobs whose klc B dump has R9 closures, `closure_structs`, an r9_walk diagnostic or
r9_args' refusal (`SH5_KEYS`), and `stages.py fail` on tests/fail's 17 R9 programs. The head:
all three clean (views: closures and `pass r9_walk` equal 614, 20 refused before B; verdict: 0
UNSOUND, diag equal 483).

| id | change | killed by |
|---|---|---|
| E01 | `views_section`: r9_walk pended on `front` after a front-end refusal too | views (20: klk pends on a front end that left nothing pending) |
| E02 | `views_section`: r9_walk never pended, an incomplete program too | **survives**: no corpus job leaves klk's front end pending (sh5-ratchet.txt has no `front` entry); it changes only the `--sh5` section's text, and where it applies the views form fails (`klc's pass r9_walk: klk neither runs nor pends it`). Not a build: `klk build` stops on any front-end pend (`stop`) |
| E03 | the bridge numbers R9 parameters without the closure-call offset | views (93), verdict (UNSOUND 31), fail (WRONG) |
| E04 | `closure_structs` never numbered into `closures` | views (319), verdict (UNSOUND 108), fail (42 WRONG) |
| E05 | r9_walk: `&` of a place through an R9 parameter not refused | views, verdict (UNSOUND 26), fail (6 WRONG) |
| E06 | r9_walk: a `for` by address over one not refused (`ForEachRef`) | **tests/fail/sh5e_r9_for_by_address.kl** (new: WRONG at klausscpu-linux and -none, klk builds what klc refuses in r9_walk); no corpus job reached the arm |
| E07 | r9_walk: W4's writable slice not refused | views, verdict (UNSOUND 27), fail (18 WRONG) |
| E08 | r9_walk: a `match` binding by address from one not refused | views (14), verdict (UNSOUND 14), probes only; now also **tests/fail/sh5e_r9_match_binds_by_view.kl** (new, probe a32_match_field: WRONG at 3 targets) |
| E09 | r9_walk: W4's write through a writable item's view not refused | views, verdict (UNSOUND 8), fail (6 WRONG) |
| E10 | r9_walk: W4's copy out of a writable item not refused | views, verdict (UNSOUND 11), fail (6 WRONG) |
| E11 | r9_walk: the refused uses not sorted by span (the first found named) | **survives, equivalent**: the walk visits in evaluation order, which in klc's (and klk's) HIR is source order (a struct literal's fields too: probe p/e11, fields written out of order, the same span); a stable sort then changes nothing. Only which use is named could differ, never the verdict |
| E12 | r9_walk: no W4 parameters | views (41), verdict (UNSOUND 46), fail (30 WRONG) |
| E13 | r9_walk: the parameter as a value not refused | views, verdict (UNSOUND 9), fail (6 WRONG) |
| E14 | `r9_args`: a closure not written at the call accepted (unrecorded, unreported) | views, verdict (UNSOUND 22), fail (3 WRONG) |
| E15 | W4's text: the `Copy` test inverted | verdict (text-differ 35), fail (stderr differs 24) |
| E16 | `pat_modes`: a `take` binding counted as by address | **survives, equivalent**: every place `r9_root` finds is reached through a view, and the checker binds a match through a view by `View`/`Address`, never `Take` (probe p/e16, `match **x { Some(s) => .. }`, refused alike); and E16 could only over-refuse |

13 of 16 killed (E06 by a new probe; E08 also by one). No survivor lets `klk build --trust` build what klc refuses.

## 55. SH5h-2: nothing pends anywhere (2026-12-15)

Branch `sh5h2` from main bc775e0. SH5h proper is split: SH5h-2 (this) closes what pends after
SH5e (§53.5, §54.5); SH5h-3 removes `--trust` and E2 and runs the fresh final verification
(the design's §2.5.5). Three pends are left, all in or after mono:

### 55.1 What remains, and klc's code for it

1. **own.rs's run on lt2u (the verdict form's "diag pending lt2u", 234).** These are klc's
   diagnostics in mono's LT2u passes (`recursive_views_inst`, `backstop`, `unaccounted`,
   `check_instances`, `mixed_inst`, mono.rs 168–233), which `klk check` pends whole
   (pipeline.kl `SH5_PASS_PENDS`) because it stops at hook B. Every pass is ported (SH5h-1),
   and own.rs's run on an instance (lt2u.rs 1103, `own::check_funcs`; holders.kl `own_run`,
   SH5a2) can't pend any more: since SH5g ported LT2x's `active_basic` it returns no group.
   So (1) closes with (3); instcheck.kl keeps `own_run`'s group as the trust-path hook.
2. **The instance check's flow passes (lt1p, 27 mono jobs; §53.2 decision 2).** borrow.rs
   `check_funcs` (225–256) seeds `check_with` with `LAST_FLOWING` and every instance whose
   template flows (LD522): pass 1 with no flowing set, pass 2 with the growing one, then
   (any seed or found) F3's flow passes over the instances' direct callers of a fresh flowing
   function (a whole program's one too), and F6's `flowing_gates` on the instances' bodies.
   Ported by reusing SH5f-2's `flow_passes` (ownstage.kl, made `pub`) in `own_borrow`, which
   keeps `FnRun`s and drops' plans as `run_checked` does. The seed's `flowing` becomes the
   set (`klk build`: `run_checked`'s; `klk stage mono --xpart`: klc's `final .. flowing [..]`
   ids). Gone with it: the pends on a flowing seed, on an instance found to flow, and on an F8
   program (`p.f8`: F8's records and `with_f8` are klk's since SH5f1, the instances' through
   their templates, `f8_fn`). Left as trust-path hooks, unreachable today (nothing pends at
   the loans or the builder, §53.2 decision 1): R2 for an instance whose run pended with a
   `Flow` (`flow_passes`' `unk`) and for a `HeldWrite` (`whole_x`), and `!seed.given`.
3. **`klk check` stops at hook B (sh3, 489).** It runs on to hook D as `klk build` does (and
   klc's `check::check`): the drops' plans applied, `mono.run_seeded` (not trusted: a pend
   stops the instance check, §47.2) with `run_checked`'s xpart and flowing sets, then
   contexts.kl's `handler_checks`. Lowering isn't run (klc's fails only on its own bugs).

### 55.2 `klk check` after this step

- **Order:** one list as klc's: the front end's, the walks', own, borrow, the gates,
  `view_items`, `hidden_names`, then mono's (its passes' ranges) and the handlers'.
- **Exit:** 1 if any error; else 3 if anything pends (the front end, a `run_checked` pend, the
  builder's `PEND_WHY`, mono's `pending`, the instance check's `pending-item`/`pending-pass`),
  with `klk check: pending STAGE REASON (N)` lines; else **0**, the warnings printed as klc
  prints them. The "not judged: SH5" message goes.
- **`--diag-keys`:** mono's diagnostics keyed `mono`, its five passes or `late` (after
  `mixed_inst`'s range, klc's `late` from mono's end); `verdict accept` on exit 0. Where
  mono isn't reached for a pend, mono's passes (and `late`) are printed pending on that pend's
  reason; where the instance check pends, it, `mixed_inst` and `late` pend on its group. After
  a refusal before hook C nothing is printed for them (klc returns there too).

### 55.3 The harness

- sh5.py: `BUILT = 'SH5h'`, `ALSO_BUILT` empty (lt2u built: every SH5 group is; any `sh5-`
  pend fails the ratchet); `KLK_CHECK_PASSES` gains `mono`, the five, `late`; a `not-run` pend
  is allowed for `debug` only; `KLK_BUILD_GROUPS` gains lt2u (SH5h), `KLK_BUILD_PASSES` mono
  and late (SH3c: a klc refusal there where klk builds is WRONG, not a baseline entry).
- stages.py mono's `unbuilt` reads `BUILT` (now every group built: a pend fails).
- The ratchet and floors rewritten by `verdict --write-floors` (equal-accept rises from 0).

### 55.4 Decisions (Claude's, for Graham to review)

1. (1) is (3): no own.rs code is ported here (55.1).
2. `klk check` runs to hook D, not through lowering, and prints klc's warnings on exit 0.
3. Mono's passes pend on the upstream pend's reason where mono isn't reached (not `not-run`),
   so the verdict form judges them like the other passes.

### 55.5 As built

- **Kl** (+318/−96 net of moves): instcheck.kl +113/−60 (`Seed.flowing` the set, `seed_of`
  reads klc's `flowing [2, 5]`; `own_borrow` keeps `FnRun`s and drops' plans, seeds the flowing
  set with LD522's instances, runs pass 2 with it and SH5f-2's `flow_passes`; the f8, flowing-seed
  and found-to-flow pends gone, R2 for flows as the trust-path hook); mono.kl +24/−5 (`marks`,
  the instance check's `ckitems`/`ckpend` in `MonoOut`); ownstage.kl (`flow_passes` `pub`);
  pipeline.kl +180/−30 (`check_cmd` to hook D, `mono_pass`, `MONO_PASSES`, `Why.say_as`,
  `SH5_PASS_PENDS` gone; `klk build` seeds the flowing set; `lib_texts`).
- **Found on the way** (the verdict form, once `klk check` ran mono): probe d3 (E's `collect`
  refusal in `collect_result`, lib/iter.kl loaded with J's regions blanked): klc's
  `in_library` compares the loaded text with its embedded files, so a blanked library isn't
  klc's library and the error stays at the library's line; klk build and klk check told it by
  the module's `builtin` flag and moved it to the program's call. `lib_texts` tells it as klc
  (as hirio.kl `load_texts` already did for `klk stage mono`); tests/fail/sh5h2_collect_blanked_library.kl.
  (klc's behaviour is itself questionable, 55.6.)
- **Harness:** sh5.py +19/−9, stages.py +3/−4 (55.3).

### 55.6 A klc question (KF candidate)

mono_traits.rs `in_library` tells klc's library by comparing the loaded text with the embedded
files. When a library is loaded with regions blanked (`jlib::blank` for J/E/V, KLC_NO_J_LIBS) or
the prelude is cut (KLC_NO_I_LIBS), the text differs, the file isn't "library", and
`at_program_call` leaves a monomorphization error at the library's line instead of moving it to
the program's call (probe d3: the second `collect` error stays at lib/iter.kl:567:16). Probably
unintended (the rule is about where the error is reported, not about which regions loaded), but
klk now follows klc exactly; if it is fixed in klc (a `lib` flag per text, from the module's
built-in origin), `lib_texts` becomes the `builtin` flag again and the tests/fail probe's
expectation changes. Reported, not fixed here.

### 55.7 Mutants (~/.cache/kl-sh5h2-tmp/mut: mutants.py, build.sh, gate2.sh)

Each a build of klk from the branch with one change, judged by the mono form on the 425 corpus
files whose klc mono dump has an instance check, a flowing seed or a mono-pass diagnostic (1,094
jobs, no seeds), the verdict form on 6,507 keys (the repo's jobs and the probes the mono form
reaches; `SH5_KEYS`), or `stages.py fail`. The head: mono ok 1,094, differ 0; verdict 0 UNSOUND,
diag equal 4,782 (its 332 harness failures are the ratchet's "now refused by both: list it",
before `--write-floors`; a mutant is killed by anything else).

| id | change | killed by |
|---|---|---|
| H01 | own_borrow: the seed without LD522's instances of flowing templates | survives (a) |
| H02 | own_borrow: pass 2 without the flowing set | survives (a) |
| H03 | own_borrow: no flow passes on the instances | survives (a) |
| H04 | own_borrow: pass 1's flows not recorded | survives (a) |
| H05 | own_borrow: the flow passes without the xpart set | survives (a) |
| H06 | seed_of: the flowing ids not read | survives (a); its parse by the unit test |
| H07 | klk build: the instance check seeded with no flowing set | survives (a) |
| H08 | klk check: the instance check seeded with no flowing set | survives (a) |
| H09 | klk check: the handlers' rules not run | verdict: UNSOUND 138 (autodrop_handlers, dyn_handlers, ...) |
| H10 | klk check: mono run on a program with errors | verdict: 39 extras (later passes' errors klc never reaches) |
| H11 | klk check: the instance check's whole pend ignored | survives (b) |
| H12 | klk check: every mono diagnostic keyed `mono` | verdict: UNSOUND 304 (keys) |
| H13 | klk check: the drops' plans not applied before mono | verdict: UNSOUND 73 |
| H14 | klk check: no text told as klc's library's | verdict: UNSOUND 20 (collect_*_mono_fail) |
| H15 | klk check: mono's diagnostics dropped | verdict: UNSOUND 610 |
| H16 | klk check: mono run where something before hook C pends | survives (b) |
| H17 | klk check: `late` keyed as `mixed_inst` | verdict: UNSOUND 86 (keys) |
| H18 | lib_texts: a library told by its `builtin` flag alone | verdict (d3) and `stages.py fail` (sh5h2_collect_blanked_library) |

(a) The instance flow passes (corrected by the review's MINOR 1). The instance check runs only on
own instances (mono.rs 269-273: instances of the program's templates given a plain view), and a
call between them always takes `flow_call` with the callee's regions, whatever the flowing set
holds (borrow.rs 6367-6369, LT2u G5, LD613); `Ev::Merge` only where there is no flow. So the
flowing and xpart sets change an instance's graph only at its calls of functions that aren't own
instances, in practice non-generic ones, whose arguments there have concrete types; and F6 on an
instance's body can only name an own instance (G6′ in `Shapes` refuses a function value of an
instance given a plain view with a writable destination, and `check_instances` returns on that
before G2c/G2d: lt2u.rs 1091-1100) or a non-generic function (refused at the whole program by F6).
Hence H01 and H04 are exactly equivalent (they change which own instances are in the set, which
no graph reads), H02 too (every caller of a flowing function is rechecked by the flow passes with
the same sets), and H03, H05, H07, H08 are observable only at an instance's call of a non-generic
flowing or xpart function; neither the builder's probes (g1-g8, f3, f6) nor the review's (q11,
q12, q15-q19) could give such an argument a wider provenance than its template does. No killing
probe exists. The instance check's own refusals (its pass 1, G2d) are now held by tests/fail:
sh5h2_instance_store (q8) and sh5h2_instance_store_deep (q10), klc refusals that come only from
`check_instances` (the templates accept), which every one of H01-H04 still refuses.
(b) Equivalent once nothing pends: with every check built (`BUILT = 'SH5h'`), the guard's
condition is always false on the corpus (verdict: no `sh5-` pend anywhere).

### 55.8 Gates (head 016bd0f + the floors 98f742d; klk built from it by the branch's klc; the forms with `--klc`; own, graph, views, verdict, mono and the oracle one after another under `~/.cache/kl-oracle-full.lock`)

| gate | result |
|---|---|
| `sh5.py own`, whole corpus | exit 0; fn-diags equal 2,532,522, own-diags 2,519,734, classes 47,092, final xpart 38,179; nothing pending, 0 differ |
| `sh5.py own --only cfg` (the graph form) | exit 0; graphs equal 2,532,522, classes 47,092, final xpart 38,179, inst-regions 873 |
| `sh5.py views`, whole corpus | exit 0; every pass equal (callonly, expansion, ... 43,158; contexts 38,737; f8walk, r9_walk, lt_leaves 38,675), nothing pending |
| `sh5.py verdict --write-floors`, then a confirming run | 0 UNSOUND; **nothing pends** (lt2u 234 and sh3 489 → 0, front end 0); refused by both 25,009 → **25,351 = every klc refusal** (the 342 that pended, the new probe); equal-accept 17,856 (floor raised from 0); diag equal 60,855; 1 text-differ (z50, KNOWN); the confirming run exit 0 |
| `stages.py mono --probes 1` | 42,081 jobs: ok 17,419, differ 0, UNSOUND 0; **no pend** (lt1p 27 → 0) |
| `oracle.sh --coverage-exit` | exit 0: tokens 8,456, ast 22,734, modules and merged 5,746, sigs and hir 9,268 equal, 0 differ (the AST printer's known chains); hir items 986,467 functions the same; message sites 0 missing. "klk/ isn't formatted" is klk/tools/fail-probes' only, as on main |
| `stages.py fail` | 4,786 jobs (the new probe's 3), wrong 0, the same 4,782; baseline (4) 0 new, 0 no longer seen |
| `stages.py build --exe --bparts --every 16` | 323 jobs: IR byte-identical 222, differ 0, B parts 0; executables 219, differ 0; klc refuses: both 98 (the sample shifted by one file: the new probe) |
| test; keepgoing; fixedpoint-selftest; chunks | 52 the same; 7 runs, 0 wrong; 6 cases, 0 wrong; holds |
| `fixedpoint.sh --quick --dumps` | holds; s2 identical at both targets; dumps B/C/D identical; peak 108,588 KiB (x86_64-linux), 109,580 (klausscpu-linux), ceiling 120,832 |
| `klc test klk/main.kl` | 27 passed |
| `klk check klk/main.kl` | exit 0 at x86_64-linux (2.96 s, 105,544 KiB) and klausscpu-linux (2.55 s, 107,868 KiB), no diagnostics, as klc; `--diag-keys`: `verdict accept`, the only pending line `pending-pass debug not-run` (lowering's debug pass, not a check: 55.2) |

**Pends left: none.** lt2u (own.rs's run, now run by `klk check` through mono), lt1p (the
instance flow passes) and sh3 (`klk check` past hook B) are gone from every form. SH5h-3 removes
`--trust`/E2 and runs the fresh final verification.

### 55.9 The review's fixes (~/.cache/kl-sh5h2-review/review.md: 0 BLOCKER, 1 MAJOR, 2 MINOR, 1 NIT)

- **MAJOR 1:** klc runs the handlers' rules (`handler_drops`, `handler_auto_drops`,
  `handler_lang_calls`) after `parts_too_large` and returns on their errors before `reached`, the
  "can't work out a type" error and `all_zero_warnings` (check.rs 640-655); klk ran them after
  mono's end, in `klk check` (this step) and in `klk build` (since SH4b5). Now `mono.run_handled`
  runs them there, with klc's `has_errors` guards, for both commands (`run_seeded` is
  `run_handled` without them, for `klk stage mono`). tests/fail sh5h2_handler_before_all_zero (h2:
  no all-zero warning) and sh5h2_handler_before_lost_type (h3: the handler's errors, not the lost
  type).
- **MINOR 1:** §55.7(a) rewritten with the mechanism; q8 and q10 added as tests.
- **MINOR 2:** tests/fail sh5h2_mono_error_no_handler (h4): a mono error stops klc before the
  handlers' rules (kills the review's R15).
- **NIT 1:** `lib_texts` and klc's `in_library` aren't the same predicate: klc's is text identity
  with any embedded library file, whatever module loaded the text (a user module that is a byte
  copy of a library file counts); klk's needs the module's `builtin` flag, then the disk file's
  text. The only reader is `at_program_call`, which moves E's `collect_option`/`collect_result`
  error (its primary span always in lib/iter.kl) to the first chain note outside the library; for
  the two to differ, that note would have to fall in a user module that is a byte copy of a library
  file and holds the program's `.collect()` call, and no library file calls `collect`. So no program
  can tell them apart today (noted in `lib_texts`' comment).
- **Gates after the fixes** (head adf767f): the five tests and the earlier probe at x86_64-linux,
  klausscpu-linux and klausscpu-none: `klk check` and `klk build --trust` stderr equal to klc's,
  exit 1; verdict `--write-floors` (lock): 0 UNSOUND, nothing pends, refused by both 25,356, diag
  equal 60,862; verdict `--every 10`: exit 0, 2,547 refused by both, equal-accept 1,776; mono
  `--every 5`: 1,035 jobs, ok 743, differ 0, UNSOUND 0; `stages.py fail`: 4,801 jobs, wrong 0,
  baseline 0 new; test 52 the same; `klc test klk/main.kl` 27 passed; `fixedpoint.sh --quick
  --dumps` holds, peak 108,284 / 108,648 KiB; `klk check klk/main.kl` exit 0 at both targets.

## 56. KF8: the order of `held_classes`' reruns, and klc's other hash orders (2026-12-15)

A klc bug found by KF7 (§48.4): `held_classes` (borrow.rs) filled `callers` by iterating
`callees`, a std `HashMap` (`RandomState`, a new order each process), so a candidate whose class
moved queued its callers in a random order. The classes, a greatest fixpoint, never changed; the
order of the worklist's reruns did, and with it `--sh5`'s `cfg # .. at classes` runs (the
corpus's probes/475391d0333e9c8e/fx2.kl: `a1`'s callers `a2`, `a4` rerun as F1 F3 or F3 F1).

- **The fix** (branch `kf8` from main bc775e0): `callees` is a `BTreeMap` (borrow.rs:716, the
  same line: loans.rs's and borrow.rs's line numbers, which the dumps' message sites name, don't
  move). `callers[c]` is then filled in ascending order, so a changed candidate's callers rerun
  ascending. That is klk's order already (ownstage.kl `held_classes`: `callers` by
  `moves.s_insert`), so no klk change is needed (below).
- **The test:** tests/suite.rs `sh5_classes_order` ("--sh5's classes runs in one order (KF8)"):
  fx2.kl's program dumped 8 times at B with `--sh5`, each time the runs F4 F3 F2 F1 F0 F1 F3
  (main's klc ends F3 F1 in about half its runs, 6 of 12 on this program, so the test fails
  with it but for 1 time in 256).
- **klc's other hash iterations** (all of src/ but the tests, found by the compiler, not grep: a
  scratch copy with `HashMap`/`HashSet` wrappers whose iteration methods are `#[deprecated]` and
  without `IntoIterator`, plus clippy's `iter_over_hash_type`; 124 sites, and every
  `{:?}` of a type holding a hash collection). Every one is order-free except `held_classes`':
  - sorted before use or print (by a key unique per entry): every section of dump_hir.rs,
    dump_hir/sh5.rs and dump.rs, types.rs's `by_id`/`sorted_ids`, mono.rs's `backstop` and
    `unaccounted` and `unique_symbols` (vtables and functions), lower.rs's shared type
    names, names/regions.rs's keys, names/traits.rs's impl indexes, check.rs's method, item and
    f8 lists, `names_seen` (sorted and deduplicated, so every "did you mean" list and
    `item_names`), callonly.rs's `closures_by_root`, plainargs.rs's `r9_walk`, doc.rs's notes,
    ide.rs's verdicts, lsp.rs's URIs, borrow.rs's `held_pairs` (sorted, deduplicated);
  - into a set or map, or a test with `any`/`contains` (no order): borrow.rs's `place_vars`,
    drops.rs's `live`/`temp_addr`, mono.rs's `keep` and `ro_pva` sets, loans.rs's three
    `held_loans` reads, lsp_rename.rs's `covered` spans (then sorted);
  - a `find` whose match is unique: loans.rs:2055 (one `ParamHeld` event per held value),
    the imports' `find`s by key (names/traits.rs `key_in`, lsp.rs, lsp_rename.rs,
    lsp_traits.rs: a module brings a key in under one name, Kl having no `as`);
  - `{:?}` of a hash collection: only `ModInfo`'s in `klc dump-ast --modules` (dump.rs), whose
    `imports` are empty at that stage (filled by `merge`) and cleared in `--merged`;
  - **one more, fixed:** lsp.rs `publish_dirty` sent its `publishDiagnostics` notifications in
    `docs`' hash order; the dirty URIs are sorted now (editor only, no dump).
  - klk mirrors none of these orders: its only port of a klc hash order was the classes runs
    (§49.2 decision 1, the own form replaying klc's order).
- **Gates** (klc-old: bc775e0's src; klc-new: kf8's):
  - fx2.kl's B dump with `--sh5`, 20 runs each: main's klc two outputs (10:10), kf8's one;
  - the corpus jobs whose cached dumps have classes runs (cache klc-sh5a1-6000692: 8,297 B
    dumps, 58 C dumps; none at D): dumped again at that stage by both klcs, 8,355 identical. Only
    13 have a rerun (a function's classes run twice); each dumped 12 times by both: main's klc
    varies on fx2.kl only (8:4), kf8's on none. So no cached dump changes but fx2.kl's
    (cached in one of its two orders), and the cache stands;
  - klk (built from main bc775e0 by klc-sh5-6000692) with a probe printing its own worklist's
    runs, on those 13: its order equals kf8's klc on all 13 (and main's klc's in 3 of 4 fx2.kl
    runs);
  - the release suite through the cargo slot: 406 unit and 16,074 suite tests passed, 0 failed
    (the new test among them);
  - cmp.py over the tree and the guide (klc-old against kf8's): 3,121 programs, 18,366 builds,
    18,366 identical; 0 newly refused, IR 0 differ, diagnostics 0 differ, run output the usual 11
    (paths.kl's addresses; the C files the guide's and escape_fixes' builds aren't given);
  - sh5.py `own` and `verdict --every 10 --klc` (kf8's klc; klk built from main): 4,322 jobs
    each, rc 0; own: fn-diags equal 252,513, own-diags equal 251,527, classes and classes-klk
    equal 4,687, final xpart equal 3,841, 0 differ; verdict: diag equal 6,261, 0 UNSOUND.
- **klk:** no change needed. Comments to update when klk is next touched: ownstage.kl's
  `held_classes` ("klc's callers' order is a `HashMap`'s; klk's is ascending") and
  `cfg_runs_x` ("whose order is klc's, a `HashMap`'s: decision 1 of §49"), and sh5.py's
  `own_one` docstring; klk's own worklist could now replace the replay of klc's runs (its order
  is klc's), a simplification, not a fix.

### 56.1 KF8b: `in_library` by the module, not by the text (2026-12-15)

Found by SH5h-2 (§55.6 on branch sh5h2): mono_traits.rs `in_library`, which `at_program_call`
asks whether a monomorphization error's primary is in klc's library (to put it at the program's
call, the library's line a note: the E verification's NIT 1, Ef-8, KL_LANGUAGE_PLAN §35.26),
compared the loaded text with the embedded library files. The prelude, lib/iter.kl and
lib/slice.kl are loaded with milestone J's, E's and V's regions blanked unless the program names
them (`jlib::blank`), which is most programs, and KLC_NO_I_LIBS cuts the prelude short; such a
text isn't the embedded file, so its errors stayed at the library's line. **A bug:** the rule is
about where klc's library is, not about which of its regions were loaded (Ef-8's commit fee9cc6
added the text test as the only way mono had to tell; the checker's own test,
`linux_library_uses`, reads the module's `builtin` flag).

- **The fix** (branch `kf8`, its own commit after KF8): `hir::Program::texts_lib`, beside `texts`,
  each text's module's `builtin || own_library` (check.rs, where the program is made: own_library
  keeps `klc test lib/iter.kl`'s root file klc's library, as its text made it before);
  `in_library` reads it. Line numbers of hir.rs, check.rs and mono_traits.rs kept (the dumps'
  message sites); the raw dump doesn't print the new field.
- **The test:** tests/fail/kf8b_collect_blanked_library.kl, SH5h-2's probe d3: both `collect`
  errors at the program's call (main's klc: the second at lib/iter.kl:567:16).
- **What moves:** errors whose primary is in a blanked library and that `at_program_call` handles
  (a monomorphization refusal: `collect`'s per-instance rule). The corpus's cached dumps have 12
  error lines with a primary in lib/ (5 jobs); only probes/930f8fb40819a6cb/d3.kl's moves (its
  B and C dumps' rendered line: `lib/iter.kl:567:16` -> `d3.kl:12:24`); the others are the
  `every` handler's drop errors (h7, h9, tests/fail/gtraits_iter_handlers: not through
  `at_program_call`, unchanged) and `klc test lib/ops.kl`'s own errors (unchanged).
- **Gates:** cmp.py over the tree and the guide (KF8's klc against KF8b's): 3,122 programs,
  18,369 builds, 18,366 identical; the only difference tests/fail/kf8b_collect_blanked_library.kl's
  3 builds (its second error moved), 0 newly refused, IR 0 differ, run output the usual 11; `stages.py fail --klc` (kf8b's klc, klk built from main, which reads the
  `builtin` flag already): 4,786 jobs, the same 4,782, wrong 0, against the baseline 0 new, 0 no
  longer seen; the release suite: 406 unit and 16,075 suite tests passed, 0 failed.
- **klk:** main's `klk build`/`klk check` already tell the library by `builtin` (pipeline.kl
  `texts_lib`); main's hirio.kl `load_texts` (`klk stage mono`, from a dump) copies klc's text
  test (`lib = lt == t`, the unblanked file's text); sh5h2's commit 016bd0f made the pipeline copy
  it too (`lib_texts`). To follow KF8b: the pipeline back to the module's flag (`mi > 0 &&
  builtin`, or `builtin || own_library` to be exact for `klk build lib/iter.kl`), and hirio's
  `lib` true for a `lib/NAME.kl` file found as klc's library (read from `--libdir`, whole or
  blanked: the dump has no flag); the probe tests/fail/sh5h2_collect_blanked_library.kl's second
  expectation becomes `sh5h2_collect_blanked_library.kl:18:24: error: `Option<Bag>` can't be
  collected here` (or the probe dropped for kf8b's, the same program). The sh5 cache's
  p-930f8fb40819a6cb B and C dumps hold the old line: redump that job (or judge it with `--klc`)
  once klk follows.

### 56.2 klk follows KF8b (2026-12-16)

Branch `kf8k` from main b78a912, kf8 merged (§55 then §56, §56.1). klk told klc's library as klc
did before KF8b (by its text); it follows the module's flag now.

- **`klk build`, `klk check`** (pipeline.kl `lib_texts`): each source text's module's `builtin ||
  own_library`, klc's `texts_lib` (check.rs) line for line (the root, module 0, included: its
  `own_library` is `klk build lib/iter.kl`'s; SH5h-2's 016bd0f text test, and its `--libdir`
  read, gone).
- **`klk stage mono`** (hirio.kl `load_texts`, new `dump_lib`): the dump has no flag; its paths
  and texts give it exactly, from modules.rs: the root (file 0) is its own library where its stem
  is one of klc's libraries (`modules.is_library`, driver.rs's list: not the prelude, nor
  lib/slice.kl) and its text is `--libdir`'s file of that name (`klc test lib/ops.kl`, which
  sh5.py dumps as `ops.kl` from lib/: before, hirio said no, klc yes); every other module is
  built in, at `lib/NAME.kl`, whole or blanked, or the program's own, beside the root. So a
  `lib/NAME.kl` file is klc's library unless the root is under `lib/` too; then only one whose
  text is `--libdir`'s lib/NAME.kl, whole or blanked (`jlib.blank`, any of the 8 region sets).
  Not told apart (and not reachable from klc's own lib/, every file of which is a library): a
  root in a lib/ directory that isn't its own library, whose `use` of a library other than
  milestone I's finds a byte copy of klc's beside it.
- **The probe:** tests/fail/sh5h2_collect_blanked_library.kl dropped for KF8b's
  kf8b_collect_blanked_library.kl, the same program (its header told the old rule, now wrong;
  kf8b's tells the rule and is klc's suite's test). sh5-ratchet.txt's `refused` line renamed to it
  (both refused by both; the job count is the same).
- KF8's stale comments (§56, "klk:"): ownstage.kl `held_classes` and `cfg_runs_x`, sh5.py
  `own_one`.
- **The sh5 cache** (klc-sh5a1-6000692, shared, not edited): p-930f8fb40819a6cb's (d3) B and C
  dumps are stale: klc's second error at `diag 39763 39909` (lib/iter.kl:567:16), KF8b's klc's at
  `diag 448 518` with the note `39763 39909 it is here, in klc's library`; the two dumps differ in
  that diagnostic only. Judged from the cache, the verdict form calls d3 UNSOUND (klk's error at
  the call, klc's "not reported") and an extra; the job is in no `--every 5/10` sample (probe
  index 21,257), so only a full run, or `SH5_KEYS`, meets it, until the cache is made again with
  KF8b's klc. A one-job check without touching the cache: a private overlay
  (~/.cache/kl-kf8k-tmp/cache-overlay: `klc`, `index.tsv`, `complete` from the cache, `dumps/XX`
  symlinks to the cache's, `dumps/93` a directory of symlinks but d3's two, which are KF8b's klc's
  dumps, zstd) passed as `--cache`: the forms judge it as the cache with d3 redumped.
- **Gates** (klc: kf8k's, `--klc` everywhere; klk built from kf8k by it):
  - the two blanked-library probes (kf8b's test, d3) at x86_64-linux, klausscpu-linux and
    klausscpu-none: `klk check` and `klk build --trust` stderr equal to klc's, exit 1, both errors
    at the program's call; `klk stage mono` on KF8b's klc's C dump of d3: its diagnostics equal
    the dump's (on the cached dump, the same output: the moved line);
  - `klk check klk/main.kl` at x86_64-linux and klausscpu-linux: exit 0;
  - `stages.py fail`: 4,801 jobs, the same 4,797, wrong 0; baseline (4) 0 new, 0 no longer seen;
    `stages.py test`: 52 the same, differ 0;
  - sh5.py `own --every 10`: 4,323 jobs, rc 0, fn-diags equal 257,115, own-diags equal 255,870,
    classes and classes-klk equal 4,707, final xpart 3,841; `verdict --every 10`: rc 0, diag
    equal 6,371, refused by both 2,547 (listed and seen), equal-accept 1,776, 0 UNSOUND;
  - verdict with `SH5_KEYS` = the five jobs with lib/ primaries (§56.1: d3, the two `every`
    handler probes h7/h9 p-74171cc9c0f4457c and p-7fded35d72f72688, gtraits_iter_handlers,
    `klc test lib/ops.kl`): from the shared cache, exit 4, d3 UNSOUND + extra (the stale dump,
    above), the other four equal; from the overlay: rc 0, diag equal 9; with kf8b's test added
    (dumped fresh with `--klc`): own rc 0 (fn-diags and own-diags equal 560), verdict rc 0
    (diag equal 11);
  - `stages.py mono --every 5`: 1,035, ok 746, differ 0, UNSOUND 0; and on d3 and kf8b's test:
    ok 4, diagnostics equal, in mono 4;
  - `fixedpoint.sh --quick --dumps`: holds, peak 108,848 / 108,664 KiB; `klc test klk/main.kl`:
    27 passed.
  - src/ unchanged beyond the merge: no release suite (kf8's ran it, §56.1).

## 57. SH5h-3: `--trust` removed, and SH5's final verification (2026-12-16)

Branch `sh5h3` from main b78a912. This is the last step of SH5. Part 1 removes trust mode (`--trust`,
E2's shortcut), so that `klk build` runs every pass and refuses on any pend, exactly as `klk check`
judges it. Part 2 is SH5's fresh final verification (the design's §2.5.5 and §4's SH5h row), run on
the head after main's KF8 (§56) is merged.

### 57.1 What was removed

- **The flag.** `--trust` (SH4-1's S4, §30: "klc accepted this program") is gone from `klk build` and
  `klk test`, in every form. pipeline.kl's `untrusted` became `trust_gone`.
- **The trust paths** (where `--trust` let `klk build` run on past a pend):
  - ownstage.kl `run_checked`: the borrow check past own.rs's pending function, the xpart closure,
    the gates and pass 2 under R2's whole pend (§49.4), and the flow passes under a whole pend
    (§51.3 decision 6);
  - `flow_passes`: F6's gates past R2's flows pend;
  - instcheck.kl `own_borrow`: the instance check past own.rs's pend, past `!seed.given`, under R2
    (xpart and flows), and its pass-wide pend;
  - mono.kl: `Mono.trust` and the `trust` parameter of `run`, `run_seeded` and `run_handled`. The
    instance check's `ckitems`/`ckpend` and `mono-pass` ranges are now recorded for every caller.
  - The bridge's unused `trust` parameter.
- **The pends that `--trust` built past now refuse in `klk build`** (exit 3, `klk build: pending
  STAGE REASON (N)`, no IR):
  - `run_checked`'s: a pending function (`own`), own.rs's whole pend (`own`), the borrow check's,
    the gates' and `view_items`' whole pends (`borrow`, `held_value_gates`, `view_items`);
  - the instance check's: pending instances and its whole pend (`check_instances`);
  - the checker's pending items (`pend_at`; `check item-STEP`), which `klk check` pends whole on
    `front`.

  Each comes after the errors of its stage, as in `klk check` (an error refuses first, exit 1).
- **The tools:** no `--trust` anywhere (board-run.sh, board-stage3.sh, spilltest.sh, stackmin.sh,
  fixedpoint.sh, stages.py, sh5.py).
  - stages.py's `trust_refuses` became `trust_gone`: every build form and `klk test` refuse
    `--trust` (exit 2, the one line, nothing written), and build and test without it. A `--trust`
    after `klk test`'s `--` is the tests' argument.
  - **The build excuses are assertions now** (nothing pends): sh5.py's `KLK_BUILD_PASSES`,
    `KLK_BUILD_GROUPS`, `KLK_BUILD_PER_DIAG`, `BUILD_PER_DIAG`, `KLK_BUILD_GROUP_PASSES` and
    `ported_refusals` are gone, and so are stages.py's `builds_covered` and `sites_tables`.
    - `stages.py fail`: klc refusing where klk builds is WRONG (UNSOUND), and so is a klk exit 3.
      Neither can be a baseline entry (the old kinds `builds` and `pends`).
    - `stages.py build`: "klc refuses, klk builds" is a failure (it was a count, "checks not
      ported").
    - `stages.py test`: a klk exit 3 is a failure.
- **Not changed:**
  - `--keep-going`'s cap (`mono.BUILD_CAP` past a refusal) and the stand-ins' `reached` check. Both
    are `--keep-going`'s, which always ends in exit 3.
  - `lib_texts` and hirio's `load_texts` (KF8's).
  - The tests/fail probes named `*_trust_*` (sh5d_a1–a4, sh5f2_m1a/b). Their comments describe the
    trust path they were written against. klc and klk now refuse each of them the same way (the
    ratchet's `refused` lines).

### 57.2 Decisions (Claude's, for Graham to review)

1. **`--trust` is an error, not an accepted no-op for one release.** It exits 2 with one line:
   `klk build: --trust is gone (SH5h-3): klk checks ownership, borrowing and lifetimes as klc does;
   drop the flag`.
   - klk has no release and no outside callers. Every caller is one of this repository's seven
     tools, all changed in the same commit. The board's klk-kc is rebuilt from the same tree as
     board-run.sh at every board run, so an old tool can't meet a new klk.
   - A caller still passing `--trust` believes it waives a check. A silent no-op would leave that
     belief in place; an error corrects it.
   - klc refuses `--trust` the same way (exit 2, an unknown option), so klk's command line is klc's
     again.
2. **"Exactly as `klk check` judges".** `klk build` exits 0 if and only if `klk check` does, except
   for the lowering's own pends (stand-ins, which follow a check pend). Where both refuse, the exits
   are the same, and at exit 0 or 1 so is the stderr, byte for byte (but the command's name).
   - One case may differ: something pends in the bridge, and later passes find an error. `klk
     check` runs on to hook D (exit 1); `klk build` stops at the bridge (exit 3). Both refuse.
   - Nothing reaches that case today: nothing pends anywhere (§55).
   - The injection harness below checks the property on 308 programs under ten injected pends.
3. **No pend-injection hook in klk.** Nothing pends on any real program (every `sh5-` source returns
   "": loans.kl `pend_of`, the builder, `held_classes`' unknowns), so the refusal paths can't be
   reached from Kl source. The mutant harness injects pends in its own builds (an environment
   variable read only there). Graham's rule against a global bypass (§30) argues against putting
   even a fail-closed variable into klk itself.
4. **`own_pend` is refused in `klk build` too, though it can't be set there.** It comes only from
   `whole`, which `klk build` always passes empty; it is kept so that the list of refused pends is
   `klk check`'s. Mutant Mc, below, is equivalent for this reason.

### 57.3 Mutants (~/.cache/kl-sh5h3-tmp/mut: mutants.py, build.sh, judge.py)

**The harness.** Every build, the base I0 included, carries ten pend injections, chosen at run time
by `MUT_PEND`:

| `MUT_PEND` | the pend injected |
|---|---|
| `own` | own.rs pends on `main` |
| `borrow` | `main`'s borrow run pends |
| `later` | R2's whole pend |
| `items` | `view_items` pends |
| `drops` | the drops pend on `main` |
| `iown` | own.rs pends on every instance |
| `iitem` | an instance's run pends |
| `ilater` | the instance check's whole pend |
| `front` | a checker `pend_at` item |
| `none` | nothing injected |

judge.py runs `klk check` and `klk build --emit-ll` under each kind on 308 programs (x86_64-linux):
every 10th of tests/run, every 15th of tests/fail, and every 4th of the 425 files whose klc mono dump
has an instance check (§55.7). The exits must be equal, the stderr equal at exit 0 or 1, and no IR
may be written on a refusal.

**The base I0: 0 mismatches under every kind.** For example, `own`: 266 pend in both, 42 refused in
both; `iitem`: 31 pend in both, 100 accepted in both, 177 refused in both. Each injection reaches
the paths it aims at.

| id | change (on I0) | killed by |
|---|---|---|
| Ma | `klk build`: none of `run_checked`'s pends refused | own 266, borrow 209, later 219, items 218 mismatches (check 3, build 0 or 1) |
| Mb | a pending function (`pending-item`) not refused | borrow: 209 |
| Mc | own.rs's whole pend not refused | survives: equivalent (decision 4: `whole` is empty in `klk build`) |
| Md | the borrow check's and the gates' whole pends not refused | later: 219 |
| Me | `view_items`' pend not refused | items: 218 |
| Mf | the instance check's pending instances not refused | iitem: 31 (`iown` also sets the whole pend, so it doesn't kill it) |
| Mg | the instance check's whole pend not refused | ilater: 48 |
| Mh | the checker's `pend_at` items not refused | front: 270 |
| Mi | the instance check's pends refused before mono's errors (exit 3 for 1) | iitem: 17 (check 1, build 3: probes c04_one_no_free, core09_fn_value_instance, ...) |
| Mj | `--trust` accepted as a no-op | stages.py `trust_gone` (every form builds instead of exit 2) |
| Mk | the drops' pends not refused | drops: 217 |

10 of 11 are killed; Mc is equivalent. The shared trust paths in `run_checked`, `flow_passes` and
`own_borrow` affect `klk check` and `klk build` alike, so this comparison can't see them. They were
the trust mode's own code, and §55.7's H-mutants and the reviews' probes judged them against klc.

**The stronger judge (the Part 1 review's MINOR 1; ~/.cache/kl-sh5h3-tmp/mut2: judge2.py, run.sh).**
That last point was the review's MINOR 1: no klc comparison can see a pend dropped in shared code,
because no real program pends, and judge.py can't tell "the injection didn't fire" from "the pend was
dropped". judge2.py runs three commands per job, `klk check`, `klk build --emit-ll` and `klk build
--keep-going --emit-ll`, and adds two rules to judge.py's:
- keep-going exits non-zero if and only if build does, writes no IR when it does, and at exit 0
  writes build's IR;
- each (kind, file)'s triple of exits must equal the base I0's (the review's differential).

All builds are from the merged tree (4fe3cd5's klk/, which is 7dbe4b3 plus Part 1), with the same
ten injections and 308 files.
- **I0:** 0 mismatches. Under every injected kind the triple is 3/3/3 wherever the pend fires,
  except `front`: 52 jobs give 3/3/1. Past the injected checker pend, `--keep-going` meets an
  error in a later stage, so it refuses with exit 1 instead of 3. Both are refusals.
- **The review's mutants, on the merged tree:**

| id | change | killed by |
|---|---|---|
| R1 | instcheck `own_borrow`: pending instances (`per[j].why`) not recorded as items (shared) | the base: `iitem` 31 (3/3/3 → 0/0/0) |
| R2 | mono `check_instances`: `ckitems` dropped (shared) | the base: `iitem` 31 |
| R3 | `run_checked`: pass 1/2's pending functions not pushed to `c.pends` (shared) | the base: `borrow` 209 |
| R5 | `--keep-going`: IR written though something pends (the final `why.any()` skipped) | keep-going: every kind, e.g. `own` 179, `borrow` 123, `iitem` 31 (3/3/0) |

R4 (`--dump-at C` past a pend) is equivalent, as the review found: `stop` comes first. R6 and R7
were killed by judge.py already.

**R5 and `--keep-going`'s contract.** `stop`'s comment gives the contract: "a report of how far klk
gets". Every stage runs, a pending function becomes a bodiless stand-in, and the refusal comes at
the end with every stage's reasons. At the end, the IR is removed and klk exits 3 ("`--keep-going`
ends here too: a report, no IR"). So the code is right: keep-going never writes IR while something
pends. What R5 exposed was a gap in the gates. stages.py `keepgoing`'s two stand-in probes stopped
pending at SH4b3 and SH4b6, and since SH5h-2 no real program pends at all, so no corpus probe can
exercise the rule. judge2.py's keep-going run, under the injected pends, now holds it (stages.py's
`KEEPGOING` comment says so).

### 57.4 Part 1's checks (head 318e0b8, before the merge)

- `klc fmt --check klk/*.kl`: clean.
- `stages.py fail`: 4,801 jobs; the same 4,797; stderr differs 4 (the baseline's); wrong 0;
  baseline 0 new.
- `stages.py test`: 52 the same, 0 refused.
- `stages.py keepgoing`: 7 runs, 0 wrong.
- The trust check passes in every form.
- frames.py against main's klk (b78a912's): the recursive checking path, J's and V-a's walks and
  the graph's path are unchanged. Only frames entered once moved: `run_cmd` 115,368 → 115,592 B and
  `own_borrow` 73,128 → 73,384 B.
- The stack table (stackmin.sh) passes at the default limit for every input:
  - klk/main.kl 383 KB, call505 3,391 KB;
  - the other 505s 1,791–2,495 KB;
  - chain 1,000 / 2,000 / 4,000: 1,855 / 3,391 / 6,398 KB; `+` 1,000 / 2,000 / 4,000: 1,727 /
    3,135 / 5,950 KB;
  - match510, nmatch509, nmatch_blocks509: 2,495, 2,495, 4,095 KB;
  - chain6000 / deep6000: 9,469 / 8,701 KB; chain16384 / deep16384: 25,401 / 23,354 KB.

  (The stack table is run again on the final head in Part 2.)

### 57.5 Part 2: the merge, the review's fixes, the site review and the fresh verification

- **The merge** (9b9240d): main 7dbe4b3 (KF8 and KF8b, with klk's `lib_texts` and hirio's
  `dump_lib`; §56) into sh5h3. The only conflict was in this plan, resolved as §56 then §57.
  Since then src/ equals 7dbe4b3's. 38c62e1 fixes three comments that still said §56.
- **The Part 1 review's fixes** (~/.cache/kl-sh5h3-review/review.md: 0 BLOCKER, 0 MAJOR, 3 MINOR,
  3 NIT; eae5ca6):
  - MINOR 1: judge2.py, and R1–R3 and R5 killed (§57.3).
  - MINOR 2: `stages.py build` counts a klk refusal where klc builds (`refused`) as WRONG, and
    `BUILD_FLOOR['refused']` is now 0. `stages.py dumps` counts a klk refusal where klc dumps with
    no error by the hook as WRONG (it was "not both dumped"). Both were checked with a klk wrapper
    that pends one program: the build form exits 1 and lists it, and so does the dumps form.
  - MINOR 3: the mono form called the deleted `sites_tables`; it now calls `sh5.fn_map`. pyflakes
    over klk/tools reports no undefined name; the 7 unused-variable warnings left were already
    on b78a912.
  - NIT 2: the fail baseline's header (stages.py and fail_baseline.txt) no longer lists `builds`
    and `pends`.
  - NIT 3: the stand-in comments are corrected. On R5, see §57.3.
- **The site review** (4fe3cd5). `sh5.py sites` was run on the fresh cache.
  - sh5-sites.txt has 233 lines and no new one. The 152 marked `new` are reviewed and unmarked. 38
    counts rose a little, from the tests added since the old cache.
  - 231 lines occur in the corpus. Their diagnostics are judged where they occur, by the own,
    verdict and mono forms below (0 differ, 0 UNSOUND).
  - Two lines occur nowhere in the corpus: `confine_at`'s "it is moved" and `confine_diag`'s "it is
    stored". Both are klk's, by reading the code: graph.kl 6972 and 3116–3120, under the head at
    4318.
  - The groups excuse nothing any more, because every group is built and any `sh5-` pend fails the
    ratchet. So a heuristic group can't hide a site. For the non-site passes, the groups agree
    with sh5.py's `PASSES`.
  - The static scan (~/.cache/kl-sh5h3-tmp/sites/scan.py, rerun on the merged tree) found 561
    message literals in klc's SH5 files. 537 are in klk, and the other 24 are explained:
    - 2 are false negatives: `{{ }}` escapes, at graph.kl 8136 and 8844.
    - 7 are IDE-only: `ide::note` hovers (borrow.rs 2093–2098, plainargs.rs 1129/1133) and `.fix`
      quick fixes (borrow.rs 4758, callonly.rs 916). These are SH6's.
    - 8 run in debug builds only: mono.rs's `recheck` (342–360) runs under
      `cfg!(debug_assertions)`, and so does loans.rs 1182.
    - 7 are "klc bug" guards: borrow.rs 2260, lt2u.rs 1140/1175/1200, plainargs.rs 1354, mono.rs
      372/376.
- **The fresh cache:** ~/.cache/kl-sh5-corpus/klc-main-7dbe4b3, built by the merged klc under the
  lock. It holds 43,215 jobs (B 25,011, BC 347, BCD 17,857), 0 failed, built in 920 s at 16 jobs.
  The corpus lists 43,218 jobs, 3 of them twice, so 43,215 are distinct. The cache is complete and
  is now the latest. It replaces klc-sh5a1-6000692, whose dumps were stale after KF8b (d3).

**The verification.** Everything below ran on head 4fe3cd5. klk was built from it by the branch's
klc, sha256 f7cbc59f…, and a rebuild after the commit gave the same bytes. Nothing was reused from an
earlier run. (The commit after 4fe3cd5 adds only this text and one change of wording, in `stages.py
dumps`'s summary: "klc fails" became "klc exits non-zero".) The SH5 forms all ran with `--klc` and the fresh cache, one after another under
`~/.cache/kl-oracle-full.lock`: own, graph, views, verdict, drops, mono, then the oracle. The other
gates ran beside them, unlocked.

| gate | result |
|---|---|
| `sh5.py own`, whole corpus (43,215 jobs, 36,914 probes) | exit 0. fn-diags equal 2,532,863, own-diags 2,520,075, classes 47,092, final xpart 38,184. 0 differ, nothing pending. 4,498 jobs don't reach B at klc |
| `sh5.py own --only cfg` (the graph form) | exit 0. Graphs equal 2,532,863, classes 47,092, final xpart 38,184, inst-regions 875 |
| `sh5.py views` | exit 0. Every pass equal: callonly, impls_keep, obligations, viewparams, mixed, recursive_views, linux and expansion 43,163; contexts 38,742; f8walk and r9_walk 38,680. Every record equal (lt_leaves, t_outlives, verdicts, f8, f8_fn, closures 38,680). Nothing pending |
| `sh5.py verdict`, with the floors | exit 0. 0 UNSOUND, nothing pends (front end 0). Refused by both 25,356 (every klc refusal), equal-accept 17,856, diag equal 60,862. 1 text-differ (z50, KNOWN). The floors (25,356 / 17,856 / 0) hold unchanged, so no `--write-floors` was needed |
| `stages.py drops --guide` | 6,304 jobs, seeds none/1/2: ok 5,446, differ 0, B not reached 858. The 112 `pending sh5-graph-error` are all where klc stops before C (the form's rule, §42) |
| `stages.py mono --probes 1 --guide` | 43,218 jobs (36,914 probes, without seeds): ok 18,207, differ 0, UNSOUND 0, no pend. D equal 17,860. Diagnostics equal in backstop 11, check_instances 163, late 263, mixed_inst 16, mono 77, recursive_views_inst 3. 191 `own_instances` compared |
| `oracle.sh --coverage-exit` | exit 0. Tokens 8,461, ast 22,736, modules and merged 5,751, sigs and hir 9,273: all equal, 0 differ (only the AST printer's known long chains differ). 984,919 HIR functions the same, 0 pending. Message sites 0 missing in every file. "klk/ isn't formatted" comes from klk/tools/fail-probes only, as on main |
| `stages.py fail` (tests/fail and fail-probes, each at its targets) | 4,801 jobs: the same 4,797, stderr differs 4 (the baseline's: klk's own name), wrong 0, UNSOUND 0, exit 3 0. Baseline: 0 new, 0 no longer seen |
| `stages.py build --exe --bparts --guide`, every job (the full cmp-style pass: tests/run, hw, examples, fail, debug, klctest, checked, doc, lsp, shim, stage-edge, lib, the guide, klk/main.kl) | 6,304 jobs: IR byte-identical 4,324, differ 0, B parts differ 0. klk refused 0 (WRONG since this step). klc refuses: both 1,932, klk builds 0. Executables: byte-identical 4,219, differ 0, both fail 36, IR only (`--checked`) 69. Floor 4,324 ≥ 4,057, refused 0 ≤ 0 |
| `stages.py dumps --at B/C/D` (every 8th, x86_64-linux) | 344 programs each. The same: B 264, C 171, D 149. Differ 0, and 0 klk refusals where klc dumps |
| test; keepgoing; fixedpoint-selftest; chunks | 52 the same, 0 refused; 7 runs, 0 wrong (every probe builds, IR klc's); 6 cases, 0 wrong; holds |
| `fixedpoint.sh --quick --dumps` | holds. s2 identical at both targets, dumps B/C/D identical. Peak 108,508 KiB (x86_64-linux) and 107,744 KiB (klausscpu-linux), ceiling 120,832 |
| `fixedpoint.sh --checked` | **FAILS** (see below). Stages 1–3 hold: s2 == klc at both targets, klk2 == klk1, s3 == s2, klk3 == klk2. But variant c's checked klk dies "out of memory" at both targets |
| `klc test klk/main.kl` | 27 passed |
| `klk check klk/main.kl` | exit 0 at x86_64-linux (2.52 s, 106,008 KiB) and at klausscpu-linux (2.16 s, 108,116 KiB), with no diagnostics, as klc. With `--diag-keys`: `verdict accept`, and the only pending line is `pending-pass debug not-run` |
| frames.py against main's klk (7dbe4b3's) | The recursive checking path, J's and V-a's walks and the graph's path are identical. Only frames entered once moved (`run_cmd` 115,336 → 115,576 B, `own_borrow` 73,128 → 73,384 B) |
| The stack table (stackmin.sh, inputs made fresh with `--gen`) | passes at the default limit for every input. klk/main.kl 447 KB, call505 3,391 KB, the other 505s 1,791–2,495 KB. Chains 1,855 / 3,391 / 6,398 KB, `+` 1,727 / 3,135 / 5,950 KB. match510, nmatch509, nmatch_blocks509: 2,495, 2,495, 4,095 KB. chain6000 / deep6000: 9,469 / 8,765 KB; chain16384 / deep16384: 25,401 / 23,354 KB |
| the mutants (§57.3) | I0 0 mismatches; R1, R2, R3 and R5 killed |

**The gap: `fixedpoint.sh --checked`.** The klk built by `klc build --checked --leak-check`
(klk1c) runs out of memory on klk/main.kl. It reaches about 4.9 GB resident in mono and 7.47 GB of
address space, against the script's `ulimit -v 8000000`. It panics with "out of memory" in lower.kl
at both targets, with 45.4 million allocations made (303,000 still outstanding at the panic).
- **It isn't this branch's.** main 7dbe4b3 fails the same way (`cd ~/Documents/src/kl && bash
  klk/tools/fixedpoint.sh --quick --checked`): out of memory at lower.kl 2239 and 2277, 45.4
  million allocations.
- **The cause.** The checked runtime never reuses memory (§14 says so too). The last recorded pass was SHM1's
  `--quick --checked` (§45.4), with 19.5 million allocations. fixedpoint.sh's comment says it
  "peaks at ~3.5 GB". SH5's ports have more than doubled the allocations since then.
- **Not tried:** a run above 8 GB. The ad-hoc limit forbids it here.

The other verification gates all pass.

### 57.6 SH5's exit

The design's exit for SH5h (sh5-design.md §4's SH5h row, §2.5 and R7), criterion by criterion:

| criterion | status | evidence |
|---|---|---|
| Scope: `recursive_views` (checker and mono), `check_instances` + `Shapes` + `set_call`, `own_instances`; the mono form unmasked; `klk check` and `klk build` run every pass; trust and E2 removed | met | SH5h-1 (§47); SH5h-2 (§55: nothing pends, `klk check` runs to hook D); §57.1 (no `--trust`, every pend refuses). mono form: no mask, 0 differ (§57.5) |
| Every form over the whole corpus, with the 36,914 probes | met | own, graph, views and verdict over 43,215 jobs; mono with `--probes 1` over 43,218; drops over the repo corpus and the guide (§57.5) |
| Site coverage (§2.5.4: required at SH5h) | met | sh5-sites.txt: 233 lines, none new or unported; the static scan's 24 unfound literals all explained (§57.5); the oracle's message sites: 0 missing |
| Frames | met | frames.py: the recursive paths unchanged against main's klk; the stack table passes at the default limit (§57.5) |
| klc's suite: the same verdicts, diagnostics and IR | met | `stages.py build` over every job: 4,324 IR byte-identical, 0 differ, 0 klk refusals, executables 4,219 identical. `stages.py fail`: 4,797 byte-identical stderr, plus the 4 baseline entries (klk's own name in a `--lib` message); test 52 the same. Verdict: every klc refusal refused by both, diag equal 60,862 (§57.5) |
| 0 UNSOUND | met | verdict, own, mono, fail and build: 0 UNSOUND (§57.5) |
| klk checks klk/main.kl as klc does | met | `klk check` exit 0 at both targets, no diagnostics; `fixedpoint.sh --quick --dumps` holds; `klc test klk/main.kl` 27 passed |
| E2 gone (§2.5.3: every klc refusal) | met | the build form: klc refuses and klk builds 0; the fail form: UNSOUND 0 |
| R7: exit 3 allowed only under SH4b's or SH2d's tags | met, and stricter | nothing pends at all: verdict front end 0, no `sh5-` pend; `klk build` refuses any pend |
| The final verification, by a fresh agent: UNSOUND rerun on the whole probe corpus | met | this section: a fresh cache and fresh runs, nothing reused |
| … and on the mutants | **partly** | The step mutants were judged: §57.3's (M, R, and the stronger judge), and each step's review mutants before it. **The seeded ownership mutants of tests/run (design §2.3) were never built.** SH5a0 deferred them to SH5a2 (§41.5 decision 9), and no later step built them. No corpus of them exists to rerun. |
| The gate list's `fixedpoint.sh --checked` | **not met** | the checked klk runs out of memory at 8 GB; the same on main (§57.5, the gap) |

**Verdict.** SH5's correctness exit is met: klk's checks equal klc's on the whole corpus and the
probes, and nothing pends. Two items are open, both for Graham to decide:
1. `fixedpoint.sh --checked`: raise the limit for variant c, make the checked runtime reuse memory,
   or drop the variant from the gate.
2. The seeded ownership mutants: build them now, or record them as superseded by the 36,914 probes
   and the per-step mutants.

### 57.7 The checked fixed point (the coordinator, 2026-12-16)

§57.5's one failing gate was `fixedpoint.sh --checked`: variant c's klk (`klc build --checked
--leak-check`) ran out of address space under the script's `ulimit -v 8000000` (main 7dbe4b3 too,
so not this branch's). The checked runtime never reuses memory, and SH5's ports took klk/main.kl to
~45.5 M allocations (19.5 M at SHM1, §45.4). fixedpoint.sh now sets `ulimit -v 24000000` with
`--checked` only (8,000,000 otherwise). On f3dc2fa + this change: **holds**. s2c identical at both
targets, peak RSS 7,639 / 7,642 MB, 21 s each; leak check 0 outstanding (45,527,295 and 45,527,367
allocated, all freed). With that, §57.6's open item 1 is closed; item 2 (the seeded ownership
mutants of tests/run, design §2.3) is built as SH5m, after the merge.

## 58. SH5m: the seeded ownership mutants of tests/run (2026-12-16)

Branch `sh5m` from main b13c1ff. This builds the one part of SH5's corpus that was never built (the
design's §2.3; §57.6's open item 2): **seeded ownership mutants of tests/run**, each judged by klc,
with `klk check` and `klk build` required to give klc's verdict. klc and klk/ are unchanged; the
step adds a tool, a gate, 50 tests/fail programs and this section.

### 58.1 The mutator (klk/tools/ownmut.py)

- **Input:** tests/run's 1,026 single-file programs (the 52 directory programs are left out).
- **On source text, with Kl's syntax.** A small tokenizer (strings, chars and lifetimes, comments,
  numbers, the operators) and bracket matching find the functions (signature, parameters and
  their types, result, body, `impl`), the blocks of each body (an `if`/`while`/`for`/`match`'s own
  brace told apart from a block in its condition, `else` chains, struct literals) and each block's
  statements (`let`/`var` and the name bound, a `;` or a block-like end). A mutation is a few text
  edits at token offsets, plus at most one helper appended to the program (`sh5m_touch`, a `str`
  or `[dyn]str` global). Each mutant ends in a comment naming its kind, the original and the line
  (`// sh5m: KIND SUB, tests/run/P.kl line N (seed S)`); line numbers above it are unchanged.
- **Seeded and deterministic.** For each program and kind, the candidate sites are shuffled by a
  `random.Random` seeded with (seed, program, kind), taken round-robin over the kind's subkinds, and
  the first `--per` (default 4) distinct texts kept; a text equal to the original or to an earlier
  mutant is skipped. The same seed writes the same bytes (checked twice, and under another
  `PYTHONHASHSEED`). The gate's seed is 5058.

### 58.2 The kinds

The design's six, then four more it suggested, then two of my own (`reorder`, `capture`):

| kind | what changes | subkinds (mutants at seed 5058) |
|---|---|---|
| ref_mut | a `&` made writable: `*const T` → `*T` or `[]const T` → `[]T` in a parameter; `self` → `var self` (not in a trait's impl); `let x` → `var x` where `&x` is taken later | param_const 165, slice_const 84, self_var 107, let_var 122 |
| use_after | a use moved after a `free`/`drop`/move: a statement using X moved after `free(X);`, `drop(X);`, `let y = X;` or a call given X; or X moved after a `defer` that uses it | free 185, drop 15, move_let 23, move_arg 561, defer 35 |
| view_block | a view kept past its owner's block: `let v = E;` (E a view of x: `&x..`, a slice, a closure, an iterator, other) becomes `let v = { x's declaration .. ; E };`; or `v = E;` wrapped with them in a block | ref 33, slice 139, closure 64, iter 16, other 353, assign_* 55 |
| store_view | a view stored into a global or a field: a str parameter's or a String's text assigned to a `str` global, pushed to a `[dyn]str` global, or given to a struct literal's `str` field | global_* 524, push_* 528, field_string 7 |
| two_writable | a second writable argument: of a call's two `&place` arguments one made the other; `a.m(&b)` made `a.m(&a)` | args 74, args_first 75, recv 40 |
| self_loop | a `var self` call inside a loop over `self`: `self.m(..);` (a `var self` method, number/bool arguments given 0/false) or `self.f.clear();` first in a `for` over `self.f`; a loop over a `[dyn]`/String field put first in a `var self` method with such a call or change in it; `x.clear();` or `x.m();` in a `for` over a local `x` | method 7, clear_self 9, synth_method 7, synth_change 33, synth_iter 33, clear_local 52, method_local 1 |
| ret_local | a view of a local returned, first in a function returning a str (`let sh5m_s = format(..); if .. { return sh5m_s[..]; }`), a slice, or a pointer (an integer local, or a copy of a pointer parameter's target) | str 118, slice 4, ptr 26, ptr_copy 3 |
| move_loop | a move inside a loop: `let sh5m_m = x;` or `drop(x);` last in a loop body, x a parameter or a local declared before the loop and used in it | let 447, drop 447 |
| rw_shared | a writable view while another view is live: `sh5m_touch(&x);` after `let v = E;` (E a view of x, v used later); a `let x` made `var` first where x is a `let`; a writable view parameter passed as it is | ref 98, slice 43, closure 65, iter 45, let_* 273 |
| free_twice | `free(x);`/`drop(x);` doubled, or done first in an `if x == x { .. }` | dup_free 193, dup_drop 20, branch_free 193, branch_drop 20 |
| reorder | two neighbouring statements swapped (the second not using the first's name), or one statement doubled | swap 1,624, dup 1,956 |
| capture | `move` added to a closure or taken from one; `.clone()` dropped; `.iter()` made `.into_iter()` | move 361, unmove 70, unclone 5, into_iter 60 |

9,418 mutants in all: ref_mut 478, use_after 819, view_block 660, store_view 1,059,
two_writable 189, self_loop 142, ret_local 151, move_loop 894, rw_shared 524, free_twice 426,
reorder 3,580, capture 496. (`self_loop` is the smallest: only 8 programs loop over `self`, hence the
synthetic loops.)

### 58.3 The judge (`ownmut.py judge`)

Each mutant runs at x86_64-linux (all of them have that target), and every 8th that has
klausscpu-linux runs there too (1,166 jobs). Parallelism 12.
1. `klc build --emit-ll` is the truth. klc exiting other than 0 or 1 would be a finding (a klc
   crash).
2. **Discards.** Where klc refuses, `klc dump-hir --raw --at D --sh5` gives the first error's pass
   (sh5.py's `pass_of`). An error in a pass outside SH5 (`check`, before hook A: parse, names,
   types; or SH2's, SH3's) discards the mutant, counted by its reason. An error in an SH5 pass keeps
   it. Mutability errors ("a pointer to a `let` variable is read-only") are the type checker's, so
   they are discards.
3. `klk check` and `klk build --emit-ll` must each give klc's exit and klc's stderr byte for byte.
   Where klc builds, the IR must be klc's byte for byte.
4. A difference is classed, worst first: UNSOUND (klc refuses, klk accepts), REFUSES (klk refuses
   what klc accepts), EXIT (any other exit), TEXT (stderr), IR.

The judge was checked against three broken klks (wrappers, every 60th mutant): one whose `check`
accepts everything (60 UNSOUND, 9 TEXT), one with an extra stderr line (162 TEXT), one with an
extra IR line (102 IR).

### 58.4 Results

**The gate set (seed 5058, 9,418 mutants, 10,584 jobs, 108 s):**

| kind | x86: refused by both | accepted by both | discarded | linux sample: refused / accepted / discarded | differences |
|---|---|---|---|---|---|
| ref_mut | 17 | 238 | 223 | 1 / 24 / 29 | 0 |
| use_after | 302 | 488 | 29 | 38 / 68 / 5 | 0 |
| view_block | 198 | 458 | 4 | 18 / 53 / 0 | 0 |
| store_view | 1,049 | 8 | 2 | 129 / 1 / 1 | 0 |
| two_writable | 109 | 31 | 49 | 13 / 4 / 2 | 0 |
| self_loop | 83 | 0 | 59 | 10 / 0 / 9 | 0 |
| ret_local | 148 | 0 | 3 | 22 / 0 / 1 | 0 |
| move_loop | 209 | 622 | 63 | 23 / 73 / 7 | 0 |
| rw_shared | 387 | 103 | 34 | 50 / 18 / 2 | 0 |
| free_twice | 416 | 6 | 4 | 43 / 2 / 0 | 0 |
| reorder | 244 | 3,326 | 10 | 30 / 416 / 2 | 0 |
| capture | 11 | 408 | 77 | 1 / 62 / 9 | 0 |
| **all** | **3,173** | **5,688** | **557** | **378 / 721 / 67** | **0** |

- **Kept at x86_64-linux:** 8,861 (3,173 refused for ownership, 5,688 accepted).
- **Discarded at x86_64-linux:** 557 (types 446, names 109, parse 2). The largest groups:
  - ref_mut: a `let` array's slice or a `let`'s pointer is read-only (92); a trait-like signature
    (`var self` against a caller's `let` or a library's signature, 58);
  - move_loop: `drop` of a view (42);
  - use_after: a name used before its declaration after the move (28);
  - self_loop: `clear` on a String or a fixed array (19), a `for` by value over owners (15).
- **0 differences:** 0 UNSOUND, 0 REFUSES, 0 EXIT, 0 TEXT, 0 IR, 0 klc crashes. Every klc refusal
  is refused by `klk check` and `klk build` with the same stderr. Every klc build gives the same IR
  (5,688 + 721 programs).
- **Coverage.** The refusals' first errors have 54 distinct heads. Over every diagnostic of the
  refused mutants, they reach 71 distinct klc sites. Five of them are SH5 sites that no corpus
  program had reached (sh5-sites.txt listed 233, §57.5), all `borrow.rs:check_use`'s variants
  for freed owners:
  - "_ is used here after it was freed" (124 mutants);
  - "_ is borrowed here, but _ was freed" (53);
  - "_ is used here, but _ was freed" (38);
  - "_ is freed here, but _ was freed" (1);
  - "_ is freed here, but _ was moved" (1).

  klk gives each one klc's text.

**Further seeds (exploration, not the gate), all with 0 differences:**
- seed 7, `--per 12`, the first ten kinds (an earlier revision of the mutator): 6,836 mutants,
  8,526 jobs (klausscpu-linux every 4th);
- seed 11, `--per 10`, all twelve kinds: 14,212 mutants, 17,729 jobs (refused 5,055, accepted
  11,787, discarded 887).

**klc's verdicts at run time (`ownmut.py run`).** Is klc's verdict itself right? Every mutant of
the gate set that klc accepts at x86_64-linux, from a program without `unsafe`, was built
`--checked` and run (stdin empty, 10 s). That is 5,431 mutants of 972 programs, in 1,021 s. The
checked runtime caught **no memory error** in any of them: no use after free, no double free, no
dead frame. 18 timed out (a moved `while` condition or a doubled statement looping); the rest ran
to an exit. So no accepted mutant shows klc accepting an unsound program. (The detector catches the
guide's checked example: `panic at uaf.kl:9:20: use after free`.) klc's refusals were read by
kind and message. Each is the rule the guide gives for the mutation (§58.2), and none looked wrong.

### 58.5 Findings

**None.** No mutant separates klk from klc. Over 36,839 judged jobs (the gate's 10,584 and the
two explorations), klk gives klc's exit, stderr and IR every time. No klc bug is suspected: no
crash, and no accepted mutant fails under `--checked`. The step's one new fact is coverage: the
five `check_use` messages above were never reached before, and are reached now (tests below).

### 58.6 The gate, and what was added

- **`stages.py ownmut --klk K [--klc K] [--jobs N]`** (= `ownmut.py gate`; libpin is checked
  first). It runs gen at seed 5058 into ~/.cache/kl-sh5m-tmp/gate-5058, then the judge. It fails
  in three cases:
  - the mutant count isn't `COUNT` (9,418), meaning the mutator or tests/run changed (check it,
    then re-pin);
  - fewer than `KEPT_FLOOR` (8,861) are kept at x86_64-linux;
  - any difference isn't exactly an entry of klk/tools/ownmut_baseline.txt. The baseline is empty
    today; an entry not seen also fails.

  The exit is 4 on a new UNSOUND. Run on the head: `gate: kept 8861 (floor 8861); differences 0
  (baseline 0)`, exit 0, in about 2 minutes.
- **`ownmut.py run --dir DIR`**: the checked-run probe above (about 17 minutes; not in the gate).
- **tests/fail: 50 `sh5m_*.kl`** (`ownmut.py failtests --write`).
  - **The pick:** the refused mutants, one per kind and first error's site and message head, from
    programs without `// flags:`/`// targets:`/C. They are taken round-robin by kind up to 48,
    plus two (`--extra`) for the new `check_use` sites that are not first errors.
  - **The files:** each is the mutant with a three-line header naming the original and the
    mutation, the original's expectations dropped (`// out:` and the like), formatted by `klc fmt`,
    and klc's errors as `// error:` lines.
  - **By kind:** ref_mut 5, use_after 7 (the two `--extra` among them), view_block 4, store_view 3,
    two_writable 4, self_loop 3, ret_local 2, move_loop 5, rw_shared 4, free_twice 4, reorder 5,
    capture 4. (A kind with few distinct first errors, store_view and ret_local, gives fewer.)
  - **Checks:**
    - `stages.py fail` on them: 150 jobs (the three targets) the same, wrong 0.
    - The SH5 forms on them (`SH5_KEYS`, dumped fresh with the branch's klc): verdict, own and
      views exit 0, and the verdict form reports refused by both 50.
- **sh5-ratchet.txt:** the 50 `refused` lines, and `jobs tests` 4,958 → 5,008.
- **sh5-sites.txt:** the five `check_use` lines above, group `base` (`check_use`'s other lines are
  `base`). klk's text equals klc's for each (the fail and verdict forms).

### 58.7 Decisions (Claude's, for Graham to review)

1. **Two kinds beyond the design**:
   - `reorder` (swap or double a statement) touches every ownership rule at once, and gives most
     of the accepted programs, so most of the IR comparison.
   - `capture` (`move`, `clone`, `into_iter`) changes how closures and adapters take what they use.
2. **The discard rule follows klc's passes, not the message.** A mutant is kept only if klc's first
   error is in an SH5 pass. So a mutability error (a read-only pointer or slice) is a type
   discard, even where the mutation meant to test writability (ref_mut, most of its 223).
3. **x86_64-linux for every mutant, klausscpu-linux every 8th.** The ownership rules don't depend
   on the target; the sample checks klk's target paths.
4. **The gate pins the count and a floor**, so a mutator change can't shrink the corpus unseen.
5. **Not in the gate:** the checked-run probe (17 minutes, and it judges klc rather than klk). It
   was run once, above.

### 58.9 The board fixed point with full checking (the coordinator, 2026-12-16)

`klk/tools/board-run.sh --klk1 KLK1 --spill` at main b13c1ff (SH5 complete: no `--trust`, every check
klc has). The fixed point **holds** on the board at both targets:

| target | digest (= the PC's s2) | board wall | board peak RSS | swap in use, start → peak |
|---|---|---|---|---|
| klausscpu-linux | b098c4f8…1ba7, **identical** | 23 min 18 s | 85.3 MiB | 12.3 → 81.1 MiB |
| x86_64-linux | f4339f82…6bc1, **identical** | 23 min 17 s | 82.9 MiB | 12.4 → 81.1 MiB |

The trend: 10 min 41 s at SH4-5 (§40), 17 min 20 s at a8a2a73 (§45.9), 23 min 18 s now; the PC's peak
stayed ~103–109 MiB throughout. Within the design's 30-minute target, but the margin is shrinking and
the cost is swap, not work (the PC's time is ~2.5 s). Memory work on the board's swap (§45.9's list,
SHM2 parked) is the obvious next step if the board time matters.

## 59. SHM3, phase 1: what the board's stage 3 spends its time on (2026-12-16)

Branch `shm3` from main 7472712. Brief: the board's stage 3 went 10 min 41 s (SH4-5) → 17 min 20 s
(a8a2a73) → 23 min 18 s (b13c1ff) per target while the PC's peak stayed ~103–109 MiB; find why the
board swaps more, then cut it to ≤ 15 min. **Measured, the premise does not hold: the board's time
is CPU work, not swap.** No klk change yet (this section first, as asked).

### 59.1 How it was measured

- klk-kc built as board-run.sh builds it (klk1 from klc, then `klk1 build --pinned --target
  klausscpu-linux klk/main.kl`), main 7472712's source; one board session under both locks,
  /data/klk-run only. Stage 3 at klausscpu-linux exactly as board-stage3.sh runs it (`--pinned
  --libdir lib --emit-ll -o s3-T.ll --spill-dir /data/klk-run/spill`, `ulimit -S -s 8192`, GNU
  `time -v`), plus `KLK_PHASES=1` and a sampler every 5 s: klk-kc's /proc/PID/status (VmRSS,
  RssAnon, VmSwap), /proc/PID/stat (utime, stime, majflt), /proc/meminfo, and smaps every 3 min
  (scratch: ~/.cache/kl-shm3-tmp/pack-mem/mem-stage3.sh, memreport.py; logs in board-base/).
  The digest is identical (b098c4f8…1ba7); wall 23 min 4 s, as §58.9's 23 min 18 s.
- The board's kernel has no VM event counters (`CONFIG_VM_EVENT_COUNTERS` off: /proc/vmstat has no
  pswpin/pswpout/pgmajfault), so klk-kc's own major faults are the measure of swap-in.
- On the PC: `KLK_PHASES` for klk1 (glibc), and a board proxy: the same klk IR linked statically
  against x86_64 musl 1.2.5 (mallocng, as the board's), once as is and once with mallocng told the
  page size is 64 KiB; resident memory counted at 64 KiB granularity from /proc/PID/pagemap
  (pgsim.py); and runs in a user cgroup with `MemoryMax` (cgprof.py: per-phase major faults, anon
  and page cache).

### 59.2 Findings

1. **CPU-bound.** `time -v` on the board: user 1,268 s + system 41 s of 1,384 s wall (95% on the
   CPU); major faults 1,337 (64 KiB pages, ~84 MiB read in all), minor 12,974. Swap and the spill
   file's I/O can account for at most the ~75 s not on the CPU.
2. **Per phase** (board: wall / CPU seconds, major faults; PC: CPU ms of klk1 with glibc, and of the
   musl-linked proxy; the ratio is board CPU over the musl proxy's):

   | phase | board wall | board CPU | majflt | PC glibc | PC musl | ratio |
   |---|---|---|---|---|---|---|
   | read, parse | 34 | 31 | 0 | 100 | 96 | 323 |
   | merge, collect | 22 | 20 | 12 | 46 | 70 | 286 |
   | check | 125 | 115 | 267 | 219 | 318 | 362 |
   | ast, bridge | 30 | 28 | 307 | 89 | 121 | 231 |
   | drops (own_run, the borrow check, drops: ownstage.run_checked) | **724** | **696** | 215 | 1,333 | 1,986 | 350 |
   | mono | 42 | 41 | 79 | 126 | 153 | 268 |
   | lower (the IR written to the spill) | **381** | **360** | 454 | 619 | 1,165 | 309 |
   | write (spill copied to -o) | 26 | 16 | 0 | 16 | 16 | (I/O) |

   The board is a uniformly ~230–360× slower musl PC in every phase, including parse (60 MiB,
   nothing swapped) and the phases run at the RAM's edge: no phase blows up from memory. SH5's
   ownership and borrow stage (`drops`) is 52% of the board's time, the lowering 27%, the checker 9%.
3. **Why it grew: work.** The phases that grew are the ones SH5 added or enlarged (`drops` runs
   own.rs's run, both borrow-check passes and the drops for every function since b13c1ff dropped
   `--trust`), on more source; the PC's ~2.5 s (glibc) hides it because the PC is ~500× faster.
4. **The swap figures were misleading.** board-stage3.sh's "swap peak" is SwapTotal − SwapFree,
   which counts the swap cache: at that moment SwapCached was ~45 MiB. klk-kc's own VmSwap peaked
   at **23.1 MiB** (23,616 KiB); its footprint (RssAnon + VmSwap) peaked at 96.5 MiB (end of check, and in the
   lowering), against 108 MiB RSS for glibc on the PC and 95–98 MiB for the musl proxy (+5 MiB
   counted at 64 KiB granularity, +3 MiB from mallocng's 64 KiB-page layout). The board has 121.4
   MiB, 88–91 MiB available when idle (slab 23 MiB, the rest the system's processes), so ~10–25
   MiB of klk-kc lives in swap from the end of checking on, cheaply: few pages come back.
5. **`give_back` does nothing on the board, and doesn't need to.** The board's kernel has no
   `madvise` (`CONFIG_ADVISE_SYSCALLS` is off in its defconfig: ENOSYS; nor `fadvise`, nor
   mallocng's `MADV_FREE`). SHM1's chunks are still returned: mallocng maps each 4 MiB chunk on
   its own and unmaps it on `free` (test program on the board: a 4 MiB block touched, RSS +4 MiB;
   `madvise` → ENOSYS, RSS unchanged; `free` → back to the start). mallocng also returns freed
   mid-sized blocks (8–120 KiB) and emptied small groups; it does not fragment badly here.
6. **The allocator costs CPU.** PC proxy: the musl-linked klk takes 3.6 s user against glibc's
   2.45 s; its flat profile: memcpy 16%, mallocng's malloc/free/realloc and internals ~22%,
   `dyn_reserve` 8%. musl's oldmalloc instead of mallocng: 3.3 s (−8%). The board's musl has its
   own memcpy (linux/musl/src/string/klausscpu/memcpy.c), so its share there is not known yet.
7. **The spill's page cache is a small lever.** The lazy types' scan reads the whole spill back
   (`Ir.scan_funcs`), which makes its pages active in the page cache against klk's own memory. A
   prototype that scans each run in memory as it is spilled (the lazy types' names are fixed before
   the functions are lowered; byte-identical IR at both targets on main's source and its own) cut
   the lowering's major faults 7,952 → 5,398 in the PC's 80 MiB cgroup, and the page cache held
   during it 36 → 2 MiB. On the board the lowering's and write's time off the CPU is ~30 s, so
   this saves at most that (patch kept: ~/.cache/kl-shm3-tmp/prescan.patch, not committed).

### 59.3 What follows for the target

≤ 15 min (900 s) per target needs ~480 s less, ~35% of the CPU time. The memory levers of the
brief (SHM2's other arenas, the sources' text, the allocator's footprint, spill sizing, page cache)
can only reach the ~75 s spent off the CPU, so they can't meet it. What could, keeping the IR
byte-identical, in the order the data suggests:

1. **CPU in `drops`** (696 s, ownstage.run_checked: holders.own_run, loans, moves, drops): profile
   on the PC (perf, glibc or the musl proxy) and cut its hot paths (in the flat profile:
   `Hir.children`, `Admitted.lt2x_now`, loans' `th_vars`/`step_inner`/`fixpoint`, moves' set
   operations, `HashMap<i64,i64>.find`, and the allocations under them).
2. **The allocator for klk-kc**: mallocng plus memcpy are ~38% of the musl proxy's time; link
   klk-kc with oldmalloc (board-run.sh's build only; a sysroot with it exists for the board's
   native clang) or cut klk's allocation rate (`dyn_reserve`, `kl_string_append_parts`, `format`).
   Measure on the board: its memcpy and cache differ.
3. **CPU in the lowering** (360 s): string building (`printf_core`, `format`), `Trie.scan`,
   `atomic_text`/`contains("double")` over every piece.

These are a CPU project rather than the memory one briefed: for Graham to choose. The board's
time is still within the design's 30 minutes.

### 59.4 The quick wins (2026-12-16)

Graham's decision after §59.3: cheap steps first, each measured; the board self-compile is a
one-off proof (klk is normally cross-compiled from the PC), so no longer optimisation programme.

Each change below keeps klk/main.kl's `--emit-ll` and `--dump-at B/C/D` byte-identical at both
targets against main's klk (7472712's, on main's source and on the branch's), and is a commit
of its own. PC: medians of 7 runs, `KLK_PHASES` (ms), klk1 (glibc) building klk/main.kl for
klausscpu-linux, spilled; "user" is `time`'s user CPU.

| change (commit) | drops | mono | lower | whole run, user |
|---|---|---|---|---|
| main 7472712's klk | 1,340 | 127 | 616 | 2,470 |
| 1. `Bd` caches `lt2x_now`'s answer and `any_vs` once true (7c3b9ac) | 1,214 | 128 | 613 | 2,340 |
| 2. hir.kl's pre/post-order walks share one pair of scratch stacks (1dbe6d8) | 1,185 | 104 | 607 | 2,290 |
| 3. moves.kl `s_add_all`: `x = s_union(x, y)` in place (81485b5) | 1,158 | 104 | 611 | 2,260 |
| 4. graph.kl `Bd.lv`: loans' read-only pool lists not copied (e41b775) | 1,143 | 104 | 620 | 2,250 |
| 5. lower.kl: the lazy types' scan done on each run as it is spilled (be5a27a) | 1,140 | 105 | 615 | 2,260 |

- **1.** `Admitted.lt2x_now` walks every function's regions, and `Bd.build_in` and `active_fn`
  asked it for every function (quadratic: 5.2% of the drops phase's samples); its inputs (the
  admitted boxed views, the functions' regions) are the checker's and instreg's, settled before
  any `Bd` exists, so `Bd.lt2x_now` asks once. `build_in` also looked at every struct and enum
  for views per function; views are only ever added (new instances copy their template's,
  `mark_*_views` adds), so once `any_vs` is true it stays true and the loop stops.
- **2.** `pre_expr`/`post_expr` made two new lists per expression (`children`'s output) and
  `pre_block`/`post_block` copied each block's statement ids (`items`); now one pair of stacks
  serves the whole walk: an expression's children are pushed above its callers', visited, and
  cut off again (`truncate`), and blocks read `ids` in place. Same visiting order.
- **3.** `s_add_all(&x, y)` returns without a new list when `y` adds nothing to `x` (in
  s_union's merge an element of `y` is pushed on its own exactly when `x` has no equal one), and
  appends when every id of `y` is past `x`'s last; otherwise it is `s_union`. 28 sites of the
  form `x = s_union(x[..], y)` (27 in loans.kl, 1 in moves.kl).
- **4.** `Bd.list` copies a pool list into a new `[dyn]`; `Bd.lv` returns the view. 33 of
  loans.kl's 43 uses only read it; the checker refused the view at the other 10 (the list kept
  across a `*Bd` call, or stored), which keep `list`.
- **5.** The prototype of §59.2 item 7: `Lw.ty_heads` gives the definitions' names and laziness
  (the module's order) before any function is lowered; `Ir.spill_run` scans each run with that
  trie as it writes it; at the end the heads are worked out again and, if they differ (never
  seen), the spill file is read back as before. CPU on the PC unchanged; the spill file is read
  back once (by `write_to`) instead of twice, which mattered under memory pressure (§59.2).

**Gates** (klk built by the worktree's release klc from be5a27a's source; "main's klk" built the
same way from 7472712; logs ~/.cache/kl-shm3-tmp/gates/):

| gate | result |
|---|---|
| byte identity against main's klk, klk/main.kl, on main's source and on the branch's | `--emit-ll` at both targets and `--dump-at B/C/D` at both targets: identical (exits and bytes), after each of the five changes for `--emit-ll`, at the head for all |
| `fixedpoint.sh --quick --dumps` | holds; s2 peaks 109,868 / 110,336 KiB (≤ 120,832); chunks gone 6 of 7; dumps identical |
| `fixedpoint.sh --quick --checked` | holds; leak check 0 outstanding (35,356,279 allocated and freed) at both targets |
| `stages.py build --exe --bparts --every 16` | IR byte-identical 220, differ 0, B parts differ 0; executables 217 identical, 0 differ; refused by both 103, UNSOUND 0 |
| `stages.py fail` | 4,951 jobs, wrong 0; against the baseline (4 entries) 0 new, 0 no longer seen |
| `stages.py test` / `keepgoing` | 52 the same, 0 differ / 7 runs, 0 wrong |
| `stages.py chunks --shift 4 --every 16` | holds (closures_every: 50 of 50 bodies given back, 34 of 36 chunks gone; every form the same at both sizes) |
| `stages.py ownmut` | kept 8,861 (floor 8,861), differences 0 |
| `sh5.py own --every 10` / `verdict --every 10` | exit 0 / exit 0 (diag equal 6,381, nothing pends) |
| `sh5.py own`, whole corpus (under the lock) | exit 0: fn-diags equal 2,535,824, own-diags 2,523,286, classes 47,101, final xpart 38,227; 0 differ, nothing pending |
| `sh5.py verdict`, whole corpus (under the lock) | exit 0: diag equal 60,941, equal-accept 17,856, refused by both 25,406, nothing pends; 1 text-differ (z50, KNOWN); the floors hold |
| `klc test klk/main.kl` | 27 passed |

The board's allocator on the PC (klk's x86_64 IR linked statically against musl 1.2.5 with
mallocng, as the board's; ms, medians of 3 runs, three sets alike, the last one): main's klk
drops 1,981, mono 154, lower 1,155, user 3,690; shm3's drops 1,723 (−13%), mono 117, lower
1,189–1,206 (+3%, the scan now between the spill's writes), user 3,440 (−7%).

**The board** (stage 3 per target, klk-kc building klk/main.kl to IR; the first two rows are
§59.1's instrumented runs of main's klk at klausscpu-linux, the rest `board-run.sh --spill` at
be5a27a with the new board-stage3.sh; every digest equals the PC's stage 2; the last row was cut off by a PC reboot and rerun alone):

| klk | allocator | target | wall | user + sys (s) | major faults | klk-kc's swap peak |
|---|---|---|---|---|---|---|
| main 7472712 | mallocng | klausscpu-linux | 23 min 4 s | 1,268 + 41 | 1,337 | 23.1 MiB |
| main 7472712 | oldmalloc | klausscpu-linux | 21 min 38 s | 1,191 + 38 | 1,160 | 18.6 MiB |
| shm3 be5a27a | mallocng | klausscpu-linux | 21 min 18 s | 1,121 + 37 | 1,291 | 26.6 MiB |
| shm3 be5a27a | mallocng | x86_64-linux | 21 min 20 s | 1,122 + 36 | 1,398 | 21.4 MiB |
| shm3 be5a27a | oldmalloc | klausscpu-linux | 20 min 21 s | 1,071 + 34 | 1,261 | 24.9 MiB |
| shm3 be5a27a | oldmalloc | x86_64-linux | 20 min 20 s | 1,070 + 34 | 1,275 | 17.9 MiB |

- **What the quick wins bought:** the code changes took the board's CPU from 1,309 s to 1,158 s
  (−12%: more than the PC's −9%, as the board's allocator and memory are slower than the PC's)
  and the wall from 23 min 4 s to 21 min 18 s. oldmalloc took 5–6% more on top (main's klk:
  1,309 → 1,229 s; shm3's: 1,158 → 1,105 s). Together: **23 min 4 s → 20 min 21 s** per target
  (−12%), CPU −16%. The 15-minute target is not met. As decided (Graham, 2026-12-16: the board
  self-compile is a one-off proof; klk is normally cross-compiled from the PC), the optimisation
  stops here; the remaining time is spread over the whole drops phase (loans' fixpoints, moves,
  the graphs: no single hot spot over ~3%) and the lowering's string building.
- **oldmalloc** is opt-in (`board-run.sh --oldmalloc`): it only changes klk-kc's link (the
  klausscpu-clang wrapper's `KLAUSSCPU_SYSROOT`); the shared toolchain and sysroots are
  untouched. It keeps freed memory in its heap (klk-kc's RSS after the lowering 33 MiB against
  8.5 with mallocng), which costs nothing here. Recommended for board runs; the default stays.
- **board-stage3.sh** now prints klk-kc's own swap peak (`klk_swap_kb`, 18–27 MiB in these runs),
  its CPU time and major faults, and labels the system's figure `sys_swap_kb` (76–84 MiB at peak:
  the swap cache included).
- **peak-ceiling.txt:** unchanged (s2 peaks 109,868 / 110,336 KiB, as before); no change proposed.

## 60. SH6: the tools and the switch (design approved, 2026-12-16)

Design: ~/.cache/kl-sh6-tmp/sh6-design.md (Revision 1; Revision 0 kept as sh6-design-r0.md), design
review ~/.cache/kl-sh6-review/review.md (0 BLOCKER, 8 MAJOR, 9 MINOR, 5 NIT; all taken in Revision
1). SH6 ports klc's remaining tools (fmt, doc, `test --doc`, the language server with rename,
signature help and quick fixes, gen-board) and SH3f (`-g`, `--checked`, `run`) to Kl, as a second
program `klc-tools` sharing klk's front end and checker (the compiler's own self-compile, which the
fixed point and peak ratchet gate, grows only by SH3f, the checker hooks and the embedded library
texts). Each tool is verified against klc's by byte-identical forms (fmt and mutants, doc trees,
doctest transcripts, IR with each flag, the recorded index and fixes, LSP sessions replayed and
live, the supervisor's fault form), site coverage of every hook and fix site, and a recording on/off
form. About 35,000 Kl lines (30,000-38,000), steps SH6a0, a, b (fmt), c (SH3f), d (doc), e (hooks,
fixes), f (server, supervisor), g (rename, signature help, quick fixes), h (h1: self-contained
binary, seeds, bootstrap), burn-in, i (`--self-check`, golden dumps), h2 (retirement).

**Graham's decisions (2026-12-16):** go, step by step at the current pace; the language and klc's
tools stay frozen through SH6 (fixes land in both compilers); the switch (retiring the Rust klc,
the design's option B with bitcode seeds and `--verify-seed`) is decided after the language server
is built and used. The design's other recommendations stand as Claude's decisions for Graham to
review: tools as a second program; new library modules `fs` and `child` (no existing IR changes);
Opus builds b, c, e, g, i and reviews every step; one builder at a time.

### 60.1 Added step SH6s: klk stands alone (Graham, 2026-12-16)

A standalone Fable review of klk (~/.cache/kl-fable-klk/review.md; klc deliberately not read) found
klk sound and fast but hard to maintain without klc: its tests are almost all "compare with klc",
its comments explain code as "klc's X", about 10% of it is comparison tooling, and the trust-era
"pending" machinery is still there. Graham approved adding a step **before h2 (klc's retirement)**:

- **SH6s (order: … → i → s → h2):**
  1. *Expected results for the whole corpus*, stored in the repo in a form klk checks on its own
     (verdicts, diagnostics, run output; IR digests where stable), generated while klc is still the
     reference and checked identical by both. SH6i's golden dumps of the 240 checker unit tests
     are a subset.
  2. *Module headers and an architecture note in klk's own terms*: what each module does and the
     cross-stage invariants (for example, that views of block locals rely on every local keeping
     its own stack slot for the whole function), without klc file names or milestone codes as the
     explanation.
  3. *Delete the pending machinery* (nothing pends since SH5h-2), with outputs unchanged.
- **After h2:** move the comparison tooling (hirio, dump, dumphir, cfgdump, the comparison parts
  of ownstage) out of the compiler, once the stored expected results replace it as the test hook.
- **Not before the switch (the freeze and byte-identity make it risky):** splitting check.kl,
  turning `Ck`'s ambient switches into parameters, one driver for check/run, a shared
  `fold_const`, id wrapper types, removing cross-stage globals. These come after the switch.
- The review's four defects (a deep-chain segfault under an 8 MB stack limit, cubic struct
  containment (shared with klc), slow many-arm `match`, the usage text) are step **KF9**.

### 60.2 Speed-ups (Graham, 2026-12-16: "This is only a hobby thing for interest")

Graham chose, to finish sooner, while still porting everything (klc is retired at the end):
- **Short trial period:** the burn-in's "7 days of editing klk/ through VS Code" becomes 1–2 days
  (or one working session) with no unexplained server restart. The other exit criteria stay
  (10 clean merges against klc-rust shrink to the merges that happen in that period).
- **Lighter checking:** one ordinary Opus built review per step instead of adversarial mutant
  reviews (b, c, e, g no longer need mutants); fewer whole-corpus reruns: a step runs its own
  forms once over the corpus at its gate, plus `--every N` samples while building. The
  byte-identical comparison against klc stays the acceptance test.
- **Split the server:** SH6f is built as 2–3 parallel parts (e.g. framing/batching/analysis/super;
  hover/completion/navigation/symbols; formatting/semantic tokens/traits/iter), each with its own
  forms, to shorten the critical path. Steps b, c and d run in parallel.
- Not chosen: dropping the doc tools; keeping klc for VS Code.

## 63. KF9 (numbered 63 because the sh6a0/sh6a branches hold 61 and 62): the Fable review's crash and blow-ups, and klk's usage (2026-12-16)

A standalone Fable review of klk (~/.cache/kl-fable-klk/review.md, probes rev/t/rb/) found a crash
(C1), two blow-ups that klc shares (C2, C3) and a usage text that listed only the dumps. All four
are fixed, in both compilers where klc had the same shape, with output unchanged. Branch `kf9` from
main 5a11247, one commit each: C1 6d96617, C2 01d6219, C3 7d66694, usage dae3fd5.

### 63.1 C1: a deep chain under a hard 8 MB stack

`(ulimit -Ss 8192; ulimit -Hs 8192; klk check ch8000.kl)` died of SIGSEGV. SH4-3's workaround
(stacklimit.kl raising the soft limit) stops at the hard limit, while the parser's height limit
(`MAX_HEIGHT` 16,384) assumed 128 MB. klc doesn't use the main stack: `on_klc_stack` runs it on a
thread of 256 MB (under `RLIMIT_AS`, a quarter of what is left past 64 MB; halved until a thread can
be had), and the parser's limit follows that stack (`height_for`: 16,384 at 256 MB, scaled, at least
64; 64 on the main thread if no thread can be had). So klc took 16,384 terms at any stack limit.

**The fix: klk does the same.** stacklimit.kl `run` creates the thread through `pthread_create`
with klc's sizes and halving, and `parser.set_height` takes klc's `height_for`. Kl can't pass a
function to C (cabi refuses `fn` types), so the start routine is an `export fn` (`klk_thread`)
whose address is read out of its function value. A second thread made glibc open a second malloc
arena, which added ~9 MB to klk's peak on klk/main.kl (110 → 119 MB, near the 120,832 KiB ceiling):
klk calls `mallopt(M_ARENA_MAX, 1)` first, found by `dlsym` (musl has no `mallopt` and no arenas;
there `dlsym` gives 0 and nothing is called). Peak is back to ~110 MB, IR unchanged.

| hard 8 MB stack | before | after |
|---|---|---|
| klk, `1 + 1 + ...` | SIGSEGV past ~5,656 terms (check), ~5,640 (build) | 16,384 accepted, 16,385 refused ("more than 16384 levels") |
| klc | 16,384 accepted, 16,385 refused | unchanged |
| ch8000.kl, klk check | SIGSEGV after 1.4 s | exit 0, 0.36 s |

Under an address space limit both compilers now take the same thread and so the same limit
(`ulimit -v` 400 MB: 5,020 terms; 200 MB: 1,717; 150 MB: 891; 128 MB: 528; 120 MB: 64, the main
thread). The other deep recursions were checked at 8 MB against klc: every stage-edge deep input and
the oracle's chain_*_16384, cm8000 and cm12000 give the same IR and `dump-ast`; the modules and
merged forms the same at 64 MB. edge.py's KNOWN entries for cm8000/cm12000 and chain_*_16384 are
gone: klk no longer differs there. klk check klk/main.kl passes at both targets under the hard 8 MB
limit. Since `RLIMIT_STACK` no longer bounds klk, klk/tools/stackmin.sh's bisection reaches its floor
(noted there and in oracle.py's `--stack`). OPEN_ITEMS §1h item 21 has the note.

### 63.2 C2: nested struct chains

`struct S0 {x: i64} struct S1 {x: S0} ...`: names' containment check searched from each struct with a
list of the visited ones (`contains_node`, a linear `seen` scan and an allocation per visit): cubic.
Now a graph of the by-value fields (arrays, tuples, a generic instance and an enum's payloads seen
through, as before) and its strongly connected components by an iterative Tarjan (names.rs
`Containment`, names.kl `Contain`). The loop is klc's: declared structs, then the enums, each in
order; a node is on a cycle if it holds itself or its component (without the nodes already cut) has
another member; a reported node's fields that reach it are cut, it is removed, and its old component
is split again. So the same cycles are reported, in the same order, at the same node, with the same
fields cut (each cycle once, at its first member; one left after a cut at its next member).

With that fixed, three loops were still quadratic: names' `too_large`, check's `parts_too_large` and
the IR's layouts each laid every struct out from scratch, the layout memo living only through the
outermost computation. Each loop now keeps the memo for its whole run (types.rs `layout_scope`, klk's
`Tys.memo_enter/leave`), forgotten after a containment cut (`layout_forget`, `memo_forget`).

| structs | klk check | klk build | klc build |
|---|---|---|---|
| 4,000, before | 5.2–6.4 s (13.4 s in the review) | — | 4.3–10.4 s (16.5 s in the review) |
| 4,000, after | 0.03 s | 0.03 s | 0.05 s |
| 20,000, after | 0.24 s | 0.28 s | 0.23 s |
| 60,000 declared backwards / a ring of 60,000, after | — | 1.0 s / 1.0 s | 1.1 s / 0.7 s |

Checks: 3,500 random struct/enum graphs (by-value, pointer, array, tuple, generic and huge-array
fields; ~/.cache/kl-kf9-tmp/c2/gen.py), old klc against new: 0 differences in exit, diagnostics or
IR; new klk against new klc: 0. tests/fail/kf9_containment_order.kl pins the order and the cuts.

**Found, then fixed by KF9b (§63.7):** a struct holding itself, reached through an enum's tuple
payload (`enum E3 { V1((S3, *E3)) } struct S3 { f0: S3 }`), overflowed klc's stack (types.rs `owns`,
from `owning_view_value` in names' collection, before the containment cut) and klk's alike: 44 of
the 2,000 random graphs, in old and new compilers.

### 63.3 C3: a `match` of many arms

Both compilers copied every row above a pattern for each pattern (the arms above and the arm's own
earlier patterns): quadratic copies. Now the rows are pushed as each pattern is checked and cut back
after a guarded arm (only an arm without a guard covers its patterns), and a nested alternative's
extra row is pushed and popped around its check. Both also split a single value against every row's
range ends (gathered, then sorted, for each literal): one value is never cut, so that is skipped.
klk only: `expand` copied the rows even with no alternative at a head (klc's returns a `Cow`), and
`specialize`/`default_rows` expanded again what their callers had expanded; the cuts were sorted by
insertion (quadratic in a `match` of ranges). Now the rows are used in place, expanded once, and merge
sorted. The `tick` budget is counted as before.

| arms (`N => N+1`, then `_`) | klk before | klk after | klc before | klc after |
|---|---|---|---|---|
| 4,000 | 0.65–0.76 s (1.45 s in the review) | 0.06 s | 0.44–0.58 s (0.63 s) | 0.04 s |
| 8,000 | 6.0–6.3 s | 0.21 s | 1.7–2.6 s | 0.14 s |
| 16,000 | 13.6 s | 0.6–0.8 s | 7.0 s | 0.6 s |
| 3,000 tuples `(N, 1 \| 2)`, some guarded | 1.65 s | 0.48 s | 2.7 s | 1.15 s |

What remains is the algorithm's: each arm is checked against all the rows above it. On literal arms
klk is 1.1–1.5x klc's time (its rows are pattern ids into an arena, one more indirection per row,
and Kl's bounds checks); on tuples it is 2.4x faster (klc's `specialize` clones each row's patterns).
Checks: 3,000 random matches (ints of four types, ranges, nested alternatives, tuples, `Option`, an
enum with payloads, guards; ~/.cache/kl-kf9-tmp/c3/gen.py), 2,879 with diagnostics: old klc against
new 0 differences, new klk against new klc 0.

### 63.4 klk's usage

`klk`, `klk --help` and an unknown command printed a usage of the two dumps (main.kl), `klk build`'s
errors one of build alone. Now one usage, pipeline.kl `USAGE`: build, test, check, dump-ast,
dump-hir and the raw forms, what each command and option does in klc's words where klc has the
command or option, and what of klc's klk hasn't (run, fmt, doc, gen-board, lsp, `test --doc`, `-g`,
`--checked`). As klc: no command is `klk: no command given` and the usage, exit 2; `-h`, `--help`
and `help` print it on stdout, exit 0; an unknown command is `klk: unknown command `X``, exit 2. No
baseline, tool or test compared the old text. `klk check --help` keeps its own text.

### 63.5 Tests

- C1: stages.py `kf9_limits` (run by `stages.py build`): 16,384 and 16,385 terms under a hard 8 MB
  stack, 891 and 892 under a 150 MB address space; klk and klc give the same exit, stderr and IR.
- C2: src/kf9_tests.rs `nested_structs_are_linear` (6,000 in order, backwards, and a ring, each
  under 2 s in release); `kf9_limits` (6,000 and a ring, klk = klc, under 2 s);
  tests/fail/kf9_containment_order.kl.
- C3: src/kf9_tests.rs `long_matches_are_quick` (12,000 literal arms; 2,000 tuples with a repeat);
  `kf9_limits` (12,000 arms, 3,000 tuples, klk = klc, under 2 s; the old klk took 5.1 s and 1.7 s).
- Usage: `kf9_limits` checks `klk --help`'s commands and an unknown command.

No deliberate output changes: klk's diagnostics and IR equal klc's, and klc's its old ones, except
where klk crashed before (C1, now klc's output) and the usage text.

### 63.6 Gates

klk built from the branch head (dae3fd5) by the branch's release klc; "main's klk" built the same way
from 5a11247; logs ~/.cache/kl-kf9-tmp/gates/. The sh5 forms on cache klc-main-7dbe4b3 with `--klc`
the branch's klc and `--klc-src` 5a11247's src/ (its lines are the cache's; the branch moved lines in
names.rs, types.rs, check.rs and coverage.rs), so the verdict form judges the new klk against the
old klc's diagnostics.

| gate | result |
|---|---|
| `--emit-ll` of klk/main.kl, both targets, against main's klk | identical |
| `cargo test` | unit tests 407 of 408 under a machine load of ~30, the 408th (lsp `did_you_mean_is_linear`, a 20 s bound in debug) took 29 s there and 6.4 s alone (klc's time on its input is unchanged, 0.34–0.44 s release); tests/suite.rs 16,131 passed, 0 failed |
| `fixedpoint.sh --quick --dumps` | holds; s2 peaks 111,704 / 111,712 KiB (≤ 120,832); B, C, D dumps identical |
| `stages.py build --exe --bparts --every 16` | kf9 checks pass; IR byte-identical 221, differ 0, B parts differ 0; refused by both 102, UNSOUND 0; executables 217 identical, 0 differ |
| `stages.py fail` | 4,954 jobs, wrong 0; against the baseline (4 entries) 0 new, 0 no longer seen |
| `stages.py test` | 52 the same, 0 differ (a first run under load timed out sh3e2_test_bare.kl's `spins`, whose loop takes ~1.6 s of its 2 s timeout, in klk's run; both executables are the same bytes) |
| `sh5.py own --every 10` / `verdict --every 10` | exit 0 / exit 0 (diag equal 6,374, nothing pends) |
| `sh5.py verdict`, whole corpus (under the lock) | 43,266 jobs: diag equal 60,947 (§60: 60,941, +6 the new fail test's), equal-accept 17,856, refused by both 25,407 (+1, the new test), nothing pends, 1 text-differ (z50, KNOWN); the only harness failure was the new test unlisted in sh5-ratchet.txt, now listed (`tests` 5,009 jobs) and the sample rerun clean |

### 63.7 KF9b: `owns` on a struct holding itself; klk's multiply by 0 (2026-12-16)

The coordinator's follow-up: fix the overflow §63.2 found, in both compilers, and run the board's
fixed point with KF9's thread (new on the board's musl Linux).

- **The overflow:** names' collection asks whether a type owns memory (`no_view_in` →
  `owning_view_value` → `owns`) before the containment check has cut a struct that holds itself;
  `owns` memoises a struct's answer only after walking its fields, so S3's walk asked S3 again for
  ever. **The fix:** `owns` marks the struct or enum it is working out (types.rs `OWNS_BUSY`, popped
  by a guard if a panic unwinds; types.kl `owns_busy`) and one met again owns nothing there. Only
  programs the containment check refuses have such a cycle, so no accepted program changes. The
  refusals are what they would have been: `enum E3 { V1((S3, *E3)) } struct S3 { f0: S3 }` gives
  the view error on `E3.V1` and "struct `S3` contains itself", the same text in both compilers.
- **klk only:** the random graphs then found klk panicking in wide.kl `mul_add` (divide by zero):
  `mul_cap` passes the high half of a count, 0 below 2^32, and a size past 2^64 made `mul_add` test
  `hi > MAX / m`. Guarded (`m != 0`); wide.kl's test covers it. klc's u128 sizes had no such case.
- **Checks:** 8,500 random struct/enum graphs (§63.2's 3,500 and 5,000 new): klk against klc 0
  crashes, 0 differences (exit, diagnostics, IR). Old klc against new on 3,000: the 37 where old klc
  overflowed differ, nothing else. Tests: tests/fail/kf9b_owns_cycle_tuple.kl (the case above),
  kf9b_owns_cycle_array.kl (through an array and a nested tuple), kf9b_size_past_2_64.kl (the
  multiply), each with its exact diagnostics, listed in sh5-ratchet.txt (refused by both).
- Main 6e81495 merged (§60.1 kept before this section).

**Gates** (klk built from 76f38f6 + the merge by the branch's release klc; logs
~/.cache/kl-kf9-tmp/gates-b/):

| gate | result |
|---|---|
| `--emit-ll` of klk/main.kl, both targets, against main's klk | identical |
| `cargo test` | unit tests 408 passed, 0 failed; tests/suite.rs 16,134 passed, 0 failed |
| `fixedpoint.sh --quick --dumps` | holds; s2 peaks 112,360 / 109,840 KiB (≤ 120,832); B, C, D dumps identical |
| `stages.py fail` | 4,963 jobs, wrong 0; against the baseline (4 entries) 0 new, 0 no longer seen |
| `stages.py build --exe --bparts --every 16` | kf9 checks pass; IR byte-identical 223, differ 0, B parts differ 0; refused by both 102, UNSOUND 0; executables 220 identical |
| `sh5.py verdict --every 10` | exit 0 (diag equal 6,382, nothing pends, no ratchet failure) |
| the board's fixed point (`board-run.sh --spill`, mallocng) | holds: stage 3 identical at both targets (klausscpu-linux 7ef0145c…, x86_64-linux b86a3133…); wall 22 min 47 s / 22 min 45 s, user 1,203 / 1,202 s, klk-kc's peak RSS 85 / 86 MB |

**The board's time.** Against §59's shm3 run (21 min 18 s / 21 min 20 s, user 1,121 / 1,122 s), the
thread costs ~7% CPU on the board. musl locks its malloc once a process has a second thread
(mallocng `MT` is `libc.need_locks`, set by `pthread_create`), so every allocation in stage 3 now
takes a lock; glibc on the PC showed no change (klk/main.kl's `--emit-ll` 2.7–3.2 s, main's and the
branch's alike). Not measured further. If it matters: run on the main stack, as SH4-3 did, where the
hard stack limit allows 128 MB and no address space limit is set (klc's thread would be 256 MB there,
so the height limit is 16,384 either way), and on a thread otherwise.

### 63.8 KF9c, KF9d: the main stack where it will do; the layout memo's clears (2026-12-16)

(KF9c was reverted after the review, §63.9: klk is on klc's thread always. KF9d stands.)

The coordinator: run on the main stack where the hard stack limit allows 128 MB and no address space
limit is set, on the thread otherwise, with the same height limit and output either way; then the
board's fixed point again.

- **KF9c (stacklimit.kl `main_will_do`, main.kl):** `klk build`, `test` and `check` stay on the main
  thread when RLIMIT_AS is unlimited and the hard RLIMIT_STACK is at least 128 MB; the soft limit is
  raised to 128 MB (SH4-3's `raise`) and the height limit is `height_for(STACK)`, 16,384, the one
  klc's 256 MB thread has there. Otherwise klc's thread, as in KF9. **The dumps keep the thread:**
  on the main path `dump-ast` of a 16,384-link chain (stage-edge chain16384.kl, edge.py's
  chain_call_16384.kl) died of SIGSEGV at 128 MB where klc's thread prints it; the compile passes
  fit (every stage-edge deep input and edge.py's 16,384 chains, cm8000 and cm12000: klk on the main
  path against klc, exit, stderr and IR or dump the same).
- **Tests:** stages.py `kf9_limits` builds 16,384 and 16,385 terms on each path: main (soft 8 MB,
  hard unlimited, no address space limit; left out, with a note, under a hard address space limit),
  thread (a hard 8 MB stack limit; the stages' 4 GB address space). Exit, stderr and IR are the same
  on each path and klc's; with strace the path is checked (a `CLONE_THREAD` clone or none).
  board-stage3.sh reports klk-kc's threads at most (`klk_threads`).
- **What the board's time was:** KF9c's board run took the main path (`klk_threads 1`) and its CPU
  fell only 2.5% (user 1,203 → 1,173 s): musl's malloc lock was not most of §63.7's +7%. Counting
  instructions on the PC (klk/main.kl `--emit-ll`, klausscpu-linux; `perf stat`): main's klk 34.68 G;
  after C1 34.93 G; after C2 38.05 G (+9%); KF9b's head 37.97 G; KF9c 37.73 G. C2 keeps the layout
  memo through each pass (`memo_enter` around names' size checks, mono's and the lowering's layouts),
  so its tables grow to every struct's entry, and an outermost layout clears them at its end, empty
  or not, slot by slot (`Index.clear`, 9.9% of the instructions). **KF9d (types.kl `memo_clear`):**
  an empty table is left alone, one past 256 entries replaced. 34.24 G, 1.3% under main's klk; IR
  identical. Peak +1.6 MB on the PC (`/usr/bin/time`, 110.9 → 112.5 MB; fixedpoint's s2 peaks
  112,256 / 114,028 KiB ≤ 120,832). klc's tables clear by a memset; its count is unchanged
  (38.06 G). (Swapping in a table kept for the scope instead kept the peak but added two fields and
  four call sites for 1.6 MB; not taken.)

| board stage 3 (`board-run.sh --spill`) | klausscpu-linux | x86_64-linux |
|---|---|---|
| §59 (shm3, main) | 21 min 18 s, user 1,121 s | 21 min 20 s, user 1,122 s |
| §63.7 (KF9b, thread) | 22 min 47 s, user 1,203 s | 22 min 45 s, user 1,202 s |
| KF9c (main stack) | 22 min 57 s, user 1,173 s | 22 min 53 s, user 1,171 s |
| KF9d (main stack) | 22 min 4 s, user 1,128 s | 22 min 3 s, user 1,128 s |

KF9c and KF9d hold: stage 3 identical at both targets, `klk_threads 1` (the main-stack path).
KF9d's CPU is back to §59's (user +0.6%); its wall time is 45 s over §59's, outside the CPU (system
time 35 s, major faults ~1,300, klk-kc's swap ~24 MB); not measured further. (A first KF9d board
run was void: I edited types.kl while board-run.sh packed the sources, so the board built a mix of
sources the PC's stage 2 hadn't; the board's digests were exactly the PC's klk on that pack.)
Logs ~/.cache/kl-kf9-tmp/board-c-1927/, board-d2-2109/.

**Gates** (klk built from 51ae59a by the branch's release klc; logs ~/.cache/kl-kf9-tmp/gates-c/,
gates-d/):

| gate | result |
|---|---|
| `--emit-ll` of klk/main.kl, both targets, against main's klk | identical (KF9c and KF9d) |
| `cargo test` (at KF9c; KF9d changes klk alone, which the suite doesn't build) | unit tests 408 passed; tests/suite.rs 16,133 passed, 1 failed: `gtraits: many generic functions bounded by an associated type` took 21.0 s at a machine load of ~40 (a 20 s bound); alone it passed |
| `fixedpoint.sh --quick --dumps` | holds (KF9c and KF9d); KF9d's s2 peaks 112,256 / 114,028 KiB (≤ 120,832); B, C, D dumps identical |
| `stages.py build --exe --bparts --every 16` | kf9 checks pass, both paths (KF9c and KF9d); IR byte-identical 223, differ 0, B parts differ 0; refused by both 102, UNSOUND 0; executables 220 identical |

### 63.9 The KF9 review: KF9c reverted; KF9e–g (2026-12-16)

The review (~/.cache/kl-kf9-review/review.md): 0 BLOCKER, 3 MAJOR, 4 MINOR, 4 NIT.

- **MAJOR 1 and 2, KF9c: reverted** (1868749); klk is always on klc's thread again, as KF9b had it.
  The main path's height limit assumed klc's thread would be 256 MB wherever no address space limit
  is set, but klc halves when the mapping fails without one (a data limit, strict overcommit): under
  `ulimit -d 200000` klc refuses a 10,000-term chain past 7,927 levels and KF9c's klk built it. (So
  §63.7's closing note, "16,384 either way", was wrong.) And 128 MB overflowed on deep types, which
  the parser doesn't bound: 100,000 nested generic structs (`S{i} { x: G<S{i-1}> }`), and 300,000
  plain ones, build on klc's 256 MB thread and died of SIGSEGV on KF9c's main stack. KF9c saved
  ~2.5% of the board's CPU, KF9d the rest of §63.7's cost; the board's last thread-path run (§63.7)
  and KF9d's CPU (§63.8) stand for the board, with no rerun.
- **MAJOR 3, KF9e (7952da6), both compilers, in main too:** `struct W<T> { w: W<T>, t: T }` with
  `struct U { w: W<u8> }` overflowed the stack in names' `too_large`: the containment check took the
  declared structs and every enum (instances included) but no struct instance, so `W<u8>`, made for
  `U`'s field, was never cut. Now the structs' instances are nodes too, after the declared structs
  and all the enums: the cycles left by then are of instances alone, whose templates are reported, so
  they are cut without a report of their own, and no declared enum's report goes to an instance.
  tests/fail/kf9_instance_holds_itself.kl (`W`, an `L<T>` enum, and `enum E { A(P<E>) }`, reported
  at `E` as before): the same 3 errors in both. The review's hand probes h1–h5: klk = klc; h2 and
  h2e, which crashed, now give the templates' errors. Six more variants (two templates holding each
  other's instances, through a tuple, an instance of an instance, an enum template, one used only
  behind a pointer, a declared struct inside: ~/.cache/kl-kf9-tmp/m3/): klk = klc; main's klc
  crashed on three, now refused with the templates' errors. 1,500 random graphs (the review's
  gen2.py, seeds 90,000 on, 367 accepted): old klc = new klc = new klk.
- **MINOR 4, KF9f (3bd67fa), both:** `owns`' busy marks are a flag per struct and enum id, not a list
  scanned at each call. own2000 (2,000 nested owning structs; instructions): klc 205.3 G → 177.5 G
  (main 193.7 G); klk 66.6 G → 21.7 G with KF9g (main's klk 52.4 G).
- **MINOR 1, KF9g (58ebb05), klk:** the lowering keeps the layout memo through the module (it asked
  each enum's `payload_layout` at each use, laying a chain of nested enums out again each time).
  6,000 nested enums: 14.6 s → 0.06 s (klc 1.5–1.9 s); IR klc's. klk's self-compile 33.33 G
  instructions (KF9d 34.23 G, main's klk 34.67 G), IR identical, peak unchanged. klc's enum chains
  stay quadratic (6,000 in 1.5–1.9 s); left.
- **MINOR 3, tests (aa0a104):** `kf9_limits` adds 10,000 terms under a 200,000 KB data limit
  (refused alike), 100,000 nested generic structs (built alike, ~4 s each), each with no address
  space limit where the hard one allows (the stages' 4 GB would hide a stack chosen by it), and 6,000
  nested enums under 2 s. KF9c's klk fails the first two, KF9's lowering the third.
- **Noted, not done:** MINOR 2, containment is still quadratic when one large component is cut many
  times (a by-value double chain, refused programs only: 20,000 in 5 s klc / 8.4 s klk), as its doc
  comment says; §63.1's "linear" is for the components cut once.
- **NITs, noted:** (1) stacklimit.kl calls `mallopt` through a Kl fn value, without klausscpu's
  `signext` on the i32 -8; latent (the board's musl has no `mallopt`, x86-64 ignores the high bits).
  (2) `run` passes the address of the internal `@kl.klk_thread`, sound while Kl's internal functions
  keep the C convention. (3) One arena gives klk's thread ~64 MB more heap than klc's under a tight
  `ulimit -v` (klc's THREAD_COST); exit parity at that edge only. (4) names.kl `type_node` takes the
  enum index base from `tys.structs.len` at each call, not the graph's stored count; correct while
  nothing in the loop adds a struct.

**Gates** (Graham's lighter set, §60.2; klk built from aa0a104 by the branch's release klc; logs
~/.cache/kl-kf9-tmp/gates-e/):

| gate | result |
|---|---|
| `--emit-ll` of klk/main.kl, both targets, against main's klk | identical |
| `cargo test` | unit tests 407 of 408 at a machine load of ~15–25: lsp `did_you_mean_is_linear` took 28.8 s (a 20 s bound, as in §63.6), 8.1 s alone and passed; tests/suite.rs 16,135 passed, 0 failed |
| `fixedpoint.sh --quick --dumps` | holds; s2 peaks 112,412 / 110,388 KiB (≤ 120,832); B, C, D dumps identical |
| `stages.py build --exe --bparts --every 16` | kf9 checks pass (with the new cases); IR byte-identical 223, differ 0, B parts differ 0; refused by both 102, UNSOUND 0; executables 220 identical |
| `stages.py fail` | 4,966 jobs, wrong 0; against the baseline (4 entries) 0 new, 0 no longer seen |

Deliberate output changes: programs where a struct's instance holds itself (h2, h2e, the variants
above) were a stack overflow in both compilers and are now refused with the templates' "contains
itself" errors. Nothing else.

## 61. SH6a0 as built: SH6's oracle and harness (2026-12-16)

SH6's first step (SH6's design ~/.cache/kl-sh6-tmp/sh6-design.md, Revision 1: §2.1, §2.2's forms,
§2.3's sessions, §2.5's sites and §4's SH6a0 row; review ~/.cache/kl-sh6-review/review.md). Branch
`sh6a0` from main d6f28c6. klc gains hidden flags and environment variables only, each off by
default; there is no Kl code. The harness is klk/tools/sh6.py, whose forms are also stages.py's
`sh6-FORM` subcommands. Every form runs klc against klc here (`--new` defaults to `--klc`).

### 61.1 klc (hidden; without the flags every output is unchanged)

- **`Fix.site`** (diag.rs): where klc made a fix, by `#[track_caller]` on `Diag::fix` and
  `did_you_mean` (whose fix is then its caller's site).
- **`--fixes`** on `dump-ast`, `dump-hir` (plain and `--raw`) and always in `dump-ide`: a `fixes`
  section at the end, `fix I J FILE:LINE TITLE` (diagnostic I's Jth fix) and its `  edit LO HI
  TEXT` lines (dump.rs `fixes`).
- **`dump-ast --roles FILE`**: each token (`{:?}`) with the role `parse_with_roles` gave it, then
  the diagnostics.
- **`dump-ide [--target T] [--module] [--off] FILE`** (src/dump_hir/ide.rs): the front end as lsp.rs's
  `analyze` runs it (J's library loaded; `--module` checks a file without `fn main` as a module,
  the server's library mode), with ide.rs recording. It prints `index`: the tables by id (the raw
  dumps' printer: `table`, `marks`, `trait`, `impl` lines), the spans, devices, registers,
  functions (`Sig` whole), globals, then each list in recorded order with each record's site
  (`use`, `expr`, `local`, `inst`, `op`, `drop`, `note`, `assoc`, `verdict`, `view-verdict`,
  `held`), then `call KIND ARGS uses U locals L @SITE` for each call that sets or edits records,
  and `end-index`. Then the diagnostics as dump-ast prints them, their `sites`, their `fixes`, and
  `end diagnostics N errors E checked B`. `--off` records nothing and prints the diagnostics
  only. A klc panic is `panic` (the server answers "klc's checker failed"). Every struct is
  destructured whole (R5).
- **ide.rs's `Sites`**: each record's site beside it (`uses[i]` at `sites.uses[i]`), kept through
  `unuse` (removed), `reuse` (the reuse's site) and `forget` (truncated), and `calls`, the
  set-and-edit calls in order (`top_level`, `enums`, `verdicts`, `view_verdicts`, `unuse`,
  `reuse`, `retype`, `rescope`, `rekind`, `forget`). Every report is `#[track_caller]`.
- **The session log** (src/lsp_log.rs, `mod session` of lsp.rs):
  - `KLC_LSP_LOG=FILE` records `>` each message given to the server, `p` each `publish_dirty`
    (a batch's end), `<` each message sent, `! panic` after an event in which klc caught a panic
    (an analysis or a request), `eof`, `exit C`, and `target T` where the server's target isn't
    the last said. A directory (existing, or a name ending in `/`) takes one log per server, named
    by the thread: the in-crate tests' sessions (in the tests, a server on an unnamed thread, the
    property and fuzz tests' `on_klc_stack` threads, isn't logged). `KLC_LSP_LOG_MAX` (default
    64 MiB) ends a log with `truncated`.
  - `klc lsp --replay FILE`: the log's messages, batch ends, `d` (every document marked changed,
    lsp_tests' re-ask, now `Server::mark_dirty`) and end given to the server on this thread; what
    it sends goes to stdout; the exit status is the session's.
  - `KLC_LSP_FAULT=SPEC[,SPEC]` (`analysis:N`, `request:METHOD[:N]`): a panic in the Nth analysis
    (inside its `catch_unwind`: "klc's checker failed on this file"), or the Nth request of METHOD
    answered as a request that panics in `catch_unwind` is (-32803, "klc lsp failed on `METHOD`
    (an internal error); please report it"), for every method, not only the four milestone L wraps.
    (61.5: `write:METHOD[:N]` added; `analysis:N` counts document analyses only.)
- **`klc doc --markdown FILE`**: FILE through markdown.rs as a doc comment is (`to_html` from
  `<h2>`, a code span that is a name linked to `#NAME`), then its `summary`, then each line
  `inline`.
- **`KLC_TEST_CAPTURE=DIR`** (src/capture.rs, `cfg(test)` only, so the shipped klc has none of
  it): the inputs the in-crate tests give `front_end_opts` (with their options), `fmt::format_with`
  (not the tests over the repo's files and their mutants) and markdown.rs's `to_html`, `inline`
  and `summary`, as DIR/KIND/TEST/DIGEST.EXT with an index.tsv.
- **Line numbers:** no file whose diagnostics the dumps cite by `site` was touched (diag.rs only
  in `Fix` and the helpers, which are `#[track_caller]`; driver.rs, dump.rs, dump_hir.rs, ide.rs,
  lsp.rs, fmt.rs, markdown.rs and doc.rs make no diagnostic a dump shows). sh5-sites.txt and the
  `--sh5` cache stand (61.4).

**Size:** +942 −25 Rust lines (lsp_log.rs 316, dump_hir/ide.rs 247, ide.rs +148, lsp.rs +83,
capture.rs 43, dump.rs +46, doc.rs +36, the rest one-liners).

### 61.2 The harness (klk/tools/sh6.py; stages.py `sh6-FORM`)

Every form takes `--klc K` (the reference), `--new K` (the judged program; default K), `--kind
klc|klk` (the new side's hidden interface), `--every N`, `--probes N`, `--jobs N`, `--keep DIR` and
`--twice` (the new side run twice, its outputs byte-identical). It prints one `DIFF` line per
difference and a summary, sorted, timings on stderr, and exits 1 on a difference. Each side of a
scenario runs at the same path, one after the other, so paths in messages are equal.
sh6.py is 1,940 lines (stages.py +10: the subcommands); sh6-sites.txt is generated.

| form | runs | compares |
|---|---|---|
| roles | `dump-ast --roles` on every .kl file (repo, guide, probes 1/N) | stdout, stderr, status |
| fmt | `fmt --stdin` on every .kl file and tests/fmt; suite.rs's fmt_cli scenarios (34 commands, each on a fresh tree: symbolic and hard links, a read-only file, a locked directory, CR LF, a lone CR, NBSP, `--`, usage); `--check .`, `--diff .` and in place on copies of tests/run, tests/fail, examples, lib and klk | stdout, stderr, status, the tree left (contents, modes, links, link counts); the new side's output formatted again is itself |
| fmt-mut | 3,000 seeded mutants (seed 6, the count pinned: deletions, duplications, swaps, cuts, indentation, insertions of ASCII, NBSP, U+2028, é, a combining accent, an astral character, CR LF, a lone CR, NUL) | as fmt, and idempotence |
| md | `doc --markdown` on tests/doc/md, the repo's .md files, lib/'s doc comments and 600 seeded mutants of them | stdout, status |
| doc | `doc --lib`, `--private`, `--fragment - --source-url`, the programs of tests/doc/sample, examples, tests/run, tests/lsp (each `-o`, `--private`, `--fragment F --source-url`), nine usage errors | the tree, stdout, stderr, status |
| doctest | `test --doc --lib`, `test --doc FILE` for the files with examples, the sample with `--filter`, `--exact`, `--timeout 0`, `--target`, `-g` | transcripts (times masked), status |
| test | tests/klctest at this machine's target and bare metal (the emulator), with `--filter`, `--exact`, `--timeout`; `klc run` on tests/run's x86 programs with their `// flags:` and `// stdin:` (not the `// uart-in:` ones, which poll without end on the host, nor four whose output varies: cmp.py's two, cpu_syscall and cpu_user's MMIO trace) | transcripts (times and the leak check's counts masked), status |
| buildg | `build --emit-ll -g` at each program's targets, `--checked` at x86_64-linux and klausscpu-linux; lldb on tests/debug but `every` (`b kl.main`, `run`, `bt`, `frame variable`, `next`, `kill`; addresses, PIDs, the process' exit lines, the stop reason and `frame variable`'s numbers masked) | IR; transcripts |
| gen-board | klaussCPU's MMIO_MAP.md and lib/board.overrides; 200 seeded mutants of either; empty files; six usage errors | stdout, stderr, status |
| cli | a generated matrix (~280): each command × each option with missing, good and bad values, wrong targets, refusing pairs, the top level, and KLC_HOST, KLC_CLANG, KLC_KLAUSSCPU_RUNTIME, KLAUSSCPU_LLVM_BIN | stdout, stderr, status, the files made |
| ide | `dump-ide` on the programs at their targets, `--module` on the module files | stdout, status |
| fixes | `dump-hir --fixes` (the programs at their options), `dump-ast --fixes` (every file) | stdout, status |
| onoff | klc: `dump-ide`'s diagnostics against `dump-ide --off`'s; klk (`--kind klk`): `check --record --diag-keys` against `check --diag-keys`, library mode for the modules | byte identity |
| lsp | `lsp --replay` over the generated and the recorded sessions | every message (`serverInfo.version` normalised), the status |
| lsp-live | every 10th session through the real `klc lsp`, in lockstep (below) | the transcripts, the status |
| columns | (SH6f2 fix-up, 71.4) hover, definition, references and implementation at every UTF-16 column (and one past each line's end) of a fixed sample, and the scenarios, through `klc lsp --replay`; `--mask` as lsp | every message, the status |
| fault | 12 generated sessions × 9 fault specs (11 since 61.5) (analysis deaths, two on one input, request deaths, a death while a large answer is written: completion, semantic tokens) through the live server, KLC_LSP_FAULT on klc and KLK_LSP_FAULT on klk | the transcripts |
| stress | a 2.9 MB and a 5.8 MB didOpen of 30,000 functions with an error each while the first's publish is written; the client reading 100 bytes, 300,000, or all, then closing its end | status, the bytes read |
| props | the new side alone: fmt idempotent and its tokens (`dump-ast --tokens` without spans) kept; `doc` on every program never crashes; the generated sessions replayed without a crash or "an internal error"; lsp_tests' rename property at a sample of the tokens of the programs that build (to a fresh name as long, one longer, a name in use): applied and built, the IR with the new name read back as the old is the original's (numbers masked for the longer, and where a shorthand field pattern grows); a rename to a name in use, if made, builds | properties |
| nochange | `--old K`: dump-ast (plain, `--tokens`, `--modules --sites`, `--merged`) and dump-hir (plain, `--sigs`) old against new; `--fixes` less its section against without | byte identity |

**Lockstep** (lsp-live, fault): each message of the session, then two sync requests (`kl/sync`, an
unknown method: -32601 in both servers), reading up to the second's answer. The first sync may
share the message's batch, so its answer comes before or after the batch's publish; it is dropped,
and the rest of the window is then the same however the reader thread batched. A session's `p`
events are not used live.

**The session generator** (`sh6.py sessions`, into ~/.cache/kl-sh6-corpus/sessions/gen; 6,556
sessions, deterministic (generated twice, the same bytes), from the repo's 2,869 programs and every
10th probe, 3,687, each under 40,000 bytes: a stress probe's one analysis takes up to a minute):
per program, `initialize` (the target and `documentChanges` varied), the module before its
program, requests at every Nth token (hover, definition, references, completion, signatureHelp, implementation,
prepareRename and `documentHighlight`, which klc doesn't serve), several in one batch now and then,
six renames (as long, longer, an existing name), documentSymbol, semanticTokens, formatting,
rangeFormatting, codeAction, workspace/symbol, three broken texts with requests, ranged changes
over é and astral characters, completion right after `.`, `use `, `fn g<T: ` and in a closure,
didSave, didClose and reopen, a request on an unopened URI, an unknown method, two target changes,
the program closed while its module stays open, and an exit without shutdown in 15% (status 1).

**Running:** every command's output goes through a file under `RLIMIT_FSIZE` 512 MiB; at most
16 MiB is read back, then its size and digest (`run`'s `read` widens it: onoff reads dump-ide's
27 MB index whole). A timed-out command's process group is killed. Peaks of the full runs: 2.3 GB
(lsp), 1.6 GB (fixes, ide, onoff), under 0.7 GB the rest.

**The imported data** (`sh6.py import`, from `cargo test --release` with `KLC_TEST_CAPTURE`,
`KLC_LSP_LOG=DIR/` and a fixed `XDG_CACHE_HOME`):
- tests/lsp/sessions: 198 sessions of 72 tests (`NAME[.K].log`, `$REPO` for the checkout's path),
  each replayed at import and equal to its recording (true of the raw logs only: 46 committed files
  were corrupt, review B1; re-imported in 61.5, the check now on the committed file). Not imported: the property and fuzz tests'
  sessions, and two whose files change on disk mid-session (rename_reaches_every_user_of_a_module
  writes broken.kl between requests; rename_refuses_a_directory_too_big_to_scan's 402 files are
  gone when it ends), which no replay can give.
- tests/fmt: 241 inputs of the fmt unit tests (not the 8,224 of the repository and mutant tests,
  off a test thread: the fmt forms take those from the repository).
- tests/doc/md: 5,555 Markdown inputs of the doc tests.

**Site coverage** (`sh6.py sites`; 61.5: a gate, with `lspfix` sites and tests/lsp/sites): klk/tools/sh6-sites.txt, 275 sites (91 `.fix(`, 33
`did_you_mean`, 151 `ide::` reports; a `#[track_caller]` helper's sites are its callers'), each
`KIND  FILE:FUNCTION#K  FILE:LINE  klk-site` (`-` until SH6e and g; generated twice, the same
bytes). `sites --count` runs dump-ide on the repo and the guide and counts the sites its records and
fixes name: 234 reached, 41 not (24 did_you_mean, 15 fix, 2 `use_` of names.rs), 0 reached but not
in the map.

### 61.3 Gates (klc against klc; `--twice` on every form but props, which judges one side)

| form | jobs | differ | time | peak |
|---|---|---|---|---|
| roles (repo, guide, every probe) | 40,423 | 0 | 797 s | 0.25 GB |
| fixes (the same) | 83,691 (2,793 fixes) | 0 | 1,376 s | 1.6 GB |
| ide (the same) | 43,547 | 0 | 1,601 s | 1.6 GB |
| onoff (the same) | 43,674 | 0 | 864 s | 1.6 GB |
| fmt | 4,038 | 0 | 48 s | 0.15 GB |
| fmt-mut | 3,000 (1,001 formatted, 1,999 refused) | 0 | 17 s | 0.08 GB |
| md | 3,100 | 0 | 25 s | 0.10 GB |
| doc | 3,352 | 0 | 684 s | 0.10 GB |
| doctest | 8 | 0 | 25 s | 0.10 GB |
| test | 1,115 | 0 | 327 s | 0.20 GB |
| buildg (IR at each program's targets, `-g` and `--checked`; lldb on tests/debug) | 11,065 | 0 (below) | 169 s | 0.7 GB |
| gen-board | 209 | 0 | 2 s | 0.06 GB |
| cli | 280 | 0 | 107 s | 0.10 GB |
| lsp (6,556 generated, 198 recorded) | 6,754 | 0 | 1,246 s | 2.3 GB |
| lsp-live | 676 | 0 | 113 s | 0.12 GB |
| fault | 108 (85 with an internal error) | 0 | 16 s | 0.05 GB |
| stress | 3 | 0 | 84 s | 0.37 GB |
| props | 19,741 (396 programs that don't build skipped) | 0 | 1,876 s | 2.3 GB |
| nochange (main's klc against the head's; repo, guide, every 10th probe) | 80,368 | 0 | 1,052 s | — |

The first full buildg run (11,066 jobs) had one difference, in lldb's transcripts of
tests/debug/every (a stop reason `step over` against `breakpoint 1.1 -5.1`; run again, where a
`next` ended): its timer handlers run while lldb steps main. It is left out of the lldb part (its
-g IR is compared) and the stop reason masked.
The lldb runs also asked the environment's symbol server (DEBUGINFOD_URLS) for libc's symbols,
which made each take one to three minutes and libc's frames depend on the network; they now run
without one (0.3 s each). The lldb part alone, each of the 24 programs three times, four times
over: 0 differ. The whole form again: 11,065 jobs, 0 differ, in 169 s (4,222 s before, nearly all
of it lldb waiting on the symbol server).

The rest:
- **The release suite** (KLC_TEST_CAPTURE and KLC_LSP_LOG on): 406 unit tests and 16,130 suite
  cases, 0 failed.
- **cmp.py** (main's klc against the head's, the repo and the guide): 3,177 programs, 18,534 builds
  identical; refused by the new 0, IR differs 0, diagnostics differ 0, run output differs 11 (the
  usual: paths.kl, escape_fixes.kl and the guide's nine C-calling programs, whose C isn't linked).
- **The existing dumps:** `sh5.py nosh5` (main's klc against the head's, dump-hir `--raw` at B, C,
  D, repo and every 10th probe): 8,914 jobs, 0 differ. The `--sh5` cache (klc-main-7dbe4b3) against
  the head's klc, every 10th of its 43,215 jobs, B, C and D: 4,322, 0 differ.
- **klk's IR** from main's klc and the head's, both targets: byte-identical (85.9 MB each).
- **klk's gates** (klk built by the branch's klc): `stages.py fail` 4,951 jobs, the same 4,947,
  wrong 0, baseline 4, 0 new; `stages.py own --every 10` and `verdict --every 10` exit 0;
  `fixedpoint.sh --quick --dumps` holds (s2 equals klc's IR at both targets; dumps B, C, D
  identical).

### 61.4 Decisions (Claude's, for Graham to review)

1. **dump-ide prints `held` sorted by span** (stably: a function's lines keep their order). klc's
   order comes from HashMap iteration and differed between runs; the server never shows the order.
2. **Live sessions in lockstep with two sync requests** (lsp-live, fault): the batch a message
   lands in depends on the reader thread, so the first sync's answer is dropped and the window
   read up to the second's is the same however the thread batched. Replay (`lsp`) is the main
   form; live runs every 10th session.
3. **Fault injection covers every method**, not only the four the server wraps today: klk's server
   will have one `catch_unwind` for every request, and the transcripts must agree for each.
4. **KLC_TEST_CAPTURE is `cfg(test)`**: the shipped klc has none of it. The session log and replay
   are in the shipped klc (hidden), since klk's server must be judged on the same logs.
5. **The generated sessions skip files of 40,000 bytes or more**: a stress probe's one analysis
   takes up to a minute, so a session of twenty would take a quarter of an hour. ide, onoff and
   fixes take those files.
6. **The test form's exclusions** (above): `// uart-in:` programs, and four whose output varies.
   The leak check's counts are masked (a threaded program's vary); its outstanding count is kept.
7. **lldb transcripts mask `frame variable`'s numbers**: a variable not yet set shows what the
   stack held. Names, types and shapes are compared; the -g IR, compared whole, carries the
   locations. `b kl.main`, not `b main` (two locations, numbered in either order under load). The
   stop reason is masked: a `next` landing on the breakpoint's line is reported either way.
   tests/debug/every isn't run under lldb (timer handlers run while it steps), and lldb asks no
   symbol server. lldb is a second check on the -g IR, which is compared whole.
8. **What import leaves out**: the property and fuzz tests' sessions (thousands, on unnamed
   threads), two sessions whose files change on disk mid-session, and the fmt inputs off a test
   thread (the repository's files and their mutants, which the forms take from the repository).
9. **Outputs are bounded** (61.2, Running; the live forms too since 61.5, M2). On 12-16 at 10:12 the test form's `klc run` of
   tests/run/uart_poll and uart_shell, which poll the UART without end on the host, was captured
   through pipes; the harness grew to 22.5 GB and the OOM killer took the session's whole scope
   (5 hours lost). Now a command's file is capped at 512 MiB (SIGXFSZ, reported on stderr) and at
   most 16 MiB is read back, the rest as its size and digest; the gate runs under
   ~/.cache/kl-heavy.sh (12 GB scope) and `ulimit -v 8000000`.
10. **Line numbers:** none of the files whose diagnostic sites SH5's dumps cite changed in a way
    that moves a cited line (61.3: the `--sh5` dumps and the cache are byte-identical), so nothing
    was regenerated.

### 61.5 Review fix-up (2026-12-16; review ~/.cache/kl-sh6a0-review/review.md: 1 BLOCKER, 6 MAJOR, 8 MINOR, 3 NIT)

**Forms added since:** `columns` (SH6f2's fix-up, 71.4): every column of a fixed sample and the scenarios through `--replay`, `--mask` as `lsp`.

**Status per finding:**

| # | status | what changed |
|---|---|---|
| B1 | fixed | `import` parses the raw log first and puts the placeholders inside each message (`$SESSIONS/files/NAME` for a test's scratch directory, `$XDG` for the import run's library copies, `$REPO`), lengths recomputed by the one writer (`log_bytes`). Its faithfulness check now runs on the **committed** file: instantiated as the forms do (`$XDG` made the replay's XDG_CACHE_HOME), replayed, and compared with the recording (both in placeholders) and the recorded exit status. Re-imported: 198 sessions from a fresh capture, each committed file replayed equal to its recording and exit status (0 differ); 78 files change (the 46 with `$REPO` now parse; the four with the library-copy path say `$XDG`); tests/fmt and tests/doc/md unchanged. `lsp` on them, `--twice`: 198 jobs, 0 differ, 0 harness failures |
| M6 | fixed | `both(..., bad=)`: a job whose reference failed in the harness's way is a `HARNESS` line that fails the form (`N harness failures` in the summary): replay status 2 or no message sent (lsp), a timeout (every form's default), a live session ended early (`<timeout>`, `<overflow>`, `<badheader>`, `<eof>`, `<unsent>`: lsp-live, fault), a session a replay can't read or of another checkout (`readable`). Before the re-import the lsp form reported the 46 broken sessions as 46 harness failures |
| n3 | fixed | one writer (`log_bytes`, `>` and `<`); `read_log` refuses what lsp_log.rs's `read` refuses (an unknown event, a bad length, a body past its length) |
| M2 | fixed | `Live` and `stress`: at most `LIVE_MAX` (64 MiB) read per session (then `<overflow>`), `LIVE_DEADLINE` (30 min) for the whole session, non-blocking writes under the deadline (a server that stops reading can't block the harness), the server in its own process group (`start_new_session`), the group killed at the end (a supervisor's worker too); stress reads at most 64 MiB. Proof: scripts/flood.py with fake/flood-klk returns in about a second (status -9, 64 MiB read; before: 2.3 GB in 2 s, OOM); `lsp-live --new fake/flood-klk`: 68 sessions, 67 differ, in 11 s, peak 0.6 GB (the 68th was one of B1's broken sessions then, a harness failure) |
| M3 | fixed | `KLC_LSP_FAULT=write:METHOD[:N]` (lsp_log.rs): the request's handler runs and its answer is replaced by the request death's: klc's transcript for "a death while the answer is written". `KLK_LSP_FAULT` is defined now in lsp_log.rs's header: the same specs; klk's `write:` kills the worker after it has written the header and half the body, flushed, which the supervisor must drop whole. `analysis:N` counts **document** analyses (`with_analysis`), not completion's and signature help's probes (klc's internals); klk's supervisor counts across worker restarts, not the analyses a restarted worker makes again while the log is replayed. The fault form runs each session without a fault first; a spec whose reference transcript equals the unfaulted one never fired, a harness failure. Specs (11): analysis 1, 2, 1+2; request hover, completion, documentSymbol (N=1: one per session), references:2, rename; write semanticTokens/full, completion:2; analysis:3 + request hover:2. `fault --twice`: 132 jobs (12 × 11), 0 differ, 0 harness failures: every spec fired in every session |
| M1 | fixed | each generated session asks a code action over the whole document after the open, after each broken change and after a two-change didChange, and with `only: ["refactor"]` and `["quickfix"]`. The server's own fixes are in sh6-sites.txt as kind `lspfix` (10: lsp_fix.rs `offers`' `add use` and `make pub`, lsp_lifetimes' three name-the-lifetime fixes and the setter fix, lsp_iter's four; `LSPFIX` in sh6.py, each title's line and pattern). Code actions offered: 4,990 in 6,763 sessions (before: 29 non-empty answers of 31,115 in 6,556). Of the 40 fix kinds over the repo's corpus, 39 are offered by a session; the 40th, `add the bound X, with its arguments`, is a help without edits, which lsp_fix.rs never offers (so `--count` counts only fixes with edits). fake/mut-klk (mode `unexercised`, the 16 kinds no session offered): `lsp` over all 6,763 sessions: 100 differ, exactly the 100 sessions whose answers the fake changed (225 answers; before: 0 of 6,754, none changed) |
| M4 | fixed | `sites --count` is a gate: it runs dump-ide (with `--probes`) and replays the sessions, and exits 1 on an unreached site not in klk/tools/sh6-unreached.txt (5, each with its reason: two dead or library-only, three with no program found yet), a listed site that is reached, a fix kind (dump-ide's fix titles) no session's code action offers, a reached site not in the map, and, once klk has sites (SH6e), a reached site whose klk column is `-`. tests/lsp/sites: nine short programs (SH6's own: in sh6.py's jobs and sessions, not in stages.py's corpus, so SH5's gates don't move) reaching 35 of the 41 sites unreached before (a probe reaches a 36th) (misspelled fields in literals, accesses and patterns, unknown structs, enums, types, functions, module items, trait methods and associated items, attributes, lifetime marks, `pub` in a trait, a box's lifetime). `sites --count --probes 1` (1,641 s, 2.3 GB): 285 sites in the map (275 + 10 lspfix), 280 reached, 5 unreached and allowed, 0 reached but not in the map; fix kinds with edits 43, all 43 offered by a session; 5,035 code actions in 6,763 sessions; exit 0 |
| M5 | fixed (mechanism) | ide and fixes rewrite both sides' record sites (`@FILE:LINE`) and fix sites (`fix I J FILE:LINE`) to the map's key `KIND/FILE:FUNCTION#K` (klc's through the line column; with `--kind klk`, the new side's through the klk column), and a diagnostic's `site N FILE:LINE` to `FILE:FUNCTION`; a site with no key prints `?FILE:LINE` (a difference), and on the reference side is a harness failure (a stale map). dump-ide and dump-hir --fixes are read whole for it. Tested with a fake klc whose first `check.rs:4624` record says another mapped site: ide `--every 300`, 23 jobs, 23 differ; saying a line in no map, as the reference: 23 harness failures. **What SH6b+ fill in:** klk's column of sh6-sites.txt, one klk `FILE:LINE` per key (or `-` where klk has no such site), made by a scanner of klk's sources as `static_sites` is klc's and rewritten with the map (`sh6.py sites` keeps the column by key); klk's dumps must print their sites as `@FILE:LINE` and `fix I J FILE:LINE` as klc does; and a decision how klk's diagnostic sites map (SH5's `--diag-keys`) before `site` lines are compared under `--kind klk` |
| m1 | fixed | lsp, lsp-live and fault give each side a fresh XDG_CACHE_HOME at one path and compare its tree (the library copies) |
| m2 | fixed | replay and live compare the header blocks that aren't `Content-Length: N` and stderr with each panic report (thread, location, message: klc's internals) as `<panic>`. fake/headers-klk and fake/stderr-klk, `lsp --every 100`: 68 jobs, 67 differ each (the 68th one of B1's broken sessions then, a harness failure) |
| m3 | deferred | live batching: in klc the batch a message lands in depends on the reader thread (decision 2), so a burst's publishes can't be compared byte for byte live; SH6f, which builds klk's supervisor and its batching, adds a burst case judged through replay's `p` marks |
| m4 | fixed | the rename property asks `references` (with the declaration) at the rename's position first: each edit that writes the new name must be on a reference, each reference under an edit. klc's lifetimes, labels and a `Self` are left out (references doesn't serve the first two; a `Self` is a reference rename leaves), and where klc's references misses a use rename makes, the pair is listed (RENAME_REFS_KNOWN, 11 renames of 10 programs: a struct named in a view type with lifetime arguments, `*Two<'a, 'b>`, and a use through a program's own module; **a klc finding for Graham**: references is incomplete there). scripts/renameprop.py (every 48th program): klc 568 jobs, 0 differ; fake/rename-klk 68 differ, all 48 distinct over-renames (68 renames) caught as an edit on no reference (before: 11 of 68) |
| m5 | partly | added: a two-change didChange, a client's response, `$/cancelRequest`, `$/setTrace`, a change and a close of an unopened document, `only`. Deferred: reversed and out-of-range ranges, requests inside module files, large files (cost, decision 5): SH6f's session work |
| m6 | fixed | a generated session's first event is `name repo PATH`; a session of another checkout is a harness failure (`readable`) |
| m7 | documented | dump-ide checks with `module_ok = --module` and no program context; the server checks a module in its program's context (`program_of`). ide and onoff don't judge that; the lsp forms' sessions do (a module opened before its program, the program closed while its module stays open) |
| m8 | fixed | cpu_syscall and cpu_user run again, their MMIO trace's DCBZ address and getpid/gettid results masked; the leak check's counts are masked only where two runs of the reference differ |
| n1 | deferred | `held` sorted by span only: no same-span case seen in any `--twice` run; sorting by (span, text) changes dump-ide, left for SH6b's first dump-ide change |
| n2 | fixed | dump-ast's and dump-hir's usage texts are main's again (the flags hidden) |

**Gates** (the branch's klc against itself, with my regenerated sessions; each whole-corpus form once, `--twice`
where the change could touch determinism):

| form | jobs | differ | harness failures | time | peak |
|---|---|---|---|---|---|
| lsp `--twice` (6,565 generated, 198 recorded) | 6,763 | 0 | 0 | 2,551 s | 2.3 GB |
| lsp-live `--twice` | 677 | 0 | 0 | 134 s | 0.12 GB |
| fault `--twice` (12 × 11 specs, all fired) | 132 | 0 | 0 | 26 s | 0.07 GB |
| stress `--twice` | 3 | 0 | 0 | 99 s | 0.37 GB |
| test `--twice` (cpu_syscall, cpu_user back; leak counts masked for 2 programs) | 1,117 | 0 | 0 | 338 s | 0.2 GB |
| props (whole corpus; the references check) | 19,768 | 0 after RENAME_REFS_KNOWN (27 before: klc's references gaps, above) | 0 | 2,135 s | 2.3 GB |
| ide `--probes 1` (sites as keys) | 43,683 | 0 | 0 | 1,433 s | 1.65 GB |
| fixes `--probes 1` (sites as keys) | 83,949 (2,840 fixes) | 0 | 0 | 1,774 s | 1.65 GB |
| sites `--count --probes 1` | (above) | exit 0 | | 1,641 s | 2.3 GB |
| cli, main's klc against the branch's | 280 | 4, all expected: two paths of main's build, two `dump-ide` cases (new); the usage texts now equal (n2) | 0 | 64 s | 0.1 GB |

Not rerun: roles, onoff, fmt, fmt-mut, md, doc, doctest, buildg, gen-board, nochange (neither their klc
code nor their part of sh6.py changed but for `both`'s timeout check); cmp.py, dumps.sh, klkgates.sh (klc's
change is lsp.rs's and lsp_log.rs's hidden fault paths and main's usage texts again: no build, IR, diagnostic
or dump output moves).

**The release suite:** the capture run had one unit failure, fmt_tests' `repository_formats_idempotently`
("tests/fmt/5f31e2668444151e.kl has syntax errors"), and the suite's "klc fmt: every .kl file and guide fence
is formatted" failed on tests/fmt's unformatted inputs: both since the import (7e4fb36), as SH6a's builder
also found. Both now leave tests/fmt (the fmt tests' raw inputs) and tests/lsp/sites (errors on purpose)
alone; tests/doc/md holds .md files, which neither check reads. Then `cargo test --release` whole: 406 unit tests and 16,130 suite cases, 0 failed.

**Fakes now caught:** fake/mut-klk (16 kinds) 100 of 6,763 sessions differ, all it changed; fake/flood-klk
67 of 68 live sessions differ in 11 s at 0.6 GB; fake/headers-klk and fake/stderr-klk 67 of 68 each; fake/
rename-klk all 48 over-renames; a fake klc with one wrong record site, 23 of 23 ide jobs.

**After the merge:** run `sh6.py sessions` once to regenerate ~/.cache/kl-sh6-corpus/sessions/gen (the gates
above used ~/.cache/kl-sh6a0-tmp/sessions; the shared directory still holds the old sessions, without the
whole-document code actions or the `name repo` line).

## 62. SH6a: `fs`, `child`, the runtime's helpers, and testrun.kl off coreutils (2026-12-16)

SH6's second step (design §3.3 and §4's SH6a row; SH6's design ~/.cache/kl-sh6-tmp/sh6-design.md).
Branch `sh6a` from `sh6a0` 85f1c65. **No language change, and no existing program's IR changes**: two
new library modules (as SH0 added four), new functions in klrt.c, klc's list entries, and klk
taught the same names so the fixed point still holds. unicode.kl and json.kl are **not** in this
step: the §4 table puts them in SH6b (unicode.kl, with fmt) and SH6f (json), so only §3.3's
description of them is in this section's scope.

### 62.1 The modules

- **lib/fs.kl** (Linux targets; uses `os.Error`, `os.File`):
  - `lstat(path) -> Meta { kind, mode, nlink, uid, gid, size }`, `FileKind` (`File`, `Dir`,
    `Symlink`, `Other`); `mode` is `st_mode & 0o7777`.
  - `read_dir(path) -> [dyn]DirEntry { name, kind }`, in the system's order, without `.` and `..`
    (`kind` from `d_type`, from `fstatat` when a file system says `DT_UNKNOWN`).
  - `rename`, `chmod(path, mode)`, `fchown(&file, uid, gid)` (`-1` leaves an id), `readlink`,
    `exe_path()` (`/proc/self/exe`).
  - `io_text(e: os.Error) -> String`: Rust's `std::io::Error` text for an OS error, the C
    library's message and ` (os error N)`: `No such file or directory (os error 2)`. For a code the
    library doesn't know, glibc's `Unknown error N (os error N)`. (On the board's musl the messages
    are musl's, which agree for the codes the tools meet; the PC is where the forms compare.)
- **lib/child.kl** (uses `os`, `c`, `process.ExitStatus`):
  - `Command.new(prog).arg(a).args(xs).env(k, v).env_remove(k).env_clear().stdin(s).stdout(s)
    .stderr(s).pipe_to(fd).pipe_from(fd).process_group().spawn() -> Child { pid, stdin, stdout,
    stderr, extra }`, with `Stdio` = `Inherit | Piped | Null`; the parent's ends are descriptor
    numbers (`-1` for none), all close-on-exec, and `Child` has `wait`, `try_wait`, `kill`.
  - `poll(fds, ms)` with `PollFd` and the `POLL*` constants, `set_nonblocking`, `read_fd`,
    `write_fd`, `write_all`, `read_exact` (how many bytes it got: fewer than asked only at the end
    of the stream; waits on a non-blocking descriptor), `close_fd`, `wait(pid)`, `try_wait(pid)`,
    `kill(pid, sig)` (a negative pid is a group; 0 and -1 are refused), `ignore_sigpipe()`.
  - The child gets an empty signal mask and the default SIGPIPE and SIGALRM, as `process.Command`'s.

### 62.2 klrt.c, klc and klk

- **klrt.c** (inside the `KL_PROCESS` part; **no existing function changed**): `kl_os_opendir`,
  `kl_os_closedir`, `kl_os_readdir`, `kl_os_lstat`, `kl_os_rename`, `kl_os_chmod`, `kl_os_fchown`,
  `kl_os_readlink`, `kl_os_try_wait`, `kl_os_poll` (restarts after a signal for the time that is
  left), `kl_os_nonblock`, `kl_os_kill`, `kl_os_ignore_sigpipe`, `kl_os_spawn2`. `kl_os_spawn2`
  takes the arguments and the environment changes as NUL-separated buffers (counted from their
  lengths, as `kl_os_spawn`'s) and a `(child fd, how)` pair for each of fds 0, 1, 2 and the extras;
  its pipe ends are above every descriptor number the child is given, so none can be mistaken for
  one, and are close-on-exec; a new process group is `POSIX_SPAWN_SETPGROUP`; `PATH` is searched in
  this process's environment (posix_spawnp's rule). The C library's `rename`, `chmod`, `kill` and
  the others are reached through `kl_os_` wrappers, because a Kl module can't declare `extern fn
  rename` and define `pub fn rename`: the wrappers also return `-errno`, so Kl never reads `errno`
  across a call. `kl_os_lstat` exists because `struct stat` differs between glibc and musl (the design's
  reason); `readdir`'s `struct dirent` is read in C for the same reason.
- **klc** (one commit's worth): `fs` and `child` in `LIBRARIES` before `iter` (the indexes from the
  end are unchanged), in `YIELDING`; the `kl_os_` extern rule for all three modules of the
  **process family** (`process`, `fs`, `child`: `Globals::family_modules`); the bare-metal refusal
  for each (one error per `use`, never inside klc's own libraries, so `use child;` reports `child`
  alone); `Program.process` (the `-DKL_PROCESS` switch) is true if any of the three is loaded.
  **Decision (Claude's, for Graham):** the new libc names go into `PROCESS_LIBC` (refused as `export
  fn` only in a program that loads one of the three, as SH0 did for `process`), **not** into
  `RUNTIME_LIBC` as the design says: `RUNTIME_LIBC` is refused in every program, and a program of
  main's that exports `rename` or `poll` would stop building. The new `kl_os_` helper names are in
  `PROCESS_RUNTIME`. tests/suite.rs's `runtime_symbols_reserved` checks `PROCESS_LIBC` against the
  `-DKL_PROCESS` object's undefined symbols and now for each of `use process;`, `use fs;`,
  `use child;`.
- **klk** (so that the fixed point holds, since testrun.kl `use`s `child`): `LIBRARY_NAMES` and
  `YIELDING` (modules.kl), `family_module(s)` and the bare-metal refusal (names.kl), the `kl_os_` rule
  and the process-family check (collect.kl), `cabi.process_libc()`/`process_runtime()`, `p.process`
  (pipeline.kl), klk/tools/libpin.py's list (`fs`, `child`; klk/libpin.kl regenerated: fs.kl, child.kl and
  klrt.c changed).
- **klk/testrun.kl** off coreutils (design §1h 47): `run_limited` is testrun.rs's: the test
  program is run with `KLC_TEST` set, standard input from /dev/null, standard output and error
  piped (non-blocking, read as they come), in a process group of its own; at the end of the test or
  the time limit the group is killed (what a passing test left running, too, as klc), the child
  reaped, and the pipes drained for at most 500 ms. The limit is `limit.max(0.001)` seconds, rounded
  up to a millisecond. A spawn failure is `can't run PROG: ` + `fs.io_text(e)`. The three
  differences recorded for E9 (exit 124 of a test itself, a background child waited for, no
  U+FFFD) lose their first two causes; the bytes that aren't UTF-8 are still shown as they are.

### 62.3 Tests

- tests/libtests/fs_tests.kl (11 tests) and child_tests.kl (17), run by tests/suite.rs's libtests
  loop (plain and `--checked`): `lstat` of a file, hard link (nlink 2), link, directory, device;
  ownership against `stat -c`; modes including setuid; `read_dir` of five entries (hidden file,
  link, directory), of an empty directory and of 600 entries; `rename` replacing a file;
  `chmod`, `fchown` (to oneself; EPERM when not root; EBADF), `readlink`, `exe_path`;
  **the error paths with their exact `io_text`**: missing file (2), `ENOTDIR` (20), `EINVAL` for a NUL
  byte, permission denied (13: a directory with mode 000; skipped, as asserted, when running as
  root), `ENOTEMPTY` (39), a link that isn't one (22), a bad descriptor (9), a missing program
  (2), `EACCES` for a directory as a program (13), `ECHILD` (10), `ESRCH` (3), `EAGAIN` (11),
  `EPIPE` (32), the unknown code. child: pipes both ways, stderr and exit codes, `Null`, the
  environment (set, override, remove, clear, empty), extra descriptors in both directions (and
  the numbers 3 to 6 at once, which would collide with ordinary pipe ends), close-on-exec, spawn
  errors, `wait`/`try_wait`, `kill`, a process group killed whole (the sleep the shell started
  too), group membership, `poll` (timeouts, events, `POLLHUP`, no descriptors), non-blocking
  reads and writes, a megabyte through a slow reader, `EPIPE` after `ignore_sigpipe`,
  `read_exact` at the end of a stream, the default SIGPIPE in a child of a process that ignores it.
- tests/fail/fs_baremetal.kl, child_baremetal.kl.
- **Board run pending (the supervisor's):** `klc test tests/libtests/fs_tests.kl` and
  `child_tests.kl` natively on the board (klausscpu-linux). They are written for busybox's `sh`,
  `stat -c`, `id`, `ls`, `wc`, `cat`, `yes`, `sleep` and `/proc/$$/stat`. For this step the two
  files were turned into plain programs (`test fn` becomes `fn`, a `main` calls each) and **built**
  for klausscpu-linux and x86_64-linux (the x86_64 ones ran, all ok); the builds are in
  ~/.cache/kl-sh6a-tmp/t (`fs_prog.klausscpu-linux`, `child_prog.klausscpu-linux`, from
  `mk_board_prog.py`).

### 62.4 Gate

Run once at the final code (Graham 12-16: whole-corpus checks once, at the end):
- `klk/tools/libpin.py --check`: current. klk's IR (the base klk sources, main's and this klc):
  byte-identical at both targets (85.9 MB each). cmp.py (base klc against this one, the repo and the
  guide): 0 newly refused, 0 IR differences; the diagnostics that differ are the 12 programs that
  print "klc's built-in libraries are: ..." (now with `fs` and `child`); run output differs 11 (the
  usual).
- `fixedpoint.sh --quick --dumps`: holds at the final code.
- `klk test` against `klc test` on tests/klctest (6 option sets each, x86_64-linux and bare metal):
  identical but for `--checked` (klk refuses it until SH6c) and `klk:` for `klc:` in one
  linker message; background children and timeouts included.
- nochange (base klc against this one): the only differences are the library-list note and files that
  use the new modules (klk/main.kl, lib/fs.kl, lib/child.kl, the two new fail programs), which the
  base klc can't read. names.rs's line numbers (the dumps cite diagnostic sites) are kept: the new
  code is at the end of the file, edits in place keep the line count.
- Library tests: fs 11, child 17 at x86_64-linux, plain and `--checked`; both built for
  klausscpu-linux. **Pending for the supervisor:** the board run of the two files.
- Final results: cmp.py 3,177 programs, 18,534 builds, 0 refused, 0 IR differences. sh6.py `test` (1,115
  jobs, `--twice`): 0 differ, reports identical. nochange (80,400 jobs): 152 differ, all the library-list
  note or a file using `fs`/`child`. nosh5 and the `--sh5` cache (every 10th, 4,321 jobs): 5 differ, all
  programs whose diagnostics list the libraries or that use the new modules.
- `cargo test --release`: unit tests 405 passed, 1 failed; suite 16,131 passed, 1 failed. The two
  failures are SH6a0's, not this step's: tests/fmt/5f31e2668444151e.kl has syntax errors (`# fn main() {}`)
  and many tests/fmt/*.kl inputs aren't formatted, which `repository_formats_idempotently` and the
  suite's "every .kl file is formatted" check reach. (The first run also caught two undocumented
  `child` constants, fixed in the second commit.) Left for SH6a0's review to settle.

### 62.5 Review fix-up

The built review (~/.cache/kl-sh6a-review/review.md: one MAJOR, three MINOR, six NITs), fixed in place:
- **M1** (`env` changes): lib/child.kl keeps one change per name in `Command.envs`, the last one
  made (`without_env` drops the earlier change of the name), so `.env(K,a).env(K,b)` gives `b` and
  `.env(K,a).env_remove(K)` unsets K, as Rust's `Command`. klrt.c is unchanged there. New test
  `environment_as_getenv_sees_it` reads the variables with `printenv` and `env` (which see what
  `getenv` sees), not only through `sh`; `env` after `env_clear` shows the whole environment, so
  one entry per name is checked directly.
- **m1** (pid range): `kl_os_kill` refuses 0, -1 and any pid outside `[INT_MIN+1, INT_MAX]`
  before the cast; `kl_os_wait` and `kl_os_try_wait` refuse a pid that isn't a positive `pid_t`
  (EINVAL). `kl_os_wait` is SH0's, so it is the one existing helper that changed; `process` only
  passes its own children's pids. Tested in `kill_errors` (2^32, 2^32-1, their negatives, ±2^31,
  0, -1, -5).
- **m2** (`kill` after a reap): `Child` keeps `status: Option<process.ExitStatus>`; `wait`,
  `try_wait` and `kill` take `var self` (as Rust's take `&mut self`); once the status is known
  `wait`/`try_wait` give it again and `kill` sends nothing and is `Ok`, as Rust's `Child`. The free
  functions `child.wait(pid)` etc. are unchanged (a second wait is ECHILD). Callers write
  `var c = ...spawn()`: klk/testrun.kl and child_tests.kl changed so.
- **m3**: `env_clear` drops the earlier `env`/`env_remove` changes, as Rust's (it was cheap).
- **n2**: `io_text` of errno 0 is `Success (os error 0)`; p/errs.kl now matches Rust's p/errs.rs
  output line for line. **n4**: the refusal of a runtime name names the family module the
  program `use`s itself (`child`, not the `process` it loads): `family_shown` in names.rs (at the
  end of the file, so the diagnostic line numbers stay) and klk/collect.kl; suite.rs checks it.
  **n6**: `kl_os_poll` treats any negative timeout as -1.
- **Not done:** n1 (`pump` has no time bound: the limit is enforced in practice, as measured) and
  n3 (`pipe_to`/`pipe_from` up to 1023 can fail with EINVAL under a soft `RLIMIT_NOFILE` of 1024:
  that is the error it gives). n5 (`ignore_sigpipe` in `run_limited`) is kept: klc, being Rust,
  ignores SIGPIPE too, so `klk test | head` behaves as `klc test | head`.
- **Gate** (lighter checking, §60.2): fs 11/11 and child 18/18 at x86_64-linux, plain and
  `--checked` (and by the new klk1); the review's probes (copies with `var` for a `Child`)
  behave as Rust: p/env_dup gives `b`, `[unset]` and an empty environment, p/kill_trunc refuses
  2^32 (22), p/errs identical to Rust's output, p/leak 4 fds before and after, p/bg identical
  between klk and klc, `use child;` + `export fn rename` names `child` in klc and klk.
  `cargo test --release`: unit 405 passed, 1 failed; suite 16,131 passed, 1 failed: the same two
  SH6a0 failures (tests/fmt) as §62.4, nothing else. `fixedpoint.sh --quick --dumps`: holds.
  `--emit-ll` of the base's klk/main.kl (85f1c65) by the base klc and by this one: identical at
  both targets (85,944,231 and 85,944,756 bytes). klk/libpin.kl regenerated (current).

## 64. SH6d: klc's doc tools in Kl (2026-12-17)

SH6's fourth step (design §4's SH6d row, §3.1; §60.2's lighter checking). Branch `sh6d` from sh6a0,
sh6a and main 905286d, with main's SH6a0 review fix-up (c0d667e, §61.5) merged in. **No language
change.** Ports of markdown.rs, doc_builtins.rs (generated once), doc.rs, doc_html.rs and
`test --doc`.

### 64.1 The files

| file | from | lines |
|---|---|---|
| klk/markdown.kl | markdown.rs (renderer, highlighter, code blocks) | 1,784 |
| klk/docb.kl, klk/dochtml_data.kl, klk/tools/gen_docb.py, docb_head.kl | doc_builtins.rs (generated by gen_docb.py from the Rust text) | 456 + 10 |
| klk/doc.kl | doc.rs (collect, build, signatures, notes) | ~3,060 |
| klk/docmain.kl | doc.rs `main` (options, files written, `--markdown`, `--fragment`) | 164 |
| klk/docfs.kl | `create_dir_all` (no library function for it) | 33 |
| klk/dochtml.kl | doc_html.rs (site, fragment) | 1,137 |
| klk/doctest.kl | `test --doc` (example extraction, build by exec of `klc build`, run) | 1,054 |
| klk/tools.kl | the minimal `klc-tools`: `doc` and `test --doc` | 29 |

About 7,900 Kl lines. The design's 9,300 estimate was for more of the Rust (the checker-facing parts
are klk's own modules).

### 64.2 How the checker's knowledge reaches doc.kl

doc.rs asks the checker three things; each is a second, fresh load of the program under
`jlib.ALL` (klc's `with_all`: every library loaded whatever the program names):

- **"Automatic" traits and trait `dyn` notes**: `collect.collect`'s `Names`, then `satisfies`,
  `user_impl_of`, `struct_instance` on `i64` arguments, `dynobj.trait_refusal/unbound/all_traits`.
  A type with an error in its declaration gets none (the collect's errors).
- **Closure notes** (J's call-only and result-only parameters, V-a's view parameters, LT1+'s store
  effect): only when the program has an `Fn` bound or a lifetime struct (doc.rs's gate), a full
  check: collect, `check.check`, `callonly.analyse`, `viewparams.check_views`, and for the store
  effect `pipeline.flowing_of` (bridge, R9 and F8 walks, `ownstage.run_checked`, the flowing set).
  Nothing on an error or a pending function.
- **`force_view_verdicts`** is a field, `names.CheckOptions.force_views`, read in
  `viewparams.check_views`' `needed`.

### 64.3 Changes to existing klk files (and the IR)

`names.kl` (field), `viewparams.kl` (one condition), `jlib.kl` (`ALL`), `modules.kl`
(`LIBRARY_NAMES` pub), `check.kl` (`clear_pre`: the length hook keeps the first collect's checker data
in a global, which a second program's check must not take), `pipeline.kl` (`flowing_of`), `main.kl`
(the field's value). **klk/main.kl's IR is not identical to the base** (the gate's text can't hold
once these exist): the new `flowing_of` function, the field, and the closure names that carry source
line numbers in names.kl. Both x86_64-linux and klausscpu-linux grow by about 17 KB (0.02%).
`fixedpoint.sh --quick --dumps` holds: klk's IR equals klc's at both targets.

### 64.4 Decisions (Claude's, for Graham to review)

1. **klk/tools.kl is the minimal `klc-tools`**: `doc` and `test --doc` by name. The exec from `klc`
   (design 3.1) is SH6b's; nothing in main.kl dispatches yet.
2. ~~**`test --doc` builds examples by exec of `klc build`**~~ Reversed by the supervisor in the
   review fix-up (64.6): examples are built in memory through klk's pipeline, as klc does.
3. ~~**`--lib` reads no disk module** in klc; accepted that klk's does~~ Fixed in 64.6
   (`modules.Env.no_disk`).
4. **A second load for each checker question** (about 2x the front end's time for doc); doc is not a
   hot path (§60.2).
5. `klk/tools/gen_docb.py` generates docb.kl from doc_builtins.rs once; it is checked in with the
   output.

### 64.5 Gates

All on the merged tree (main c0d667e), klc built from the branch, run under ~/.cache/kl-heavy.sh and the
oracle lock; the harness is sh6.py of main's §61.5 (sessions regenerated first).

| gate | result |
|---|---|
| `sh6.py md` (whole corpus) | 3,168 jobs, 0 differ, 0 harness failures |
| `sh6.py doc` (whole corpus; 277 s) | 3,352 jobs, 0 differ, 0 harness failures |
| `sh6.py doctest` (whole corpus) | 8 jobs, 0 differ, 0 harness failures |
| `fixedpoint.sh --quick --dumps` | holds (s2 = klc's IR at both targets; dumps B, C, D identical) |
| `stages.py build --every 16` | 327 programs x targets, IR byte-identical 223, differ 0, klk refused 0 (WRONG), failed 0 |
| `cargo test --release` | suite 16,137 passed, 0 failed; unit tests 407 passed, 1 failed |

The one unit failure is `kf9_tests::long_matches_are_quick` (tuples 3.03 s against the limit): a timing
test of the Rust checker, which this step does not touch (no src/ change); it failed again alone while two
other sessions' cargo jobs were running. To be rerun on a quiet machine.

One bug the first full `doc` run found: three programs (loop_value_types) panicked because `len_hook`'s
global `PRE` held the first collect's checker data (fixed: `check.clear_pre`, 64.3). The first whole-corpus
run of `doc` was with the pre-fix-up harness; the gate above is the rerun.

### 64.6 Review fix-up (2026-12-17; review ~/.cache/kl-sh6d-review/review.md: 1 BLOCKER, 3 MAJOR, 5 MINOR, 2 NIT)

main (7ea8795, SH6a's fix-up) merged first (0887a0a; SELF_HOSTING_PLAN.md only: every section kept,
§61.5 where main has it, before §62); klc rebuilt. The fix-up is 595bafb.

| # | status | what changed |
|---|---|---|
| 1 BLOCKER, 4 MAJOR | fixed (the supervisor's decision; reverses 64.4.2) | `test --doc` builds each example **in memory** through klk's pipeline, as klc's `build_program` with `text`: `pipeline.build_text` gives the example's text to `compile_link`, which is `run_cmd`'s build after the options (front end, checks, own and borrow, mono, lowering, the same clang invocation as `klk build`), now shared by `klk build`, `klk test` and klc-tools; its messages go to a `Sink` (stderr as they come for klk, kept for a doc test: klc's `Err` text; warnings of an example that builds go to stderr, as klc's). The example's path is `HOME/doctest_K.kl` (its `use` finds the file's modules) but nothing is read or written there; the executable, clang's files and the spill file are in the private temporary directory. The libraries are the doc side's (`$KLK_LIB`, else `lib`; `KLK_PINNED` as klk's). `$KLC_BIN` and the exec are gone. A pend (exit 3) is `FAIL NAME (not judged: a part klk can't build yet pends)` with klk's pend lines, and the run exits 3 when every failure is a pend. `--checked`: klk's checked build is SH6c's (branch sh6c), so `test --doc --checked` is refused (`klc-tools test --doc: --checked isn't built yet (klk's checked build is SH6c's)`, exit 2) after klc's usage checks; **to do when SH6c merges**: pass `checked` to `build_text` and add a `--checked` job to the doctest form. Before each build `check.clear_pre()`; the other module-level `var`s were audited (§64's review, question 2: `GQUIET` is set before it is read in every build, `drops.PENDED` is never read, `mono.MADE` counts only under `--keep-going`'s cap). klc-tools now holds the back end too |
| 2 MAJOR | fixed | `pipeline.flowing_of` runs what klc's `check` runs after `mixed`, to hook D: `linux_library_uses`, the expansion, `recursive_views`, `contexts`, the bridge, R9's and F8's walks, own.rs's run and the borrow check, and mono with its rules (`run_handled`), and gives `None` on any error or pend; `closure_notes` then stores no note (the ones built before are dropped), as klc's `let Some(prog) = prog else { return out }`. The reviewer's 1,635 programs (tests/fail, klctest, libtests, checked, lib/*.kl, site and fragment, his docrun.py): 0 differ (were 12) |
| 3 MAJOR | fixed | klk/tools.kl runs on klc's stack with `parser.set_height` exactly as main.kl (thread, `height_for`; without a thread the soft limit raised and, unlike klk, not given back: the examples inherit it). `doc` and `test --doc` of 8,000- and 16,000-term sums, and an example holding an 8,000-term sum, as klc |
| 5 MINOR | fixed | the example's file is numbered among the chosen (`ci`) |
| 6 MINOR | fixed | `modules.Env.no_disk` (klc's `read = none`), set under `--lib` by doc.kl's load: a `use` there finds only the libraries (`read_disk` gives `Missing`) |
| 7 MINOR | fixed | the run's output through `dump.lossy` (each of stdout and stderr, as `from_utf8_lossy`), the "no output" test by Unicode white space (`markdown.ws_at`), signal names 16 to 31 as Rust's `signal_string`, `lines` keeps a final lone `\r` (also the leak line and the `panic at` search) |
| 8 MINOR | fixed | `docfs.create_dir_all` as Rust's `DirBuilder::create_dir_all` (the whole path first, the parent only on ENOENT, "failed to create whole tree" without one); `docfs.parent` is Rust's `Path::parent` (used by doctest.kl too: NIT 11's `a//m.kl`) |
| 9 MINOR | fixed | tests/doc/outcomes: outcomes.kl (pass, compile error, warnings with pass and with failure, panic, exit status, invalid UTF-8, a lone `\r`, Unicode-blank output, SIGXCPU, SIGSYS, SIGABRT, a leak, `no_run`, `ignore`, `fragment`, `rust`, `should_panic`, `kl,should_panic`, `compile_fail`, `norun`, `targets=`, hoisting, a whole program, an example using helper.kl beside it), spins.kl (a time-out), doctest_0.kl (the input named as the first example). The doctest form: each job in its own copy of its directory (jobs run in parallel without sharing a file), both sides at the same path, the tree compared, and each side's tree must be the one made (no file created, changed or deleted); jobs added: `--leak-check`, `--mmio mock`, filters choosing failing examples, `doctest_0.kl` itself and with `--filter two`, stray `doctest_1.kl` and a `doctest_2.kl` symlink beside the input, `--lib` with `collections.kl` and `fs.kl` in the current directory, the deep example. Checked to catch the old exec-based klc-tools (16 of 21 jobs differ). The doc form: `gen_docb.py --check` as a job; tests/fail (each program, fragment); 8,000/16,000-term sums; `--lib` with a broken `collections.kl` here; `-o /dev/null/x` and `-o FILE/y`; cases run in parallel, each in its own directory |
| 10 NIT | fixed | markdown.kl `split_lines` keeps a final lone `\r` (the reviewer's mdfuzz case 2512 now identical) |
| 11 NITs | fixed / noted | `--timeout` takes any finite positive number (`t - t == 0.0`); klc itself panics in `Duration::from_secs_f64` past ~1.8e19 s when an example runs, which klk doesn't copy. `flowing_of` restores `GQUIET`. The klk/zz_*.kl scratch files deleted. klk/doc.kl's trailing blank line formatted away. The merge as above |

Not done: nothing of the review is left open but `--checked` (SH6c, above).

**Gates** (merged tree, klc rebuilt after the merge, klc-tools and klk built from 595bafb by it;
`KLK_LIB=lib`; under ~/.cache/kl-heavy.sh, the forms under the oracle lock with `--tmp
~/.cache/kl-sh6d-fix/run`):

| gate | result |
|---|---|
| `sh6.py md` (whole corpus) | 3,170 jobs, 0 differ, 0 harness failures |
| `sh6.py doc` (whole corpus, with tests/fail, the long sums and `gen_docb.py --check`; 134 s) | 4,958 jobs, 0 differ, 0 harness failures |
| `sh6.py doctest` (whole corpus, with tests/doc/outcomes and the tree checks) | 21 jobs, 0 differ, 0 harness failures |
| the reviewer's reproductions | dt1, dt2 (m, n, w), deep (8,000 and 16,000 terms, doc and `test --doc`), hm (the six hashmap_* and two more), libcwd (`doc --lib`, `test --doc --lib`, also with a broken collections.kl), crlf, mdfuzz 2512, `-o /dev/null/x` and `-o FILE/y`: identical to klc; his docrun.py over doclist1b (1,635 programs, site and fragment): 0 differ (were 12) |
| `fixedpoint.sh --quick --dumps` | holds (s2 = klc's IR at both targets; dumps B, C, D identical; peak 112.5/113.7 MB, ceiling 118 MiB) |
| `stages.py build --every 16` | 327 programs x targets, IR byte-identical 223, differ 0, klk refused 0 (WRONG), failed 0 |
| `cargo test --release` | unit tests 408 passed, 0 failed (`kf9_tests::long_matches_are_quick` passed); suite 16,137 passed, 0 failed |

A stray process seen during the gates, not this step's: `/tmp/klc-2252816-0-900960/doc0`, a doc-test
example orphaned at 02:03 (before this fix-up began; parent gone, 100% CPU). klc's `run_limited`
spawns the example before `Duration::from_secs_f64(limit)`, so `klc test --doc --timeout 1e305` panics
with the example running and never kills it (a klc bug, KF candidate; klk's `run_limited` doesn't
panic there). Left running for whoever started it.

## 65. SH6c: the compiler's extras in klk (-g, --checked, run, KLC_HOST, gen-board, klc's command line) (2026-12-17)

SH6's third step (§4's SH6c row of SH6's design, ~/.cache/kl-sh6-tmp/sh6-design.md; m1 "CLI parity").
Branch `sh6c` from 8a113f9 (main c0d667e plus sh6a), main 7ea8795 merged (SH6a's review fix-up).
**No language change; klk's own IR without the new flags is unchanged.** About 3,050 Kl lines
(3,258 added, 205 removed in klk/*.kl; the design said 3,100).

### 65.1 What was ported

- **klk/debuginfo.kl** (new, 681 lines): debuginfo.rs whole. Nodes are numbered in klc's call order;
  types are keyed by klk's interned type id, files by source index, locations by `line:col:scope`.
- **lower.kl's `-g`:** a function's subprogram (instances by their shown name, handlers by their
  linkage), parameters' and locals' `#dbg_declare`, lexical blocks for blocks, arms and `for` loops,
  locations set per statement and per expression, globals' and vtables' variables, the `every`
  dispatcher's and C `main`'s and export wrappers' artificial subprograms, and the helpers'
  `what<T>` subprograms (cmp and drop). klk appends its IR line by line, so `, !dbg !N` isn't written
  with each line as klc's `emit` does: `line()` records a tag (the line's offset and the location
  node) while a location is set, and the function's text gets the suffixes when it is finished
  (`body_text`; `insert_body` shifts the tags past an insertion). The expression's location is set in
  an outlined function (`expr_dbg`, through `self.o`) so that `expr`'s frame doesn't grow (KF9's
  stack depth).
- **lower.kl's `--checked`:** live flags (AD31) and the zero report, `kl_dropping`, `kl_free_at`,
  `%kl.sp`, `check`/`check_ty`/`check_header` at klc's sites (derefs, elements, `for`, take, swap,
  append, reserve, atomics, dyn calls, panics, printing), aggregate parameters copied, the helpers'
  `ptr %loc` parameter and their checks, `#2`, CHECKED_DECLS and CHECK_FN.
- **`klk run`** (main.rs `run_program`), **`KLC_HOST`** (target.rs `host`; any other value refuses
  every command, as klc), and **klc's command line for build, run and test**: the arguments read as
  main.rs reads them, its messages in its order, klc's usage (a usage error ends with the usage and a
  blank line, `eprintln!`'s). Rust's texts for an io error (`... (os error N)`) and an exit status
  (`signal: 9 (SIGKILL)`) where klk's build gave the C library's message alone.
- **klk/genboard.kl** (new, 1,164 lines) and **klk/tools.kl** (new, 12 lines, `klc-tools
  gen-board ARGS`): gen_board.rs whole. The generated board.kl is checked by klk's front end and
  checker on a copy of the library with board.kl replaced (klc compiles it through the driver with
  its library overridden).
- **Stack and height under `ulimit -v`:** nothing left. KF9 (§63.1, §63.9) put klk on klc's thread
  with klc's sizes (`stack_wanted`, THREAD_COST) and the parser on klc's `height_for`. Checked again:
  `1 + 1 + ...` at 1,717/1,718/5,020/5,021 terms under `ulimit -v` 200,000 and 400,000 KB, klk's and
  klc's outputs and exits are the same (the limits 1,640 and 4,866 levels on this machine); stages.py's
  `kf9_limits` holds.

### 65.2 Decisions

1. **The usage is klc's** (main.rs `USAGE`, its words, named klk until the switch). klk's own hidden
   commands and options (check, the dumps, stage, --libdir, --pinned, --keep-going, --spill-dir,
   --dump-at) move to `klk --help-klk` (KF9 had listed them in `klk --help`); stages.py's KF9 usage
   check now expects klc's command list.
2. **klk keeps its name** in its messages until the switch (SH6h, the design's m1 "the four
   fail-baseline lines naming klk fixed by h"). Under `--kind klk`, sh6.py reads klk's name as klc's:
   the buildg form at the start of a stderr line (`named`), the cli form wherever it is a word of the
   output (`named_all`: the usage names it throughout), as stages.py did since KF9.
3. **The cli form under `--kind klk`** runs the compiler's cases: build, run, test, the top level and
   the environment's (231 of 280). fmt, doc, gen-board, lsp and `test --doc` are klc-tools' (SH6b,
   SH6d; the cli form for the tools is SH6h's).
4. **`test --doc`**: klk reads its usage errors as klc does, then says it is klc-tools' (SH6d's exec).
5. **sh6.py sets KLK_LIB** (the repository's lib/) under `--kind klk` when it isn't set: the forms
   run klk in temporary directories, where its default `lib` isn't.
6. **stages.py build --flag -g|--checked** (new): each job with the flag too (`--checked` at the
   hosted targets, not --lib, as the buildg form).
7. gen-board is in klc-tools (design §3.1), so klk/tools.kl is created here with gen-board alone. sh6d
   creates it too: the merge unions the two dispatchers (`genboard.run`, not `main`: klc refuses a `fn
   main` in a module).

### 65.3 Gates

All with klk built by this branch's release klc from the final source (6bf2a70's klk/*.kl), KLK_LIB
the repository's lib/.

| gate | result |
|---|---|
| sh6.py buildg, full (`-g` at three targets, `--checked` at two, lldb on tests/debug) | 11,095 jobs, 0 differ (the first full run: 1, tests/fail/lib_baremetal.kl's message naming klk mid-line; `named` now reads every word `klk` of stderr) |
| sh6.py cli, full under `--kind klk` | 231 jobs, 0 differ |
| sh6.py gen-board, full | 209 jobs, 0 differ |
| stages.py build `--every 16` | 223 identical, 0 differ; `--flag=--checked` 148 identical, `--flag=-g` 223 identical, 0 differ; KF9's limits and usage checks hold |
| `--emit-ll` of klk/main.kl by the base klk (8a113f9) and by this one | identical at x86_64-linux (87,805,932 bytes) and klausscpu-linux (87,806,585) |
| fixedpoint.sh `--quick --dumps` | holds; peaks 114,808 / 114,216 KiB (ceiling 120,832); dumps B, C, D identical |
| `cargo test --release` | 408 passed, 0 failed (the suite among them) |

### 65.4 Pending for the supervisor

- The board: nothing of SH6c's runs there yet (the brief: no board run). A board klk built from this
  branch, and `klk run`/`-g`/`--checked` on the board, are left.
- The merge with sh6d: klk/tools.kl (both create it) and pipeline.kl's `test --doc` line.
- The merge with sh6b (§65.5, NIT 6): put klc's usage lines for fmt, doc, gen-board and lsp back in
  pipeline.kl's USAGE, and delete sh6.py's `unlisted`/TOOL_USAGE.

### 65.5 Review fix-up (2026-12-17)

The built review (~/.cache/kl-sh6c-review/review.md, head e5d0e41) found one MAJOR, four MINORs and
five NITs. Fixed in d447607 (klk) and 0dc5ce3 (the gates):

- **MAJOR 1, `klk test --checked` didn't judge leaks.** pipeline.kl's `TestOpts` takes `leaks:
  leak_check || checked_build` (testrun.rs:98). Bare metal reads the same field, so it is fixed too.
  `klc test checked.kl --checked --filter leaks --exact` (a run whose only fault is a leak) gives
  `0 passed, 1 failed`, exit 1, under both compilers at both targets. The gate: sh6.py's test form
  now runs `test --checked` on each tests/klctest file at both targets, `test --leak-check` at this
  machine's, and, for checked.kl (the file with `test fn leaks`), `--checked` and `--leak-check`
  with `--filter leaks --exact` at both targets. No new file: checked.kl filtered to `leaks` is the
  leak-only test, and a new tests/klctest file would move the corpus and suite.rs.
- **MINOR 2, gate coverage.**
  - buildg compares the test builds' IR: each `--test` job at x86_64-linux with `-g` and with
    `--checked`, the IR caught from `test` by a stand-in clang (`test_ir`, KLC_CLANG, as stages.py's
    lower form catches it). `test` refuses klausscpu-linux, and bare metal finds its clang by
    directory, so those targets are left out.
  - `stages.py build` does the same for its `--test` jobs at x86_64-linux, with and without
    `--flag`. The jobs at the other targets are still counted "not klk build's".
  - The test form applies `named` (stderr's word `klk` read as `klc`), so `sh6.py test --kind klk`
    compares klk's `run` and `test`. The review's 24 name-only differences are gone.
  - buildg builds every 16th hosted, non-`--lib` job with `-g --checked` too (GC_EVERY).
  - `--checked` at klausscpu-none and with `--lib` stays out of buildg (1,181 + 15 jobs, compared
    once by the review, 0 differ). It isn't cheap.
- **MINOR 3, `-g`'s non-UTF-8 directory.** debuginfo.kl's `Di.new` and `file` read the directory
  and the file name through `dump.lossy`, giving klc's `display()` (each invalid sequence U+FFFD). In
  a directory `bad\xff\xfename`, both compilers write `bad\EF\BF\BD\EF\BF\BDname`.
- **MINOR 9, an unreadable source.** klk says `klk: can't read X: stream did not contain valid UTF-8`,
  without `error: `, which is klc's message under sh6.py's naming. `klk check` has the same message.
  sh5.py's verdict form reads only its exit status, which stays 1.
- **NIT 4.** A non-UTF-8 KLC_HOST is shown through `dump.lossy`, as klc's `to_string_lossy`. Both
  print the same bytes.
- **NIT 6.** klk's usage leaves out klc's lines for fmt, doc, gen-board and lsp (the four synopsis
  lines and their descriptions) until klk runs them. This is the smaller change: SH6b already has
  the dispatch to klc-tools (branch sh6b, main.kl `is_tool`/`run_tools`), and building it here
  would build it twice. In the cli form under `--kind klk`, `unlisted` drops those lines from
  klc's usage before comparing (TOOL_USAGE). **At the sh6b merge, put klc's lines back in USAGE
  and delete `unlisted`/TOOL_USAGE.** `klk fmt` still says ``unknown command `fmt` `` until then.
- Skipped:
  - NIT 5 (drop_plan restores the location where klc's early return doesn't): believed
    unreachable, recorded by the review.
  - NIT 7 (`--timeout` above 1e300): predates SH6c, an absurd value; left for SH6h's cleanup.
  - NIT 8 (klc-tools gen-board needs `lib/` and the runtime outside the repository): expected
    until the libraries are embedded.

Gates (klk built from d447607 by the branch's release klc, KLK_LIB the repository's lib/):

| gate | result |
|---|---|
| sh6.py buildg, full, `--kind klk` | 11,456 jobs, 0 differ (11,095 before: +64 test builds, +297 `-g --checked`) |
| sh6.py cli, full, `--kind klk` | 231 jobs, 0 differ |
| sh6.py test, full, `--kind klk` | 1,148 jobs, 0 differ (2 with leak counts masked, as before) |
| the same test form, review's klk (e5d0e41), klctest jobs | 4 differ, all checked.kl's `leaks` under `--checked`: the gate sees MAJOR 1 |
| stages.py build `--every 16` | 225 identical (2 of them test builds), 0 differ; `--flag=--checked` 149 identical (1 test without IR on both sides), 0 differ; `--flag=-g` 225 identical, 0 differ; KF9's limits and usage hold |
| fixedpoint.sh `--quick --dumps` | holds; peaks 114,504 / 114,908 KiB (ceiling 120,832); dumps B, C, D identical |
| `cargo test --release` | 408 passed, 0 failed; the suite 16,137 passed, 0 failed |

**Main merged (3f5b1fc, main 6110688: SH6d).** Conflicts in pipeline.kl (`front`: SH6d's in-memory
text with SH6c's `klk: can't read` message), klk/tools.kl and this file (§64 and §65 both kept).
- `compile_link` (SH6d's shared build) takes `run`, `checked_build` and `debug`.
- `pipeline.build_text` takes `checked`, so `klc-tools test --doc --checked` builds each example
  checked, as klc does (§64.6's pending item). doctest.kl's refusal is gone. sh6.py's doctest form
  has `--checked` jobs on outcomes.kl and the sample.
- klk/tools.kl dispatches doc, `test --doc` and gen-board, on klc's stack.
- genboard.kl fills SH6d's new fields (`modules.Env.no_disk`, `CheckOptions.force_views`, both false).
- SH6b's USAGE restore (§65.4) is left to its merge.

Gates on the merged tree (klk and klc-tools built from 3f5b1fc by the release klc; no src/ change
from main; KLK_LIB the repository's lib/):

| gate | result |
|---|---|
| sh6.py buildg / cli / test, `--kind klk`, whole corpus | 11,456 / 231 / 1,148 jobs, 0 differ |
| sh6.py md / doc / doctest (klc-tools), whole corpus | 3,170 / 4,958 / 23 jobs, 0 differ (doctest: 21 + the 2 `--checked`) |
| sh6.py gen-board (klc-tools) | 209 jobs, 0 differ |
| stages.py build `--every 16` | 225 identical, 0 differ; `--flag=--checked` 149 identical, 0 differ; KF9's checks hold |
| fixedpoint.sh `--quick --dumps` | holds; peaks 113,076 / 114,828 KiB; dumps B, C, D identical |
| `cargo test --release` | 408 passed, 0 failed; the suite 16,137 passed, 0 failed |

## 66. SH6b: `klc fmt` in Kl, the parser's roles, unicode.kl and `klc-tools` (2026-12-17)

SH6's step b (design ~/.cache/kl-sh6-tmp/sh6-design.md, Revision 1: §3.1, §3.3 and §4's SH6b row;
§60.2's lighter checking). Branch `sh6b` from main 7ea8795. Built by Opus.

### 66.1 As built

- **The parser's roles** (parser.kl): klc's `Role` (17 kinds, and `role_name`, its `{:?}`), a
  `roles` field, `mark`, and `parse_with_roles(tokens, diags, table, tree, *roles)`. The 24
  `mark` sites of parser.rs, the register loop after `reg_decl` (now `let rr = reg_decl(); ...
  rr?`, as klc), and `qualified`'s test of the role already given (`role_here`). `parse` keeps
  no roles (`roles` stays empty, so `mark` does nothing): the compiler's parse is unchanged.
  `klk dump-ast --roles FILE` prints klc's lines (dump.kl `roles`).
- **klfmt.kl** (fmt.rs; `fmt` is a library's name, so the module is klfmt): the pieces, the
  layout (derive, `where`, tight braces, `join_braces`, `indents`, `brace_level`), the spacing
  (`tok_space`, `joinable`, the alignment of trailing comments and registers), `emit`, the safety
  net (`check`, with `{:?}` of the differing items through dump.kl), `same_tokens`, the diffs
  (Myers, `hunks`, `range_hunks`, `unified_diff`: the server's range formatting needs the middle
  two in SH6f) and the command (`--check`, `--diff`, `--stdin`, in place: the walk, `write_back`
  through the link's target, in place for a file with other hard links, otherwise
  `write_atomically`: `O_EXCL` 0600, `fchmod`, `fchown`, `fsync`, `rename`). `std::fs::metadata`
  is `process.canonicalize` then `fs.lstat` (the canonical path has no links); errors print
  through `fs.io_text`. `format_with` keeps klc's `crlf` flag for the server.
- **klc-tools** (klk/tools.kl): `fmt` now (SH6d's `doc` and `test --doc` join it at the merge);
  it ignores SIGPIPE as Rust's runtime does for klc.
- **The dispatch** (main.kl `is_tool`, `run_tools`): `klc fmt|doc|lsp|gen-board` and `klc test`
  with `--doc` (before any `--`) run `klc-tools` beside klk's executable (`fs.exe_path`) with
  the same arguments and standard streams, and exit with its status (128 + a signal).
- **unicode.kl**, generated by klk/tools/unicode_tables.rs from rustc 1.99.1's tables:
  `is_whitespace`, `is_control`, `is_alphanumeric`, `ws_at`, `trim`/`trim_start`/`trim_end`,
  `push_lower` (`char::to_lowercase`, İ's two chars too) and `to_lowercase` (`str::to_lowercase`
  with its final-sigma rule: Cased and Case_Ignorable read off Rust's behaviour, since Rust
  doesn't expose them), `char_at`, `push_char`. fmt itself needs none of it (columns count the
  bytes that aren't UTF-8 continuation bytes); markdown, lsp and gen-board's sites will. Checked
  against Rust on all 1,112,064 scalar values (each predicate, the char's lowercase, a sigma
  after and before it, `trim`): identical. Its generated test runs in `klc test klk/tools.kl`.
- **sh6.py**: `props --parts` (default all; SH6b judges `fmt` alone).

**Size:** 2,780 lines of Kl added (klfmt.kl 1,851, unicode.kl 656 of which 314 are generated
tables, parser.kl +157, main.kl +75, tools.kl 32, dump.kl +19), 2,046 of them hand-written code
(no comments, blank lines or tables): klfmt.kl 1,542, parser.kl +110, main.kl +66 (the dispatch
50, `--roles` 16), dump.kl 16, tools.kl 23, unicode.kl's code and test 289. Plus
unicode_tables.rs (364 Rust lines). **The ratio:** the port proper, fmt.rs (1,053 code lines) and
the roles (~75 lines of parser.rs and dump.rs), became ~1,700 Kl code lines: **~1.5 Kl lines per
Rust code line**, against SH5's 2.1 that sized SH6 (design §4). At 1.5 the rest of SH6 (c–i,
32,700 at 2.1) would be ~23,500; fmt is plain text processing, the checker hooks of e and the
server of f may sit nearer 2.1, so ~25,000–28,000 is the fairer range.

### 66.2 Gates (the final code; each whole-corpus form once)

| form (klc against klk's `klc`, which runs klc-tools) | jobs | differ | time |
|---|---|---|---|
| roles (repo, guide, every probe: `--probes 1`) | 40,686 | 0 | 354 s |
| SH1's oracle, `--forms ast,tokens` (the corpus, edge files, 14,241 mutants) | ast 23,022, tokens 8,781 | 0 | 1,143 s |
| fmt (every .kl file and tests/fmt, idempotence, the 34 fmt_cli scenarios, `--check`/`--diff`/in place on five trees) | 4,061 | 0 | 26 s |
| fmt-mut (3,000 seeded mutants: 1,024 formatted, 1,976 refused) | 3,000 | 0 | 9 s |
| props `--parts fmt` (idempotence and tokens kept, klk alone) | 3,387 | 0 | 60 s |

- **klk's own IR unchanged:** the base's klk/main.kl (7ea8795) through this branch's klk
  (`build --pinned --emit-ll`) and through klc: identical at both targets (86,311,109 and
  86,311,762 bytes). The branch's own klk/main.kl IR grows by 79 KB (86,390,338: the roles and the
  dispatch).
- **`fixedpoint.sh --quick --dumps`:** holds (s2 equals klc at both targets; dumps B, C, D
  identical); peak 113,104 / 113,532 KiB, under the 120,832 ceiling.
- **klc-tools in the build form:** `--emit-ll klk/tools.kl` by klc and by klk: identical at both
  targets (8.57 MB).
- **unicode.kl** against Rust on every scalar value: identical; `klc test klk/tools.kl`: 9 passed.
- `klc fmt --check klk/*.kl`: clean.
- `cargo test --release`: unit 408 passed, suite 16,137 passed, 0 failed (klc is unchanged; its
  fmt tests run over the repository, klk's new files included).

### 66.3 Decisions (Claude's, for Graham to review)

1. **A child, not `exec`:** klk's `klc fmt` spawns `klc-tools` with inherited streams and exits
   with its status. The library has no `exec`, and adding one would be a library change to land in
   both compilers; for every compared output the two are the same. The cost: one more process
   while a tool runs (the server's supervisor in SH6f sits under it), and two that must act as
   one (the review's m7; §66.4): **klc-tools dies with klk** (klk sets `KLC_TOOLS_PARENT` to its
   pid; klc-tools, on its main thread before anything else, removes the variable, sets
   `PR_SET_PDEATHSIG` to SIGKILL through `prctl`, and ends at once if its parent is no longer
   that pid; run directly it is tied to nothing), and **a child killed by a signal kills klk by
   the same signal** (its default action restored, then `raise`; exit 128 + N only if klk
   survives that), so a caller sees klc's death and core flag, not an exit status. Chosen over
   forwarding SIGTERM/SIGINT/SIGHUP from klk: a parent-death signal covers SIGKILL too and needs
   no handler in Kl; no klrt.c helper was needed (`prctl` is declared `extern` in tools.kl).
   SIGSTOP on klk alone still leaves the child running (klc would stop); not handled.
2. **No version check yet** (design §3.1: both programs `use version;`, klc-tools refusing a
   mismatch): it needs the generated digest module, which belongs with SH6h's libtext.kl and
   exe-relative layout. Until then klc-tools is found beside the executable, unchecked.
3. **The module is klfmt.kl**, not fmt.kl: `fmt` is one of klc's libraries, so `use fmt;` would be
   ambiguous.
4. **`parse` keeps no roles:** the role vector is made only by `parse_with_roles`, so the compiler's
   memory and IR for programs are unchanged (klc fills it always; only `qualified` reads it, and
   the parse is the same either way).
5. **`std::fs::metadata` is lstat, then canonicalize + lstat for a link:** `fs` has no `stat`
   that follows links (glibc's and musl's `struct stat` differ, so it would be a klrt.c
   addition); the canonical path has no links left, and the errors are the same errno. (Before the
   review's m2 it canonicalized every path, which fails past PATH_MAX where `stat` works; now only
   a link at the end of such a path is refused where klc's `stat` would follow it.)
6. **unicode.kl's final sigma** reads Cased and Case_Ignorable off `str::to_lowercase` itself (Rust
   exposes neither); a char that is both acts as case-ignorable in both places the rule looks, so
   the two derived tables reproduce Rust exactly (checked on every scalar value).
7. **sh6.py `props --parts`:** the fmt property alone until doc, the server and rename exist.
8. **tools.kl's shape follows SH6d's** (981304a: the same `main`, `rest`, `USAGE` and "not built
   yet"): whichever of sh6b and sh6d merges second adds the other's `use`s and branches.

### 66.4 The built review's fix-up (~/.cache/kl-sh6b-review/review.md: 1 MAJOR, 8 MINOR, 4 NIT)

Commits d68a5e0, 5a25586, 37c6b97, d6c58dc, 68925e4 (and this section).

- **M1 (fixed): `--check`/`--diff` wrote stdout once at the end**, so with stdout and stderr
  merged (a terminal, `2>&1`, CI) a syntax error's message came before names klc prints first.
  klfmt.kl `run` now writes each name and each diff as it is made, as klc's line-buffered
  `println!`/`print!` do. sh6.py's fmt form runs every fmt_cli scenario and every tree also with
  stderr in stdout's file (`run(merged=True)`), and a new `mixed` tree (files needing
  formatting around one with syntax errors, two non-UTF-8 names) judges the order; the old
  klc-tools fails it, the new one passes.
- **m1 (fixed, one difference recorded):** klc-tools' `startup` opens a closed fd 0, 1 or 2 on
  /dev/null, as Rust's runtime does: `<&-`, `>&-`, `2>&-` now match klc (8 scenarios). A failing
  stdout (EPIPE, ENOSPC) in `--check`, `--diff` or `--help` stops klc-tools at the same point klc
  stops, with exit 1 and nothing on stderr (klc's `--stdin` behaviour); klc panics there ("failed
  printing to stdout", exit 101). **KF candidate:** klc's fmt should report a failing stdout and
  exit 1 instead of panicking; the panic (thread id and all) isn't copied.
- **m2 (fixed):** `metadata` lstats first and canonicalizes only a symbolic link (decision 5
  updated): in a directory 4,864 bytes deep, `--check a.kl`, `--check .`, `--diff`, in place and
  a missing file all match klc (in place both say `can't write a.kl: File name too long`).
- **m3 (fixed, one difference recorded):** names are shown as Rust's `display()` shows them
  (`dump.lossy`: each maximal invalid sequence one U+FFFD), in `--check` lines, diff headers,
  syntax errors and every message; the temporary file's name too (klc's `to_string_lossy`).
  **KF candidate:** a non-UTF-8 argument makes klc panic in `std::env::args` (exit 101); klc-tools
  handles it (shown lossily).
- **m4 (fixed):** `is_tool` skips the value after `--filter`, `--timeout`, `-o`, `--target`,
  `--mmio` and `-l`, as klc's option loop does: `klc test t.kl --filter --doc` (and the five
  others) stays klk's ordinary `test`. **For the sh6d merge:** doctest.kl's `wants_doc` (klc-tools
  run directly) has the same gap; through klk, `is_tool` decides.
- **m5 (fixed in klc-tools; wider gap recorded):** klc-tools refuses an unknown `KLC_HOST` before
  any command with klc's message and usage (`KLC_USAGE`, main.rs's text; sh6d's doctest.kl holds
  the same text: one copy at the merge), the value shown lossily: bogus, empty, klausscpu-none,
  non-UTF-8 all match. klk's own commands (`build`, `test`, `check`) still read no `KLC_HOST`:
  that is SH6c's (the cli form), not fmt's.
- **m6 (fixed):** tools.kl's `main` runs `tools_main` through `stacklimit.run` with
  `parser.set_height`, in sh6d's shape (595bafb: the same `main`, `tools_thread`,
  `tools_main`; `startup()` is the one added line in `main`). 500-deep parens and blocks at
  `ulimit -s` 128, 512, 1024, the 512/513 limit at 256 KB and a 16,384 chain at 1 MB all match
  klc (klc-tools segfaulted below 1–2 MB before).
- **m7 (fixed; decision 1 updated):** klc-tools dies with klk (`KLC_TOOLS_PARENT`,
  `PR_SET_PDEATHSIG` SIGKILL), and a child's signal death is klk's (restore the default, `raise`).
  Checked: SIGTERM, SIGINT, SIGHUP, SIGQUIT and SIGKILL sent to klk or to its klc-tools give the
  status klc gives when sent that signal (-N), with no child left behind; klc-tools run directly
  outlives the shell that started it; a `KLC_TOOLS_PARENT` that isn't the parent ends it. Not
  copied: a SIGSEGV sent by `kill` leaves klc running (Rust's stack-overflow handler returns);
  klk dies of it.
- **m8 (fixed):**
  1. `klk/tools/build-tools.sh --out DIR` builds klk's `klc` and `klc-tools` from the tree and
     writes `DIR/BUILD-INFO` (commit, clean or not, klc's digest, the sources' digest:
     klk/*.kl, lib/*.kl, runtime/klrt.c). sh6.py refuses to judge `--new DIR/klc` when a
     `klc-tools` beside it has no BUILD-INFO or other sources (`--any-build` to override), and
     prints the BUILD-INFO it used.
  2. `klk/tools/unicode_check.sh` (with unicode_check.rs, the review's uni/ check): klk/unicode.kl
     against Rust on all 1,112,064 scalar values; rerun with unicode_tables.rs. Identical with
     rustc 1.99.1.
  3. `format_with(crlf = true)`, `uses_crlf` and `range_hunks` are now reached by klc's own unit
     tests, ported (klfmt.kl `crlf_output_for_the_language_server`,
     `range_hunks_take_the_range_lines`; `klc test klk/tools.kl`: 11 passed). Byte-identical
     forms over a corpus need the server's entry points: **SH6f's** (range formatting, CRLF
     documents).
  4. sh6.py `tree()` compares all mode bits (`0o7777`: setuid, setgid, sticky).
- **n3 (fixed):** `child.write_all` returns EIO on a write that takes nothing (as
  `os.File.write_all`), instead of looping; libpin.kl regenerated, klc rebuilt.
- **n1, n2, n4 (not fixed, as asked):** n1 (`not built yet` until SH6d/SH6f merge) goes with
  those merges; n2 (`run_tools` doesn't give back `stack0` before the spawn: only on the
  no-thread fallback, and for SH6d's doc tests) is for the sh6d merge, which runs examples under
  klc-tools; n4 (`fs.read_dir` failing a whole directory on a mid-`readdir` error) is
  theoretical and a library change.

**Gates (the fix-up's code, sources digest 8f57f2ed; klk's `klc` and `klc-tools` built by
build-tools.sh with the branch's rebuilt klc, BUILD-INFO checked by sh6.py; own `--tmp`,
the whole corpus once under the oracle lock):**

| form | jobs | differ | time |
|---|---|---|---|
| fmt (now with merged-stream scenarios and trees, and the `mixed` tree) | 4,118 | 0 | 33 s |
| fmt-mut | 3,000 | 0 | 9 s |
| roles `--probes 1` | 40,686 | 0 | 342 s |
| props `--parts fmt` | 3,387 | 0 | 51 s |

- The review's scenarios rerun against the new pair (~/.cache/kl-sh6b-fix/review: scen.py,
  targeted.py with the paths changed, and extra.py for m1, m2, m4, m5, m6, m7): targeted.py 111
  cases, 0 differ; scen.py 94 same, 3 differ, each a klc panic recorded above (EPIPE in `--check`
  and `--diff`, a non-UTF-8 argument); extra.py 0 unexpected (the known: klc's panic on
  /dev/full three times, klc living on after a kill-sent SIGSEGV twice).
- `fixedpoint.sh --quick --dumps`: holds (s2 equals klc at both targets; dumps B, C, D
  identical); peak 114,312 / 113,220 KiB, under the 120,832 ceiling.
- `klc test klk/tools.kl`: 11 passed. `klk/tools/unicode_check.sh`: identical. `klc fmt --check
  klk/*.kl lib/*.kl`: clean. `libpin.py --check`: current.
- `cargo test --release`: unit 408 passed, suite 16,137 passed, 0 failed.
- **Merged with main 6110688 (SH6d)** in fadd6fd: SELF_HOSTING_PLAN.md (every section kept,
  §64 before §66) and klk/tools.kl (both built it in the same `stacklimit` shape: the merge is
  SH6b's `startup`, KLC_HOST check and `fmt` with SH6d's `doc` and `test --doc`). klc's usage
  text has one copy, doctest.kl's `USAGE`, now `pub`; doctest.kl's `wants_doc` skips option
  values as `is_tool` does (m4); klk's usage says `doc` and `test --doc` run klc-tools. No Rust
  or library change came from main, so klc needed no rebuild; klk and klc-tools were rebuilt by
  build-tools.sh (sources ea49becf).
- **After the merge** (own `--tmp`, the oracle lock, `KLK_LIB=lib`): fmt 4,131 / 0 differ,
  fmt-mut 3,000 / 0, roles `--probes 1` 40,699 / 0, props `--parts fmt` 3,400 / 0, and SH6d's
  forms with this klc-tools: md 3,170 / 0, doc 4,958 / 0, doctest 21 / 0 (0 harness failures
  each); scen.py and targeted.py as above (94 same and the same 3 klc panics; 111 / 0);
  extra.py 0 unexpected; `klc test klk/tools.kl` 33 passed; `fixedpoint.sh --quick --dumps`
  holds (peak 112,836 / 114,276 KiB); `cargo test --release`: unit 408, suite 16,137 passed, 0
  failed.
- Left for SH6c's cli form: `klc test t.kl --timeout --doc` (and `-o`, `--mmio`, `-l`,
  `--target` with `--doc` as the value) is now klk's own `test`, as in klc, but klk's `test`
  words its usage errors as klk (`klk test: ...`), not klc.

**Main merged again (c0ba2fc, main b33c7dd: SH6b).** Conflicts in main.kl, pipeline.kl,
klk/tools.kl and this file (§64, §65 and §66 all kept, in that order).
- klk's USAGE is klc's again whole: doctest.kl's copy with `klc` read as `klk`. fmt, doc,
  gen-board and lsp run klc-tools through SH6b's `is_tool`/`run_tools`. sh6.py's
  `unlisted`/TOOL_USAGE are gone (§65.4's note done).
- main.kl checks KLC_HOST first (SH6c, for every command, as main.rs), then dispatches to klc-tools.
- klk/tools.kl has SH6b's startup, KLC_HOST check and fmt, SH6d's doc and `test --doc`, and
  SH6c's gen-board.
- SH6b's open item (§66.4's last point), `klc test t.kl OPT --doc` with `--doc` as the value of
  `--filter`, `--timeout`, `-o`, `--target`, `--mmio` or `-l`, was already klc's under SH6c:
  `usage_error` gives klc's words. The cli form now has those six cases, and under `--kind klk` it
  leaves out only a real `test --doc` (`is_doc_test`, `is_tool`'s reading). KLC_HOST with build
  and test was SH6c's already.
- The cli form's first run on this merge stopped on its own filter (`c[1][0]` of the no-argument
  case); fixed, and the form run again.
- lib/child.kl changed (SH6b's n3), so klc was rebuilt. klk's `klc` and klc-tools were built by
  build-tools.sh (sources 666afe01, tree clean); every form judged `--new` that `klc`, which runs
  klc-tools for the tools.

| gate (second merge) | result |
|---|---|
| sh6.py buildg / cli / test, `--kind klk` | 11,456 / 237 (231 + the six `OPT --doc` cases) / 1,148 jobs, 0 differ |
| sh6.py md / doc / doctest | 3,170 / 4,958 / 23 jobs, 0 differ |
| sh6.py fmt / fmt-mut / roles `--probes 1` / props `--parts fmt` / gen-board | 4,133 / 3,000 / 40,701 / 3,402 / 209 jobs, 0 differ |
| stages.py build `--every 16` | 225 identical, 0 differ; `--flag=--checked` 149 identical, 0 differ; KF9's checks hold |
| fixedpoint.sh `--quick --dumps` | holds; peaks 114,472 / 115,660 KiB; dumps B, C, D identical |
| `cargo test --release` | 408 passed, 0 failed; the suite 16,137 passed, 0 failed |

## 67. SH6e: the checker's IDE hooks and quick fixes in klk (2026-12-17)

SH6's fifth step (design §4's SH6e row; §1.3, §2.1, §2.5, §3.1's `Rec`; §61.5's M5 note). Branch
`sh6e` from main 6110688. **No language change.** klk records what the language server learns (klc's
ide.rs `Index`), gives each diagnostic klc's quick fixes, and has `klk dump-ide`, the oracle's other
side; SH6f/g build the server on it. The fixes were ported by a sub-step (branch `sh6e-fix`, merged).

### 67.1 What was ported

| part | where | Kl lines |
|---|---|---|
| ide.rs: `Def`, the records, `Index`, every report (`use_`, `expr`, `local`, `note`, `dropped`, `op`, `inst`, `assoc`, `unuse`, `reuse`, `retype`, `mark`, `rescope`, `rekind`, `forget`, `held`, `func_use_in`, `verdicts`, `view_verdicts`), Rust's `{:?}` of what they hold | klk/ide.kl | 835 |
| `klc dump-ide` (src/dump_hir/ide.rs): tables, records with their sites, calls, diagnostics, fixes | klk/dumpide.kl, pipeline.kl `ide_cmd`, main.kl | 600 + ~100 |
| the 151 hook sites (check.rs, check/*.rs, names.rs, names/traits.rs, drops.rs's hover texts, borrow.rs's build notes, check.rs's R9/F8 notes, held results, top level, enums, verdicts) | check.kl, names.kl, traits.kl, drops.kl, graph.kl, ownstage.kl, pipeline.kl | ~1,500 |
| the 125 fix sites (91 `.fix(`, 33 `did_you_mean`, and one the scanner had missed, generic.rs's `extern_needs_unsafe` caller) with graph.kl's 2, `check_ref`'s, `missing_methods`/`into_fixes`; `Diag.fixes`, `dump-ast --fixes`, `klk check --fixes` | diag.kl, attrs.kl, parser.kl, names.kl, collect.kl, traits.kl, check.kl, callonly.kl, contexts.kl, regions.kl, moves.kl, graph.kl, merge.kl | ~1,400 |
| library mode (`check --module`, `dump-ide --module`: a file without `fn main` as a module, `CheckOptions.library`), `--record` | pipeline.kl | |
| `Files.context` (modules to load besides the file's, for their devices) | modules.kl (`Env.context`; empty until the server) | 23 |

In all, klk/*.kl +4,800 / −320 (27 files): about 4,500 net Kl lines against the design's 2,100 (the
fixes' texts and edits are most of the difference; the design counted 89 sites).

### 67.2 How the index lives (design §3.1, m8; where it departs from them, §67.3's item 7)

- `Names.rec: ide.Index` (inline; `on: bool`); `CheckOptions.record`. A hook is
  `if self.g.rec.on { ide.X(&self.g.rec, ..., "KIND/FILE:FUNCTION#K"); }`: with recording off it is
  one load and branch, and nothing it would compute is computed. The scope spans `local` needs
  (`Fs.block_spans`) are pushed only while recording.
- `unrecorded` (klc's trial resolutions: a closure's probe, a `where` clause's retry) saves `rec.on`,
  clears it and restores it; `ide.mark` is 0 when off.
- After the bridge the index travels in `Bridged.rec`; the borrow check's graphs keep borrow.rs's
  `build` notes in `graph.NOTES` (with `graph.REC` on only while recording and only where klc runs
  the borrow check), drained into the index after `run_checked` and after mono; drops.rs's hover
  texts and the held results are computed after `run_checked` from the applied program and the
  classes (`Checked.classes`, moved, not copied).
- The tables klc snapshots (`Index.structs`, `enums`, traits at the top level and the enums at the
  end) are taken as copies of `Tys` at the same points and printed from them (since the review
  fix-up, `Tys.snapshot`: the tables without the interner's map and the memos).
- Each record's site key (the `s_*` lists beside the records, `Index.calls`) is kept only for
  `klk dump-ide` (`Index.sites`, from `CheckOptions.record_sites`): the language server records
  without them (§67.5).

### 67.3 Decisions (Claude's, for Graham to review)

1. **klk's site is the key, not a line.** Each report and fix passes its map key
   (`"ide.use_/check.rs:func#1"`) and klk prints the key where klc prints `FILE:LINE`; the harness
   maps klc's side through the map's line column. Where one klc site is reached from several klk
   places (klk splits some of klc's functions), each place passes the same key. The klk column of
   sh6-sites.txt is now filled by a scanner of klk/*.kl (`sh6.py sites`: every key literal's places,
   `klk/F.kl:LINE`, comma-separated); a key in klk's sources not in the map fails it. 276 of 286 keys
   have klk places; the 10 without are the language server's own (`lspfix`, SH6f/g), exempt from
   `sites --count`'s NO KLK SITE.
2. **klk keeps no diagnostic sites.** klk's `dump-ide` prints `site N -`, and under `--kind klk`
   the harness rewrites klc's to `-` (§61.5's M5 question: diagnostics are compared by text, as
   SH5's verdict form does; their sites are klc's debugging aid).
3. **onoff** compares `klk check --record --diag-keys` against `klk check --diag-keys`, with
   `--module` passed through (it had been turned into `--lib`). Since the review fix-up it first
   compares `klk dump-ide` with `klk dump-ide --off` (diagnostics and fixes), as klc's side does: the
   server's mode, every library region loaded (§67.5).
4. `instreg`'s `params_in`/`classes` take `Tys` (`params_in_t`, `classes_t`) so the checker's
   plain-argument hover note (plainargs.rs `admit_own`) can use them; `Program`'s callers wrap them.
5. dump-ide prints an impl of an unresolved trait as `R18446744073709551615`, klc's `usize::MAX`
   (klk's id is -1).
6. `Files.context` is ported but nothing sets it before the server (klc's dump-ide passes `&[]`). No
   form runs it yet: SH6f's lsp form will, through the generated sessions' "the module before its
   program" and "the program closed while its module stays open" (the review's NIT 1).
7. **Module state (the review's MINOR 1).** The design (§3.1, m8) keeps the index out of module
   state; it is (inline in `Names`, then `Ck.g`, then `Bridged.rec`), but the recording path uses
   module-level variables, which the language server, analysing many times in one process, must
   reset each time:
   - `graph.REC` and `graph.NOTES` (new): borrow.rs's `build` notes, kept while the graphs are built
     with `REC` on, drained into the index by `pipeline.graph_notes`. (klc keeps them in its
     thread-local recorder; Kl's graphs have no path to the index.)
   - `jlib.ALL` (relied on): every library region loaded, klc's `jlib::with_all`, which `dump-ide`
     and the server set.
   - `check.PRE` (relied on): what `len_hook`'s checker leaves for the next `new_ck`.
   - `graph.GQUIET` (existing): no builder inputs lines, stderr only.

   `pipeline.ide_begin(all)` starts an analysis with all of them clean (`ALL` = `all`) and returns
   what was set; `pipeline.ide_end` clears them again (notes not drained are dropped) and restores
   `ALL` and `GQUIET`. Between the two, an analysis sets `graph.REC = rec.on` before
   `ownstage.run_checked` (which narrows it to where klc runs the borrow check and restores it) and
   calls `graph_notes` after `run_checked` and after mono. `check_file` (`klk check`, `klk dump-ide`)
   runs exactly that; SH6f's analysis must call the same pair. doc.kl now saves and restores `jlib.ALL`
   around its load instead of setting it false. The other module state the review lists
   (`drops.PENDED`/`PEND_WHY`, `mono.BUILD_CAP`/`MADE`, `lower.PENDED`, `parser.HEIGHT`) is not
   SH6e's: SH6f's analysis inherits it from the passes it runs.

### 67.4 Gates

All on the branch at 648ea0a (sh6e-fix merged), klc built from the branch (no src/ change), under
~/.cache/kl-heavy.sh; the whole-corpus forms under the oracle lock, with the sessions generated for this
checkout (~/.cache/kl-sh6e-tmp/sessions; the shared ones are another checkout's, which `sites --count`
skips, leaving 134 code actions and 24 "fix kind in no session").

| gate | result |
|---|---|
| `sh6.py ide --every 1 --probes 1` | 43,707 jobs, 5 differ, 0 harness failures; four fixed in 648ea0a (from_int's use, admit_own's line once per call), each job rerun the same; `--every 8` on the final klk: 0 differ. The fifth is z50 (below) |
| `sh6.py fixes --every 1 --probes 1` | 83,987 jobs, 1 differ (z50), 0 harness failures; 2,848 fixes |
| `sh6.py onoff --every 1 --probes 1` | 43,707 jobs, 0 differ, 0 harness failures |
| `sh6.py sites --count --probes 1` | 286 sites in the map, 284 reached, 2 unreached (both allowed), 0 reached but not in the map, no NO KLK SITE; fix kinds 44, all 44 offered by a session; 5,145 code actions in 6,773 sessions; exit 0 |
| SH5's dumps (`stages.py dumps --at B/C/D --every 16`) | pass at each: differ 0, WRONG 0 |
| `stages.py build --every 16` | 327 programs x targets: IR identical 223, differ 0, WRONG 0, failed 0 |
| `stages.py verdict --every 16` | 4 harness failures, all text-differ against the cache's klc (13-modules_485, 13-modules_181: the built-in library list without SH6a's `fs`, `child`); the base klk (6110688) prints the same: the cache is older than SH6a, not this step |
| `fixedpoint.sh --quick --dumps` | holds: s2 = klc's IR at both targets, dumps B, C, D identical; peak 118,156 KiB (x86_64-linux) and 116,484 KiB (klausscpu-linux), ceiling 120,832 |
| hook cost (§0.1): klk0 (6110688) and the new klk build 7472712's klk/main.kl, recording off, 5 runs each alternately, quiet machine | IR identical; time 2.38 s / 2.39 s median (+0.4%); peak 108,304 / 108,676 KiB median (+0.36 MiB), within ±3% and ±1 MiB |
| the self-build's growth (reported) | klk building its own tree: 112.9 MB, 2.40 s (base, 6110688) → 117.2 MB, 2.59 s; the code is ~4,500 lines more |
| `cargo test --release` | unit 408 passed, suite 16,137 passed, 0 failed |

**z50** (`probes/f1ff5bc792254d0b/z50.kl`): klc's "give them" help for `Iterator.map` lists
`<Self, B, F>`, klk's `<B, F>`. This is SH5's KNOWN entry (sh5-known.txt: klc's quirk, its
`method_own` is cleared by the nested calls in the closure argument; for a KF stream). sh6.py has no KNOWN
list, so ide and fixes show it. It is the base klk's text too, and no fix site.

### 67.5 The built review's fix-up (~/.cache/kl-sh6e-review/review.md: 0 BLOCKER, 0 MAJOR, 6 MINOR, 4 NIT)

Commits b92ac83 (klk), 518fc9d (sh6.py), the plan's §67.2/§67.3 items, then the merge of main 2ae63bb
(SH6b, SH6c, SH6d).

| finding | status |
|---|---|
| MINOR 1, module state | fixed: `pipeline.ide_begin(all)`/`ide_end` start and end one analysis (`graph.REC`, `graph.NOTES`, `check.PRE` cleared; `jlib.ALL` set for it, restored with `graph.GQUIET`), `check_file` runs them, `graph_notes` is `pub`; the protocol and every variable are recorded in §67.3's item 7. doc.kl saves and restores `jlib.ALL` |
| MINOR 2, onoff's mode | fixed: either side compares `dump-ide` with `dump-ide --off` (diagnostics and fixes, every library region loaded); klk's side then compares `check --record --diag-keys` with `check --diag-keys` too |
| MINOR 3, the site scanner | fixed: `klk_sites` reads code only (`kl_code`: a `//` outside a string or character literal ends the line), so ide.kl's doc comment is no longer a place. `sites --count --kind klk` reports klk's own reach after klc's: this tree's klk/*.kl copied with each key literal as `KEY~F.kl:LINE`, built by `--klc`, run as the forms run klk (dump-ide on the ide jobs, `check --fixes` on the programs, `dump-ast --fixes` on every file); an unreached place fails unless its key is allowed unreached or it is listed in sh6-unreached.txt as `place KEY klk/F.kl FUNCTION#N`, and a listed place that is reached fails too. Four places are listed (expr#2 in `inherent_const`, expr_inner#3's first in `type_base`, `checked_parts`' pending branch for verdicts and enums); tests/lsp/sites/near_methods.kl (the review's hand/fa.kl) reaches field_access#1's and #2's second places. The lspfix exemption names its ten keys (`LSPFIX_EXEMPT`) and ends once klk has any `lspfix/` key |
| MINOR 4, headroom | noted, no action (as asked): below |
| MINOR 5, SH5's gates in full | done on the merged tree: `stages.py build` whole, own, views and mono at `--every 4` (table below) |
| MINOR 6, recording memory | fixed: `Index.sites` (from `CheckOptions.record_sites`, set only by `dump-ide`) keeps the `s_*` site lists and `Index.calls` (whose arguments are no longer formatted when off), so the server records without a heap key per record. `Tys.snapshot` replaces the three whole `Tys` clones: the tables without the interner's map and the layout and view-target memos (printing only). `Fix.site` is kept (few diagnostics; `check --fixes` and the dumps print it) |
| NIT 1, `Files.context` | left for SH6f, noted in §67.3's item 6 |
| NIT 2, `escape_warnings` | fixed: returns before walking a body with no escapes |
| NIT 3, the unreachable keys' places | noted in sh6-unreached.txt |
| NIT 4, `sites --count`'s wording | fixed: the summary says the count is klc's (the reference's), the usage says how klk's reach is shown |

**Recording memory** (peak RSS, `/usr/bin/time`, klk/main.kl of 256da21 at x86_64-linux, the same
input before and after; 3 runs of dump-ide, 2 of check):

| command | 256da21 | fix-up (b92ac83) |
|---|---|---|
| `klk dump-ide` (sites kept) | 251,492 / 251,724 / 251,624 KiB | 247,348 / 247,464 / 247,364 KiB (output byte-identical, 61 MB) |
| `klk check --record` (the server's mode: no sites) | 216,808 / 216,632 KiB | 155,204 / 154,824 KiB |
| `klk check` (off) | 112,980 / 113,016 KiB | 113,048 / 112,928 KiB |

So the recording costs 42 MB on klk/main.kl instead of 104 MB when only the server records; the
snapshots save about 4 MB of the dump's. On the merged tree's klk/main.kl: dump-ide 249,188 KiB,
`check --record` 156,892, `check` 115,140.

**Headroom (MINOR 4).** The merged tree's fixed point peaks at 118,588 KiB (x86_64-linux) and
119,580 KiB (klausscpu-linux) against the 120,832 ceiling: 1.2 MB left, about 1,100 lines of
klk/main.kl's program at the review's measured 1.15 MB per 1,000 lines. The growth is the input, not
the hooks (the review's Q6). The next step that adds to klk/main.kl's program (SH6f's analysis entry
and hook fixes land in the shared checker) will cross it: plan the ratchet's next raise, or move
`dumpide.kl`, `ide_cmd` and `f8_notes`' printer-only parts out of klk/main.kl's program into
klc-tools (the review's option 2, about 0.7 MB of input).

**Gates on the merged tree** (e177fef; klk's `klc`/`klc-tools` by build-tools.sh, tree clean; klc rebuilt
for main's lib/child.kl; the whole-corpus forms under the oracle lock, `--tmp`
~/.cache/kl-sh6e-fix/run, the sessions generated for this checkout):

| gate | result |
|---|---|
| sh6.py ide, `--kind klk --every 1 --probes 1` | 43,712 jobs, 1 differ (z50), 0 harness failures |
| sh6.py fixes, same | 83,993 jobs, 1 differ (z50), 0 harness failures; 2,851 fixes |
| sh6.py onoff, same (now dump-ide against `--off`, and `check --record` against `check`) | 43,712 jobs, 0 differ, 0 harness failures |
| sh6.py sites `--count --kind klk --probes 1` | klc: 286 in the map, 284 reached, 2 unreached (both allowed), 0 unmapped, no NO KLK SITE; fix kinds 44, all offered by a session; 5,145 code actions in 6,773 sessions. klk: 291 places of 276 keys (13 split), 285 reached; the 6 unreached all allowed (the two keys' attrs.kl places, the four listed places); exit 0 |
| sh6.py fmt / cli / buildg / doc / doctest, `--kind klk`, whole corpus | 4,137 / 237 / 11,460 / 4,958 / 23 jobs, 0 differ, 0 harness failures (buildg's first run, with TMPDIR under ~/.cache, showed 1: the ffi lldb case's link error names its temporary object, which the harness masks only under /tmp/; rerun with the default TMPDIR, 0) |
| stages.py build, whole (MINOR 5) | 5,231 programs x targets: IR byte-identical 3,561, differ 0, B parts differ 0, WRONG 0, failed 0, UNSOUND 0; refused by both 1,634; KF9's, pin and trust checks pass |
| stages.py own / views / mono, `--every 4` | own: 10,820 jobs, own-diags equal 632,499, fn-diags 634,962, graphs' classes and xpart equal, no difference; views: sh5-a count equal 10,806, no difference; mono: 1,308 programs x targets, seeds None/1/2, ok 930, differ 0, UNSOUND 0 |
| fixedpoint.sh `--quick --dumps` | holds: s2 = klc's IR at both targets; dumps B, C, D identical; peaks 118,588 / 119,580 KiB (ceiling 120,832) |
| cargo test `--release` | unit 407 passed, 1 failed: kf9_tests::long_matches_are_quick took 2.56 s against its 2 s limit while two other suites and a corpus run loaded the machine; rerun alone, it passed (0.89 s for both kf9 tests). Suite 16,137 passed, 0 failed |

z50 is SH5's KNOWN entry (above), fixed separately on branch kf10.

## 68. SH6f1: the language server's foundation in Kl (2026-12-17)

SH6's step f, its first part (§60.2: the server split so that it finishes sooner; design
~/.cache/kl-sh6-tmp/sh6-design.md §0.2, §3.2, §3.3's json.kl and §4's SH6f row). Branch `sh6f1`
from main b33c7dd. Built by Opus.

### 68.1 As built

- **json.kl** (json.rs): `Json` (Null, Bool, Num f64, Str, Arr, Obj of members in order), the
  writer (`text`, `write`: an integral number below 9e15 as an integer, other finite numbers as
  Rust's `{}`, NaN and infinities `null`; `quote` escapes `"`, `\`, `\n`, `\r`, `\t` and the other
  controls as `\u00xx`), the parser (klc's messages, depth 200, `\u` with Rust's `from_str_radix`
  tolerance of a `+`, surrogate pairs, a lone surrogate U+FFFD, numbers through
  `text.parse_float`), the builder `Obj.new().put(k, v)...done()` and the lookups (`get`, `at`,
  `str_at`, `num_at`, `null_at`, `clone_at`: Kl can't return a view of a global's `Null`).
- **lsp_base.kl**: `Lines` (UTF-16 positions both ways), `uri_to_path`/`path_to_uri` (klc's
  percent coding, its `+` quirk), `library_dir` and `library_copy` (FNV-1a directory, temporary
  file renamed), `canonical` (remembered) and `same_file`, `has_main`, the `Analysis` (its
  source, lines, modules, diagnostics and outline) and `analyze`, `position`/`range`/`location`
  /`file_uri`, and the diagnostics as LSP says them (`diagnostics`, `diagnostic`: notes as
  related information or `= note:`, a module not open as "the problem is here").
- **lsp_log.kl** (lsp_log.rs): the session log (`KLC_LSP_LOG`, its size limit), its reader for
  `--replay` (klc's messages), and the faults (`KLK_LSP_FAULT`: `analysis:N`, `request:M[:N]`,
  `write:M[:N]`), each reported on stderr as Rust's panic hook writes klc's (the harnesses see
  `<panic>`).
- **lsp_server.kl**: the document store (`didOpen`, `didChange` with UTF-16 ranges and whole
  texts, `didSave`, `didClose` publishing `[]`, `didChangeConfiguration`'s target), the analyses
  (`analysed`: the program a module belongs to first, a fault, a poisoned document), `publish`
  (klc's order, keys, library directories, versions), `send` (the `write:` fault).
- **lsp.kl**: `handle` and the dispatch, `initialize` (capabilities in klc's order),
  `shutdown`/`exit`, the requests at a position (`at`), formatting and range formatting
  (klfmt.kl's `format_with`, `hunks`, `range_hunks`; an internal failure is klc's
  `window/showMessage`), `workspace/symbol` (the loop; its items are f2's), the replay
  (`klc-tools lsp --replay FILE`) and the worker (`--worker`).
- **super.kl**, the supervisor (`klc lsp` = `klc-tools lsp`; its header comment gives the
  protocol). It reads fd 0 itself and frames as klc's `read_message` (case-insensitive
  `Content-Length`, a header line that isn't UTF-8 ending the input, a body that isn't UTF-8 or
  JSON skipped); everything is non-blocking through `child.poll`; SIGPIPE ignored and EPIPE drops
  the client's output, as klc. Batches as klc's reader thread makes them: the worker says `B`
  and gets every message waiting, then a `batch` control (`Klk-Control: N` frames, so a client's
  message can't be one), or its input closed at the client's end. The worker's fd 3 lines (`B`,
  `M`, `A uri`/`a`, `S {"d":..,"c":..}`, `P`/`p`, `X`) tell the supervisor where it is. The log
  of state-changing messages is compacted without parsing edits (a `didOpen` drops the
  document's entries, a `didClose` all of them, a whole-text `didChange` the earlier changes).
  A death: a request with no analysis under way is answered with klc's -32803 text; a death in
  an analysis poisons that document (the new worker's analysis is klc's failed one) and the
  request is given again; a death in a notification drops it; in a publish the batch's end is
  given again. The new worker gets the log silently (`replay`), then `restore` (the last `S`
  and the analyses since, the fault counts), then the rest of the batch. More than 5 deaths in
  60 s end the server with a message on stderr. The worker has `KLC_TOOLS_PARENT` (it dies with
  the supervisor). (The review fix-up, 68.5, changed the death handling: a list of poisoned
  documents, a restore's deaths, the output's marks and which deaths count.)
- **The method families** each in a module of its own, for SH6f2/f3/g to fill without touching
  the core: lsp_hover.kl, lsp_nav.kl (definition, implementation, references), lsp_complete.kl,
  lsp_symbols.kl (the outline is ported; workspace items aren't), lsp_tokens.kl (the legend is
  klc's), lsp_sig.kl, lsp_rename.kl (prepareRename, rename) and lsp_fix.kl (the kind filter and
  the analyses as klc; `actions_in` empty). A family's function returning None is answered
  -32601, as klc answers an unknown method.
- **The compiler's side** (small, for the server): pipeline.kl `analyze_text` (check_cmd's
  sequence without outputs, every library region loaded as klc's `jlib::with_all`),
  `LSP_MODULE_OK` (klc's `module_ok`; gone at SH6e's merge, 68.3 item 1), `LSP_FRONT_HOOK` (the outline is made from the merged
  module before the checker), modules.kl `READ_HOOK` (open documents' texts for the modules).
- **check.kl**: `value_names`' item list made once per module and kind, as klc's `item_names`
  caches it (`vn_cache`, `diag.suggest2` over the two lists). Without it a file with thousands
  of unknown names (the stress form's) was cubic in klk: 8,000 took 42 s (klc 1.5 s), now 0.3 s.

### 68.2 The methods

Ported and gated: `initialize`, `initialized`, `shutdown`, `exit`, `didOpen`, `didChange`,
`didSave`, `didClose`, `didChangeConfiguration`, unknown methods and notifications, responses,
malformed and batched input, `textDocument/publishDiagnostics`, `textDocument/formatting`,
`textDocument/rangeFormatting`, `textDocument/documentSymbol`.

Not ported (answered as klc answers when it has nothing; differing until f2/f3/g land):
`hover` (`null`), `definition` (`null`), `implementation` (`[]`), `references` (`null`),
`signatureHelp` (`null`), `prepareRename` (`null`, after the analysis), `semanticTokens/full`
(`{"data":[]}`), `workspace/symbol` (`[]` after the analyses), `codeAction` (`[]` after the
analyses); `completion` and `rename` have no neutral answer and are -32601.

### 68.3 Decisions

1. **An interim analysis driver** (pipeline.kl `analyze_text`), since every session publishes
   diagnostics and SH6e's hooks weren't merged. At SH6e's merge: take SH6e's `let opts` line in
   `front` (the one conflicting line) and move `analyze_text` onto `front_rec` and
   `Files.context` (the open program's modules, not loaded yet: `context` is passed and
   unused). **Done at SH6e's merge (97d2a59):** `front_rec` takes `context` (modules.kl
   `Env.context`) and the server passes its program's other modules, as klc's `program_of`;
   `analyze_text` runs `check_file`'s sequence on SH6e's recording front end between
   `ide_begin(true)` and `ide_end` (§67.3 item 7: `graph.REC = rec.on` before `run_checked`,
   `graph_notes` after it and after mono, `f8_notes`, the held and dropped hover texts), with
   `record` on and `record_sites` off, and returns the index (`Analysis.index`, for f2).
   `LSP_MODULE_OK` and `lsp_has_main` are gone (SH6e's `module_ok` parameter and `has_main`).
   Kept: `LSP_FRONT_HOOK` (the outline, which SH6e's machinery doesn't make; set only in the
   server) and modules.kl `READ_HOOK` (klc's `Files.read`; SH6e has no reader of open
   documents). The merge's other conflict: SH6f1's `did_you_mean2` (attrs.kl) became a `Diag`
   method beside SH6e's `did_you_mean`, with its fix (`change ... to ...`).
2. **The supervisor's protocol** above (control frames on stdin, lines on fd 3). Faults under
   the supervisor kill the worker (SIGKILL), alone (`--replay`) they answer as klc's
   `catch_unwind` does.
3. **sh6.py `--mask M,M`** (lsp, lsp-live, fault): the answers to the methods not ported are
   `<masked M>` on both sides (an internal-error answer still compared), and the library-copy
   tree keeps only the copies the transcript names. The gates below are masked by the methods of
   68.2's second list.
4. **The outline was ported here** (not left to f2) because the stress form's `documentSymbol`
   is the bulk of its bytes; it is made from the merged module through a hook, as klc's
   `symbols` walks `a.module`.
5. **The checker's cache** (68.1): klc's own memo, so klk's answers stay klc's; the fixed point
   and the oracle's hir form judge it (68.4).

### 68.4 Gates

On ce19d1a, binaries by build-tools.sh (~/.cache/kl-sh6f1-tmp/bin3), sessions generated for this
checkout (`sh6.py sessions`: 6,574, plus the 198 committed), `--mask` of 68.2's second list:

- `sh6.py lsp`: 6,772 jobs, **0 differ**, 0 harness failures (583 s). Unmasked, every 10th: 671
  of 678 differ, all on the unported methods' answers (expected until f2/f3/g).
- `sh6.py lsp-live`: 678 jobs, 0 differ. `fault`: 132 jobs (12 sessions x 11 specs), 0 differ.
  `stress`: 3 jobs, 0 differ (35 s; documentSymbol compared).
- Framing, malformed and batched input against klc (~/.cache/kl-sh6f1-tmp/frames/frames.py: 33
  inputs, whole and trickled 7 bytes at a time: lowercase, `+` and padded `Content-Length`,
  other headers, no or a bad length, bad JSON, a body or a header line that isn't UTF-8, arrays
  and scalars, odd ids, responses, a truncated last message, EOF without `exit`, edits with
  surrogate and out-of-range positions, range formatting): 66 runs, 65 identical; the one
  difference is where klc's reader thread happened to cut a batch (a publish before the next
  request), a race of klc's that the lockstep forms don't see.
- json case set (~/.cache/kl-sh6f1-tmp/jsoncases: json.rs compiled with rustc against json.kl
  built by klc): 1,974 cases (numbers including 900 random doubles and decimal strings,
  subnormals, overflow, ties; escapes, astral characters, lone surrogates, `\u+041`;
  nesting at 199/200/201; malformed input): parse-and-print and `parse_float` identical.
  (Paired surrogates appeared only as literal astral characters, never as an escaped pair; the
  review's NIT 4. The escaped pairs were added in 68.5.)
- The supervisor: 6 deaths in a minute end it with its message (status 1); a worker dies with
  its supervisor (SIGKILL of the supervisor leaves none).
- `fixedpoint.sh --quick --dumps`: holds (peak 112,740 / 113,240 KiB). `cargo test --release`:
  unit 408, suite 16,137 passed, 0 failed. `oracle.py --forms hir` on d66e90a (the checker's
  cache): 9,324 inputs, 1 differs, a mutant of guide_06 whose `can't infer` help lists `<B, F>`
  where klc lists `<Self, B, F>`: klk before SH6f1's checker change gives the same, so it is
  main's, not this step's.

### 68.5 Review fix-up (2026-12-17; review ~/.cache/kl-sh6f1-review/review.md: 2 MAJOR, 3 MINOR, 5 NIT)

Main was merged first (4335fb5, main 2ae63bb: SH6c, which brings SH6b, c and d). The conflicts
were in klk/tools.kl (its USAGE now lists both gen-board and lsp) and in this file (main's merge
note closes §66, then §68 follows). pipeline.kl and main.kl merged without conflicts, and klc's
sources didn't change. The fix-up commits are 827b3e1 (klc), ff15c3d (klk), 4ce4f86 (sh6.py) and
this section.

- **MAJOR 1, fixed: several poisoned documents.** The worker's `S` line now also lists, as
  `"f"`, the open documents whose cached analysis is the failed one (lsp_base.kl
  `Analysis.failed`). The supervisor keeps that list. At a death it gives the restore all of
  them as `poison`, which is now a list, plus the document the worker died in. The worker
  restores each of them as klc's failed analysis. While it restores, the worker tells each
  analysis it makes again (`R "URI"` ... `a`). If it dies inside one, that document is
  poisoned too and the restore is given again: at most one more death per open document, never
  a loop.
  - A checker that really crashes is now tested. klc's hidden `KLC_LSP_FAULT` and klk's
    `KLK_LSP_FAULT` have a new spec, `crash:MARK`: every document analysis of a text that
    contains MARK dies. klc gives that document its failed analysis each time. klk's worker
    dies in each such analysis, including while it restores, unless the document is already
    poisoned. With it, a crashing document is served as failed and the server goes on, as in
    klc. The crash fixture has 9 edits of the crashing document, a crashing module of an open
    program, the mark taken out and put back, and a close and reopen, run under 8 specs: 16 and
    32 deaths in a session, all served as klc serves them.
  - On SH6f1's own binaries (ce19d1a), the new fault form differs on 25 jobs: the review's
    `two`, `poison2`, `mature` and `batch` reproductions, `nluri` (MINOR 1) and the crash
    sessions. With the fix it differs on none.
- **MAJOR 2, fixed: gate coverage** (sh6.py).
  - **The fault form** now runs, for each of its 12 generated sessions and for the fixtures:
    - analysis deaths spread over the session's analyses: at its 1/4, 1/2, 3/4 and last
      analysis, counted by klc's `--replay` of the session as lockstep batches;
    - two-death specs: two analyses in a row, the first and the last analysis, and an analysis
      death followed by a late request death;
    - request and write deaths at the last and the middle request of the session's two most
      used methods.
  - **The fixtures** (`lsp_fixtures`) are the review's `mature`, `two`, `poison2`, `nluri` and
    `batch` sessions with the review's specs, plus the crash sessions.
  - A fault now counts as fired when klc's stderr has its panic report. Before, it counted when
    klc's transcript differed from the run without a fault, but a module's own failed analysis
    can leave the transcript unchanged.
  - `norm_stderr` now makes each panic report one `<panic>` line. Before, the blank line Rust
    writes before a report went with the report before it, so three panics in one klc process
    read differently from three klk workers.
  - **The batch form, new** (`sh6.py batch`): the same sessions as the fault form, 8 generated
    and the fixtures. Each session's messages are written in groups of up to 6 messages, each
    group under PIPE_BUF so that one write gives the server the whole group as one batch (the
    `batch` fixture keeps its own groups). The live server is judged against klc's `--replay`
    of the same groups, with a publish after each group. The form runs without a fault and
    with each session's specs, and compares status, transcript and stderr.
- **MINOR 1, fixed.** The fd-3 lines carry the URI JSON-quoted (`A "URI"`, `R "URI"`). The
  only other free text on them was `S`, already JSON. The `nluri` fixture is a URI with a line
  end.
- **MINOR 2, fixed: the death limit's rule.** Recovery *absorbs* a death when it can attribute
  it and move the session on:
  - an analysis death whose document is newly poisoned;
  - a request death with no analysis under way (answered -32803), or a death after the
    request's answer was relayed;
  - a death in a restore's analysis of a document not yet poisoned.

  An absorbed death is served as klc serves its caught panic, and it doesn't count. These
  deaths can't loop, because each one answers a request or poisons a new document. Every other
  death counts: one in a notification, in a publish's writing, in the log's replay, between
  messages, or in a restore's analysis of a document already poisoned (a death that repeats).
  More than 5 counted deaths in 60 s end the server, with the message as before. The backstop
  is more than 1,000 deaths of any kind in 60 s. A crashing document being edited therefore no
  longer ends the server. The cost is one worker restart for each analysis of it.
- **MINOR 3, fixed.** The worker writes `Klk-Mark: 1` frames into its output (not relayed):
  `M` when a message's handling starts and `P` when a publish starts. The supervisor reads the
  output in order, so it knows what it relayed after the last mark. If the worker died after
  its request's answer was relayed whole, the request is treated as done (kept in the log if it
  is `initialize` or `shutdown`) and isn't answered again. If it died in a publish, the
  documents whose notifications were relayed are dropped from the dirty list before the
  batch's end is given again, so no notification is sent twice. These windows are tested by
  klk-only faults, which klc ignores, so their oracle is klc's transcript without a fault:
  - `answered:METHOD[:N]` dies after the answer is written, before its `S`;
  - `published:N` dies after a publish's Nth notification;
  - `restore:N` dies in the Nth analysis a restore makes again.

  The counts carry across workers. The fault and batch forms run `answered:` at the session's
  later requests and at shutdown, and `published:1` and `published:2`. A klc-tools built
  without the two guards differs on all 116 of the fault form's klk-only jobs.
- **NIT 1, skipped:** the mask pairs an answer with its request by id alone. 0 of the 6,772
  sessions reuse a masked request's id.
- **NIT 2, fixed:** with `KLC_LSP_LOG=FILE`, a restarted worker (`--worker --again`) appends
  to the file. It writes no header, writes a `name restart` line, doesn't log the replayed
  session again, and counts the size limit from the file's size. The message the worker died
  in is logged twice: the appended log is a debugging record, not klc's.
- **NIT 3:**
  - fixed: fd 1's flags are read at the start and given back at the end;
  - fixed: the client's framing resumes where it stopped (`fr_*`), so a header line of many MB
    is scanned once;
  - skipped: the log isn't compacted for clients that send only ranged changes (klc advertises
    full sync);
  - skipped: the `canonical` memo is lost at a restart (it only matters for a file renamed
    mid-session);
  - skipped: `read_open` takes the first open document in open order, where klc's answer is
    itself random (two URIs for one file).
- **NIT 4, fixed:** 68.4's json wording is corrected. 84 escaped-pair cases were added (pairs
  in either case, in text, keys and arrays; high+high, high+letter, high+`A`, low+high,
  a lone low, bad and short hex, `\u+`, truncated). Together with the review's 1,684 that makes
  3,742 cases (~/.cache/kl-sh6f1-fix/jsoncases), and json.rs and json.kl agree on every one.
- **NIT 5, done at SH6e's merge (68.3 item 1), not left to f2:** `analyze`'s `context` (the
  open program's other modules) was unused; klc loads those modules, so `Board` is seen through
  the program's `use board;`. Today's methods can't show the difference (a module of an open
  program publishes from the program's analysis), so f2's hover and definition are the first to
  depend on it; since 74f6da7 `front_rec` loads it as klc's `Files.context`.

Then main 97d2a59 (SH6e) was merged (74f6da7): decision 1 of 68.3 done there (the server's
analysis on SH6e's recording front end, `Files.context` loaded, the interim `LSP_MODULE_OK`
gone).

**Gates (on 74f6da7, main 2ae63bb and 97d2a59 merged, binaries by build-tools.sh, tree clean;
`--mask` of 68.2's second list; whole forms under the oracle lock):**

| gate | result |
|---|---|
| sh6.py lsp (6,772 sessions) | 6,772 jobs, 0 differ, 0 harness failures (628 s) |
| sh6.py lsp-live | 678 jobs, 0 differ, 0 harness failures (54 s) |
| sh6.py fault (12 generated sessions and 6 fixtures; FAULTS, late and two-death specs, the fixtures' and crash specs) | 520 jobs, 0 differ, 0 harness failures; 116 klk-only jobs (58 s) |
| sh6.py batch (new; 8 generated sessions and 6 fixtures, without a fault and with each session's specs) | 297 jobs, 0 differ, 0 harness failures; 87 klk-only jobs (21 s) |
| sh6.py stress | 3 jobs, 0 differ (53 s; 36 s before SH6e's merge: the analyses now record) |
| sh6.py fmt / cli `--kind klk` / doc | 4,151 / 237 / 4,958 jobs, 0 differ, 0 harness failures |
| sh6.py ide / onoff, every 4th (the checker unchanged by the merge) | 1,668 / 1,668 jobs, 0 differ |
| the review's drive.py, pointed at these binaries | two.json (4 specs), poison2.json (2), nluri.json, `mature` analysis:10,analysis:11, batch.json with `ORACLE=replay` (4 specs): same. Full sweeps: `mature` (analysis:1–45, request: and write: at documentSymbol and formatting 2–5, request:shutdown and request:initialize, two pairs) 65 / 65 same; batch.json with `ORACLE=replay` (analysis:1–12, request:/write:/hover counts, two pairs) 18 / 18 same |
| the supervisor's properties (~/.cache/kl-sh6f1-fix/props/limits.py; on 4ce4f86) | `analysis:10` plus 1, 2 or 4 restore deaths: status 0, the transcript is klc's. 5 publish-writing deaths: the server goes on; 6: it ends with its message, status 1. `crash:` with 16 and 32 deaths: status 0, klc's transcript |
| the old binaries (ce19d1a) under the new fault / batch forms (klc specs) | 25 / 15 jobs differ (MAJOR 1, MINOR 1, crash). A klc-tools without the MINOR 3 guards: all 116 klk-only fault jobs differ |
| json cases | 3,742, json.rs and json.kl identical |
| `fixedpoint.sh --quick --dumps` | holds; peaks 119,724 / 119,924 KiB (ceiling 120,832, not raised; 115,748 / 115,252 before SH6e's merge); dumps B, C, D identical |
| `cargo test --release` | unit 408 passed; suite 16,136 passed, 1 failed: `run/every_several.kl -O2`, the order of two `every` handlers' timer ticks (`ABABABAABA` for `ABAABABAAB`) while the machine ran the gates; 5 reruns of it pass (11 / 11 each). klc's sources are unchanged by SH6e and by the merge; on 4ce4f86 the suite passed whole (16,137) |

On 4ce4f86 (main 2ae63bb merged, before SH6e) the same forms were run too: lsp 6,772, lsp-live
678, fault 520, batch 297, stress 3, fmt 4,147, cli 237, doc 4,958 jobs, all 0 differ.

## 69. KF10: z50's help, references against rename, `--timeout`, stdout and arguments (2026-12-17)

The klc bugs SH5 and SH6 found (Graham's rule: fixed in klc, and in klk wherever klk copied
them), on branch `kf10` from main 2ae63bb. Four OPEN_ITEMS records: z50 (§1h), and the KF10,
KF11 and KF12 candidates. klc's IR doesn't change (klk/main.kl's `--emit-ll` at both targets, and
klk/tools.kl's, is byte-identical from main's klc and the branch's; the gates below).

### 69.1 z50: a trait method's `method_own`

traits.rs set `method_own` (how many type parameters the receiver gives) around a trait method
call's `generic_args` and cleared it after; the arguments are checked inside, so a method call
nested in them cleared it for the outer call, whose "give them" help then listed `<Self, B, F>`
for `Iterator.map`. The probes found a second face of it: a plain generic call nested in a trait
method's arguments saw the outer call's value and dropped its own first parameters
(`(0..3).map(|x| gb()).count()`: "`gb` takes `<>`"; `pick<A, B>`: "takes `<B>`"). Not the stack
the record proposed: `generic_args` takes `method_own` at its start (before the arguments'
count check, whose `args` checks them) and hands it to `infer`, which takes it as it takes
`admit_next` and gives it back to `settle` alone. That is klk's shape exactly (it passes `own` as
a parameter, 0 for every other call), and klk already printed the right text for every probe (z50
and five variants, byte-identical diagnostics). Diagnostics only: the call ids are given in the
same order. Written as tuple assignments (`(self.admit_next, self.method_own) = ...`) so that
check.rs and generic.rs keep main's line numbers: klk/tools/sh6-sites.txt's klc column (which
SH6e is filling in) needs no change, and main's klc and the branch's compare through one map. sh5-known.txt is empty (z50 was its last entry). tests/fail/kf10_z50_give_them.kl
(three faces, with `// no-error: <Self` and `takes \`<>\``; listed in sh5-ratchet.txt as refused by
both) and src/kf10_tests.rs `z50_give_them_help`.

### 69.2 References are rename's edits

klc's `textDocument/references` returned each use's recorded span; rename (`occurrences`)
narrows each to the name's token. Where a use is written with more than the name the two
differed: a struct named in a view type with lifetime arguments (the span is `Two<'a, 'b>`) and a
use through a module of the program's own (`atomic.fence`, `m.drop`). Now references narrows the
same way (lsp_rename.rs `name_tokens`: the last token of the definition's name in the span; a span
without it, `Self` or an operator, kept whole). With `RENAME_REFS_KNOWN` emptied, the props form's
rename check (klc against klc) found a twelfth: `impl<'a> L<'a>`, a header the index records no
use for, which rename adds explicitly; references adds the same headers (`impl_headers`, shared
with `occurrences`). klk's server has no references yet; SH6f2 ports this one. lsp_tests
`kf10_references_are_rename_edits` (eight programs: references' ranges equal rename's edits).

### 69.3 KF11: a `--timeout` past a `Duration`

`klc test --doc --timeout 1e305` passed the command line (positive, finite), started the example,
then panicked in `Duration::from_secs_f64` and left the example running (its process group was
killed only on the normal path); `klc test` the same. Now the command line takes a time a
`Duration` holds (`Duration::try_from_secs_f64`: under 2^64 s), refusing more with the usage
error it gives for `--timeout x`, and `run_limited` converts its limit before the spawn (past a
`Duration`: no limit; it can't be reached from the command line). Its other callers
(`run_native`, `run_emulated`) are the same function. klk took under 1e300 for `test`
(testrun.kl) and any finite time for `test --doc` (doctest.kl); both now take klc's bound
(`MAX_SECONDS`, 2^64). So 1e305, 2^64 and `inf` are refused by both, 1e19 and 2^64 − 2048 run.
The cli and doctest forms then found a klk bug under them: the limit in milliseconds is `ms as
i64` rounded up, and past 9.2e18 ms the saturated i64::MAX + 1 wrapped to i64::MIN, a 1 ms limit
(every test "timed out after 10000000000000000000 s"). Past 9e18 ms the limit is now 9e18 (about
285 million years), in testrun.kl and doctest.kl.

### 69.4 KF12: standard output, and arguments that aren't UTF-8

**Standard output.** klc's `print!`/`println!` panic when the write fails, exit 101. The rule in
both compilers now: a failed write of a command's output to standard output (a full disk, a
closed pipe) ends the command with exit status 1 and says nothing, as `fmt --stdin` did. klc:
main.rs `out` (a write and a flush, checked), at every site of a command's output: the usage
(`--help`/`-h`/`help`, `fmt --help`, `doc --help`), `fmt --check`/`--diff`, `build --emit-ll -o -`
(an empty error, which main prints as nothing), `test`'s report, `test --doc`'s report, `doc
--fragment -` and doc's summary line, `gen-board`, and the hidden `doc --markdown`. `klc test` set
SIGPIPE's default so that `| head` ended it quietly; it killed klc between tests and left its
temporary directory: dropped, so a closed pipe is the same exit 1. What klk did: klc-tools' fmt
already this; its doc and `test --doc` ignored the failure (`print`, exit 0); the compiler's
usage ignored it or died of SIGPIPE; its IR and test report said `klk: can't write standard
output: ...` and exited 1. Now klc's everywhere: spill.kl `put` (SIGPIPE ignored first, then the
checked write) in main.kl, testrun.kl, doctest.kl, docmain.kl, genboard.kl and lower.kl's `-o -`;
spilltest.sh's two IR cases expect the quiet exit 1.

**Arguments.** klc read `std::env::args`, which panics on an argument that isn't UTF-8. It reads
`args_os` now: files and directories as given (the program, `-o`, C files, fmt's paths, doc's
file, `-o` and `--fragment`, gen-board's two files) and the program's arguments after `--`; the
rest as text with U+FFFD (options, commands, values, `--filter`, `-l`, `--source-url`). klk read
every argument as given and printed it so: now it shows them as klc does (`dump.lossy`): unknown
commands, options, targets and `--mmio` values, `--filter`, `-l`, `--source-url`, doc's paths in
its messages and summary, gen-board's in its, and the program's name (pipeline.kl `front`: read
by the path given, named by the lossy text, so diagnostics, the IR's header and
`source_filename`, and the tests' locations are klc's), a doc example's location (doctest.kl)
and doc's program, whose module name is its file's (doc.kl `read_input`; both found by the forms). So `klc build h\xff.kl` builds in both, the IR saying `h\u{FFFD}.kl`.

**Left, noted:** the hidden dumps (`dump-ast`, `dump-hir`, `dump-ide`) still panic in klc on a
failed write (klk exits 1, quietly through `spill.out`, or saying so for `--dump-at`); klc reads
their and `lsp`'s arguments with U+FFFD, klk as given. A program whose directory isn't UTF-8
finds its modules in neither compiler (both look in the lossy directory).

**Also noted (not KF10's):** main's klk/tools/sh6-sites.txt is stale against main's own klc (82
of its 285 klc lines moved since SH6a0's review: check.rs, generic.rs, names.rs), so the ide and
fixes forms fail on main with "sites not in the map". `sh6.py sites` regenerates it; left for
SH6e, which rewrites the file for its klk column. KF10's ide and fixes gates ran on a regenerated
copy, put back after.

### 69.5 Tests and harness

- src/kf10_tests.rs: `z50_give_them_help`, `run_limited_takes_any_limit`; lsp_tests
  `kf10_references_are_rename_edits`; tests/kf10.rs (klc's command line): `--timeout` refused and
  taken, ten commands against /dev/full and a closed pipe (exit 1, stderr empty), non-UTF-8
  files, `-o`, commands and options.
- sh6.py: `run`/`scenario` take `sink` ('full': /dev/full; 'closed': a pipe whose reader is gone,
  SIGPIPE's default restored). fmt: `--check`, `--diff`, `--help`, `--stdin` to each sink, and
  four non-UTF-8 arguments in the mixed tree; cli: KF12's 32 cases (16 non-UTF-8, 16 sinks; under
  `--kind klk` the compiler's), `--timeout` 1e305, 2^64 and 1e19 in the matrix; doctest: the
  sample with `--timeout` 1e305, 2^64, 2^64 − 2048 and 1e19, to each sink, with non-UTF-8 values
  and a non-UTF-8 file; doc: help, fragment and site to each sink, six non-UTF-8 cases.
- tests/fail/kf10_z50_give_them.kl (above).

### 69.6 Gates

klc built from the branch (`klc-new3`, 61d913ed); klk's `klc` and klc-tools by build-tools.sh from
the branch's sources (9ff6f70b, tree clean). "main's klc" is 2ae63bb's.

| gate | result |
|---|---|
| `cargo test --release` | 411 passed, 0 failed (unit, with the three KF10 tests); tests/kf10.rs 3 passed; the suite 16,138 passed, 0 failed |
| klk/main.kl and klk/tools.kl `--emit-ll`, main's klc against the branch's | identical (both targets; tools.kl at x86_64-linux) |
| sh6.py props `--parts rename`, klc against klc, `RENAME_REFS_KNOWN` empty | 3,452 jobs, 0 differ, 0 harness failures |
| sh6.py lsp, klc against klc (sessions regenerated: 6,575 + tests/lsp) | 6,773 jobs, 1 differ: klk/main.kl's session, whose workspace symbols moved as klk's doc.kl changed in the tree during the run; that session again: 0 differ |
| sh6.py ide `--probes 10`, main's klc against the branch's | 10,364 jobs, 1 differ: tests/fail/kf10_z50_give_them.kl's help (the fix) |
| sh6.py fixes `--probes 10`, main's klc against the branch's | 17,545 jobs, 1 differ (the same), 787 fixes |
| sh6.py nochange `--old` main's klc | 50,984 jobs, 1 differ (the same) |
| sh6.py fmt / cli / doctest / doc, `--kind klk` | 4,150 / 268 / 36 / 4,971 jobs, 0 differ, 0 harness failures |
| stages.py fail | against the baseline (4 entries): 0 new, 0 no longer seen |
| stages.py build `--exe --bparts --every 16` | kf9 checks pass; IR byte-identical 224, differ 0, B parts differ 0; refused by both 102, UNSOUND 0; executables 221 identical, 0 differ |
| fixedpoint.sh `--quick --dumps` | holds; s2 peaks 115,404 / 114,416 KiB (≤ 120,832); dumps B, C, D identical |
| spilltest.sh `--klk` | 0 failed |

The forms first found the three klk bugs fixed after (the 1e19 limit, an example's file, doc's
program name); fmt, cli and doctest were 0 differ with them fixed before the doc fix, and all four
ran again after it.

### 69.7 Review and merge (one agent, §60.2's lighter checking)

The review (~/.cache/kl-kf10-review/review.md) found no BLOCKER or MAJOR. z50: `method_own` is
read only by `settle`'s help, so no verdict can move; 18 probes (generic calls in trait methods'
arguments and the reverse, three deep, closures, a generic function as a value, `fold(two(),
..)`, struct literals, `sort_by_key`) changed only wrong help lists, and the branch's klc and
klk print them byte-identically. KF11: 34 `--timeout` texts at the bounds (`-0`, NaN, `inf`,
2^64 − 2048, the decimal that rounds to it, the one that ties to 2^64, 2^64, the largest double,
`1e-400`, ...) identical in both, `test` and `test --doc`. Each new test fails with its fix
reverted (`kf12_arguments_not_utf8` by inspection). Three MINORs, fixed (31e1923):

- **Standard error that can't be written.** klc's `eprintln!` panicked (exit 101) on a full or
  closed stderr; klk kept its status, or died of SIGPIPE in the compiler on a closed pipe. Now
  main.rs shadows `eprintln!`/`eprint!` crate-wide (the error ignored), and klk/main.kl ignores
  SIGPIPE from the start (klrt.c's spawns give children the default back, so `run`'s program
  still dies of it, as under klc). tests/kf10.rs `kf10_review_stderr_failures`; sh6.py `run`'s
  `err-full`/`err-closed` sinks, 18 cli cases.
- **Paths in build.kl's messages** (a missing C file, `--lib`'s `can't replace`/`can't write`
  and the foreign header) shown with U+FFFD, as klc's `display()`.
- **`--emit-ll -o OUT` that can't be written** (older than KF10): klk said `klk build: can't
  write OUT: Is a directory`, klc `klc: can't write OUT: Is a directory (os error 21)`; now
  klc's (lower.kl `write_err`). The cli form has `-o .` and `-o no\xff/x.ll`.

Merge of main 97d2a59 (SH6e): one conflict, this file (§67 and §69 both kept). sh6-sites.txt
regenerated: klc's column unchanged, four klk pipeline.kl lines moved by one (d0a6928).

Gates on the merged tree (klc 034279a9, klk and klc-tools by build-tools.sh, sources 36486075):

| gate | result |
|---|---|
| `cargo test --release` | 411 unit, tests/kf10.rs 4, the suite 16,138: 0 failed |
| sh6.py fmt / cli / doctest / doc `--kind klk` | 4,154 / 283 / 36 / 4,971 jobs, 0 differ, 0 harness failures |
| sh6.py ide / fixes `--kind klk --every 1 --probes 1` | 43,713 / 83,995 jobs (2,851 fixes), 0 differ: z50 is gone |
| sh6.py onoff, same | 43,713 jobs, 0 differ |
| sh6.py sites `--count --kind klk --probes 1` | klc: 286 in the map, 284 reached, 2 unreached (both allowed), 0 unmapped; fix kinds 44, all offered by a session (5,060 code actions in 6,775 sessions, generated for this checkout); klk: 291 places of 276 keys, 285 reached, the 6 unreached allowed; exit 0 |
| sh6.py props `--parts rename`, klc against klc | 3,452 jobs, 0 differ, 0 harness failures |
| ide / fixes `--probes 10`, nochange `--probes 10`, main's klc against the merged one | 10,368 / 17,551 / 80,536 jobs, 1 differ each: tests/fail/kf10_z50_give_them.kl's help (the fix) |
| stages.py build `--every 16` | 327 programs x targets: IR identical 224, differ 0, B parts differ 0, WRONG 0, UNSOUND 0; refused by both 102 |
| fixedpoint.sh `--quick --dumps` | holds; s2 peaks 119,724 / 118,264 KiB (ceiling 120,832); dumps B, C, D identical |

## 70. SH6s-1: the corpus's expected results, checked without klc (2026-12-17)

§60.1's SH6s, item 1 (items 2 and 3, the module headers and the pending machinery's removal, come
later: they would conflict with sh6f1, kf10 and f2/f3 in flight). Branch `sh6s1` from main 94ec5d3.
**No compiler change:** data, a tool and this text. Until now almost all of klk's testing was "run
klc too and compare"; this stores what a user sees of the compiler on the repository's corpus, once,
generated with klc while it is the reference, so that any compiler (klk after h2) can be checked
against it with nothing else.

### 70.1 What is stored

klk/tools/expect.py runs a compiler over the corpus and compares with tests/expect/*.txt (and
tests/ir.sums). It is standalone: it imports neither stages.py nor sh6.py (they are comparison
tooling that h2 retires); the few pieces it needs (suite.rs's `parse_expect`, `kl_files` order,
`run_test`, `checked_paths`, `klc_test_cli`, `klc_test_file`, `library_tests`, `fmt_repository`,
`readme_programs`, tests/guide/mod.rs's `extract`; sh6.py's doc, doctest, fmt-scenario and cli case
lists and its masks) are ported into it.

| family | what | records | shard(s), size |
|---|---|---|---|
| build | `build FILE --emit-ll -o -`: status, all diagnostics, IR digest. tests/run, tests/hw, examples at the three targets as `ir_unchanged` builds them, and tests/run's and examples' `--checked` and `-g` IR at x86_64-linux; tests/fail as `fail_test`; the guide's programs (extracted as tests/guide/mod.rs does: the same 388 files, checked byte for byte against the suite's); tests/lsp and its sites, tests/debug (and `-g`), tests/shim, klk/tools/stage-edge, README.md's programs | 8,250 | build-{run,hw,examples,fail,guide,other}.txt, 3.0 MB |
| run | x86_64-linux, -O0, as `run_test` (mock, switches, UART input, args, env, stdin, C files, C mains; a second run for `// merged:`): exit and all of stderr stored, the program's own lines checked; tests/checked/paths.kl, all its cases | 1,390 | run-{run,hw,examples,guide,checked}.txt, 0.1 MB |
| test | tests/klctest (`klc_test_cli`'s commands, and each file plain, `--checked`, `--leak-check`; the four bare-metal ones on the emulator), the `// klc-test:` files of tests/run and the guide, lib/'s tests (a copy, a copy `--checked`, in place), tests/libtests (plain, `--checked`) | 77 | test.txt, test-baremetal.txt, 28 KB |
| fmt | `fmt --stdin`: tests/fmt's 240 inputs (the output stored), every other .kl file and the guide's Kl fences (`same`, or the record where fmt refuses: tests/fail's syntax errors, tests/lsp/sites); `fmt_cli`'s 38 scenarios, each also with stdout and stderr merged (transcript and the tree left) | 3,882 | fmt-{tests,repo,cli}.txt, 0.4 MB |
| doc | `doc --lib` (and `--private`, `--fragment`), the usage errors, long sums; `doc`, `--private` and `--fragment` of the sample, examples, tests/run and tests/lsp; `--fragment` of every tests/fail program; `doc --markdown` of tests/doc/md (digests) | 5,933 | doc.txt, doc-{programs,fail,md}.txt, 1.8 MB |
| doctest | `test --doc`: `--lib`, every doc program with an example, the sample's and tests/doc/outcomes' options, stray files, a deep example: transcript, and the directory left unchanged | 23 | doctest.txt, 49 KB |
| cli | build, run and test with each option and missing, bad or clashing values; the top level; KLC_HOST, KLC_CLANG, KLC_KLAUSSCPU_RUNTIME, KLAUSSCPU_LLVM_BIN (transcript and files made; executables as `binary`) | 231 | cli.txt, 79 KB |
| | **in all** | **19,786** | **22 files, 5.4 MB** |

Rules that keep it small and reviewable:
- **IR digests, not IR.** tests/ir.sums is reused as it is: the plain IR of tests/run, tests/hw and
  examples at the three targets, built exactly as suite.rs's `ir_unchanged` builds them, is checked
  against it and not repeated in the records; `--update` rewrites it in suite.rs's order, byte for
  byte what `KL_BLESS_IR=1 cargo test` writes. The first update added the 45 keys of 15 tests/run
  programs added since the last bless (suite.rs only notes a missing key). The other IR (`--checked`
  programs, `--checked` and `-g` at x86_64-linux, tests/debug's `-g`, tests/lsp, stage-edge, the
  guide, README.md) is an `ir D` line in its build record (FNV-1a, this checkout's path masked; all
  stable over the runs below).
- **A run's stdout stays in the program.** tests/run programs already carry their exact stdout and
  status (`// out:`, `// exit:`, `// mmio:`, `// merged:`, `// stderr:`); expect.py checks those as
  run_test does (an `OWN` line when one fails) and stores only the status and the whole of stderr,
  which the programs' lines only sample.
- **Digests where text isn't reviewable:** `doc --markdown`'s HTML, doc trees (a line per file: path,
  mode, links, sha256/16), any output over 16 KiB. The command-line usage, which ~150 cli errors
  repeat after their message, is `{usage}` there and stored once (`cli --help`).
- **Masks** (both when storing and when checking): this checkout's path `{repo}`, the run's working
  directory `{tmp}`, a job's `{job}`, a program's `{scratch}`; times `T s` and /tmp paths in `test`,
  `test --doc` and cli transcripts (sh6.py's `mask_times`); leak counts of the two programs whose
  handlers allocate as they run, and the MMIO trace's address and ids in cpu_user/cpu_syscall
  (sh6.py's `LEAK_VARY`, `TRACE_MASKS`). Copied inputs take the umask's mode (022, set by the tool),
  not the checkout's.
- **Layout:** one text file per family and directory (22 files), records sorted by key, `== KEY`
  then field lines (`status`, `exit`, `err|`/`out|` line by line, `ir`, `tree|`, `same`, ...), a
  blank line between records. One test's expectations: `grep -n tests/fail/x.kl tests/expect/*.txt`.
  tests/expect/README describes the fields.

**Size: 5.4 MB** in tests/expect (the largest: build-fail 2.1 MB of full diagnostics, doc-programs
1.3 MB of tree digests); tests/ir.sums 0.2 MB as before. Under the brief's ~20 MB, so nothing was
trimmed.

### 70.2 The checker

```
klk/tools/expect.py [--compiler K] [--only build,run,...] [--match TEXT]... [--every N]
                    [--update] [--twice] [--jobs N] [--list] [--tmp DIR]
```
- `--compiler` defaults to `$KLC`, else target/release/klc. klk is the `klc` of
  klk/tools/build-tools.sh: `--kind klk` (found by itself from `klc-tools` beside it) sets `KLK_LIB`
  to this tree's lib/ and reads the word `klk` as `klc` in its stderr (and in the cli family's
  stdout, its usage), sh6.py's `named`/`named_all`: the one difference until klk takes klc's name at
  the switch (SH6h), when the rule becomes a no-op.
- Each difference is printed with the stored and the new record as a unified diff (`DIFF`), a key
  with nothing stored as `NEW`, a stored key no job makes (a deleted test) as `STALE` on a whole run,
  a program's own failing lines as `OWN`. Exit 0 iff none; 2 on a harness failure.
- `--update` stores what the compiler gives (only the records run, with `--match`; stale keys are
  dropped on a whole run). `--twice` runs every job twice and reports records that differ between
  the runs (the stability check).
- The four bare-metal `test` records (klctest on the emulator) are skipped, and said so, where
  klausscc or the bare-metal kit isn't there.
- Parallel (a thread per CPU, each job's processes in their own session, killed on a timeout;
  outputs through files with RLIMIT_FSIZE 512 MB and a 4 GB address-space limit, as sh6.py's): the
  tests/run programs that print without end (uart_poll, uart_shell) run with their `// uart-in:`
  through the mock, as the suite runs them, and end.

**Timings** (24 cores, 24 jobs at a time; whole corpus, 19,786 jobs):

| run | wall |
|---|---|
| `--update --twice` with klc (every job twice: the stability check) | 171 s |
| klc against the stored set | 130 s |
| klk against the stored set | 103 s |
| the mutant | 86 s |
| `--every 10` (1,979 jobs), klc / klk | 12–23 s / 25 s |

The machine was shared with other agents' cargo tests throughout. A single test: `--match NAME`,
under a second.

### 70.3 Who regenerates, and when

- **The rule from now on:** a change that alters what users see (a diagnostic's words, a new test
  file, a new library function's doc page, a usage text) runs `expect.py --update` with the compiler
  that has the change, reviews `git diff tests/expect tests/ir.sums`, and commits the records with
  the change. A new test file always needs it (its records are `NEW` until then). Until h2 the update
  is made with klc (the reference) and `expect.py --compiler <klk>` must then pass too; after h2 with
  klk.
- **Branches in flight:** each branch regenerates on its own tree before it merges (its builder,
  with its merge into main's current head), and the merge commit's tree must pass with klc and klk.
  Conflicts in tests/expect/*.txt are not resolved by hand: take either side and rerun `--update` on
  the merged tree. `--match` makes a small update cheap (seconds).
  - **kf10** (klc bug fixes: a few diagnostics, klc's argument and stdout handling, some cli
    messages): expect changes in build records and in cli.txt (the `cli --help` record and the cli
    errors); kf10's builder regenerates at its merge. (z50, whose help text kf10 changes, is an SH5
    probe, outside the stored corpus.)
  - **sh6f1** (the language server): no stored family covers the server; it changes nothing here
    unless it changes klk's diagnostics.
  - **f2/f3**: as any branch.
- **Not a gate yet:** the stored set is not in `cargo test` (the suite is unchanged); SH6s's later
  items or h2 decide whether `expect.py` joins the merge gates. Until then the step that changes
  output runs it.

### 70.4 Gates

Logs ~/.cache/kl-sh6s1-tmp/gates/. klk's `klc`/`klc-tools` by build-tools.sh from 94ec5d3 (tree
clean) with this tree's release klc; the whole-corpus runs under ~/.cache/kl-oracle-full.lock.

| gate | result |
|---|---|
| `expect.py --update --twice` with klc | 19,786 stored; 0 unstable (every record the same on both runs), 0 harness failures, 0 programs failing their own lines |
| `expect.py` with klc (target/release/klc of 94ec5d3) | 19,786 checked, 0 differ, 0 stale, 0 harness failures; exit 0 |
| `expect.py --compiler <klk's klc>` (`--kind klk`, found) | 19,786 checked, 0 differ, 0 stale, 0 harness failures; exit 0 |
| the mutant: klk with check.kl's "non-exhaustive match: ... not covered" made "not handled" (built from a copy of the tree, then deleted; not committed) | 7 differ, exit 1: tests/fail/exhaustiveness.kl, guard_cover.kl, match_errors.kl, range_exhaustiveness.kl, and three of the guide's `fail` programs (guide-03 L484, guide-07 L592, guide-21 L1534); nothing else |
| `cargo test --release` | unit tests 408 passed; tests/suite.rs 16,137 passed, 0 failed (with tests/ir.sums' 45 new keys; suite.rs unchanged) |

While building it, two `--every 10` and `--every 7` samples of klk against klc's records found three
harness faults, fixed before the gates: the `klk` → `klc` reading also rewrote the path
klk/tools/stage-edge/; symbolic links' targets in the trees held the run's directory; a `-g`
executable's digest held its directory. And the first whole update found tests/run/os_args.kl failing
its own line (it looks for its name in `args[0]`): the executables are now named as the suite names
them.

### 70.5 Not covered (for h2's checklist)

- **The language server.** SH6f/g's lsp forms (sh6.py lsp, lsp-live, fault, stress, replayed and
  live sessions) still compare with klc; the stored set has no session transcripts. **h2's checklist
  item:** store the sessions' replies (the `lsp --replay` outputs of tests/lsp/sessions and the
  generated sessions) as expected results the same way before klc goes.
- **Other things the stored set doesn't hold**, each still covered by cargo test's suite (klc) or the
  sh5/sh6/stages forms (comparison with klc) until h2:
  - runs other than x86_64-linux -O0: -O2, checked builds, `-g` executables (their IR digests are
    stored at x86_64-linux), bare-metal runs on the emulator, klausscpu-linux executables (the
    board's tests/board.sh);
  - lldb sessions on tests/debug (the `-g` IR digests are stored);
  - gen-board (its input is ../klaussCPU/MMIO_MAP.md, another repository) and lib/board.kl's
    currency;
  - the Linux backend's shim test (tests/shim: runtime, not compiler output; its program's build is
    stored);
  - the hidden dumps (`dump-ast`, `dump-hir`, `dump-ide`, `--fixes`) and SH5's ownership forms over
    the probes corpus (~/.cache/kl-sh5-corpus): comparison tooling, outside the repository;
  - sh6.py's seeded mutants (fmt, markdown, gen-board) and properties (rename, idempotence);
  - the suite's timing tests (deep chains, wide tuples, KF9's limits).

### 70.6 Merged with main 6fc3279 (2026-12-17)

Main (SH6f1, §68) was merged into sh6s1; the plan conflict was only the two appended sections, kept
in number order (§68, then §70). `expect.py --compiler klc` on the merged tree: 19,800 jobs, 14 NEW
and nothing else: the `fmt-repo` records of the klk files SH6f1 added (json.kl, lsp.kl, lsp_*.kl
(11 files), super.kl). Explained by main; no DIFF, STALE or OWN. Regenerated with `--update` using
klc (only tests/expect/fmt-repo.txt changed, +42 lines), commit 3d887f9. Then klc: 19,800 checked,
0 differ; `--compiler <klk>` (build-tools.sh output of the merged tree): 19,800 checked, 0 differ.

## 71. SH6f2: the language server's hover and navigation in Kl (2026-12-17)

SH6f2 is one of the two parallel steps that finish the server (§60.2): `textDocument/hover`,
`definition`, `implementation`, `references` (KF10's), `workspace/symbol` and
`semanticTokens/full`. Completion is SH6f3's (beside it, from this step's first commit), and
rename, prepareRename, signatureHelp and codeAction are SH6g's.

### 71.1 As built

- **klk/lsp_common.kl** (the first commit, f6300ce, which SH6f3 starts from): klc's lsp.rs
  helpers from `import_spans` on that more than one family uses (`def_at`, `smallest_expr`,
  `show`, `signature`, `generics_text`, `doc_comment`, `def_span`, `type_functions`,
  `variant_text`, the device texts, completion's `item`), the shared parts of lsp_traits.rs
  (`trait_fn`, `impl_words`, `inst_text`, `bounds_text`, `trait_decl`, `method_detail`,
  `trait_items`, `traits_seen`, `param_bounds`, `enclosing_trait`/`impl`) and of lsp_rename.rs
  (`idents_in`, `def_name`, KF10's `impl_headers` and `name_tokens`).
- **klk/lsp_traits.kl**: the rest of lsp_traits.rs that hover and navigation use
  (`conversion_at`, `assoc_here`/`assoc_target`, `method_role`, `op_at`/`op_targets`/
  `op_hover`/`op_uses`, `family`, `implementations`, `self_hover`). Completion's parts
  (`assoc_items`, `missing_methods`, ...) are SH6f3's.
- **klk/lsp_iter.kl**: lsp_iter.rs (`unwritable`, `builtin_instance`, `held_iterators`,
  `definition`).
- **klk/lsp_lifetimes.kl**: lsp_lifetimes.rs but its quick fixes (hover, definition, references
  of a lifetime or label, semantic tokens, the signature with elided lifetimes named). Its
  binder and position machinery (`of`, `Lifetimes`, `Binder`, `Pos`, `positions`, `Edit`,
  `label_of`, `label_uses`) is `pub` for SH6g. Shapes that differ from klc's: `Lifetimes.at`
  gives an index (-1: none), `of_binder` indices; `positions` takes a type of `a.tree.types`;
  `Pos.written` is an `ast.Ident` (a symbol id); klc's `(Span, String)` edit is `Edit{span,
  text}`. The document is lexed again with its own `Syms` (the analysis' isn't written).
- **klk/lsp_hover.kl** (hover, `describe` and the view, closure, parameter and two-lifetime
  texts), **lsp_nav.kl** (definition, implementation, references, rename's `import_at`),
  **lsp_symbols.kl** `workspace_items`; lsp_tokens.kl calls lsp_lifetimes.

### 71.2 Decisions

1. **What the analysis keeps.** klc's methods read the merged module (`a.module`), and klk's
   checker frees the bodies. The front hook (pipeline.kl `LSP_FRONT_HOOK`, which now also
   passes the `merge.Modules`) captures, before checking, the merged module, its modules, the
   names (`Syms`) and the tree without expressions (`lsp_base.capture`), and the labels (klc's
   rename `labels`, walked there since the bodies go: `Analysis.labels`). The declarations
   (klc's `decls`) are made after the analysis. `pipeline.analyze_text` returns the end type
   table whole (`Analyzed.tys`, `Analysis.tys`).
2. **Index tables.** klc's one `Index` is klk's index plus two snapshots: type parameters and
   traits from the top one (`lsp_base.top`), structs, enums and closures from the end one
   (`lsp_base.end`); types are ids of `a.tys`. An `impl` lookup (`impl_for`,
   `impl_for_inst`) uses `a.tys`, which has the interner the snapshots lack.
3. **The families take the analysis writable** (`*Analysis`; lsp.kl `analysis_mut`): naming a
   type (`Tys.show`) can make one. Signature change for SH6f3: lsp_complete's stub takes
   `*Analysis` too.
4. **References are KF10's** (`impl_headers`, then `name_tokens` instead of sort and dedup).
   KF10 (branch kf10) wasn't on main when this step was gated: see 71.3.
5. **`viewed_struct` without F8 forms** in lsp_lifetimes' `signature`: klc's `Index::defs` has
   none, so it sets `a.tys.f8 = false` around the call and restores it.

### 71.3 Gates

On 8364101, binaries by build-tools.sh (~/.cache/kl-sh6f2-tmp/bin3), sessions generated for this
checkout (`sh6.py sessions --sessions ~/.cache/kl-sh6f2-tmp/sessions`: 6,576, plus the
committed ones), `--mask` of the methods still SH6f3's and SH6g's (completion, rename,
prepareRename, signatureHelp, codeAction). Hover, definition, implementation, workspace/symbol,
semanticTokens/full and documentSymbol are compared. Whole forms under the oracle lock.

KF10 wasn't on main (main 6fc3279), so references were judged against klc built from kf10
(31e1923, ~/Documents/src/kl-kf10's target/release/klc, copied): the `lsprefs` row masks every
other method, and the other forms mask references. After KF10's merge, references need no mask (a merge condition: 71.4).

| gate | result |
|---|---|
| sh6.py lsp (references masked) | 6,774 jobs, 0 differ, 0 harness failures |
| sh6.py lsp, references alone against kf10's klc | 6,774 jobs, 0 differ, 0 harness failures |
| sh6.py lsp-live | 678 jobs, 0 differ |
| sh6.py fault | 519 jobs, 0 differ (115 klk-only faults) |
| sh6.py batch | 296 jobs, 0 differ (86 klk-only faults) |
| sh6.py stress | 3 jobs, 0 differ |
| sh6.py props --parts lsp, every 4th (no crash at the sessions' positions) | 1,644 jobs, 0 differ |
| sh6.py ide / onoff, every 10th | 668 / 668 jobs, 0 differ |
| lsp_lifetimes alone (drive.py at every column, 378 files: tests/lsp, the lifetime, label and view-struct tests of tests/run and tests/fail, 60 guide examples, 7 written for it) | 0 differences over ~13,100 lifetime and label requests, ~6,000 signature hovers, every file's semantic tokens |
| `fixedpoint.sh --quick --dumps` (on afe4c1c; main.kl unchanged since) | holds; peaks 118,900 / 120,380 KiB (ceiling 120,832, not raised; SH6f1's were 119,724 / 119,924); dumps B, C, D identical |
| `cargo test --release` (klc's sources unchanged) | unit 408 passed; suite 16,137 passed, 0 failed |

The klausscpu-linux peak rose 456 KiB against SH6f1's own measurement; that is not what
this step keeps. (Corrected by the review, MINOR 1: `analyze_text`'s kept `Tys` and the
hook run only in the server, and `klk build` never calls either; the lsp_*.kl modules aren't in
klk/main.kl's program.) What reaches klk/main.kl's program is pipeline.kl's ~15 lines of
source, the *input*. The review's A/B, the same klk compiling main 6fc3279's tree and then
this branch's (`--pinned --emit-ll`, three runs each, KiB): klausscpu-linux 120,144 / 119,928 /
120,040 against 120,264 / 119,960 / 120,080 (+40 to +120); x86_64-linux 117,424 / 117,136 /
116,592 against 119,248 / 119,040 / 118,920 (about +2 MB, in `lower`: the IR is only 6.9 KB
longer, so this is the allocator's layout reacting to a slightly larger input; the check
phase's high-water mark went down, 115,512 to 113,064). The peak is chaotic at the scale of
the headroom (1-2 MB from a few lines of input), so 452 KiB left under the ceiling is no
more stable than that. The server's runtime cost isn't in the fixed point.

### 71.4 Review fix-up (2026-12-17; review ~/.cache/kl-sh6f2-review/review.md: no BLOCKER, no MAJOR, 3 MINOR, 3 NIT)

| # | status | what changed |
|---|---|---|
| MINOR 1 | fixed (text) | 71.3's cause of the peak rise is corrected there: the input grew, not what the step keeps; the A/B against main is in 71.3 |
| MINOR 3 | fixed | `sh6.py columns` (below; also a row of 61.2's form list and 61.5's list of forms) |
| MINOR 2 | recorded, no code change | below |
| NIT 1 | recorded as a merge condition | below |
| NIT 2, 3 | nothing to fix | see the review: `a.tys.f8`'s toggle wraps one expression with no early return, Kl has no unwinding, and `a.tys` belongs to one analysis |

**The `columns` form.** Hover, definition, references (`includeDeclaration` on every other
column) and implementation at every UTF-16 column of every line, and one column past each
line's end, then documentSymbol and semanticTokens/full, over a fixed sample, each session
through `klc lsp --replay` (`--mask` as for `lsp`; the output is read whole, since a masked
answer cut at 16 MiB would be compared raw). The sample: every file of tests/lsp and
tests/lsp/sites; each tests/lsp program both ways round (the program with its modules open, and
each module with the program open); the device files tests/hw/{irq_ack,fields,wait_change},
tests/run/{traits_shadow_device,methods_register}; lib/uart.kl and lib/text.kl as documents;
8 tests/fail and 24 tests/run files (every Nth by name, under 6,000 bytes); the two CR LF files
of tests/fmt (read with `newline=''`, sent as they are), two tests/lsp programs made CR LF, one
made lone CR, and three made astral (`/*😀𝔘é*/` before the code on odd lines, `// 😀𝔘é` after it
on even ones). The scenarios (the review's scen.py): a module open with unsaved text, a CR LF
module, the program, a module that isn't open, workspace/symbol (unsaved module); edits between
analyses; the module before its program (`Files.context`) and the program closed; broken text
and back, a target change; an open library file (lib/text.kl) with unsaved text, a program using
it, the file closed, lib/iter.kl; a module using a device without `use`, swept before the
program is open, while it is, and after it is closed. 93 sessions, 538,894 requests, about 35 s
with `--jobs 6` on this machine (far under the 10-minute bound; raise the sample, not the
bound, if more is wanted).

Gate, on 2bf5583 + this fix-up, klk built by build-tools.sh: against this branch's klc with
references masked: 93 jobs, 0 differ, 0 harness failures. Against kf10's klc (31e1923), nothing
masked, references included: 93 jobs, 0 differ, 0 harness failures. As a control, this branch's
klc against kf10's klc, nothing masked: 22 differ (references: the KF10 fix), so the form does
see a difference. `cargo test --release --bins` (the unit tests; klc's sources unchanged; `--lib` doesn't exist, klc is a binary crate): 408 passed, 0 failed.

**MINOR 2 (a possible later improvement, not done).** The hook clones the merged module,
`Modules`, `Syms` and every tree table but the exprs *before* the checker runs, so the front
end's copies and the clones are both alive at the checker's peak: about 18 MB more per analysis
in the worker. Hover on klk/main.kl, main's klk server against this branch's (2 runs each,
worker plus supervisor): after the analysis RSS 135.8 to 153.5 MB, high-water mark 164.8 to
182.4 MB. With 4 documents open (main.kl, pipeline.kl, check.kl, types.kl) and main.kl changed
repeatedly: steady RSS about 350 to 430 MB, high-water mark 374 to 456-464 MB (about 20 MB more
per analysis held). Still far below klc (495 MB for main.kl alone, 1.47 GB in the 4-document
scenario), and bounded: 20,000 mixed requests on klk/main.kl took RSS from 153.4 to 156.4 MB,
and 12 change-and-hover cycles stayed within 420 to 442 MB. The optional fix: keep the labels
walk in the hook (it needs the bodies), and have `analyze_text` hand back the tree without its
exprs, the module, `Modules` and `Syms` by *move* after the analysis instead of cloning them
before it. That also removes a latent trap: the captured `Syms` is a snapshot from before
checking, so a later method reading a name the checker interned afterwards would index out of
range (it can't today: the index keeps names as strings; until then, `a.sy` has only the names
interned by the merge).

**Merge conditions (NIT 1).** Merge KF10 first (the `lsprefs` row compares against kf10 at
31e1923, and kf10 also changes klc's lsp.rs and lsp_rename.rs; a further KF10 fix-up makes that
comparison stale). Then, on the merged tree, run `sh6.py lsp` with only SH6f3's and SH6g's
methods masked and **references unmasked**, and `sh6.py columns` with references unmasked,
before SH6f2 merges. KF10 also adds lines to klk/main.kl's program, so run `fixedpoint.sh
--quick` on the merged tree too, with the ceiling decision ready (raise it, or §67's option 2:
dumpide and the printer-only parts out of klk/main.kl's program).

## 72. SH6f3: the language server's completion in Kl (2026-12-17)

SH6's step f, its third part (§60.2: the server split; §68's foundation), beside SH6f2 (hover and
navigation, branch `sh6f2`). Branch `sh6f3` from f6300ce (SH6f2's shared helpers, lsp_common.kl,
on main 6fc3279). Built by Opus. **No language change, no klc change.**

### 72.1 As built

| part | where | Kl lines |
|---|---|---|
| klc's lsp.rs completion section: `complete`, `visible_locals`, `closure_probe`, `members`, `trait_members`, `in_bounds`, `declares_generics`, `params_in_scope`, `module_names`, `pub_items`, `use_list`, `in_type_position`, `number_trait_items`, `type_trait_items`, `complete_member`, `receiver_movable`, `open_trait_args`, `complete_types`; lsp_sig.rs's `in_header` (a copy: lsp_sig.kl is SH6g's) | klk/lsp_complete.kl | 2,131 |
| lsp_traits.rs's completion parts: `trait_name_completion`, `without_line`, `missing_methods`, `inherent_consts`, `assoc_items`; the probes, the tokens before the cursor (lsp_sig.rs `tokens`), items with more members | klk/lsp_complete_traits.kl | 733 |
| the dispatch: the open documents' texts for the probes | klk/lsp.kl | +8 |

klc has no `completionItem/resolve` (its `completionProvider` has no `resolveProvider`), so there is
none to port. No function of lsp_common.kl, lsp_base.kl or lsp_server.kl was changed.

### 72.2 Decisions (Claude's, for Graham to review)

1. **The probes' open texts.** klc's probes (`analyze(uri, &t, target, &a.open, ...)`) read the
   modules among the open documents from `a.open`, which holds their texts. klk's `Analysis.open`
   holds only paths and URIs, so lsp.kl's dispatch puts the open documents' texts in
   `lsp_complete_traits.OPEN_TEXTS` for the request (and empties it after). Every change, open or
   close drops every analysis (`invalidate`), so these are the texts the analysis saw. This keeps
   lsp_base.kl's `Analysis` as SH6f2 has it (no shared struct changed); SH6g's probes (signature
   help, rename) can call the same `lsp_complete_traits.probe`, or the field can move onto
   `Analysis` at the merge. A probe is not a document analysis: no `KLK_LSP_FAULT` count, as klc's
   `session::document` counts only `with_analysis`.
2. **Types are ids of their own table.** A probe's members are found and shown through the probe
   (klc's `members(&p, ...)`). The exception is the locals of a closure probe, which klc shows with
   the document's analysis (`show(a, &l.ty)`): its `Type` values carry the probe's struct ids, which
   the document's tables then name (a closure's `{closure@...}` can be another closure's). klk
   copies the type into the document's table with its ids kept (`transplant`) and shows it there.
   Found by the targeted sessions (below): one differing answer before, none after.
3. **One table for the trait questions.** `satisfies`, `impl_for`, `head_of`, `impls_of`,
   `trait_map` and `dyn_closed` run on the analysis' end table (`a.tys`), while klc's
   `Index::defs()` has the traits and parameters as at `top_level` and the structs and enums as at
   `enums`; the lookups of definitions use `lsp_base.top`/`end` as SH6f2's code does. No session
   shows a difference.
4. **`missing_methods`' declarations** use lsp_common.kl's `decl_in`, which reads the index's copy
   of a signature: the probe's copy is given the substituted parameter and result types for the
   call and then given back (klc builds a changed `Sig`), so the shared function is unchanged.
   `impl_method_types` is check.kl's `impl_method_type` again, on the probe's table.
5. **Rust's string semantics** where completion depends on them: `trim`/`split_whitespace` by
   Unicode white space (unicode.kl), `Path::parent`, component equality and `extension`/`file_stem`
   for `use `'s module names, `max_by_key`'s last maximum, stable sorts.
6. **Copies of klc's lists** private to other klk modules (jlib's `SLICE_METHODS`, the `f64`
   constants' names, `Bound::ALL`, `BUILTIN_VARIANTS`, `KEYWORDS`, `TYPES`).

### 72.3 Targeted sessions (not a gate)

~/.cache/kl-sh6f3-tmp/compgen.py writes completion-heavy sessions: per program, completion at 50
tokens and after up to 40 `.`, then 31 snippets typed on top-level lines and 46 inside blocks
(each twice, and with text after the cursor: `impl `, `#[derive(`, `#[allow(`, `trait Zz: A + `,
`fn g<T: `, `where `, `use `, `use cmp.{`, `Iterator<Item = u8, `, `box dyn `, `<u8 as `, `Self.`,
`f64.`, `u8.`, `<u8 as From<u8>>.`, `2.0.`, `1..=3`, `Some(1).`, a `[dyn]str`, a closure in a
call, ...), and inside each `impl Trait for X {` an empty line, `fn `, `fn f`. Two corpus samples
(every 20th program, 144 sessions each, seeds 1 and 7) and three programs of its own
(~/.cache/kl-sh6f3-tmp/progs: inherent constants, a `Display` with its `Formatter`, a device
register with `trigger`, a module's `pub` items, enums, traits and variables), against klc with
`sh6.py lsp`: 342, 342 and 207 jobs, 0 differ (the first, before decision 2's fix: 1 differ).

### 72.4 Gates

On 5e36203 (klc-tools built by build-tools.sh from a clean tree, sources 31736a21), the mask
being the methods still SH6f2's or SH6g's (hover, definition, implementation, references,
semanticTokens/full, workspace/symbol; signatureHelp, prepareRename, rename, codeAction), so
`textDocument/completion` is judged:

| gate | result |
|---|---|
| `sh6.py lsp` (whole) | 6,774 jobs, 0 differ, 0 harness failures |
| `sh6.py lsp-live` | 678 jobs, 0 differ |
| `sh6.py fault` | 519 jobs, 0 differ (klk-only faults 115) |
| `sh6.py batch` | 296 jobs, 0 differ (klk-only faults 86) |
| `sh6.py stress` | 3 jobs, 0 differ |
| `sh6.py props --parts lsp` (no crash at the sessions' positions, completion among them) | 6,576 jobs, 0 differ |
| `fixedpoint.sh --quick --dumps` | holds; peaks 119,236 / 119,884 KiB (ceiling 120,832, not raised); dumps B, C, D identical |
| `cargo test --release` | unit 408 passed; suite 16,137 passed, 0 failed |

### 72.5 Review fix-ups (SH6f3's built review: 0 blocker, 0 major, 2 minor, 3 nit)

- **MINOR 1 (fixed).** `module_names` read `fs.read_dir`'s raw names; klc takes `to_string_lossy` of the stem and the
  file name, so a file `\xff\xfe.kl` gave `U+FFFD U+FFFD` in klc and raw bytes (invalid JSON) in klk. Now the name goes
  through `dump.lossy` before `near`. The other places completion shows a file or directory name hold none from the
  file system: the open documents' paths come from URIs (strings), and the library copies' names are klc's constants.
- **MINOR 2 (accepted divergence, no code change).** A real checker panic inside a completion probe (`without_line`,
  `closure_probe`) kills klk's worker, so the supervisor answers -32803; klc's `analyze` wraps its front end in
  `catch_unwind`, so a probe that crashes is a failed probe and the completion is still answered (after
  `session::panicked()`). It needs a checker crash, itself a bug to fix. SH6g's probes (signature help, rename) raise the
  same question and take the same divergence unless a way is found (for example the worker announcing a probe so that
  the supervisor can give the request again with the probe poisoned). `KLK_LSP_FAULT` and `crash:` count document
  analyses only, so nothing tests this.
- **NIT 1.** `trait_members` indexes the top-level table's impl list with an index from `a.tys`: a comment says the two
  lists are identical (nothing after `top_level` pushes to `traits.impls`).
- **NIT 2.** `OPEN_TEXTS` stays a global of lsp_complete_traits.kl. **SH6g should move it onto `Analysis`** when it adds
  probes (a caller of `probe` that forgets to set it indexes out of range and kills the worker).
- **NIT 3.** A comment above the copied lists names klc's source for each (file and line), so drift is easy to check.
- **Gaps.** `klk/tools/sh6_compl.py OUT [--every N]` (self-contained, no form of sh6.py; its programs are
  klk/tools/compl-progs/d3a..d3d) writes the review's completion sessions into OUT/gen: the targeted programs as LF,
  CRLF, no final newline and with the modules open (astral characters, positions past the end and mid-surrogate,
  strings and comments, `::`); corpus programs with astral prefixes, CRLF or no final newline; the same on files of
  20,000 bytes and over (up to 120,000; compgen skips them); valid documents with a closure head split onto its own
  line (the closure probe on a text that differs from the document, checked through mono); and a directory of odd file
  names (OUT/files/odd, with the bytes ff fe). Gate: `sh6_compl.py OUT; sh6.py lsp --sessions OUT --mask ...` (default
  every 10: 388 sessions, 586 jobs with the committed ones, under a minute at 8 jobs).

## 73. A klk checker fix: a call of a global `var` (2026-12-17)

Found by the SH6f3 review (~/.cache/kl-sh6f3-review/kf-var-call.kl), on main too, in `klc build`
and `check` as well as the server. Branch `varcall` from main 6fc3279. Built by Opus.

**The difference.** `var a: i32 = f(); var f: i32 = 0;`: klc says "`f` is a variable of type
i32, not a function"; klk said "`f` is a `var`, so its value isn't known when the program is
compiled", with its note.

**The cause.** klc's `call` (check.rs, the `A::Name` callee) looks the name up as a local, then
as a global, and checks the callee's **type** first: a type that can't be called is "a variable
of type T, not a function"; only a callable type, a function value or a type not known yet (a
`var` without a type: `None`, so `Type::Error`, flexible) goes on to `expr`, whose `A::Name` arm
refuses a `var` in a constant's value. klk's `name_call` (klk/check.kl) refused a `var` callee in
a constant's value by its name before looking at its type (SH2b2-7's "whatever its type"),
so it gave the `var` diagnostic where klc gives the type's. klc isn't wrong: both are errors, and
a callee's type refusing the call first is what a body's call does too; so klk copies klc.

**The fix.** The early refusal is gone from `name_call`: a global callee goes through the pending
check, `callable`, the `Fn`/flexible test and then `expr` (`global_ref`, which refuses the `var`
and records the callee for the IDE, as the removed branch did by hand), then `call_value`, which
checks the arguments with no expected type on an error callee as klc's does.

**Variants checked** (klc's `build` against klk's, byte for byte: 27 programs, before and after).
Differed before, equal now: a typed `var` declared after its use and before it; in a `let`'s
value; with arguments (each still checked, a `var` among them refused); a `bool`, a struct type;
inside an array literal and a struct literal; in an array's length; another module's `var` by its
path (`m.f()`) and by a `use`d name. Equal before and after: a `var` without a type (before and
after its use: the `var` diagnostic in both), a `var` of a function type (the `var` diagnostic),
a `let` global (typed or not, before or after: "cannot call a value of type T", through
`call_value`, both), a call through a field and a method call on a `var` (refused as a `var`
through the base), a C global (`extern var`), a call with type arguments, and a call in a
function body (declared before or after: "variable of type T" in both).

**Tests.** tests/fail/varcall_global_var.kl (the review's case and the variants, with the cases
that stay `var` diagnostics), varcall_array_len.kl, varcall_module/ (main.kl, m.kl).

**Gates** (binaries by build-tools.sh at dcb801c, tree clean):

| gate | result |
|---|---|
| the review's kf-var-call.kl and the 27 variants, klc against klk byte for byte | all equal (10 differed before) |
| `stages.py build --every 16` | 328 programs x targets: IR identical 223, differ 0, WRONG 0, failed 0, UNSOUND 0 |
| `stages.py verdict --every 8` (`--klc` this checkout's) | diag equal 7,491, pending 0; exit 1 on 7 harness failures, the same with main's klk (6fc3279): 6 text-differs against the cache's klc (main 7dbe4b3: the built-in library list before SH6a's `fs`, `child`, as in §67's gates) and the guide's 21-reference_1534 now refused by both (the ratchet's floor, not this step) |
| `stages.py own --every 8` | exit 0 (own-diags equal 322,414) |
| `sh6.py ide` / `fixes`, `--kind klk --every 4` | 1,669 / 2,548 jobs (126 fixes), 0 differ, 0 harness failures |
| the same at `--every 1` (no probes) | 6,686 / 10,186 jobs (505 fixes), 0 differ, 0 harness failures |
| `fixedpoint.sh --quick --dumps` | holds; peaks 118,748 / 119,952 KiB (ceiling 120,832, not raised); dumps B, C, D identical |
| `cargo test --release` | unit 408 passed (the lsp fuzz 3,417 s); suite 16,140 passed, 0 failed (the three varcall tests among them) |

(The sampled `build`, `verdict`, `own`, `ide` and `fixes` runs were made without the oracle lock;
the unsampled `ide`/`fixes` runs should have taken it and didn't.)

## 74. SH6g: rename, signature help and quick fixes in Kl; probes told to the supervisor (2026-12-17)

SH6's step g, the language server's last methods (§60.2; §68's foundation; §71's and §72's shared
helpers). Branch `sh6g` from int2 8c9c2f7 (main 6fc3279 + KF10 + SH6f2 + SH6f3 + §73). Built by
Opus; signature help by a second Opus agent on `sh6g-sig`, merged. **No language change.** One klc
change: a hidden fault, `KLC_LSP_FAULT`'s `probe:N` (decision 1). With this step klk's server
answers every method klc's does; the server is judged whole, nothing masked.

### 74.1 As built

| part | where | Kl lines |
|---|---|---|
| klc's lsp_rename.rs: `prepareRename`, `rename` (and a lifetime's), what is under the cursor and why it can't be renamed, the occurrences, the shorthand fields written out, `clash` (locals, associated items, trait methods, methods, fields, variants, type parameters, module items), `unchecked_names` with `syntax_spans`, the edited program checked again (`edited`, `Mapper`, `verify_with`), `programs_using`, `edits_json`, `same_def`, `fix_checks` | klk/lsp_rename.kl | 2,607 |
| klc's lsp_sig.rs: `textDocument/signatureHelp` (the second agent) | klk/lsp_sig.kl | 1,138 |
| klc's lsp_fix.rs: `textDocument/codeAction` (the kind filter, the range, the document's and its program's diagnostics), `offers`, `use m;`, `pub`, `shows_private_type`, `text_edit` | klk/lsp_fix.kl | 599 |
| the server's own quick fixes: lsp_lifetimes.rs's `name_it_fix`, `setter_fix`; lsp_iter.rs's `collect_strings`, `deref_twice`, `holder_param`, `holder_result` (each with its `lspfix/` site key) | klk/lsp_qfix.kl | 793 |
| the probes told (`Q N`/`q`), `probe:N`, the `probes` control, the restore's count | lsp_log.kl, lsp_base.kl, lsp_server.kl, lsp.kl, super.kl | +71, +49, +28, +39, +69 |
| additive: `pub` on lsp_common `item_key`, lsp_nav `import_at`, lsp_complete `visible_locals`/`KEYWORDS`/`TYPES`/`VARIANTS`, lsp_base `diagnostic`; `lsp_base.probe_analysis` | | |
| `OpenRef.text`: the open documents' texts on `Analysis.open` (§72.5 NIT 2); `lsp_complete_traits.OPEN_TEXTS` gone, completion's `probe` reads `a.open` | lsp_base.kl, lsp_server.kl, lsp_complete_traits.kl, lsp.kl | |

### 74.2 Decisions (Claude's, for Graham to review)

1. **Probes are told to the supervisor (the faithful option; §72.5 MINOR 2 closed).** klc's
   `analyze` catches a checker panic in every analysis, a probe's too: the probe is the failed
   analysis ("klc's checker failed ..."), `session::panicked()`, and the request is answered. klk
   can't catch, so every analysis that isn't a document's goes through one function,
   `lsp_base.probe_analysis` (completion's and signature help's probes, rename's fresh analysis,
   the programs it scans and the edited program it checks, a quick fix's check), which tells the
   supervisor `Q N` (the request's Nth probe) and `q`. A death between them: the supervisor gives
   the request again (as after an analysis death: counted once, absorbed), preceded by a control
   `{"op":"probes","fail":[N...]}`; the worker makes those probes klc's failed analysis and logs the
   panic. Probes are numbered within the request and the analyses before them are cached, so the
   numbering is the same when the request is given again; each death fails one more probe, so it
   can't loop. The supervisor counts the probes across workers (the restore's `probes`) and takes
   back a re-given request's. To test it, klc gets a hidden fault `probe:N` (lsp_log.rs: the Nth
   analysis outside `with_analysis` panics inside its `catch_unwind`), klk the same in
   `KLK_LSP_FAULT`, and sh6.py's fault form a session's probe deaths (`probe_count` by bisection
   like `analysis_count`; `probe:1`, the middle, the last, two in a row, one with an analysis
   death). The other option, extending the divergence, would have left rename (which analyses
   whole programs again) answering -32803 where klc renames. Cost: ~250 lines over five files.
2. **`syntax_spans`' `within` units by parsing again.** klc walks the bodies of `a.module.items`;
   klk's analysis keeps no bodies (§68), so `unchecked_names` parses again only the files it
   searches (those holding the old or new name) and walks their items' bodies as klc does (`fn`,
   handlers, `every`, globals' values; not trait or impl items). The spans are the same (each file
   lexed at its base).
3. **One `Edit` list, Rust's orders.** Edits are sorted by path component-wise (Rust's `PathBuf`
   order) then start; the shorthand fields' adjusted spans; `{:?}` of a definition for the
   comparison after the edits is ide.kl's `def_debug`. Rename's analyses are a list with the
   document first (`first` = 1 when the scan has it), as klc's `use_doc`.
4. **lspfix sites.** Each of the ten server fixes carries its key (`lspfix/lsp_fix.rs:offers#1`,
   ...) in `Offer.site`. klk's places of these keys are reached, in `sites --count --kind klk`, by
   the sessions' code-action titles klk's server offers (the same patterns `LSPFIX` uses for klc's
   reach), since the key isn't in a code action. With klk's keys in the map `LSPFIX_EXEMPT` no
   longer applies.

### 74.3 Gates

These ran on 11e224c, with binaries built by build-tools.sh from a clean tree (sources 8143a73a) and klc 369248e2 (this branch's, with `probe:N`). Sessions were generated for this checkout (6,580).

| gate | result |
|---|---|
| `sh6.py lsp` (whole, nothing masked) | 6,778 jobs, 0 differ, 0 harness failures |
| `sh6.py lsp-live` | 678 jobs, 0 differ |
| `sh6.py fault` (with the probe deaths) | 578 jobs, 0 differ, 0 harness failures (klk-only faults 114) |
| `sh6.py batch` | 338 jobs, 0 differ (klk-only faults 88) |
| `sh6.py stress` | 3 jobs, 0 differ |
| `sh6.py columns` | 93 jobs, 0 differ |
| `sh6_compl.py` sets (384 sessions) | 582 jobs, 0 differ |
| signature help's own targeted sets (second agent, on `sh6g-sig`) | 0 differ over ~55,000 signatureHelp requests |
| `cargo test --release` (quiet machine, rerun) | unit tests 411 passed, 0 failed (`kf9_tests::long_matches_are_quick` ok; 3,145 s, `fuzz_every_position` the long one); 4 passed; suite 16,141 passed, 0 failed |
| `props --parts lsp` | 6,580 jobs, 0 differ, 0 harness failures |
| `props --parts rename` | first run 3,471 jobs, 2 differ: `helper` renamed in tests/lsp/rename/main.kl also edits other.kl (another program using util.kl), which no reference of main.kl's program covers. klc's own rename gives the same two (the same run with klc as the subject), so the check was too strict: `rename_vs_references` now judges only edits in files that have a reference. Rerun: 3,471 jobs, 0 differ, 0 harness failures |
| `sites` (map regenerated, 12cec9f: 286 sites, lines moved; did_you_mean 33, fix 92, ide 151, lspfix 10) and `sites --count --probes 1 --kind klk` | 286 in the map, 284 reached, 2 unreached (both allowed), 0 reached but not in the map, no NO KLK SITE (`LSPFIX_EXEMPT` no longer applies: klk has `lspfix/` keys, so `lsp_started` is true and the exemption is off); fix kinds 44, all offered by a session; 5,318 code actions in 6,778 sessions. klk: 303 places of 286 keys, 295 reached, 8 unreached, 0 not allowed; exit 0. The first run failed with two unreached places, `analyze_text`'s `ide.held_results/check.rs:check#1` and `ide.dropped/drops.rs:hover_texts#1` (pipeline.kl, the server's analysis path, SH6f1): the forms run klk as dump-ide, check --fixes and dump-ast, never as the server, so no session can reach them in this count; listed in sh6-unreached.txt as `place` lines (the other place of each key is reached; the server's hovers are compared by `sh6.py lsp`) |
| `fixedpoint.sh --quick --dumps` (klc-ref, klc 369248e2) | holds; peaks 119,608 / 119,972 KiB (ceiling 120,832, not raised); chunks gone 7 of 8; dumps B, C, D identical |

### 74.4 VS Code

The repo already has a headless harness, editors/vscode-test/run.sh. It uses gjs with a stubbed vscode API (e2e.js) and drives the extension's real providers against a real `klc lsp`; rename, quick fixes and signature help are among them. To drive it against klk, the setting `kl.klcPath` (which e2e.js fixes as target/debug/klc) has to point at build-tools.sh's `klc`, and the steps needing klausscc and lldb-dap have to be skipped or kept. Driving the real VS Code headless would take node and npm (neither is installed), `@vscode/test-electron`, `xvfb-run` (installed) and a VS Code build. The snap `code` may not work with test-electron, which downloads its own build. Nothing was built here.


### 74.6 Review fix-ups

The SH6g review (Opus, ~/.cache/kl-sh6g-review/review.md) found one MAJOR, two MINORs and a NIT.
Branch `sh6g-fix` from sh6g c46bdc4: efa0f51 (KF11), 451d4de (MAJOR 1, MINOR 2, NIT 1).

- **MAJOR 1: a re-given request's failed probes outlived it** (super.kl). `probe_fail` was cleared
  only at a message's `S`. A request given again after a probe death (`probes` control) that
  then died after its answer (`write:`: the supervisor answers klc's -32803; `answered:`: the
  answer was relayed whole) took `from = k + 1` and kept the list, so `restore_batch` sent the
  control again in front of the next request, whose probe of that number became klc's failed
  analysis. `recover` now clears `probe_fail` on every path that doesn't give the request again
  (`from > k`), and in a publish's death (no request is given again). The other paths were
  checked: the restore's own death gives the same batch again (the request first: the list is
  right), and a death between messages resends from `done` (the re-given request only when it
  hasn't started, else its `S` cleared the list). Lockstep hid it: each `kl/sync` request
  consumed the stale list. The review's reproductions (`batchf.py specs/pfb.py
  'probe:3,write:textDocument/rename:1'`, and `answered:`) now match klc, with `probe:10` with
  `write:`/`answered:` of rename 2, `probe:3,write:...:1,probe:10`, every probe of rename 1, and
  `probe:3,request:...:2`; lockstep (`fault.py` on pf.py) is unchanged.
- **MINOR 2: the batch form's probe specs** (sh6.py `probe_specs`, the batch form only). Per
  session, for the first and the middle probe, `probe:N,write:M:i` and `probe:N,answered:M:i`
  for the request holding probe N, and every probe of the first probing request dying (up to
  16). `probe_owner` finds the request from klc's own log of a replay with `probe:N` (the
  message before `! panic`; at most ~6 more replays a session). The batch judge takes a mixed
  spec (a klc fault with klk's own `answered:`): klk must report one panic more for each
  klk-only part, then the panics are left out of the comparison.
- **MINOR 1 → KF11: the open documents' order** (a klc bug, fixed in klc and klk under Graham's
  rule). klc kept the open documents in a `HashMap`, and `open_docs()` followed its order. It
  decides the first failure `programs_using` reports among open documents outside the module's
  directory, and which text `find(same_file)` reads for a file open under two URIs (`analyze`'s
  module reader, `programs_using`, `edits_json`, `file_uri`). `open_docs()` is now sorted by URI
  (lsp.rs), and klk's (lsp_server.kl, opening order before) too. Every other `docs` iteration in
  src/lsp*.rs was sorted already (KF8's publish, `program_of`, `workspace_symbols`) or sets flags
  or looks up (`values_mut`, `get`, the `programs` map); `CANONICAL` is only looked up. KF8's
  audit (§56) missed this one: the iteration is collected into a Vec, and the order matters only
  downstream.
  - **Found with it, a klk bug:** klk's `same_file` compared paths as strings, where klc's
    `Path` equality compares components, so `file:///d/./util.kl` (or `//`) wasn't the file
    `/d/util.kl` when neither was on disk, and a program's module wasn't read from that open
    document. It compares `components` now (lsp_base.kl).
  - **The test:** lsp_tests.rs `open_documents_in_order_of_their_uris` and its session
    tests/lsp/sessions/open_documents_in_order_of_their_uris.log (imported with `sh6.py
    import`): six broken documents mentioning `util` opened out of order (x0.kl is named), and
    util.kl open as `./util.kl` too (main's diagnostics read its text). The previous klc gave 4
    different transcripts of it in 5 replays, this one 1; the review's hm.py: x5/x1/x4/x5/x4
    before, x0 always now, as klk.
  - (OPEN_ITEMS' "KF11 candidate" of SH6d's fix-up was fixed by KF10, §69; this KF11 is the
    next klc fix by number.)
- **NIT 1:** `Live` sets `KLK_LIB` (as `main` does) when it isn't set, so `live_one` and
  `live_groups` work from outside `main` (checked: the review's fault.py without its own
  `KLK_LIB`).

Gates (on 451d4de; binaries by build-tools.sh from a clean tree, sources a91b259d, klc 0f8c46f4;
sessions generated for this checkout, 6,580; `--tmp` ~/.cache/kl-sh6g-fix/run):

| gate | result |
|---|---|
| the review's reproductions (its tools, retargeted: ~/.cache/kl-sh6g-fix/tools) | `batchf.py specs/pfb.py` with `probe:3,write:`/`answered:textDocument/rename:1` and the others above: SAME; `lspx.py cmp` on 13 of its specs (hm, fs, users, mods, mods2, fixws, pf, pfb, cglob, qf, sigb, within, within2): SAME; `fault.py` (lockstep) on pf.py: SAME |
| `sh6.py lsp` (whole, nothing masked) | 6,779 jobs (the new session too), 0 differ, 0 harness failures |
| `sh6.py lsp-live` | 678 jobs, 0 differ |
| `sh6.py fault` | 578 jobs, 0 differ, 0 harness failures (klk-only faults 114) |
| `sh6.py batch` (with the new specs) | 372 jobs, 0 differ, 0 harness failures (klk-only faults 88, mixed 16). With sh6g's klk (11e224c, `--any-build`): 10 differ, the new `probe:N,write:`/`answered:` specs of 5 sessions: MAJOR 1, now caught |
| KF11: `sh6.py lsp --kind klc`, the previous klc (369248e2) against this one | 6,779 jobs, 1 differ: the new session (x1.kl named in that run, x0.kl now). No other answer changed |
| `cargo test --release` | unit tests 411 passed, 1 failed: `kf9_tests::long_matches_are_quick`'s time limit under the gates' load; alone, it passes (0.7 s). Then tests/kf10.rs 4 passed, tests/suite.rs 16,141 passed, 0 failed |

## 75. SH6i: `klk --self-check`, the checker unit tests' golden dumps, and the props gate (2026-12-17)

SH6's step i (§60; SH6's design §7 decision 4): what replaces klc's Rust tests and debug builds
once klc is retired. Branch `sh6i` from c282e09 (int2: main with KF10, SH6f2, SH6f3 and §73's
fix). Built by Opus. **No language change, no klc change.**

### 75.1 As built

| part | where | lines |
|---|---|---|
| the checks (below), their dispatch for klc-tools' compiler commands, the trace | klk/selfcheck.kl (new; klc-tools only) | 963 |
| the hooks (`Option<fn>` globals, None in klk's `klc`), the inline checks under `diag.SELF_CHECK`, `sc_fail`; the hand-off of any command with `--self-check` (before `--`) to klc-tools | diag, hir, pipeline, ownstage, instcheck, mono, holders, graph, loans, check, f8walk, lower, main, tools (.kl) | +261, −34 (main.kl +10, tools.kl +23) |
| `stages.py selfcheck`: the gate | klk/tools/stages.py | +90 |
| the golden dumps' tool | klk/tools/unitgold.py (new) | 300 |
| the checker unit tests' programs; their records | tests/unit/programs.txt (777 programs, 366 KB); tests/expect/unit-*.txt (18 shards, 1.97 MB) | |

**`klc --self-check CMD ...`** (hidden; klk's `klc` only: klc has no such flag) runs `build`,
`check`, `test`, `run` or `dump-ide` as without it, with the ports of klc's debug-only checks on.
A failed check prints `self-check: WHAT (in `FUNCTION`, bytes LO..HI)` on stderr and exits 70.
With `KLK_SELFCHECK_TRACE` set, each check that met its case says so once (`self-check ran
NAME`), which `stages.py selfcheck` counts, so that a check that never meets its case shows.

**Where the checks live.** The fixed point's peak had 92 KiB of headroom on c282e09
(klausscpu-linux 120,740 KiB of 120,832), so the check bodies are in a module only klc-tools
imports (selfcheck.kl, the precedent being pipeline.kl's `LSP_FRONT_HOOK`): klk's `klc` hands a
command with `--self-check` to klc-tools (`is_tool`, as `fmt`), which installs the hooks
(`hir.SC_AT`, `mono.SC_MONO`, `graph.SC_GRAPH`, `loans.SC_LOANS`, `holders.SC_OWNING`) and runs
the command through pipeline.kl's functions. In klk's `klc` every hook is None: a hook site is one
test of a global, and klk's `klc` grows by 160 (text; data +32) bytes of code.

### 75.2 What is ported, and what isn't

klc's debug-only code (non-test src): 17 `debug_assert!`/`debug_assert_eq!` (the design's 37
counted the lines that mention one), and 17 `cfg(debug_assertions)`/`cfg!` sites, of which 3 are
the stack sizes (main.rs) and 1 an `allow(dead_code)` (names/regions.rs).

| klc's check | klc | klk --self-check |
|---|---|---|
| `assert_recorded` (plainargs.rs), `assert_own_recorded` (lt2u.rs) | check.rs 539 | ported (selfcheck `recorded`, `own_recorded`), at the bridge |
| the exempt set they read | check/generic.rs 709 | klk's `exempt_calls` (a superset: every call `targs_ok` skipped) copied into `admitted.exempt` at the bridge, under the flag only |
| `elision_agrees` (LD103) | borrow.rs 161, 662 | ported, before the borrow pass |
| `assert_routed` (G8, LD649) | lt2u.rs 1088 | ported, at instcheck's `shapes` |
| mono's recheck: own and borrow of the instances and their callers in recheck mode, the shape checks, `check_modes` | mono.rs 234 | ported (`mono_recheck`, at the end of `lt2u_checks`; own.rs's recheck-mode `owning_iter_next` exemption through `holders.SC_OWNING`) |
| `recheck_drops` (traits.rs) | mono.rs 234 | ported |
| X7's coverage walk and its bookkeeping (`seen_holders`, `placed`, `cover_placed`) | borrow.rs 2251, 3139, 3768, 4121, 4083 | ported (`graph_check`, kinds 1–6); klk's `borrow` lacked klc's `cover_placed` call (now made, a no-op without the flag) |
| TH's event order (Part, Made, ElemAssign after their Copy) | loans.rs 517–523 | ported (`graph_check` kind 7, at `Loans.new`) |
| `check_families` after each `parts_step` | loans.rs 2219 | ported (`loans_check` 1) |
| F2 step 3 (LD536) | loans.rs 1472–1481 | ported (`loans_check` 2) |
| LD155's destination path | loans.rs 2140 | ported (`loans_check` 3) |
| `store_is_flow` agrees with `held_write` | loans.rs 1310 | inline |
| LT1x: a parameter's held value holds its H_p only; the store's target is its parameter's | loans.rs 2075, 2079 | inline (`cross_part`) |
| an incomplete family of element loans | loans.rs 2547 | inline (`children`) |
| pass 2 finds no cross-part store pass 1 didn't | borrow.rs 350 | inline, in ownstage's pass 2 and instcheck's (there with the seed and an instance's template) |
| `writes_besides` on a path that isn't an element path | borrow.rs 1840 | inline (both arms) |
| `const_deps_first`'s depth | check.rs 2814 | inline |
| `call_args`' checked arguments are the parameters | check/closures.rs 1663 | inline |
| LD738: a `dyn` call with an F8 result | check/f8walk.rs 169 | inline |
| a closure body's receiver against its kind | mono_traits.rs 305 | inline (mono.kl `fn_call`) |
| `()` reaching lowering (a parameter; a field or element) | lower.rs 345, 411 | ported (`lowered`, before `lower_ir`) |
| a union's constant holds plain data | lower/cdata.rs 159 | inline (`const_bytes`) |
| no struct passed directly aligned past 8 | cabi.rs 134 | inline (`c_direct_of`) |
| the two debug-build notes ("a klc bug in this debug build") | loans.rs 1181, 1531 | **not ported**: they are notes added to an error, not checks, and tests/fail/held_unknown_no_loan.kl reaches 1181 on purpose; a self-check failure there would break the corpus gate, a note would change the output |
| the debug stack sizes | main.rs 186–197 | not a check |

Nothing needed state klk doesn't keep: where klc keyed by expression address (`seen_holders`),
klk keys by expression id (a generation-stamped table in selfcheck.kl).

### 75.3 The checker unit tests' golden dumps

`cargo test --release --bins` with `KLC_TEST_CAPTURE=DIR` (SH6a0) writes every program the
in-crate tests give klc's front end. `klk/tools/unitgold.py import --capture DIR` keeps the checker
tests' ones (every module but the language server's, the doc tools' and fmt's, whose inputs are
tests/lsp/sessions, tests/doc/md and tests/fmt already), single-file programs only (all of the
checker tests' are), and leaves out the 343 that are the repository's own files (tests that loop
over tests/run): **777 programs of 208 tests** (src/*_tests.rs, drops.rs's, mono.rs's
generics_tests.rs, check.rs's closures_tests.rs and viewparams_tests.rs, jlib.rs's), in one
file, tests/unit/programs.txt (366 KB): each as `== MODULE/TEST.N.kl<TAB>TEST<TAB>OPTIONS<TAB>BYTES`
and its text, the options being the target, the MMIO model and `--lib`. They are not .kl files of
the repository because some have syntax errors on purpose, and every walk over the repository's
.kl files would take them (fmt's `repository_formats_idempotently` failed on the first layout;
sh6s1's expect.py `fmt` family would too). Each run writes them into a scratch directory.

`klk/tools/unitgold.py [--compiler K] [--update] [--match TEXT]` records, per program, in
expect.py's form (sh6s1's: `== unit FILE` then field lines; one shard per test module,
tests/expect/unit-MODULE.txt, 18 shards, 1.97 MB):

- `status N` and `err| ...`: `build --emit-ll -o /dev/null`'s status and diagnostics (klk's word
  `klk` read as `klc`; this checkout's path as `{repo}`): 453 build, 324 are refused;
- `dump D LINES SHA`: the digest of the hook D dump (klc `dump-hir --raw --at D`, klk `build
  --dump-at D`, with fixedpoint.sh's cut and without the `at-hook diagnostics` line, below);
- `hir| ...`: the dump's records of the program's own code (its functions, instances, structs
  and enums with a span in the program's file) and what the checker admitted and recorded
  (`admitted`, `own_instances`, `marks`, `f8`, `index_calls`, `lost_at`, `proj_stops`,
  `own_wheres`, `reached`, `last_call_id`), which is what the tests assert: 18,310 lines.

A difference prints the stored and the new record as a diff; judging it is the reviewer's (the
design's accepted loss of precision). With klc the records are reproduced exactly; with klk's
`klc`, 0 differ (below). **One divergence found and held out:** klk's `--dump-at D` counts the
front end's and the pipeline's diagnostics in `at-hook diagnostics`, not the warnings issued by
the passes between (drops.tests/escapes.1.kl: klc 2, klk 0, both warnings, the same rendered
diagnostics); `stages.py dumps` and `fixedpoint.sh --dumps` never saw it, as they compare only
programs with no diagnostic by the hook. It is a dump field only; the record's `err|` lines hold
the diagnostics themselves.

**Beside SH6s-1 (branch sh6s1):** unitgold.py's shards (`unit-*.txt`) sit in expect.py's
directory and form, and don't collide with it: expect.py reads only its own families' shards.
Folding unitgold.py into expect.py as a `unit` family after the merge is a small change.

### 75.4 The props gate (klk alone)

`sh6.py props` (§61.2's row: fmt idempotent and its tokens kept, `doc` on every program without
a crash, the generated sessions replayed without a crash or an internal error, i.e. no crash at
every position, and the rename property) uses only `--new`: `--klc` is never run. The generated
sessions come from `sh6.py sessions`, which is Python alone (a deterministic generator over the
corpus and the probes). With klk alone, `--klc` naming no file:

    sh6.py sessions --klc /nonexistent --sessions S
    sh6.py props --klc /nonexistent --new KLK --kind klk --sessions S [--parts ...]

ran clean (75.6). **It is a standing gate from now on**, after klc's retirement as before:
every step that changes klk's tools runs `props` (whole, at its gate). The `rename` part waits
for SH6g's rename (branch sh6g): on this base klk answers rename -32601 (lsp_rename.kl), so the
part runs once SH6g is merged.

### 75.5 Findings

1. **A latent X7 gap, klc's too.** `--self-check` fails on one corpus program,
   tests/fail/sh5a1_r9_index_holder.kl: `(**x)`, a `[2]str` read through a closure's
   `*const *const [2]str` parameter by `ws.push((**x)[0])`, is reached by neither `expr` nor
   `place` (X7's allow-list doesn't judge it). klc's debug build (target/debug/klc) reports the
   same (`klc bug: a holder's use that X7 doesn't see` at 8:66 and 8:85); the program is refused
   anyway (8:96). A variant with only the push (~/.cache/kl-sh6i-tmp/x7-variant.kl:
   `v.iter().filter(|x| { var ws: [dyn]str = []; ws.push((**x)[0]); ws.len > 1 })`) is
   **built** by both compilers' release builds, and klc's debug build and `--self-check` both
   report the gap there: the port is faithful, and the gap
   is a checker question for Graham (sound or not: the str read is a copy of what the holder
   holds, W2's case, but the node goes through no W2 arm). `stages.py selfcheck` lists the program
   in `SELFCHECK_KNOWN` (it must keep failing with that message). No compiler change here. (Fixed in 75.7, KF12: the list is empty.)
2. **A latent parity gap: an instance's holder_info.** klc's builder calls
   `own::holder_info(.., f.inst.is_some())` (borrow.rs 2071) in release builds too, so for an
   instance own.rs's recheck mode is on and a call of an owning iterator's `next`/`next_back`
   is exempt (own.rs 655, `owning_iter_next`). klk's holders.kl had no recheck mode: its
   `holder_info` never exempts. Under `--self-check` the hook `holders.SC_OWNING` gives the
   exemption where klc has it (own_run: always; holder_info: in an instance), which the mono
   recheck needs; without the flag klk is as before. No program of the corpus, the guide or the
   probe sample builds or refuses differently with the flag (75.6's identity), so no output
   shows the gap; it is recorded for Graham, not changed (a change to klk's verdicts belongs to
   its own step with klc's comparison).
3. **klk's `exempt_calls` is a superset of klc's debug-only `exempt`** (generic.rs 709 inserts
   only calls with a plain view argument at an admitting context; klk lists every call
   `targs_ok` skipped). For `assert_recorded`/`assert_own_recorded` that can only hide a
   failure, never make one: a weaker check than klc's, accepted.
4. **`--dump-at`'s `at-hook diagnostics`** (75.3).

**The seeded bug (shown once, not committed).** graph.kl's W2 arm (`lv >= 0`: a str read out of
a holder local) without its `cover_placed()`: `--self-check` fails on 8 of the 52 tests/run/lt2x
programs (`a holder's use that X7 doesn't see`, e.g. lt2x_a22_elem_assign.kl,
lt2x_a27_array_copy.kl, lt2x_a28_str_read_out_and_kept.kl); the build without the seed: 0.

### 75.6 Gates

Final binaries by build-tools.sh at 591f311 (sources 639bdf36; klk's sources unchanged since).

| gate | result |
|---|---|
| `stages.py selfcheck --guide G --probes 10` (whole corpus at its targets, the guide's programs, every 10th probe; oracle lock) | 10,059 jobs: 10,040 clean (and byte-identical status, stdout and stderr with and without the flag), 1 known (75.5, 1), 18 skipped (`--test` jobs at other targets), 0 failed; 147 s |
| the checks that met their case there (jobs) | assert_recorded 8,836; assert_own_recorded formed 8,836, calls 1,252; elision_agrees 8,677; check_families 8,677; TH event order 8,677; lower's () 5,677; recheck_drops 3,587; mono shapes 1,975; mono recheck 1,624; holder coverage 295; LD155 243; assert_routed 69; F2 step 3 58 |
| klc's debug build (target/debug/klc) over every non-test job of the corpus (oracle lock), the cross-check | 5,185 jobs: 2 with a debug finding, both known: sh5a1_r9_index_holder.kl (X7, the same as `--self-check`) and held_unknown_no_loan.kl (the debug note at loans.rs 1181, not a check, 75.2); no `debug_assert!` fails |
| the seeded bug | 75.5: 8 of 52 lt2x programs fail; 0 without the seed |
| `fixedpoint.sh --quick --dumps` (flag off) | holds; s2-T.ll identical; dumps B, C, D identical; **peaks 119,816 / 120,764 KiB** (x86_64-linux / klausscpu-linux; ceiling 120,832, not raised: 68 KiB left on klausscpu-linux). c282e09 measured the same way: 118,668 / 120,740. An earlier build of this branch (before 591f311's ten lines in main.kl): 120,272 / 120,384: the peak moves by a few hundred KiB with the input, as §71.3 found |
| `stages.py build --every 16` (flag off) | 328 programs x targets: IR identical 223, differ 0, klk refused 0, failed 0, UNSOUND 0; klc refuses: both 102 |
| hook cost (§67's A/B): klk0 (c282e09) and the new klk building this tree's klk/main.kl (`--pinned --emit-ll`, x86_64-linux), 5 runs each alternately; the machine was loaded (load 14–21, other sessions' gates) | IR identical; peak medians 118,932 / 118,776 KiB (−156 KiB); times 4.38 / 4.67 s median, within the load's noise (3.4–6.5 s on both sides); klk's `klc` is 160 bytes of text larger |
| `unitgold.py` with klc and with klk's `klc` | 777 programs (453 build, 324 refused): 0 differ, 0 differ |
| `sh6.py props --parts fmt,doc,lsp --every 4 --klc /nonexistent` (klk alone, own sessions from `sh6.py sessions`) | 4,294 jobs, 0 differ, 0 harness failures, 93 s |
| `cargo test --release` | unit 411 passed (the lsp fuzz 2,773 s); suite 16,141 passed, 0 failed (on de5721c's tree). Earlier runs: fmt's `repository_formats_idempotently` failed on tests/unit/*.kl (the first layout, 75.3); `kf9_tests::long_matches_are_quick` (a timing test) failed twice under the machine's load and passes alone and in this run |

### 75.7 Review fix-ups (the SH6i review's minor findings, 2026-12-17)

The review (~/.cache/kl-sh6i-review/review.md) found no blocker or major finding; these are its
three minors and the cheap nits. Branch `sh6i`, no push.

1. **KF12 (MINOR 1): X7's audit gap in `r9_read`, in both compilers.** `r9_read` walked down
   `Index`/`Deref`/`Field` (and `Temp`/`MoveOut`) to the R9 parameter without covering the
   holder-typed nodes on the way, so in a function with a holder local the audit reported
   `a holder's use that X7 doesn't see` for sound programs (75.5, 1: not a soundness gap, the
   value read is the parameter's placeholder). Now each node the loop visits is covered: klc's
   borrow.rs `r9_read` inserts it into `seen_holders` under `cfg!(debug_assertions)` only (release
   output cannot change), klk's graph.kl `r9_read` calls the `SC_GRAPH` cover hook (None without
   `--self-check`). Both programs of 75.5, 1 now leave the audit clean:
   tests/fail/sh5a1_r9_index_holder.kl fails only with its real error (8:96, `ws` may hold views);
   the push-only variant is tests/run/lt2x_r9_str_push_closure.kl (builds, prints 0), clean under
   klc's debug build and `--self-check`. `SELFCHECK_KNOWN` in stages.py is empty.
2. **MINOR 2: `mono_recheck` ignored a pended recheck.** `instcheck.own_borrow` can pend
   (`inner.pend`, `inner.items`), checking nothing; klc's recheck has no pend (it always runs own.rs
   and borrow.rs), so a pend is the port checking less than klc: now a self-check failure
   (`the recheck of the instances pended`). The corpus, guide and probes never pend (selfcheck gate below).
3. **MINOR 3: the trace counted candidates.** `ran()` now fires where the condition that can fail has
   been tested: assert_recorded (a plain view for a parameter the set admits, recorded or not),
   assert_own_recorded.formed (a type holding an unmarked instance), .calls (a plain read-only view
   argument), assert_routed (a plain view argument), recheck_drops (a type with a `Drop`), f2_step3
   (a pair of writable loans compared), ld155 (each step of a non-empty path), mono.recheck (after the
   recheck ran and its verdict). `stages.py selfcheck` lists every traced check (`SELFCHECK_TRACED`),
   0 included. The counts of 75.6 are replaced (below): the two own_recorded checks met **no** case in
   the corpus, the guide or the probes (their old counts, 8,836 and 1,252, were candidates). The 17
   inline checks still have no trace.
4. **Nits.** NIT 4: a mono recheck failure names the function of the recheck set holding the span
   (not `-`). NIT 5: `--self-check` given as the value of `--filter`, `--timeout`, `-o`, `--target`,
   `--mmio` or `-l` is an argument, not the flag (main.kl `is_tool`, tools.kl `tools_main`). NIT 7: unitgold.py reads
   only a line-leading `klk:` on klk's stderr as `klc:` (no longer every `klk`). NIT 6 (the golden `dump D N SHA` digest covers the library, so
   a lib/ edit changes every `dump` line; the `hir|` lines are unaffected): **left, recorded**, the
   trade-off stands (the digest also catches a change to a program's lib instances); expect `--update`
   churn on a lib change. NIT 8 (selfcheck.kl's `PLACED`, `SEEN`, `GEN` are global, klc's per Builder; a
   nested build could only give a false failure, none seen): left, as the review says no action beyond
   this note.

Gates after the fix-ups (binaries by build-tools.sh, sources 29ed3d9a; klc's release build rebuilt by `cargo test --release`):

| gate | result |
|---|---|
| `stages.py selfcheck --guide G --probes 10`, whole, under the oracle lock | 10,062 jobs (the new tests/run program is one), **10,044 clean, 0 known, 0 failed**, 18 skipped; 151 s. The checks that met their case (jobs): assert_own_recorded.calls **0**, assert_own_recorded.formed **0**, assert_recorded 572, assert_routed 65, check_families 8,680, elision_agrees 8,680, event_order 8,680, f2_step3 29, holder_coverage 298, ld155 243, lower.unit 5,680, mono.recheck 1,627, mono.shapes 1,978, recheck_drops 237. These replace 75.6's counts (candidates then, tested cases now); no recheck pended |
| klc's debug build (target/debug/klc) on the two programs | tests/run/lt2x_r9_str_push_closure.kl: no finding; tests/fail/sh5a1_r9_index_holder.kl: only 8:96, its real error |
| `stages.py build --every 16` | 328 programs x targets: IR identical 223, differ 0, klk refused 0, failed 0, UNSOUND 0; klc refuses: both 102 |
| `unitgold.py` with klc and with klk's `klc` | 777 programs (453 build, 324 refused): 0 differ, 0 differ |
| `fixedpoint.sh --quick --dumps` | holds; dumps B, C, D identical; **peaks 119,628 / 120,656 KiB** (x86_64-linux / klausscpu-linux; ceiling 120,832, not raised: 176 KiB left) |
| `cargo test --release --no-fail-fast` | unit 411 passed, 4 passed, suite 16,152 passed, 0 failed (kf9's timing test passed) |

The review's reading of 75.5, 1 stands: no soundness gap, only the audit's bookkeeping; the klk
`klc`'s own text grew by the one hook call in `r9_read` (peaks above are unchanged in kind).
Not done: the debug-klc cross-check of 75.6 over every non-test job (5,185 jobs) was not rerun; the
two programs above and the corpus's self-check run are the evidence; the 17 inline checks have no trace.

## 76. SH6h: h1 of the switch — the Kl klc built from a seed, with its library inside (2026-12-17)

Branch `sh6h` from main 2c6f0c5. SH6's design §6 (§6.1 the seed and the audit chain, §6.2 h1,
§6.3 libtext.kl and exe-relative defaults) and SH6h's row in §4. After h1 the Kl programs `klc`
and `klc-tools` (klk/main.kl, klk/tools.kl), built by `bootstrap/build.sh` into `<repo>/build/`,
are the compiler and the tools; the Rust klc stays beside them as `klc-rust` (`cargo build
--release`, target/release/klc), the oracle, until Graham's short trial (§60.2). h2 retires it
in a later step, and tags its source commit `seed-1` then (§76.7; first planned as `rust-klc-final`).

### 76.1 What was built

- **klk/libtext.kl** (klk/tools/libpin.py, which now writes it; `--check` says whether it is
  current; klk/libpin.kl is gone). It holds the 23 lib/*.kl files and runtime/klrt.c as string
  constants, with each file's size and FNV-1a digest and a `VERSION` over them (357 KB of
  source). Both programs embed it: `modules.lib_file` gives the embedded text (gen-board's
  board.kl override aside), and `modules.klrt()` gives the runtime. So klc needs no checkout and
  no `lib/`. `--libdir`/`KLK_LIB` stay as hidden developer flags. They no longer give the
  library: they name a directory that must hold the same texts, or klc refuses (exit 2, "rebuild
  klc after changing lib/ …"). They still give the checkout location, for sh6.py's runs from
  temporary directories. `--pinned`/`KLK_PINNED` are kept as no-ops; `KLK_RUNTIME` is gone.
  The doc logo was already embedded by SH6d (docb.kl's `LOGO_B64`), so it isn't in libtext.
- **The klc-tools handshake.** klc passes `KLC_TOOLS_VERSION` (libtext's `VERSION`) when it
  spawns klc-tools, and klc-tools refuses a different one: "klc-tools (beside klc) was built
  with another library than klc …" (exit 2). It covers the library and the runtime, not
  klk/*.kl. A committed digest of klk's own sources would change at every klk edit and conflict
  at every merge. bootstrap/build.sh and build-tools.sh always build the two together.
- **Exe-relative defaults** (`build.checkout`). The checkout is `<repo>` when the exe is
  `<repo>/build/klc` and `<repo>/lib/prelude.kl` exists; else `--libdir`'s parent; else none.
  From it come klausscpu-runtime, klausscpu-llvm/build/bin and klausscc, beside the repository
  as before. Nothing is baked in at build time: no build of klc or klc-tools contains the PC's
  paths (grep of /home in all four binaries: 0). The board's klc gives the PC's IR (§76.3).
- **klc's name.** The user-facing commands (build, run, test, the top level, the usage, the
  build errors, LIB_BAREMETAL's "give klc the C files", spill, temp dirs `klc-*`) say klc. The
  hidden developer commands (check, stage, dump-*, KLK_USAGE, CHECK_USAGE) keep klk's name, as
  do lower.kl's and debuginfo's internal bug texts (sh6i's files). `--trust`'s refusal says
  "klc checks ownership, borrowing and lifetimes always" (stages.py's trust check with it).
  This removes "the 4 baseline lines": fail_baseline.txt's four `stderr@e42ec47158a0`
  entries, whose only difference was klk's name.
- **bootstrap/**:
  - `SEED`: the records.
  - `klc-seed.bc.xz`: seed 1. It is LLVM bitcode of klk/main.kl at f921a91, at both targets,
    made by the Rust klc of that commit and llvm-as (the host's 21.1.8 for x86_64-linux,
    klausscpu-llvm's 23.0.0git for klausscpu-linux).
  - `klrt.c.xz`: the seed's runtime.
  - `build.sh`: seed → c0 (clang) → c1 → c2, then IR_b == IR_c at both targets (c1's and c2's
    IR of klk/main.kl, byte for byte), then klc-tools by c2. It installs build/klc,
    build/klc-tools and BUILD-INFO (commit, seed, digests, the sources' digest that sh6.py
    checks). It needs xz, clang and python3 (libpin's check), and no Rust.
  - `build.sh --verify-seed [--rust-klc K]`: (1) the newest seed rebuilds itself (its chain at
    its source commit gives the seed again, through llvm-as); (2) each seed comes from its
    previous seed, and the first from the Rust klc of its own commit (the diverse check).
  - `reseed.sh --with KLC`: writes a new seed. Its use is one merge adding a language feature
    and the next re-seeding.
- **tests/suite.rs**: `KLC` is `$KLC` if set (made absolute), else cargo's klc, so `KLC=build/klc
  cargo test --release --test suite` runs the suite against the Kl klc.
- **sh6.py's cli form** under `--kind klk` now runs every case but the hidden dumps, the tools'
  too (fmt, doc, gen-board, lsp, `test --doc`, through klc → klc-tools), and so do the KF12
  cases.
- **Editors**: vscode 0.16.0. The checkout detection takes `<kl>/build/klc`, run and watched
  alone; install-vscode.sh records build/klc first; `kl.klcPath` is unchanged. vscode-test's
  e2e runs against build/klc (`KL_E2E_KLC` names another) and has a new test of an install at
  `<kl>/build/klc` (a rebuild restarts the server).
- **tools/build-board-klc.sh**: build/klc cross-builds klc and klc-tools for klausscpu-linux
  (`--target klausscpu-linux klk/main.kl`, `klk/tools.kl`) into build/board/ (8.8 MB and 9.6 MB,
  static). There is no cargo cross-build any more. The bare-metal kit is unchanged.
- **Docs**: README's "Building and running" (bootstrap/build.sh, build/klc, klc-rust), "klc on
  the board", the guide's chapters 0 and 22, editors/vscode/README.

### 76.2 The seed's size

The two targets' bitcode files are 29.9 MB each. With xz -9e they are 11.67 MB apart (23.3 MB
both), and 12.21 MB as one stream, because the two are nearly the same program. So seed 1 is
`klc-seed.bc.xz`, 12,211,432 bytes, plus `klrt.c.xz`, 30,988 bytes: **12.24 MB**, at the top of
the design's ~6–12 MB. For comparison, xz of x86_64-linux's IR text alone is 5.4 MB, and of both
IR texts 10.5 MB. Text IR would need llvm-as in the chain, which bitcode doesn't, so the seed
stays bitcode, as the design says. Each re-seed adds ~12 MB to the repository's history.

### 76.3 Gates

Run on the sh6h tree with the binaries that `bootstrap/build.sh` installs into build/ (sources as
at 38d4f10; d40c8ef only changes tests, the baseline and bootstrap/build.sh). Whole-corpus runs
held the oracle lock.

| gate | result |
|---|---|
| `bootstrap/build.sh` from a clean clone | c0 65 s, c1 60 s, c2 73 s, klc-tools 70 s; **the fixed point holds** (IR_b == IR_c at both targets, 93,356,995 / 93,357,704 bytes); 4 min 28 s |
| `bootstrap/build.sh --verify-seed --rust-klc target/release/klc` | **holds**: seed 1 rebuilds itself, and the Rust klc of f921a91 gives seed 1's bitcode at both targets |
| `KLC=build/klc cargo test --release --test suite` | 16,136 passed, 3 failed (below); the Rust klc's oracles skipped |
| sh6.py cli (`--kind klk`, the tools' cases now included) | 341 jobs, 0 differ, 0 harness failures |
| sh6.py fmt | 4,183 jobs, 0 differ |
| sh6.py lsp (whole; sessions generated for this checkout, 6,580 + the committed; `--mask` rename, prepareRename, signatureHelp, codeAction: SH6g's) | **6,778 jobs, 0 differ, 0 harness failures** (911 s) |
| sh6.py fault (the same mask) | **518 jobs, 0 differ, 0 harness failures** (114 klk-only faults; 1 fault the transcript doesn't show) |
| stages.py fail (full, `--write-baseline`) | 4,980 jobs, the same; the 4 baseline entries gone (0 left) |
| vscode-test (editors/vscode-test/run.sh) against build/klc | sh6h alone: the syntax and unit parts pass (97 + 13), and e2e stops at rename (SH6g's). sh6h with sh6g merged (a throwaway worktree, 3b46570, its bootstrap/build.sh): **63 passed, 0 failed**, the lldb-dap and emulator steps included |
| `fixedpoint.sh --quick --dumps` | the fixed point holds, and dumps B, C, D are identical; **the peak is over the ceiling**: 121,144 / 121,476 KiB against 120,832 (§76.4). The ceiling was not raised |
| the board (one check, /data/sh6h-run, under both board locks; removed afterwards) | build/board/klc and klc-tools: 16 of 16. `klc build hello.kl && ./hello` 50 s and `klc run` 49 s, with the board's clang. Three tests/run programs give their expected output. Their IR at both targets is the PC's build/klc's, byte for byte (no path baked in). fmt --check, doc, the x86_64 refusal and the unknown-command usage work. A first attempt had no /opt/llvm/bin on PATH (non-login ssh) and failed the clang steps; it was repeated with PATH set |

**The suite's three failures**:
- `klc lsp: a scripted session` is SH6g's rename, which klk on main doesn't have. With sh6g
  merged (the same throwaway worktree) it passes.
- `gtraits: many generic functions bounded by an associated type` and `types: generic instances
  nested deep in signatures compile quickly` are klk performance gaps that predate SH6h. main's
  klk (2c6f0c5) takes 133 s on the first (the Rust klc 0.8 s) and over 170 s on the second (the
  Rust klc 0.09 s), against the suite's 30 s limit. A KF item, not SH6h's.
- The first suite run had a fourth failure, child_tests' `extra_descriptors` (`count <= 6`).
  Its cause is the harness: `flock CMD` and kl-cargo-slot.sh pass their lock descriptors to
  the suite, the suite passes them to klc, and klc passes them to the test's child. Two inherited
  descriptors make 7, for the Rust klc too (checked). With `flock -o` (one inherited
  descriptor) it passes.

### 76.4 The peak: over the ceiling by ~0.3–0.7 MiB (Graham's decision)

The embedded library costs stage 2 about 2 MiB of peak. The texts are in klk's source (357 KB),
then in the lexer's interned literals, then in the lowering's string table and its globals. An
interleaved comparison, 5 rounds per target, main's klk on main against sh6h's klk on sh6h:

| target | main 2c6f0c5 | sh6h | difference |
|---|---|---|---|
| x86_64-linux | 118,384 – 119,084 KiB | 120,932 – 121,712 KiB | +2.4 – 3.1 MiB |
| klausscpu-linux | 119,936 – 120,796 KiB | 121,412 – 122,172 KiB | +0.7 – 2.0 MiB |

main was already within 36–900 KiB of the 120,832 KiB ceiling, so any embedding passes it.
KLK_PHASES shows the growth from parse on (+1.3 MiB at parse, +1.5 MiB by check, +1.7 MiB by
lower). Keying the lowering's `str_values` by the constant's name instead of the text again
(one copy fewer) didn't move the peak measurably, so it wasn't kept.

The choices for Graham:
1. **Raise the ceiling** to ~123 MiB (125,952 KiB), with this section as the reason (§45.8's
   rule).
2. **A memory step** first, using §45.8's levers (SHM2 parked; the other arenas ~9 MiB, the
   source text ~6 MiB, HIR `Expr` 80 → 64 bytes ~6 MiB).
3. **Embed the library more cheaply**, for example by letting the lowering take a literal's
   text from the interned symbol without copying it (~0.3 MiB). The other copies are inherent
   to a compiler compiling its own literals.

The board (§45.9) runs stage 2 capped by its RAM, so the PC's peak is a weak proxy there.

### 76.5 Notes and decisions

- The seed's audit chain needs each seed's source commit to stay reachable: seed 1's for the
  Rust sources after h2 removes src/*.rs, and each later seed's for its own bootstrap/build.sh.
  `--verify-seed` checks out the commit hashes in SEED, not a tag; merges stay merge commits and
  no history rewrite may touch these commits. So each seed's source commit is tagged when it is
  merged: `seed-1` (f921a91) at h2, `seed-2` at the next re-seed, and so on (§76.7; this replaces
  the earlier `rust-klc-final`). Each later seed checks against its previous one by the previous
  commit's own bootstrap/build.sh.
- The version handshake covers lib/ and runtime/ only (§76.1). A klc and klc-tools from
  different klk sources but the same library aren't caught. Both scripts build the pair
  together.
- sh6.py's lsp and fault forms need sessions generated for the checkout they run in
  (`sh6.py sessions --sessions DIR`); `--mask` takes full method names
  (`textDocument/rename`, ...).
- Merges: sh6.py's cli filter (sh6g edits sh6.py too, elsewhere), stages.py's trust line and
  pipeline.kl's trust_gone (sh6i touches both files), and tests/suite.rs (sh6s1 has tests/expect
  only). klk/tools/sh6-sites.txt (generated; klk line numbers) is regenerated here (pipeline.kl's
  lines moved) and conflicts with sh6g's: resolve by running `sh6.py sites` after the merge.
- `bootstrap/build.sh` runs on x86_64 Linux only. The board takes the pair cross-built by
  tools/build-board-klc.sh. Installing it on the board's system was not part of h1 and wasn't
  done.

### 76.7 Review fix-ups (2026-12-18)

The SH6h review (~/.cache/kl-sh6h-review/review.md: approve, M1 as a follow-up needing no
re-seed) found one MAJOR, four MINORs and nine NITs. main was merged in first (1c3a65c, the
ceiling at 131,072 KiB, §45.10, which settles §76.4). Fixed:

- **M1, `--verify-seed` compared bitcode bytes.** Bitcode carries the llvm-as build that wrote
  it (byte 17, the identification block, already differs between Ubuntu's llvm-as 21 and
  klausscpu-llvm's 23.0.0git for the same module), so a clang update would have reported a sound
  seed as "ISN'T the seed". Now `same_as_seed` decides through one LLVM per target: its llvm-dis
  of the committed bitcode against its llvm-as then llvm-dis of the rebuilt IR, the same text
  but for the first line (`; ModuleID = '<file>'`). Any LLVM that reads the seed verifies it. The
  byte compare stays as information, printed when the llvm-as is the one SEED records ("and its
  bitcode is the seed's byte for byte"), else "not compared: this llvm-as isn't the seed's".
  `KLC_LLVM_AS_X86`/`KLC_LLVM_AS_KLAUSSCPU` name an llvm-as; llvm-dis is taken beside it.
  - **SEED records the toolchain**: `llvm-as-T` (the --version's version and build lines and the
    revision the binary embeds, build.sh's and reseed.sh's `llvm_ver`), `package-x86_64-linux`
    (dpkg), `klausscpu-llvm` (the checkout's commit, `+dirty` if its tracked files changed), and
    for the first seed `rustc`. Seed 1's lines were filled in from the record, its bitcode and
    archive unchanged: Ubuntu llvm-21 1:21.1.8-6ubuntu1 (installed 2026-10-16, before the seed);
    klausscpu-llvm's build/bin/llvm-as built 2026-11-17 at a01260d9 (the revision in the binary;
    `--version` says only 23.0.0git), in the checkout at 94b044cb, unchanged since 2026-11-23;
    rustc 1.99.1 (58cf8f9c3 2026-10-13), stable since 2026-10-16. reseed.sh writes the same lines
    (checked in a throwaway clone: a seed 2 entry whose `llvm-as-T` lines equal seed 1's).
  - **The demonstration**: seed 1 verified twice, in full (the self check and the Rust klc of
    f921a91), once with the host's llvm-as 21 for the x86_64 part (SEED's: "byte for byte" too)
    and once with klausscpu-llvm's llvm-as and llvm-dis for it (KLC_LLVM_AS_X86): both hold. The
    old byte compare fails the second (llvm-dis-21 of the seed's x86_64 part, llvm-as again:
    21's gives the seed's bytes, klausscpu's differs at byte 17). A different module is still
    refused (this tree's klk IR against seed 1: "ISN'T the seed: llvm-dis shows another
    module").
- **n9**: `--verify-seed` checks llvm-as and llvm-dis of both targets (and the `--rust-klc` or
  cargo) before any chain work, and prints each target's LLVM against the seed's.
- **m1, a stale build/klc.** BUILD-INFO's `sources` (now bootstrap/sources_digest.py, the one
  Python definition: build.sh, build-tools.sh and sh6.py use it) is checked by tests/suite.rs
  when `KLC` names a klc with a BUILD-INFO beside it: a mismatch prints a warning at the start and
  again above the totals (it warns, it doesn't refuse). The VS Code extension (0.16.1,
  `util.staleBuild`) logs the same warning in the Kl output channel when the server starts on a
  `<kl>/build/klc`. Both compute the digest themselves (sha256sum in Rust; Node's crypto), and a
  unit test checks the JS against the Python on a fixture with a non-ASCII byte.
- **m2**: libpin.py reads the names from klk/modules.kl's `LIBRARY_NAMES` line (plus prelude and
  slice), refusing a line it can't read; `--check` also fails on a lib/*.kl that isn't embedded.
  build.sh, reseed.sh and fixedpoint.sh run `--check`.
- **m3**: a toolchain program missing at a `./../klausscpu-…` path (klc found no checkout: it
  isn't `<kl>/build/klc`) now ends "(this klc isn't a kl checkout's build/klc, so it looks for
  the KlaussCPU toolchain beside the current directory: set KLC_KLAUSSCPU_RUNTIME and
  KLAUSSCPU_LLVM_BIN, or make klc a symbolic link to <kl>/build/klc instead of a copy)". The
  bare-metal path already had its own message. "." itself is unchanged (see below).
- **m4**: the guide's chapter 1 builds with bootstrap/build.sh; README names
  `bootstrap/klc-seed.bc.xz`, says how `--verify-seed` compares and that a copy needs the
  variables; tests/board.sh and tests/board-baremetal.sh take `KLC` (made absolute), default
  build/klc when it exists, else the Rust klc as before (not run on the board); the VS Code
  README's language-server paragraph and the vim README (build/klc in the Neovim example).
- **NITs**: n1, background steps are waited for by PID (`bg`/`wait_all`; the review's race
  script is caught in both orders); n2, `--jobs N` limits the steps at once (`--jobs 2` checked);
  n3, Needs lists python3 and /usr/bin/time, both checked at the start, and the digest no longer
  imports sh6.py; n4, `.work` is removed by an EXIT trap (unless `--keep`); n6,
  build-board-klc.sh makes `KLC` absolute; n7, the extension's `klCheckout` asks for
  `<kl>/lib/prelude.kl` for a build/klc, as klc does.
- **n5, tags**: each seed's source commit is to be tagged when it is merged: **h2 tags f921a91
  `seed-1`** (in place of the planned `rust-klc-final`), and each re-seed's merge tags its
  commit `seed-N`. The audit uses the hashes in SEED, so what matters is that the commits stay
  reachable (merge commits kept; no history rewrite, e.g. a filter-repo to shed the ~12 MB per
  seed, may touch them); the tags make that visible. No tag was made here. SEED's and reseed.sh's
  texts say the same (§76.5 reworded).

Left, as the review allows:
- n8: `--help-klk` still says "usage: klk build …": intended (hidden developer usage).
- m3's larger option, a checkout of "none" so the current directory is never consulted: not
  done; a copy outside a checkout still resolves `./../klausscpu-*` from where it runs (now with
  the hint).
- README's "klc on the board" section still ends "Self-hosting (klc written in Kl) is not
  started" (not in the review's list; for h2's docs pass).

Gates (sources at 064482c; `KLC=build/klc` etc. with the build of that commit):

| gate | result |
|---|---|
| `bootstrap/build.sh`, a fresh clone (~/.cache/kl-sh6h-fix/clone) and this worktree | the fixed point holds (93,362,811 / 93,363,520 bytes); the two give byte-identical klc and klc-tools (3448ac0b…, fd5c6525…) |
| the same sources as before: the merge 1c3a65c (sources = 38d4f10's) with the new bootstrap/, `--jobs 2` | klc 2b8b4072…, klc-tools 836ada2f…, IR f6de42c9…/2cdc0a29…: SH6h's binaries and IR exactly (§76.3's build) |
| `--verify-seed --rust-klc target/release/klc` (the Rust klc of src/ = f921a91's), host llvm-as 21 | **holds**: the self check and the Rust klc, both targets, "and its bitcode is the seed's byte for byte" |
| the same with `KLC_LLVM_AS_X86` = klausscpu-llvm's llvm-as (M1's demonstration) | **holds**: x86_64-linux "is the seed (its bitcode's bytes not compared: this llvm-as isn't the seed's)", klausscpu-linux byte for byte too |
| `KLC=build/klc cargo test --release --test suite` | 16,136 passed, 3 failed: the known three (the lsp scripted session, SH6g; gtraits and types, KF13); no stale warning (BUILD-INFO current). The warning itself checked with stale_klc compiled alone against a BUILD-INFO with another `sources` |
| sh6.py cli (`--kind klk`) / fmt | 341 jobs, 0 differ / 4,187 jobs, 0 differ (0 harness failures) |
| `fixedpoint.sh --quick --dumps` | holds; dumps B, C, D identical; peak 120,560 / 121,992 KiB, under 131,072 |
| VS Code unit tests (gjs: syntax, test-pure, test-tasks) | 102 + 13 passed (5 new: klCheckout, staleBuild) |
| `sh6.py sites` | unchanged (klk/build.kl has no site) |

## 77. KF13: two checker blow-ups in klk that klc had fixed (2026-12-18)

Found once SH6h runs cargo's suite against the Kl `klc`: two suite cases time out at 30 s under
klk, on main too. Branch `kf13` from main 2c6f0c5. Built by Opus. klc is unchanged: in both cases
klc had already fixed the blow-up (milestone I, KF3), and klk had ported the code from before the
fix, so klk now copies klc's complexity and its exact bookkeeping.

**`gtraits: many generic functions bounded by an associated type`** (`many_projections`: 8,000
`fn f{i}<C: G>(c: C) -> i64 { f{i+1}(c.up()) }`, `G` with `type Up: G`). Two scans of every type
parameter of the program per call, quadratic in the number of generic functions (each function
adds its own parameters and projection parameters):

- `into_by_rule` (check.kl; asked at each method call on a type parameter, for Rust's
  `U: From<T>` gives `T: Into<U>`) copied and scanned every parameter's bound instances and every
  assumption. klc (check/traits.rs, milestone I) keeps `Globals.bound_args`: a set of (trait,
  first argument) filled as the parameters and the assumptions grow, with the counts already
  indexed. klk now keeps the same set and counts on `Names` (`bound_args`, `bound_args_params`,
  `bound_args_assumed`) and indexes exactly as klc does. (klc's index is a watermark, and klk
  copies its quirks, which change verdicts. The case that matters, found by the KF13 review
  (MAJOR 1): `pop_local_bounds` takes a function's own assumptions away but never lowers the
  count, so once an earlier function with its own assumptions has made a method call on a type
  parameter, a later function's own `where C: From<T>` sits below the count and is never read,
  and a valid `x.into()` is refused with "the method `into` needs `T: Into<C>`". Small, ordinary
  programs that the old full scan accepted are refused: the review's probes p02, p02b, p13, p14
  in ~/.cache/kl-kf13-review/probes. Also: an entry is never removed, so a popped assumption
  changes a sibling's message (p04), and a parameter replaced in place below the count isn't read
  again. None of it showed in the corpus: the old full scan agreed with the index there, and on
  1,424 tests/run and tests/fail programs with conversions, `where`s, projections and generic
  structs the new klk's IR and diagnostics are the old one's, byte for byte. **Fixed in both
  compilers by KF14, §78.**)
- `check_bounds` (check.kl; at each call of a generic function) scanned every parameter for the
  projection parameters rooted at the callee's. klc (check/generic.rs) keeps
  `Globals.proj_roots`: root to its projection parameters (not a method's own copies), filled as
  the parameters grow, and visits the callee's in parameter order. klk keeps the same map
  (`Names.proj_roots`, `proj_roots_params`) and visits them sorted, as klc's `BTreeSet`.

**`types: generic instances nested deep in signatures compile quickly`** (`nested_instances`:
`W<W<...<*const i64>...>>` 30 deep, 200 deep over `[0]*const i64`, `W3`, `WT`, `WO`, `E`, a self-
holding `List` and a cycle of 30 view structs; and its `_moved` half). klk's `view_targets` had
KF2-1's memo only (answers kept while no view struct is on the stack), and `view_writes`,
`owns_heap`, `iterator_part` and `drop_part` walked each field: `W<T> { a: T, b: T }` is walked
2^depth times, and as a generic instance holding a view it is a view struct (LT2u's G4), so
KF2's memo never applied under it. klc fixed all five in KF3-1/KF3-fix-1 (types.rs); klk never
ported them. Ported now, the same algorithm:

- `view_targets`: klc's `ViewTargets` (frames with the view structs each walk entered and cut, a
  memo whose answers hold wherever none entered is on the stack and every cut is, the view
  structs numbered into bit sets, `leaf_walk`'s early answer with no frame). New Tys fields
  `vt_frames`, `vt_memo` (`VtKept`), `vt_ids`, `vt_stack` (numbers now), `vt_on`; the `bits_*`
  helpers are klc's `Bits`.
- `view_writes`: each type walked once per outermost call (`vw_seen`, `vw_open`).
- `owns_heap`, `iterator_part`, `drop_part`: a set of the types found to hold none, per call.

**Same shape in klc, not luck.** After the port, klk and klc are both about cubic in a single
`W<...>` chain's depth (depth 100 / 200 / 400 over `[0]*const i64`: klk 0.16 / 1.1 / 10.9 s, klc
0.03 / 0.05 / 0.54 s): `closure_held`'s `plain` asks `view_like` (an outermost `view_targets`,
linear) of each level, and is itself asked of each level. Both compilers share it; klk's constant
is ~20x klc's (`sfields` copies, a `HashSet` per `holds_writable`/`pva_writable`). Not changed:
the suite's 200 levels take klk 1.3 s, and nothing in the corpus nests so deep.

**Timings** (release klc against klk built by build-tools.sh; `--emit-ll` unless noted):

| case | klc | klk before | klk after |
|---|---|---|---|
| many_projections, 8,000 functions | 0.89 s | 175.6 s (2,000: 5.4 s) | 0.95 s (2,000: 0.16 s) |
| nested_instances (`--emit-ll`) | 0.08 s | over 600 s (killed) | 1.30 s |
| nested_instances, the suite's build to an executable | 1.09 s | – | 2.2–2.5 s, prints `1` |
| nested_instances_moved (three use-after-move errors) | 0.01 s | – | 0.01 s, stderr equal |

Output is byte-identical to klc's in each (IR; diagnostics of the moved half). The suite's own
guards (20 s per case) stay as they are; suite.rs on main doesn't honour `KLC` (SH6h adds it), so
the two cases were run by hand, from the repository root, as the suite runs them.

**Gates** (binaries by build-tools.sh at 29b8071, tree clean):

| gate | result |
|---|---|
| the two suite programs, klk against klc | IR identical, the moved half's diagnostics identical, within the suite's limits (table above) |
| tests/run and tests/fail with conversions, `where`, projections or generic structs (1,424 files), klk before against after | IR and diagnostics identical, all 1,424 |
| `stages.py build --every 16` | 328 programs x targets: IR identical 223, differ 0, WRONG 0, failed 0, UNSOUND 0 |
| `sh6.py ide` / `fixes`, `--kind klk --every 10` | 673 / 1,022 jobs (59 fixes), 0 differ, 0 harness failures |
| `fixedpoint.sh --quick --dumps` | holds; peaks 116,728 / 117,956 KiB (ceiling 120,832, not raised); dumps B, C, D identical |
| `cargo test --release` | unit 411 passed (the lsp fuzz 3,785 s), kf10 4 passed; suite 16,141 passed, 0 failed (klc's, as on main) |

## 78. KF14: `x.into()` under a function's own `where`, refused after an earlier function's (2026-12-18)

The KF13 review's MAJOR 1 (~/.cache/kl-kf13-review/review.md), a klc bug that KF13 ported to klk
for byte identity. Fixed in both compilers under Graham's rule. Branch `kf14` from int4 0e9f342.
Built by Opus.

### 78.1 The bug

`x.into()` on a type parameter `T` finds `Into<C>` by Rust's rule when some bound or assumption
says `C: From<T>` (`into_by_rule`). klc keeps the (trait, first argument) pairs of every
parameter's bounds and every assumption in an index, `Globals.bound_args`, with the counts of
parameters and assumptions already indexed (milestone I). A function's own bounds and assumptions
are in force only while its body is checked: `push_local_bounds` puts its bounds on shared
projections in place on their parameters and appends its assumptions (on types holding a shared
parameter) after the global ones, and `pop_local_bounds` takes both away again. The index didn't
follow either:

- **The count of assumptions was never lowered** after `pop_local_bounds` truncated them. Once an
  earlier function with k ≥ 1 own assumptions had made a method call on a type parameter (which
  runs `into_by_rule`, which indexes), a later function's own `where C: From<T>` landed at the
  same places, below the count, and was never read: a valid `self.x.into()` was refused with "the
  method `into` needs `T: Into<C>`". Two methods of one `impl`, trait default methods, and two
  `impl`s all showed it (review probes p02, p02b, p13, p14).
- **An entry was never removed**, so a popped assumption stayed in force for the rest of the
  program: a sibling method without the `where` got "`C` doesn't convert from a `T`" instead of
  "the method `into` needs `T: Into<C>`" with its add-the-bound help (p04; refused either way, and
  no stale entry made a program accepted, since the conversion is checked again after).
- **A parameter replaced in place** below the parameter count was never read again: a default
  method's `where Self.A: From<U>` (a local bound on the shared projection `Self.A`) was missed
  after any earlier method call on a type parameter had indexed the parameters (§77's case; my
  probe ~/.cache/kl-kf14/probes/q1_inplace_proj.kl, refused by klc and KF13's klk, accepted by
  main's klk).

Before KF13 klk scanned every parameter and every assumption live at each call, which is the
right answer; KF13 copied klc's index to remove that scan's quadratic cost (§77).

### 78.2 The fix (klc and klk alike)

The index now holds only what is in force everywhere, and the function being checked's own are
read where they are:

- `Globals.local_on` (klk `Names.local_on`, `local_from`): the parameters `push_local_bounds` put
  the function's local bounds on, and where its own assumptions begin (`usize::MAX` / `i64.MAX`
  outside a function). Set by `push_local_bounds`, cleared by `pop_local_bounds`.
- `index_bound_args` (names/traits.rs; klk names.kl), moved out of `into_by_rule`: indexes the
  parameters added since and the assumptions below the function's own. The checker calls it
  before each `push_local_bounds` (check.rs; klk check.kl), so a parameter is always indexed as
  declared, never with a function's local bounds on it, and the assumption count never passes a
  function's own.
- `local_bound_arg`: the function's replaced parameters' bound instances and its own assumptions,
  scanned directly (a handful), consulted when the index has no entry.

So `into_by_rule` answers exactly what the old full scan answered (the parameters as they stand,
local bounds included, and every assumption in force), at KF13's cost: the index is still filled
once, incrementally, and the per-call scan is over one function's own few. The reviewer's
one-line form (`ix.1 = ix.1.min(n)` on pop) would have fixed the miss only; p04's stale message
and the in-place parameter case needed the split, and it was as cheap. klc's
names-phase `push_local_bounds` (signatures) doesn't index: `into_by_rule` isn't asked there.

### 78.3 Tests and klc's output

- tests/run/kf14_into_after_local_assumptions.kl (p02 with p02b's one-assumption sibling as well,
  `5 6 5`), kf14_into_default_method_assumption.kl (p13, `4 4`), kf14_into_other_impl.kl (p14,
  `1 2`), kf14_into_local_projection_bound.kl (the in-place case, `3 7`): refused by klc before.
- tests/fail/kf14_into_assumption_out_of_scope.kl (p04): "the method `into` needs `T: Into<C>`"
  with its help, at the sibling's `into`, and nothing about the method that has the `where`.
- p02c (the control, no method call in the earlier method) adds nothing the run cases don't
  cover, so it stays a probe.

Every review probe (p00–p14, r_range, t1, w1, w2, x1) and mine (q1–q3, x2) gives the same exit
status, stderr and IR in klc and klk, and the same stderr and IR as main's klk before KF13
(~/.cache/kl-kf13-review/out/*/base.*). **klc's output on the corpus didn't change**: its full
tests/expect run (19,878 jobs) differed only in the new tests' records (`--update --match kf14_`
stored them and their tests/ir.sums lines), so the quirks never showed in the corpus, as §77 found.
(The first run also showed int4's own stale records, README/guide line shifts and lsp_base.kl,
which int4 regenerated in ad11ab0b; kf14 merges that.)

### 78.4 The sibling bound leak: recorded, not fixed

The review's out-of-scope finding (probes/x1_sibling_bound_leak.kl): `impl<T> S<T> { fn a(self)
.. fn m<U>(self, u: U) -> T where T: From<U> { u.into() } }` refuses a call of the sibling `a`
with `T = C` ("`C` isn't `From<U>`, which `S.a` needs of `T`"); Rust accepts it. names/traits.rs
`where_pred` keeps a method's `where` the method's own only on a shared projection (`local_bounds`)
or on a type holding a shared parameter (`local_assumptions`); on the shared parameter itself it
becomes the parameter's bound (`bound_param`, `written_insts`), so the whole `impl`'s. It leaks both
ways: siblings' calls are asked for it, and siblings' bodies may use it (my probe x2_sibling_body.kl:
`fn a(self) -> T where T: Copy`, then `fn b(self) -> T { let y = self.x; let z = self.x; y }` is
accepted in both compilers; Rust refuses `b`). Older than KF13, identical in klc and both klks.

Not fixed here: the fix makes such a `where` local through the I-b machinery, whose body copies
(`local_param_copies`) and call-site checks are built for projections, not for an `impl`'s own
parameters; it also refuses sibling bodies that lean on the bound today, so it is a language-
visible change with its own review, not a one-liner. Recorded in OPEN_ITEMS (1h, the klc fix
stream list) as a KF candidate with both probes (~/.cache/kl-kf14/probes).

### 78.5 Gates

Binaries: klc `cargo build --release` at 222f4e1 (sha256 640e4fcd…); klk by build-tools.sh
(~/.cache/kl-kf14/new, sources digest d7c089b5…, the same at the later commits, which change only
tests/expect and sh6-sites.txt). Logs in ~/.cache/kl-kf14.

| gate | result |
|---|---|
| review probes p00–p14, r_range, t1, w1, w2, x1 and mine q1–q3, x2 | klc = klk (status, stderr, IR); stderr and IR = main's klk before KF13 |
| `stages.py build --every 4` | 1,313 programs x targets: IR identical 893, differ 0, B parts differ 0, WRONG 0, failed 0, timed out 0, UNSOUND 0 (klc refuses both 411) |
| `stages.py fail` (full) | 4,983 jobs, the same 4,983; stderr differs 0, other exits 0, wrong 0; baseline (0 entries): 0 new |
| `stages.py own --every 8` | 5,413 jobs: fn-diags equal 318,130, own-diags equal 317,177, graph classes equal 5,453, final xpart equal 4,794; exit 0 |
| `sh6.py ide` / `fixes`, `--kind klk --every 10` | 669 / 1,023 jobs (49 fixes), 0 differ, 0 harness failures (after sh6-sites.txt was regenerated for the line shifts) |
| `fixedpoint.sh --quick --dumps` | holds; peaks 122,124 / 121,700 KiB (ceiling 131,072); s2 IR identical both targets; dumps B, C, D identical |
| tests/expect, klc and klk | 19,878 jobs each: 0 differ, 0 stale |
| `cargo test --release` | unit 412 passed (the lsp fuzz 3,341 s), kf10 4 passed; suite 16,195 passed, 2 failed: every_fast_tick -O2 and every_several -O0, `every` timer tests whose output depends on scheduling, at a load average of ~40 from other gates; both pass on rerun (8 and 11 cases). The new tests pass at every build |

## 79. SH6s-3: the pending machinery deleted (2026-12-18)

§60.1's SH6s, item 3. Branch `sh6s3` from main 8b633b9. Built by Opus. Nothing has pended since
SH5h-2, and SH5h-3 took `--trust` away; the machinery that held a part back (and refused with exit
3) was still there, in the checker, the bridge, the SH5 stages, mono, the lowering and the
harness. It is gone, and klk's outputs are unchanged on the corpus.

### 79.1 What went

Lines of klk/*.kl against main after the merge of SH6s-2 (d75bff9; comments included): **2,643
deleted, 377 added (net −2,266)**, in 24 files.

| area | what | lines (−/+) |
|---|---|---|
| the checker (check.kl, names.kl, types.kl, traits.kl, collect.kl, ast.kl, regions/callonly comments) | `Ck.pending`/`pended`/`pend_item`, `Fs.pend`, `Done.pend`, `PendAt`/`pend_at`, `gpend`, `assoc_pend`, `sig_pend`/`item_pend`/`struct_pend`/`pend_args`/`pend_step`/`step_rank`, `todo`, the pending closures' source walk (`closures_in*`, `pend_closures`, `drop_closures`), the closure guard in an empty `closure_base`; `types.Pend`, `Tys.pend`/`pending`; `Names.pending`, `Pending`, `pend`/`pend_ctx`/`any_own_pending`, the trait steps' `set_ctx`/`clear_ctx`/`param_ctx` labels; the AST's `crits` (the H1 refusal's input) | −905 / +46 |
| contexts.kl, dumphir.kl, lsp_base.kl | H1's and H5's refusals (`contexts` and `linux_library_uses` return nothing now), `AstMarks`; dump-hir's `pending` lines | −209 / +11 |
| pipeline.kl, main.kl | `Why` (`klk build: pending STAGE REASON (N)`, exit 3), `stop`, `front_pends`, `SH5B_PASS_PENDS`, `CheckedParts.skipped`, the bridge's stand-ins for pending functions (`pend_ids`/`pend_why`), `klk check`'s pending lines and exit 3, the views section's `pending` lines, the build's per-stage pend tallies | −636 / +164 |
| the SH5 stages (ownstage, loans, holders, graph, drops, instcheck, flow) | `own_run`'s and the loans' groups (`pend_group`, `classify_pend`, `Loans.pend`), `Bd.pending`, `class_used`, the unknown classes (`Unk`, `used_unknown`, `class-pending`), `FnPend`, `FnRun.why`, `run_checked`'s `whole`/`borrow_whole` and its five pend fields, R2's unknown cross and flows (`runs-pending`, `referenced`, `flow_unk`), `check_with`'s, `view_items`' and `flow_passes`' groups; drops' `PENDED`/`PEND_WHY`; the instance check's `Item`s | −716 / +121 |
| mono.kl, selfcheck.kl | `Mono.pending` (`pending program`), `ckitems`/`ckpend`, `BUILD_CAP` (`--keep-going`'s instance cap) | −54 / +17 |
| lower.kl | the stand-ins' pends (`Fl.pending`, `Lw.pend`/`pend_why`/`stand_in`, `PENDED`, `is_stand_in`, `say_pending`); `lower`/`lower_ir` lose the `stand_ins` argument | −106 / +14 |
| doctest.kl | `Result2.pend` and exit 3 when every failure pended | −17 / +4 |

### 79.2 Decisions (Claude's, for Graham to review)

1. **`--keep-going` stays, as a no-op** (as `--pinned` was kept): stages.py's trust check and
   board-stage3.sh pass it; nothing is left for a later step to go on past.
2. **The bridge's fail-closed guards stay, as hard internal errors** (the docs review's §2.4: a
   guard against a state that "can't happen" is kept loud, not deleted). `error-type`,
   `unchecked-function`, `sh5-admitted`, `unchecked-global` and `test-missing` can only come from
   a klk bug now; they were `why.add(..)` (exit 3) and are `error: internal error in klk: bridge
   REASON (please report this)`, exit 70, as the lowering's own (`bridge_bugs`): `klk build` and
   `klk test` after the bridge's walks, `klk check` at once (before own, borrow and mono).
   `flowing_of` returns `None`; the editor's analysis reports the same text as an error
   diagnostic, so the borrow check and mono don't run and the server stays up. (Superseded by
   §79.6: the editor's analysis is klc's failed one, and a function with an error type no longer
   reports `unchecked-function` too.) The loans' hooks
   (`pend_group`, `classify_pend`, `Loans.pend`) always answered nothing and are deleted, not
   guarded: no state they could catch is left.
3. **`klk check --diag-keys` keeps `pending-pass debug not-run`**: a true statement about klc's
   debug-only recheck, which sh5.py's verdict form reads.
4. **Kept, because a stage form reads them and they aren't pends of klk's:** `klk stage own`'s
   `pending no-classes-line` and `pending interim-classes` (the replay of klc's runs can't rebuild
   an interim class), `klk stage mono`'s `pending-pass check_instances sh5-lt1x|lt1p` where
   `--xpart` isn't given (`Inner.unseeded`; `klk build` and `klk check` always seed), and `klk
   stage drops`' `pending F<id> sh5-graph-error` on stderr.
5. **`Done.func` stays an `Option`**, though every entry is `Some` now (27 readers; a follow-up).

### 79.3 Two live pends outside the corpus

Outside the corpus, two pends were still live:

- **A closure in an associated constant's value** (`impl T for Z { let N: i64 = (|x: i64| x)(3);
  }`): klc refuses it ("`N` must be a constant"); klk pended it (`pending check item-d`,
  `assoc-d`, exit 3), from `closure_expr`'s "not reached" guard for an empty `closure_base`. Now
  klk gives klc's error. New test: tests/fail/sh6s3_assoc_closure.kl (expectations from klc).
- **A cast inside a struct field's array length** (`struct S { a: [([0u8; K + 1] as [K +
  1]u8).len]u8 }`): names.kl's `array_len` pended `Const` where `len_hook` had no checker. klc
  reports 2 errors, klk 1 (it misses "cannot cast [3]i64 to [3]u8"), before and after: a
  pre-existing difference, not the pend's. **KF candidate** (OPEN_ITEMS).

  **Corrected by the review (§79.6):** "before and after" held for this exact shape only, and
  the pend wasn't the cast's alone. `Pend.Const` was live in valid programs too, through two paths
  (a layout's length reading a constant whose declared type has a computed length; a qualified
  path with a computed length in its trait arguments): where klk refused them honestly (exit 3),
  after the deletion the length was a silent `{error}`, so klk refused valid programs, ended in
  internal errors, and `klk check` accepted programs klc refuses (the cast case among them: `let
  A: [K + 1]u8 = ..; struct S { a: [(A as [K + 1]u8).len]u8 }`). Both paths are fixed, the cast
  case with them (§79.6).

The module headers SH6s-2 wrote (merged from main) said the machinery "is being removed (branch
sh6s3)" in check, collect, names, traits, types, pipeline, ownstage, loans, lower, mono, drops,
graph and dumphir; they describe the code as it is now, and ARCHITECTURE.md §2.4 and invariants 8,
28, 29 and 34 likewise (21 lines in, 22 out).

### 79.4 The harness

By a subagent (Opus); its forms run in the gates below. klk/tools/*.py and data: **2,093 deleted,
335 added**.

- **stages.py:** the `keepgoing` form (it judged `--keep-going`'s exit 3) and the `lowershare` form
  (the pending share) with their helpers; the pending-line parser and `ir`'s `--dump`/`--err`;
  `check_ir` takes `strict=`. mono, drops, build and test: their pend tallies gone, and an exit 3
  or a `pending` line (but drops' `sh5-graph-error`, where klc stops before C) now fails the form.
  `fail` keeps refusing an exit 3 as WRONG (never a baseline entry). `trust_gone` and mono's
  `--xpart` stay; the fixed-point self-test's fake klk fails with exit 70 now.
- **sh5.py:** the step and group tables (`GROUPS`, `STEPS`, `BUILT`, `step_built`), the event tags,
  `pending_ok`, the own form's `class-pending`, `runs-pending`, `unknown [..]` and `pre-diags`
  handling, the verdict form's front-end pends, item and pass checks and the "pends whole"
  excuses. Only `pending-pass debug not-run` is accepted; any other `pending` line fails, a
  missing klc error is UNSOUND. The ratchet's `front` kind and the `diag pending (front end)`
  floor are gone (sh5-floors.txt now fails on an unknown key); `refused`, `jobs` and the two other
  floors stay. `stage own`'s `no-classes-line` and `interim-classes` runs fail the form as
  before ("not replayed").
- **oracle.py:** the pending ratchet (`--pend-only`, `--pend-baseline`, `--write-pend-baseline`)
  and klk/tools/pend_baseline.txt; the sigs form's tag check. **sigs.py, hirform.py:** `pending`
  lines and their excuses (one would now differ).
- Kept: klk/tools/stage-edge/sh4b_kg_standin.kl and sh4b6_kg_standin_d.kl (corpus files of
  stages.py and expect.py: their counts and floors), tags.py (the oracle's site measurement;
  otherwise pend-only, a later deletion). Earlier sections' mentions of `keepgoing`,
  `--pend-only` and pend_baseline.txt are history and stay.
- sh6-sites.txt regenerated (`sh6.py sites`) for the line shifts.

### 79.5 Gates

Binaries by build-tools.sh at the merge b9c17d6 (tree clean; klc rebuilt with KF14), against
klc. Earlier runs at ba5f6f6 and c23a7a8 (before the merge) gave the same results.

| gate | result |
|---|---|
| `stages.py build --every 4` | 1,313 programs x targets: IR identical 896, differ 0, B parts differ 0, klk failed 0; klc refuses: both 409, UNSOUND 0 |
| `stages.py fail` (full) | 4,986 jobs: the same 4,986; stderr differs 0, other exits 0, wrong 0; baseline 0 new, 0 no longer seen |
| `stages.py own --every 8` | 5,413 jobs, 0 differ (own-diags equal 316,983, fn-diags equal 317,938), 0 harness failures |
| `stages.py selfcheck --probes 10 --guide` | 10,076 jobs, 10,058 clean, 18 skipped |
| `unitgold.py` (klk) | 777 programs, 0 differ |
| `expect.py` (klk) | 19,881 jobs, 0 differ, 0 stale; with klc too (tests/expect current, nothing to regenerate) |
| `sh6.py ide` / `fixes --every 10` (klk) | 670 / 1,023 jobs (44 fixes), 0 differ, 0 harness failures |
| `sh6.py lsp` (klk, sessions made for this checkout) | 6,781 jobs, 1 differ, 0 harness failures: the session on klk/main.kl, where the **reference** side failed: klc ran out of the harness' 4 GiB address space (`memory allocation failed`, status −6; klk peaks at 3.5 GB and stays under it). Replayed without the limit, klc's and klk's messages are byte-identical (both exit 1, as on main). The session is generated from this checkout's klk/main.kl; main's own session for it costs klc 1.47 GB, this one more than 3.75 GB: the probes moved with the text. A memory cliff of klc's, not a klk difference; the session wants watching (a larger limit for it, or a smaller program) |
| `fixedpoint.sh --quick --dumps` | holds; s2 IR identical; dumps B, C, D identical; **peaks 119,776 / 119,956 KiB** (ceiling 131,072), against main's last recorded 122,124 / 121,700 (§78) and 122,352 / 121,992 (§80): about 2 MiB lower, though the peak moves by several hundred KiB from run to run (§71.3; base and branch measured back to back here: 120.4–121.2 MB either way) |
| `bootstrap/build.sh` | the fixed point holds (IR_b == IR_c at both targets) |
| `KLC=build/klc cargo test --release --test suite` | 16,196 passed, 0 failed |
| klk binaries (build-tools.sh) | built: ~/.cache/kl-sh6s3-tmp/fin2 |

An earlier `own` run (before the merge) had one harness failure: tests/fail/kf9_instance_holds_itself.kl
at B, where the SH5 corpus cache's klc (klc-main-7dbe4b3, older than KF9b) overflows its stack on a
job missing from the cache; the current klc gives its errors (exit 1). Not this step's; the cache
wants refreshing (`sh5.py cache`) or the job an sh5-exempt.txt entry.

**The forms the step edited, in full** (the review's MINOR 4; run at the fix-ups' a10b891, klk
~/.cache/kl-sh6s3-tmp/fx3, against the checkout's klc, logs ~/.cache/kl-sh6s3-tmp/final2):

| form | result |
|---|---|
| `stages.py verdict` (full) | 43,309 jobs: program equal-accept 17,879, refuse (klc refuses) 25,427, unreadable 3; diag equal 60,948; ratchet: refused by both, listed and seen 25,406; **75 harness failures**, all `text-differ ... not in sh5-known.txt` on "no module `m`" messages (tests/fail/hw_syntax_errors.kl, modules_unknown/main.kl, traits_review_d_missing_module.kl, and guide and probe files of 08-methods, 13-modules, 15-testing): klk's text is the checkout klc's byte for byte (and the branch's klk before the fix-ups gives the same), but the note listing klc's built-in libraries has changed since the SH5 cache's klc (klc-main-7dbe4b3). Pre-existing, the stale cache's (the review saw 4 of them; `sh5.py cache` would clear them all) |
| `stages.py views --every 4` | 10,829 jobs, every pass equal, 0 differ, 0 harness failures |
| `stages.py mono --every 4` | 1,317 programs x targets, seeds none/1/2: ok 940, differ 0, C not reached 377, UNSOUND 0 |
| `stages.py drops --every 4` | 1,317 programs x targets, seeds none/1/2: ok 1,172, differ 0, B not reached 145 |
| `oracle.py --forms sigs,hir --mutants 20` (tests/run, tests/fail, examples) | sigs 4,102 inputs, 4,102 equal; hir 4,102 inputs, 4,102 equal (428,250 functions, 0 differ; 2,875 diagnostics, 150 handlers, 0 differ) |

### 79.6 Review fix-ups (2026-12-18)

The review (~/.cache/kl-sh6s3-review/review.md: request changes; BLOCKER 1, MAJOR 2, MINOR 3
and 4, NITs 5 and 6) found that `Pend.Const`, names' "a length I can't work out", was still
live outside the corpus, through two paths; the deletion turned its honest refusal (exit 3) into
a silent `{error}` length. Fixed in a39402d, 0dbe6d9 and a10b891 (tests in those and 947ff21,
cf1d3a6), by Opus.

**BLOCKER 1, path A: a layout's length reads a constant whose declared type has a computed
length** (`let A: [K + 1]u8 = ..; struct S { a: [A.len]u8 }`), or a length holds a type with
one (a cast). Struct and enum lengths are worked out before the layouts by `len_hook`'s checker;
`const_global` resolves `A`'s type there, and `give_lens` gave nothing before the layouts, so
names' `array_len` met a length no one gave. klc's `Globals::array_len` makes a FnChecker
wherever it is met, inside another one's length too. Now `give_lens` works such a length out in
`len_hook`'s checker as well (`array_len_ck` keeps the checker's function state aside, as a
nested FnChecker would), so `len_hook` is re-entrant; a length `length_ok` refuses is left to
names, which reports it as klc does before it makes the FnChecker. names.kl's comment ("only a
refused cast holds") is replaced.

**Path B: a qualified path's trait arguments hold a computed length** (`<Z as Tr<[K +
1]u8>>.n()`). `qualified_parts` resolved the bound with nothing given. Giving every length
first, as `resolve_type` does, would not be klc: a type's resolution goes on past an error, but
a bound's stops at its first refused argument, so klc never works out (or reports) a later
argument's length (`<Z as Tr<[K + 1]u8, [K + Q]u8, [Q2]u8>>`: klc reports `Q` only). New
`resolve_bound_ck`: names is asked which lengths the resolution reaches (`len_ask`: a length
not given is put in `len_wanted` and taken as an error; that resolution reports nothing and
records no index), they are given in that order, and it asks again until nothing new is wanted;
then the bound is resolved. Only a bound with a non-literal length asks. `qualified_split` (the
quiet question whether names follow the constant) resolved its type and bound with nothing given
too: the same now, quietly (the lengths' errors with the rest, as klc's quiet `Diags` take its
nested FnChecker's).

**Item 3, fail closed.** Every call of the checker into names' `resolve_in`, `resolve_type` and
`resolve_bound` now gives its lengths (`resolve_type`, `resolve_type_g`, `qualified_parts`,
`qualified_split`). names' `array_len` with no hook, no given length and no question is a klk
bug: `error: internal error in klk: names array-len (please report this)`, exit 70 (diag.kl
`internal_error`; in the editor's worker a crash, which the supervisor gives as klc's failed
analysis).

**MAJOR 2.** The bridge no longer counts a function refused for an error type as missing: one
reason, `error-type`. Hidden `KLK_BRIDGE_FAULT=REASON` makes the bridge report REASON as a guard
would (usage in pipeline.kl's header and ARCHITECTURE.md §2.4). tests/suite.rs's `bridge` jobs
(only when `$KLC` is klk): `build` (`error-type`), `check` (`unchecked-function`) and `test`
(`test-missing`) exit 70 with exactly the message, and pass without the fault; the editor with the
fault publishes the failed analysis on open and after a change, answers hover (`null`) and
symbols (`[]`), shuts down and exits 0. Both jobs fail with the branch's klk before the fix.

**MINOR 3, decided: klc's form.** A bridge bug in the editor's analysis is now the analysis klc
gives when its checker panics: `analyze_text` returns at the bridge (`Analyzed.failed`) and
lsp_base.kl `analyze` gives `FAILED` at 0:0 with no index, as for a poisoned analysis; the panic
is marked in the session log (`! panic`, as klc's `catch_unwind`; `Server.analysed`, and a
probe's through `PROBES.panicked`). Not hard, and sh6.py compares the server with klc. The
comment "stops before the later passes" is gone with the code. (§79.2 item 2's editor sentence
is superseded.)

**§79.3 and OPEN_ITEMS** said the cast case was "the same before and after"; corrected in both
(the claim held for r1g's exact shape only). The KF candidate is closed by path A's fix: r1g
and r1e now get both of klc's errors.

**The index's order** (found here, comparing `dump-ide`): `give_lens` works a type's lengths
out before names resolves the type, so the records the length's checking makes (the use of `K`
in `[K + 1]u8`, the expressions' types) went into the index before the type's own, where klc's
nested FnChecker makes them when names reaches the length. That already put klk's index out of
klc's order for `let y: (S, [K + 1]u8)` in a body (before SH6s-3 too), and the two fixes above
would have spread it (the uses in `<Z as Tr<[K + 1]u8>>` came before the trait's). Now the
records are cut out as the length is worked out (ide.kl `rec_mark`/`rec_cut`, kept in names'
`len_recs`) and put back when `array_len` reads it (`rec_put`, a `Call`'s counts moved with
them); a length names never reaches leaves none, as in klc. The length's diagnostics likewise
(names' `len_diags`): they go into the `Diags` names is given when it reads the length, so they
come in klc's order (`let x: (Nope, [K2 + 1]u8)`: `Nope` first; the editor publishes them in that
order, and `dump-ide` lists them so), a quiet resolution's are quiet (`qualified_split` no longer
swaps the checker's `Diags`), and a bound's length past its first refused argument reports
nothing. (0dbe6d9, a10b891; tests/run/sh6s3_len_const_type.kl's body case,
tests/fail/sh6s3_len_order.kl.)

**Probes, against klc** (klc build: diagnostics byte for byte, exit, IR where accepted; `klk
check`'s exit and diagnostics; `klk test` of v16; `dump-ide` with the sites' tags masked):
- The review's 18 named ones (v1, v2, v4, v5, v7, v8, v11, v15, v16, x7, n7, a1, v19, v21, v23,
  e1, e2, x8): all equal klc. x7 now gets klc's "mismatched types: expected [3]u8, found [2]u8"
  from `klk build` and `klk check` (exit 1); n7 and a1 klc's cast error. All 75 of the review's
  probes equal klc on build and check, and on dump-ide but for two fix lines' site tags (a3,
  n11: the tags' text, which sh6.py maps).
- 29 more (~/.cache/kl-sh6s3-tmp/probes-fixups, with pr.sh and ide.sh): qualified paths
  through `qualified_split` (`<Z as Tr<[K + 1]u8>>.C.f`), a binding (`Out = i64`), a generic (`T: Tr<[K + 1]u8>`), a
  function value, three arguments of which the second is refused (klc reports its length only),
  an unknown trait over a bad length; constants chained (`C: [A.len * 2]i64`, a cast of `B` in
  `C`'s type), a `var` of such a struct, a generic struct, a constant whose type names nothing,
  uses itself, or two that use each other, `size_of` and a `var` in a constant's type, an enum
  discriminant, a body's `(S, [K + 1]u8)` and `(Nope, [K2 + 1]u8)`: all equal klc, dump-ide
  included. The branch's klk before the fix-ups differed on 17 in build or check and on 20 in
  dump-ide (four of these, the body's types, already on main).
- The editor (the review's lsp/drive.py: diagnostics, a hover, shutdown): v4, x7 and v23 give
  klc's server's answers (x7's hover `let A: {error}` is klc's too); with `KLK_BRIDGE_FAULT`,
  klc's failed analysis and a clean exit.

**Tests** (expectations recorded with klc, `expect.py --update --match sh6s3_`; each fails with
the branch's klk before the fix-ups, but the two NIT 6 closures, which it already got right):
- tests/run/sh6s3_len_const_type.kl (path A: v1, v4, v5, v11, v15 shapes, a constant chain, a
  generic struct, a `var`, and a body's `(S, [K + 1]u8)` for the index's order),
  tests/run/sh6s3_qualified_len.kl (path B: a function, a constant, `qualified_split`'s `.C.f`,
  a binding, a generic's bound, a function value; v23's literal sum).
- tests/fail/sh6s3_len_const_mismatch.kl (x7), sh6s3_len_const_unknown.kl,
  sh6s3_len_const_cast.kl (n7, a1, the KF candidate's r1g shape, a cast to a longer array: 4
  errors), sh6s3_qualified_len_unmet.kl (e1, e2), sh6s3_qualified_len_nofn.kl (x8),
  sh6s3_qualified_len_reached.kl (`// no-error: Q2`: the length past the refused argument),
  sh6s3_len_order.kl (the diagnostics' order; `// no-error: K3`), sh6s3_trait_default_closure.kl
  (NIT 6's c1).
- tests/suite.rs `bridge` (klk only): MAJOR 2's hook, as above.

NIT 5 (`--keep-going`, the `pending` lines' name) is left as the review says it can be.

**Found and not fixed:** an lsp session (below; probe a8a0e2cbf5b0fce6, of
f08_mixed_elem_sibling.kl) on which both servers overflow their stacks: klc
aborts (its checker's thread, "has overflowed its stack"), klk's worker dies of SIGSEGV. The same
with main's klk before SH6s-3 (8b633b9) and the branch's before the fix-ups: not this step's. It
appeared because the generated sessions' edits are seeded by their index, and the new test files
moved this probe's from 05321 to 05335. Under the real `klc lsp` klk's supervisor survives it
(a worker death in an analysis gives klc's failed analysis) where klc's process ends.

**Gates** (binaries by build-tools.sh at a10b891, tree clean: ~/.cache/kl-sh6s3-tmp/fx3; logs
~/.cache/kl-sh6s3-tmp/final2):

| gate | result |
|---|---|
| `stages.py build --every 4` | 1,317 programs x targets: IR identical 896, differ 0, B parts differ 0, klk failed 0; klc refuses: both 411, klk builds 0 (UNSOUND) |
| `stages.py fail` (full) | 5,010 jobs: the same 5,010; stderr differs 0, other exits 0, wrong 0; baseline 0 new, 0 no longer seen |
| `stages.py own --every 8` | 5,415 jobs, 0 differ (own-diags equal 316,945, fn-diags equal 318,093), 0 harness failures |
| `stages.py selfcheck --probes 10 --guide` | 10,090 jobs, 10,072 clean, 18 skipped |
| `expect.py` (klk) | 19,925 jobs, 0 differ, 0 stale, 0 unstable |
| `sh6.py ide` (klk, the full form, `--every 1`) | 6,726 jobs, 0 differ, 0 harness failures |
| `unitgold.py` (klk) | 777 programs, 0 differ |
| `sh6.py ide` / `fixes --every 10` (klk) | 672 / 1,025 jobs, 0 differ, 0 harness failures |
| `sh6.py lsp` (klk, sessions made for this checkout: 6,597) | 6,796 jobs, 1 differ, 0 harness failures: the session on klk/main.kl, the reference side again (klc out of the harness' 4 GiB, status −6, as in §79.5). Replayed with klc unlimited: klc passed 10 GB and was stopped after 12 minutes; klk finishes under the 4 GiB (exit 1), and its 1,567,538 bytes of messages begin with every one of the 1,544,184 klc had written. It recurs: the session wants a larger limit for klc, or a smaller program |
| `fixedpoint.sh --quick --dumps` | holds; s2 IR identical; dumps B, C, D identical; peaks 119,808 / 118,832 KiB (ceiling 131,072) |
| `bootstrap/build.sh` | the fixed point holds (IR_b == IR_c at both targets) |
| `KLC=build/klc cargo test --release --test suite` | 16,228 passed, 0 failed (the `bridge` jobs among them) |
| klk binaries (build-tools.sh) | built: ~/.cache/kl-sh6s3-tmp/fx3 |

The probe session above (both servers overflow their stacks) came up in a run at 947ff21, whose
sessions put it at 05335; at a10b891 the new fail test moved it on again and the run has no such
difference. It is recorded under "Found and not fixed".

## 80. SH6s-2: module headers and an architecture note, in klk's own terms (2026-12-18)

§60.1 item 2. klk's comments explained code as "klc's X" or by step codes, which mean nothing once
klc is retired. This step is comments and one document; no code changed.

**What was done.**
- All 96 `klk/*.kl` have a new leading header (`//!`): what the module does, its stage (front end,
  names, check, ownership, mono, lower, build, tools, support), its main types and entry points,
  what it relies on and who uses it, and an `Invariants:` paragraph where another stage depends on
  something it establishes (or the other way round). Provenance is one line ("ported from
  src/x.rs"); step codes are references in parentheses only. Headers that mention the pending
  machinery or `--trust` say it is being removed (branch sh6s3). Only header lines were touched (a
  diff with comment lines removed is empty).
- The generated files' headers come from their generators, so the generators were changed to emit
  the new text: klk/tools/libpin.py (libtext.kl), klk/tools/gen_docb.py (dochtml_data.kl),
  klk/tools/docb_head.kl (the head of docb.kl). `libpin.py --check` holds, and regenerating gives
  no diff. debugesc.kl's header is hand-written (esc_ranges.rs prints only the ranges); unicode.kl's
  comes from klk/tools/unicode_tables.rs, changed to match (review corrections, below).
- klk/ARCHITECTURE.md (about 530 lines): the two programs; the pipeline from source to executable
  in the order pipeline.kl runs it (lexer, parser, modules, merge, collect/names, check and its
  whole-program follow-ups, bridge, the view walks, ownstage, mono with instcheck, lower, build);
  the data between stages; the ownership stages; mono and lowering; the language server's process
  model; the bootstrap, the embedded library and the fixed point; the test hooks (tests/expect,
  `--self-check`, the unit tests, the fixed point); 33 cross-stage invariants, each with where it
  is established and where relied on; and where to start for a language feature or a checker bug.

**Invariants found** (the plan's design sections, and the modules' comments, were searched for
"invariant", "relies", "must", "assumes"): the stack slot of every local for the whole function
(the one §60.1 names; lower.kl against the borrow check, guarded by
tests/run/vareview_core_b34d.kl); the untracked loan of a view value (graph.kl); no view as a type
argument (checker, mono); no abstract instance reaches lower; mono's once-only, deterministic
order and unique symbols; an instance's view sources are its template's; hoist, exit numbers and
call regions before any graph, and plans applied before mono copies them; `Program.admitted`;
interned drop plans; stable ids; one position space; output independent of table order (the fixed
point); the tools/compiler split and `is_tool`; self-check hooks; the ide recorder and the sites
map; libtext against lib/; C parameter lists; stack depth; fmt idempotence; the character
tables; type interning; `collect`'s step order; the vtable slot order; symbol ids of keywords; blanked
library regions; node forwarding; array lengths; the freed AST; the view walks before ownstage; the
verdicts; the worker's control lines; the language server's capture hook; markdown as a leaf.
Two were stated from the plans and the old comments without tracing both ends of the code, and
want a reviewer's eye: lsp_lifetimes' `a.labels` (built while bodies still exist) and
`modules.READ_HOOK` (set in `lsp_base.analyze`).

**Notes for the sh6s3 merge.** Header text only; where a header names `pend`, `pending`, `trust`
(check, collect, pipeline, ownstage, loans, lower, mono, drops, graph headers), the lines go with
the code. `loans.pend_group`, `classify_pend` and `Loans.pend` are leftovers the loans header marks
for removal.

**Gates.**

| gate | result |
|---|---|
| diff of the 96 files with comment lines removed | empty |
| `klc fmt --check klk/*.kl` | clean |
| `libpin.py --check`, `gen_docb.py` | current; no diff |
| `fixedpoint.sh --quick` (klc built from this tree) | holds; s2 IR identical both targets; peaks 122,352 / 121,992 KiB (ceiling 131,072) |
| `expect.py`, klc | 19,878 jobs, 0 differ, 0 stale (the fmt-repo records did not change: no line counts are stored) |
| `expect.py --kind klk` (klk built from this tree by build-tools.sh) | 19,878 jobs, 0 differ, 0 stale |
| `sh6.py sites` | regenerated (286 sites), committed |

**Review corrections** (2026-12-18; review ~/.cache/kl-sh6s2-review/review.md: 6 invariants
correct, 25 imprecise, 2 wrong). Comments, ARCHITECTURE.md and one generator only; no code changed.
- §9's invariants rewritten after tracing each in the code: 3 (type arguments and boxes: the
  checker's admissions, mono's `no_view_boxed`; no alignment rule) and 26 (hoist moves a node's
  content to a new id; there is no forward, and mono moves nothing) were wrong; the 25 imprecise
  ones now name where each is established and relied on. Added 34 (module `var`s live per
  process), 35 (call ids and `last_call_id`) and 36 (span-keyed `boxed_views`): 36 invariants.
- §1's module split (klc-tools holds every compiler module but main.kl); the pipeline diagram and
  §2.3-§5 (regions in collect, regcheck in the checker, lt2x in the ownership stages, the
  follow-ups after hook A, hook B after the view walks, `decide` private to `apply`, instcheck on
  the admitted instances only, `MonoOut`, mono's roots, `--checked` is memory checking); §2.4's
  error stop is before the bridge, and the bridge's guards (`sh5-admitted`, `unchecked-function`,
  `unchecked-global`) are live; §8 (unitgold.py owns the unit-* goldens; the unit tests' modules;
  fmt-repo records hold only `same`) and §10 (`klc build FILE --dump-at B`).
- 29 module headers corrected as the review listed (graph, pipeline, check, merge, contexts,
  cabi, lower, hir, instcheck, mono, types, f8walk, collect, super, lsp_base, docmain,
  docb_head.kl then docb.kl, ide, dumpide, selfcheck, lsp_log, doc, doctest, unicode, and the
  minor drops, moves, loans, ast, build).
- unicode.kl's header comes from klk/tools/unicode_tables.rs, which wrote the old one: the
  generator now writes the corrected header (users: the language server and super.kl), and
  rerunning it reproduces klk/unicode.kl byte for byte.

| gate | result |
|---|---|
| diff of klk/*.kl against a402a2a with comment and blank lines removed | empty (96 files) |
| `klc fmt --check klk/*.kl` | clean |
| `libpin.py --check`, `gen_docb.py --check` | current |
| unicode_tables.rs (rustc 1.99.1) | reproduces klk/unicode.kl |
| `sh6.py sites` | regenerated (286 sites; only klk line numbers changed) |
| `expect.py`, klc | 19,878 jobs, 0 differ, 0 stale |
| `expect.py --kind klk` (build-tools.sh pair from this tree) | 19,878 jobs, 0 differ, 0 stale |

## 82. KF15: three open klc/klk bugs (2026-12-18)

Three items left open by KF14's review and by SH6s-3 (OPEN_ITEMS "KF14 merged", "SH6s-3 merged").
Branch `kf15` from main 238e108. Built by Opus. Two are fixed in both compilers; the third would
change which programs are accepted, so it is reported, not fixed (§82.2).

### 82.1 `local_param_copies` was linear in all the parameters per method (KF14 review, MINOR 1)

After the body of a function with its own `where` on a shared projection, `local_param_copies`
(klc names/traits.rs; klk check.kl) makes the body's own copies of those parameters and of their
projections, found by owner. klc built that owner map over every parameter of the program for
each such method (a `HashMap` rebuilt, 47% of the time in hashing and allocation); klk scanned
every parameter for each parameter it copied, with no allocation. Both were methods × parameters:
perf/mixA_inplace.kl (the suite's `many_projections`, 8,000 generic functions, then a trait with
2,000 default methods `fn cN<U: Tr>(self, u: U) -> Self.A where Self.A: From<U>`) took klc 47 s.

Both now keep the map as the parameters grow, as `proj_roots` is kept (KF13): klc
`Globals.proj_children` and klk `Names.proj_children`/`proj_children_params`, a watermark and the
projection parameters (not copies) by owner, in parameter order, brought up to date at each call.
It is exact because a parameter's `proj` owner and `copy_of` never change once it is pushed, but
for the copies' own (which the map leaves out): the in-place replacements (`push_local_bounds`,
`bounded_defs`, the impl-method checks) only change bounds and instances, and the one `pop`
(names phase, trait placeholders) is before the first call. The output is unchanged: IR and
diagnostics byte-identical before and after, klc and klk, on the four perf inputs.

| input (release, `--emit-ll`) | klc before | klc after | klk before | klk after |
|---|---|---|---|---|
| mixA_inplace (8,000 fns + 2,000 methods) | 46.6 s | 1.31 s | 2.32 s | 0.80 s |
| mixA_half (8,000 + 1,000) | 23.0 s | 0.98 s | 1.63 s | 0.73 s |
| many_mixed | 54.6 s | 1.51 s | 2.53 s | 1.07 s |
| many_projections (8,000 fns) | 0.94 s | 0.85 s | 0.64 s | 0.64 s |

(Inputs in ~/.cache/kl-kf14-review/perf; one run for klc before, the best of two otherwise. The
review measured 32 s for klc on a quieter machine.)

### 82.2 The stale "doesn't convert" message through an in-place bound's copies: not fixed

The cause (probes b4/b4r, ~/.cache/kl-kf14-review/probes): the copies `local_param_copies` makes
after `fn conv(..) where Self.A: From<Self.B>` carry the bound `From<Self.B>` and are ordinary
parameters to `index_bound_args`, which indexes (From, `Self.B`) for good at the next function. A
later sibling's `b.into()` on `Self.B` then finds `Into` by rule, and the conversion check refuses
it with "`Self.A` doesn't convert from a `Self.B`" instead of "the method `into` needs `Self.B:
Into<Self.A>`". The same in klc, KF14's klk and main's klk before KF13 (whose full scan read the
copies too): a klc bug klk copied.

The fix is one line in both (`index_bound_args` skips parameters with `copy_of`, which are a body's
own, as `proj_roots` skips them). Tried in klc: b4 then gets b4r's message, and b8/b8r stay
accepted. **But it changes a verdict**, so it is not made (the language is frozen):

```kl
struct S<T> { x: T }
impl<T> From<T> for S<T> { fn from(x: T) -> S<T> { S { x: x } } }
struct C { d: i64 }
impl From<i64> for C { fn from(x: i64) -> C { C { d: x } } }
trait K {
    type A;
    type B;
    fn conv(self, b: Self.B) -> Self.A where Self.A: From<Self.B> { b.into() }
    fn other(self, b: Self.B) -> S<Self.B> { b.into() }
}
struct W {}
impl K for W { type A = C; type B = i64; }
fn main() { let w = W {}; print(w.conv(3).d, " ", w.other(4).x, "\n"); }
```

klc and klk accept it today and print `3 4`: the stale entry gives `other`'s `b.into()` the `Into`
method, and `S<Self.B>: From<Self.B>` holds by the written `impl`. With the two methods swapped,
both refuse it ("the method `into` needs `Self.B: Into<S<Self.B>>`"), as they refuse a plain
`fn f<T>(b: T) -> S<T> { b.into() }`. The fix makes the first order refused too (consistent, and
Kl's rule for `x.into()` on a type parameter), so it refuses a program both compilers accept.
Rust accepts both orders (its blanket `Into` for every `From`). Probes v2_generic_impl.kl,
v2r_generic_impl.kl in ~/.cache/kl-kf15-tmp/probes. Nothing in the corpus relies on it: klc with
the one-line fix, over the whole of tests/expect (19,935 jobs), differs only in 33 jobs that need
the toolchain beside the checkout (the trial klc was built outside it): no diagnostics, status or
IR digest changed. A decision for Graham: OPEN_ITEMS, KF15.

### 82.3 Both language servers overflowed their stacks on one generated session

The session (`sh6.py sessions`, probe a8a0e2cbf5b0fce6 over f08_mixed_elem_sibling.kl, seed
5335) breaks the text into `struct R<'a> { s: [dyn]*const R, wr: *[dyn]i64 }`: a view struct
holding an owner of views of its own type. Not an IDE problem: `klc build` of `struct R<'a> { s:
[dyn]*const R } fn main() {}` overflowed too, in klc (abort) and klk (SIGSEGV), on main as well.

A real infinite recursion, not deep input (klc's backtrace, types.rs): `lts_elem(*const R)` (may
`*const R` be a rule 1 owner's element?) runs `held_closures` and `holds_view_instance`, fresh
walks that go through `*const R` into `R`'s fields and ask `view_like([dyn]*const R)`, so
`view_targets` of the owner, so `lts_elem(*const R)` again, with the same view structs open, for
ever. `view_targets`' cycle cut (KF3) is only at view structs, and `view_like(R)` answers `true`
for a view struct without entering it. Every shape of it overflowed: `Option<[dyn]*const R>`,
`[dyn](*const R, i64)`, `box *const R`, `[2]*R`, `[dyn]Option<*const R>`, `[dyn][dyn]*const R`,
`enum E<'a> { A([dyn]*const E), B }`, and `P`/`Q` holding owners of views of each other. With a
view struct between (`struct R<'a> { s: Option<V> }`, `struct V<'a> { x: [dyn]*const R }`) the
declarations alone compiled: the inner walk is cut at `V`. But a program using them overflowed
too (the review's NIT 3, its probe m8_nested_vs.kl: a `name: str` field and a `main` storing `&a`
in a `V`; base klc 134, klk 139), and KF15 fixes it as well
(tests/run/kf15_view_struct_between_owner.kl, §82.6).

The fix (klc types.rs, klk types.kl, the same): `lts_elem` keeps the elements it is deciding, each
with the number of view structs `view_targets` has open (klc thread-local `LTS_OPEN`, popped on
unwind as `view_targets`' `Open`; klk `Tys.lts_open`). Asked again of the same element with the
same number open, it answers `true`: the walk already open decides it (the greatest fixed point).
That condition is the one that recursed for ever: with no view struct opened on the way, the
inner call repeats the outer one's walk and meets the same question again; with one opened, the
inner walk is cut there and the old answer stands, so no program that compiled before is
affected. Such programs now compile and run in both compilers (tests/run below), with the same IR
and diagnostics, and the session's answers are byte-identical between the two servers. (Those
whose struct also holds a view instance are refused since the review fix-ups, §82.6.)

### 82.4 Tests

- src/kf15_tests.rs `many_methods_with_their_own_where_are_quick` (mixA_inplace generated; 10 s in
  release, 100 s in debug; it takes about 1 s) and the suite's "gtraits: many default methods
  with their own where on a projection" (20 s, as `many_projections`; under `KLC=build/klc` too).
- tests/run/kf15_view_struct_owns_views_of_itself.kl: `R` (a tree, counted), `O`, `T`, `E`, `P`/`Q`
  (`3 b`, `o1`, `t1 7`, `2 1`, `pq`); its records in tests/expect and tests/ir.sums
  (`expect.py --update --match kf15_`).
- lsp::tests::view_struct_owning_views_of_itself (open, diagnostics, hover, completion; the
  session's broken text, a code action, hover) and its session
  tests/lsp/sessions/view_struct_owning_views_of_itself.log (`sh6.py import`: replay equal). Main's
  klk dies on it with SIGSEGV.
- No test for §82.2 (not fixed).
- klk/tools/sh6-sites.txt regenerated (`sh6.py sites`; klk line numbers only).

### 82.5 Gates

Binaries: klc `cargo build --release` at 7afb521 (sha256 2b25357f…); klk by build-tools.sh at
7afb521, tree clean (~/.cache/kl-kf15-tmp/fx, sources digest 0611efbe…); ac49175 changes only
sh6-sites.txt. Logs in ~/.cache/kl-kf15-tmp/gates.

| gate | result |
|---|---|
| `stages.py build --every 4` | 1,318 programs x targets: IR identical 896, differ 0, B parts differ 0, klk failed 0, timed out 0; klc refuses: both 413, klk builds 0 (UNSOUND) |
| `stages.py fail` (full) | 5,010 jobs, the same 5,010; stderr differs 0, other exits 0, wrong 0; baseline (0 entries): 0 new |
| `expect.py`, klc and klk | 19,935 jobs each: 0 differ, 0 stale, 0 unstable |
| `unitgold.py check` (klk) | 777 programs (453 clean, 324 refused), 0 differ |
| `sh6.py ide --every 10` (klk) | 672 jobs, 0 differ, 0 harness failures (after `sh6.py sites`: the first run's 672 harness failures were the line shifts) |
| `sh6.py lsp` (klk, sessions made for this checkout: 6,598) | 6,798 jobs, 1 differ, 0 harness failures: the session on klk/main.kl, klc out of the harness' 4 GiB (status −6), as in §79 |
| `fixedpoint.sh --quick --dumps` | holds; s2 IR identical both targets; dumps B, C, D identical; peaks 118,584 / 118,388 KiB (ceiling 131,072) |
| `bootstrap/build.sh` | the fixed point holds (IR_b == IR_c at both targets) |
| `KLC=build/klc cargo test --release --test suite` | 16,240 passed, 0 failed (the new perf case among them) |
| `cargo test --release` | unit 414 passed (the two new; the lsp fuzz 3,881 s), kf10 4 passed; suite 16,239 passed, 1 failed: every_fast_tick -O2 checked ("7 ms ran at least 4 times: false"), the `every` timer test whose output depends on scheduling, at a load average of ~40; it passes on rerun (8 of 8 cases) |
| the session of probe a8a0e2cbf5b0fce6 (seed 5335) and the new session | klc and klk replay both to the end, answers byte-identical; main's klc aborts and main's klk dies of SIGSEGV on both |

### 82.6 Review fix-ups

The review (~/.cache/kl-kf15-review/review.md; Opus, 0 BLOCKER, 1 MAJOR, 1 MINOR, 1 NIT) found
KF15's own changes correct. Its MAJOR is older than KF15, which made new shapes reach it. Fixed in
both compilers on `kf15` (3de209a, sites c895162).

**MAJOR 1: an owner's element was checked before the fields it depends on were known.**
`no_view_in_owner` (klc names.rs, klk names.kl) runs while a type is resolved, so for a field it
ran while the fields were still being resolved: the struct being declared and every later struct
had none yet (klc stores them after the loop; enums' payloads come after all structs).
`lts_elem(*const S)` then walked an empty `S` and answered `true`, so `[dyn]*const S` was accepted
as a rule 1 owner even when `S` holds a view instance (`w: W<*const i64>`). With the fields in, it
answers `false`; the owner is then neither a rule 1 owner nor view-like (`view_targets_in` gives
it nothing), and the loans of the views stored in it were never followed. Use after free,
accepted depending on declaration order: the review's y7 (on main: `R { kids: [dyn]*const S }`
before `S`), x4 (`R` owning views of itself, crashed both compilers before KF15) and m4 (`Q`/`P`
mutual, `Q` first) all ran to `use after free` under `--checked`; with `S` (or `P`) declared
first, both compilers refused them.

The fix, the same in both: while the structs' fields and the enums' payloads are resolved (klc
step 2 to 2b'; klk `struct_fields` to `fill_instances`), each element `no_view_in_owner` takes as
a rule 1 owner's is recorded with its span and what it is (klc `Globals.owner_rechecks`, klk
`Names.owner_rechecks`). After `fill_instances`, when every field and every instance's fields are
known, each is asked again, `!lts_elem(e)` (for a recorded element the same as lt2u.rs's
`view_like(e) && !lts_elem(e)`: it was view-like and not a `str`), and refused through
`no_view_in`, which gives the message the declaration-time check gives when `S` is declared first
("a [dyn] array's elements can't be a view (*const S)"). Only elements the declaration-time check
accepted are recorded, so a field is reported at most once; the rechecks are pushed in the order
written, after the field diagnostics and before the marks' check (2b''), in both compilers. The
field's type is left as written, as the declaration-time refusal leaves it, so what follows is the
same in either order: y7/x4/m4 and their reordered versions give exactly one error each, at the
same field. Locals are resolved after the fields and were never affected (the review's y3).

What it refuses: an owner, in a struct field or enum payload, of views of a struct or enum
declared at or after it whose own fields hold a view instance or a view closure. Nothing in the
corpus has one (expect.py with klc and klk: 0 differ over all 19,963 jobs; no tests/run program
refused). tests/run/kf15_view_struct_owns_views_of_itself.kl (no view instances) is still accepted.
Its cost: one list of the recorded elements and one `lts_elem` each (the fixed point's peaks
below, 120,068 / 120,648 KiB, against §82.5's 118,584 / 118,388, under the ceiling).

The new gate trips `lt2u_tests::gate_sites_tripwire` (names.rs's lines naming a view gate, 34 →
36: the recheck and its comment). Revisited as it asks: lt2u.rs's `formable_one` already applies
the same test to an instance's owners (`view_like(e) && !lts_elem(e)`), after every field is
known, so instances given a plain view need nothing new, and §38.37.16's table (check.rs's
gates) is unchanged; the new count and fingerprint are recorded.

**MINOR 2: stale `view_targets` memo entries under the cycle's assumed `true`.** The fix doesn't
touch the memo: in m1/m2 the outer `lts_elem(*const R)` still answers `false` and the entries
memoized inside its walk keep `[R]`. But the outer answer can be `false` only when an owner of `R`'s
views sits in a field reached from `R` (that is the cycle), and that field is now refused. So the
stale entries are reached only in a refused program (klc goes on checking after the names phase's
errors; the larger answer errs on the strict side). The comments (klc types.rs `lts_elem`, klk
types.kl) say so.

**NIT 3:** §82.3 now says that the view-struct-between shape ended only for the declarations, and
that KF15 also fixes a program using them (the review's m8_nested_vs.kl, which crashed both base
compilers); it is tests/run/kf15_view_struct_between_owner.kl.

**Tests.** tests/fail: kf15_owner_elem_declared_later.kl / kf15_owner_elem_declared_first.kl (y7
and its reordered version: the same error at `R.kids`), kf15_owner_elem_of_itself_view_instance.kl
(x4), kf15_owner_elem_mutual_later.kl / kf15_owner_elem_mutual_first.kl (m4 and m3: the same error
at `Q.ps`), kf15_owner_elem_two_fields.kl (m1: two owners in one struct, two errors in order);
tests/run/kf15_view_struct_between_owner.kl (m8, prints `a`). Their records in tests/expect and
tests/ir.sums (`expect.py --update --match kf15_`, additions only).

**The review's 54 probes** (`~/.cache/kl-kf15-review/run.sh`, with the base pair; outputs in
~/.cache/kl-kf15-fix/probe-out): klc and klk give the same status, byte-identical diagnostics
and, where accepted, byte-identical IR on all 54. Against the review's run, 10 accepted probes
are now refused, each with the one "can't be a view" error at the owner's field: m1, m2, m4, w3,
x2, x4, y4, y6, y7, y8 (each a struct holding `W<*const i64>` and an owner of views of itself or
of a later struct). w1, w2, x1, x3 (refused before by a later check) now get the field's error
instead; y3 (a local, refused before) gets the field's error too. No accepted probe panics under
`run --checked`.

**Gates** (klc `cargo build --release` at 3de209a; klk by build-tools.sh at 3de209a, tree clean,
~/.cache/kl-kf15-fix/bin, sources 6c7ec9f1…; logs in ~/.cache/kl-kf15-fix/gates):

| gate | result |
|---|---|
| the review's probes (54) | klc == klk on all 54 (status, diagnostics, IR) |
| `stages.py build --every 4` | 1,320 programs x targets: IR identical 898, differ 0, B parts differ 0, klk failed 0, timed out 0; klc refuses: both 412, klk builds 0 (UNSOUND) |
| `stages.py fail` (full) | 5,028 jobs (the 6 new tests at 3 targets), the same 5,028; stderr differs 0, other exits 0, wrong 0; baseline: 0 new |
| `expect.py`, klc and klk | 19,963 jobs each: 0 differ, 0 stale, 0 unstable |
| `unitgold.py check` (klk) | 777 programs (453 clean, 324 refused), 0 differ |
| `sh6.py sites` | regenerated (286 sites; klc's names.rs lines shifted), c895162 |
| `sh6.py ide --every 10` (klk) | 671 jobs, 0 differ, 0 harness failures |
| `fixedpoint.sh --quick --dumps` | holds; s2 IR identical both targets; dumps B, C, D identical; peaks 120,068 / 120,648 KiB (ceiling 131,072) |
| `bootstrap/build.sh` | the fixed point holds (IR_b == IR_c at both targets) |
| `KLC=build/klc cargo test --release --test suite` | 16,257 passed, 0 failed |
| `sh6.py lsp` (klk, sessions made for this checkout: 6,605) | 6,805 jobs, 1 differ, 0 harness failures: the session on klk/main.kl, klc out of the harness' 4 GiB (status −6), as in §79 and §82.5 |
| `cargo test --release` | unit 413 passed, 1 failed: `lt2u_tests::gate_sites_tripwire` (above), the lsp fuzz among the passed (3,555 s); with the new fingerprint it passes, then kf10 4 passed and suite 16,257 passed, 0 failed (cargo stops at the failed unit binary, so those two were run after it) |

## 83. KF16: quick fixes that broke the program or changed nothing (2026-12-18)

The Fable review's 3.3 (~/.cache/kl-fable2/review.md; probes qf.py, qfshow.py): four quick fixes
gave a wrong edit, and a klk unit test was stale. Branch `kf16` from main 238e108. Built by Opus.
klc's and klk's fixes are compared byte for byte (`sh6.py fixes`), so each was the same bug in
both, ported: each is fixed in both, the same way. **No language change**: only quick fixes'
edits (and one klk unit test) change; diagnostics, verdicts and IR are the same.

### 83.1 The fixes

1. **"delete the lifetime" left a syntax error.** In a body (klc parser.rs `view_lifetime`, klk
   parser.kl) the edit deleted the lifetime token alone: `box dyn Show + 'a` became `box dyn
   Show +  =`, `L<'a>` became `L<>`. Both parsers now have `item_cut(k0, k1)`, what deleting
   tokens `k0..k1` deletes so that what is left still parses: after a `+` the `+` too, alone in a
   `<...>` the `<>` too, one of several its comma (and the space after it), the last of several
   the comma before it. The same fix of an undeclared lifetime in a signature (regions.rs/kl,
   "`'b` isn't declared") left `str<>`. The regions pass runs in `names::collect`, before the
   sources are kept (`Globals.texts`, `Names.src`), so it can't read the text: the parser records
   the cut of each lifetime written in a signature's type whose cut is more than the lifetime
   (`Module.lt_cuts`, by the lifetime's start; merged across modules as `move_names` is), and
   regions looks it up (`lt_cut`). Also "delete it" of a lone `<'static>` (parser.rs:
   `generic_params_marked`) left `fn a<>`: it takes the `<>` now.
2. **"write `'static` for `'a`" left `fn f<'a: >`.** The edit deleted the bound alone. It now
   deletes the parameter with its bounds (the parser's `item_cut`, recorded in `lt_cuts` for each
   lifetime parameter bounded by `'static`) and writes `'static` for each use of `'a` in the
   signature: the parameters' and result's types, the type parameters' bound arguments, the
   `where`s, the other lifetimes' bounds and the `T: 'a` outlives (`static_for`, regions.rs/kl).
   `fn f<'a: 'static>(x: *'a const i64) -> *'static const i64` becomes `fn f(x: *'static const
   i64) -> *'static const i64`.
3. **"add the bound: `where Self.A: PartialOrd`" added a supertrait.** The edit for every
   parameter was `: B` (or ` + B`) at the parameter's declaration, which for a projection is the
   trait's name: `trait Tr: PartialOrd`, the error unchanged and every implementer asked for
   more. Now (`bound_edits`, klc check/generic.rs, klk check.kl): a projection's bound is a
   `where` on the function being checked: ` + B` after its predicate on that projection, else
   `, Self.A: B` after its last predicate, else `where Self.A: B ` before its body (the
   function's own `where`s are kept as it is checked: klc `FnChecker.own_where`, klk
   `own_body`/`own_wheres`); in a trait's `impl` none (its methods may not ask more than the
   trait's). The projection's `add `where ..`` fix of a type argument (`bound_fix_inst`) had no
   edit; it has this one now. The same review found two more of the kind (`sh6.py applyfix`,
   §83.2, and probing it): a trait's `Self` bound went before its supertraits (`trait Ord +
   PartialOrd: Eq`), and a parameter bounded in a `where` (`fn f<T>(..) where T: Eq`) got `fn f<T + B>`, a
   syntax error (its `where` bounds counted as written at the parameter). `ParamDef::bound_edit` (klc types.rs, klk types.kl `bound_edit`) is the one edit
   for a declared parameter, used by every "add the bound" fix (generic.rs, user_ops.rs,
   borrow.rs's two `Copy` fixes; klk check.kl, moves.kl, graph.kl): a trait's `Self` after the
   header's supertraits (` + B`, or `: B` with none); else at the parameter's declaration, ` + B`
   if it has bounds written there (or a `:` follows), else `: B`.
4. **"copy into a `let` first" changed nothing.** The `let x = x;` went before the statement of
   the call that keeps the closure (`keep(r)`), after the closure was made (`let r = |..| ..x..`).
   The checker now records the start of the statement that makes each closure (klc
   `Globals.closure_stmts`, by the closure's start, in `closure()`; klk `Names.closure_stmts`, in
   `closure_expr`), and callonly.rs/kl put the `let` before it.
5. **The stale unit test.** klk/doctest.kl's `transcript_helpers_as_rust` asserted
   `seconds("1e305")`, true before KF11 capped `--timeout` at 2^64 s; the code was right. The test
   now takes tests/kf10.rs `kf11_timeout_past_a_duration`'s times (`1e19` and
   `18446744073709549568` taken; `18446744073709551616`, `1e305`, `inf`, `0` not). klc has no unit
   test of its own of the parse (main.rs; tests/kf10.rs is its test, and right);
   src/kf10_tests.rs `run_limited_takes_any_limit` gives `run_limited` `1e305` on purpose (a
   limit past a `Duration`'s is no limit), not stale.

### 83.2 The gate: `sh6.py applyfix`

`python3 klk/tools/sh6.py applyfix --klc build/klc --kind klk` (klk alone; `--kind klc` with klc
works too): over every .kl file of the repository but klk's own and lib/prelude.kl, the guide's
programs, and `--probes N`, each file opened in a live server, every quick fix offered on the
whole document asked for, and each applied: a fix fails if the edited text has a parser error
the file didn't (`dump-ast`), or, the edited text given to the server, the diagnostic it names is
still there (as many with its severity and first line as before). Known exceptions are in
klk/tools/applyfix-known.txt, a reason each; a full run fails on one it no longer meets. FILE
arguments run those alone. 12 servers, about 15 s.

(lib/prelude.kl is left out: opened as a file its traits clash with the prelude's own, and its
"add the bound" fixes name the other `PartialOrd`.)

**What it found on main** (main's klk, 3,593 files, 463 fixes): 24 failures. The review's four
(lt2x_r07 and lt2w_s23_boxed_pusher; lifetimes_static_bound_s15 and t08; gtraits_where_own;
closures_views, twice); "delete the lifetime" left `<>` (lifetimes_syntax, the guide's
06-ownership-and-borrowing, tests/fmt 2de4b2fa2f50fcb5 and 331e8a32a3cededb, each twice: `str<>`,
`Lexer<>`); "delete it" of `<'static>` (tests/lsp/sites/parse.kl); the prelude's (a trait's `Self`
bound before its supertraits, `trait Ord + PartialOrd: Eq`; the rest its clashes with itself); and
the placeholders below. The `where`-bounded parameter (§83.1 3) was found by probing the same
code. All are fixed but the known list:

| file | fix | why it stays |
|---|---|---|
| tests/fail/gtraits_decl.kl | "add the missing constant" (syntax) | a placeholder on purpose: `let SIDES: T;` asks the writer for the value |
| tests/lsp/sites/impl_items.kl | "add the missing constant", "add the missing type" (still) | the item goes at the impl's end, after `fn are(self: &Self)`, a syntax error on purpose whose recovery skips to the `}`; in a file that parses it is added |
| tests/fail/lifetimes_static_bound_t08.kl | "write `'static` for `'b`" (still) | a chain: `fn g<'b: 'static, 'a: 'b>` becomes `fn g<'a: 'static>`, the same error on `'a`, which the same fix then removes |

### 83.3 Tests

- lsp::tests::kf16_quick_fixes (src/lsp_tests.rs; `fix1`, SH6g's style: each fix applied leaves
  no diagnostics, and the text is as written): the five "delete the lifetime" shapes, both
  "write `'static`" shapes, "delete it", the projection's `where` (none, and after its own
  predicate), a trait's `Self`, a `where`-bounded parameter (PartialOrd, `ops.Add`, `Copy`),
  "copy into a `let` first". Its 13 sessions in tests/lsp/sessions (`sh6.py import`, replay equal).
- tests/lsp/sites/kf16_lifetimes.kl, kf16_bounds.kl, kf16_copy.kl, kf16_closure.kl: the same
  shapes for `sh6.py fixes` (klc against klk) and `applyfix`; their records in tests/expect
  (`expect.py --update --match kf16_`, with klc).
- klk/doctest.kl `transcript_helpers_as_rust` (§83.1 5).
- klk/tools/sh6-sites.txt regenerated (`sh6.py sites`; line numbers only).

### 83.4 Gates

All on the merge with main 75002fd (KF15), 5c81f7e: klc `cargo build --release` (sha256
82713397…); klk `bootstrap/build.sh` (build/klc and build/klc-tools, tree clean, sources digest
851fc4ec…). Logs in ~/.cache/kl-kf16-tmp/gates (before the merge: pre-merge/, the same results).

| gate | result |
|---|---|
| `sh6.py applyfix` (klk alone, build/klc) | 3,604 files (1,930 with diagnostics), 479 fixes: 0 differ, 0 harness failures; known: 3 still, 1 syntax, all met |
| `sh6.py applyfix --kind klc` (klc) | the same: 0 differ |
| `sh6.py fixes` (full, klk) | 10,276 jobs, 0 differ, 0 harness failures, 526 fixes |
| `sh6.py ide --every 10` (klk) | 675 jobs, 0 differ, 0 harness failures |
| `stages.py fail` (full) | 5,028 jobs, the same 5,028; stderr differs 0, other exits 0, wrong 0; baseline 0 new |
| `expect.py`, klc and klk | 19,971 jobs each: 0 differ, 0 stale, 0 unstable |
| `unitgold.py check` (klk) | 777 programs (453 clean, 324 refused), 0 differ |
| `fixedpoint.sh --quick --dumps` | holds; s2 IR identical both targets; dumps B, C, D identical; peaks 118,448 / 119,268 KiB (ceiling 131,072) |
| `bootstrap/build.sh` | the fixed point holds (IR_b == IR_c at both targets) |
| `build/klc test klk/tools.kl`, `klk/main.kl` | 35 passed, 0 failed; 27 passed, 0 failed |
| `KLC=build/klc cargo test --release --test suite` | 16,257 passed, 0 failed |
| `cargo test --release` | unit 415 passed (kf16_quick_fixes among them; the lsp fuzz 2,900 s), kf10 4 passed, suite 16,257 passed; 0 failed |
| `sh6.py sites` | regenerated after the merge (286 sites; klk line numbers only) |

## 84. KF16b: the KF16 review's minor items (2026-12-18)

Branch `kf16b` from main 9f5449b. The review: ~/.cache/kl-kf16-review/review.md (MINOR 1-4, NIT 1-4). klc's and klk's quick fixes stay byte-identical (`sh6.py fixes`), so each fix is in both, the same way. **No language change**: quick fixes' edits (and the harness) only; diagnostics, verdicts and IR are the same.

### 84.1 The fixes

1. **The trailing comma (MINOR 1).** `item_cut` (parser.rs, parser.kl): alone in a `<...>` with a comma after it and the closing token next (`<'b,>`), the cut takes the `<>` too, so `M<'b,>` becomes `M` and `fn s<'a: 'static,>` becomes `fn s`. The same in `generic_params_marked`'s "delete it" (`<'static,>`).
2. **`bound_edit` without scanning text (MINOR 2).** The parser records each trait header's end, after its supertraits, in `lt_cuts` (keyed by the trait's name, the span from the `:` of the supertraits, or the end if none, to the end), `names/traits.rs` / `traits.kl` copy it into the new field `TraitDef.head` (not dumped; hirio gives it 0), and `bound_edit` takes it (its new argument `traits`). A comment before the `{`, or a `{` in one, no longer matters; `trait C1<T: Copy> {` gets `trait C1<T: Copy>: PartialOrd {`. (Kept: a trait whose header is wrong, such as `where` on a trait, records no head: its fix goes after the name; the error stays, as it did.)
3. **applyfix (MINOR 3, NIT 2, NIT 3).** A fix also fails (`scope`) when it adds an "isn't declared" or "unknown name" error. Files are read with `newline=''` (CRLF files are checked as CRLF); the usage lists `applyfix` once. The new rule found "remove the mark" on `struct H<'a> { b: box dyn Show + 'a }` (tests/fail/lt2x_c08_marked_field.kl, tests/lsp/sites/parse.kl): not fixed, **listed** in applyfix-known.txt with the reason: the `+ 'a` of a field's type is not in the AST (the parser keeps only `bound_lts`/`t_outlives` for signatures), so the fix cannot delete it; a fix that did would need the parser to record a cut for it, as `lt_cuts` does for signatures' lifetimes.
4. **"copy into a `let` first" for a block's tail (MINOR 4).** The checker keeps, beside `stmt_los`, where the tail of each block being checked starts with the depth of `stmt_los` there (`tail_los`, klc check.rs, klk check.kl); `closure_stmts` takes the tail's start when the tail is the innermost (check/closures.rs, `closure_expr`). `let q = { var m = 1; m += 1; keep(|x| x + m) };` gets `let m = m;` before `keep(..)`, inside the block. Obligations' `stmt_lo` is unchanged.
5. **NITs.** `static_for` no longer sits between `of_fn`'s doc comment and `of_fn` (klk/regions.kl). NIT 1 (`item_cut` deleting comments inside the cut) **not done**: the tokens carry no comments, so keeping them means scanning the text between tokens in both parsers; the review calls the loss acceptable.

### 84.2 Tests

- lsp::tests::kf16b_quick_fixes (src/lsp_tests.rs; `fix1`): trailing commas (signature, body, `'static` bound, "delete it"), three trait headers (a comment, a supertrait and a comment, a `{` in a comment), the block-tail closure. Its 8 sessions in tests/lsp/sessions (`sh6.py import`, replay equal).
- tests/lsp/sites/kf16b_commas.kl, kf16b_header.kl, kf16b_tail.kl (`sh6.py fixes`, `applyfix`); records in tests/expect (`expect.py --update --match kf16b_`, with klc).
- klk/tools/applyfix-known.txt: the two `scope` entries.

### 84.3 Gates

On the tree (main 9f5449b plus this branch): klc `cargo build --release`; klk `bootstrap/build.sh` (sources digest 8407cd58...). Logs in the scratchpad of the session.

| gate | result |
|---|---|
| `sh6.py applyfix` (klk, build/klc) | 3,612 files (1,933 with diagnostics), 493 fixes: 0 differ, 0 harness failures; known: 2 scope, 3 still, 1 syntax, all met |
| `sh6.py applyfix --kind klc` | the same: 0 differ |
| `sh6.py fixes` (full, klk) | 10,302 jobs, 0 differ, 0 harness failures, 540 fixes (after `sh6.py sites`: the first run, before it, only said "sites not in the map") |
| `sh6.py ide --every 10` (klk) | 673 jobs, 0 differ, 0 harness failures |
| `expect.py`, klc and klk | 19,977 jobs each: 0 differ, 0 stale, 0 unstable |
| `unitgold.py check` (klc, klk) | 777 programs (453 clean, 324 refused), 0 differ |
| `fixedpoint.sh --quick --dumps` | holds; dumps identical |
| `bootstrap/build.sh` | the fixed point holds (IR_b == IR_c at both targets) |
| `cargo test --release` | unit 416 passed (kf16b_quick_fixes among them), kf10 4, suite 16,257; 0 failed |
| `KLC=build/klc cargo test --release --test suite` | 16,257 passed, 0 failed |
| `sh6.py sites` | regenerated (286 sites; line numbers only) |
| the review's probe.py (14 files + the 3 new) | klc and klk: diagnostics and actions identical |
