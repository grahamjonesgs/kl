# Kl: open items

What is still open in Kl: the language, the compiler (`klc`, written in Kl in klk/), its tools and
the hardware side. Everything that is done, and the text each entry below was taken from, is in
[OPEN_ITEMS_HISTORY.md](OPEN_ITEMS_HISTORY.md); "History: X" names a heading or a bold entry there. PLAN =
SELF_HOSTING_PLAN.md, KLP = KL_LANGUAGE_PLAN.md (both by `## N.` section). The decisions that bind
are indexed in [DECISIONS.md](DECISIONS.md).

Status words: **open** (not chosen yet), **deferred** (wanted, to be done later), **parked**
(stopped on purpose; not to be picked up without a new reason). "Status not confirmed" marks an
entry whose present state was not checked against the code when this list was made (2026-12-23).
A "won't do" is not listed here.

## Language

### Lifetimes and views

- **open: lifetime forms Kl refuses as "not yet".** A third lifetime on one struct; a lifetime
  bound on a declaration; a written lifetime in a trait's method; globals, `where`, bounds and `fn`
  types with lifetimes; `+ 'a`; the arena parser's `*'b [dyn]Node<'a>`. Why: each milestone took
  the forms it needed. (Some of the refusals' notes still say "one lifetime per struct".) KLP §38 (§38.30.11 for the arena form); History:
  the LT1 to LT3 entries in section 1.
- **deferred: LT2w-b (A6)**, `&` of places holding a writable view. Graham, 2026-12-07: not needed
  for self-hosting. Its design (LT2w-b0, LD681 to LD692) has an open design review and is not in
  force. History: §1g; KLP §38; docs/design/.
- **parked: LT2u-e (LT2w-u)**, writable views through a program's templates (`iter_mut()` over
  view-holding elements stays refused), and **T3**, not built. History: §1g.
- **open: costs of the view rules** (programs Rust accepts and Kl refuses): a view struct's trait
  result is never static (LD353); a tuple holding views counts as one view for copies out and for
  two arguments or captures taken from it; a one-lifetime view struct is one view to a call; a
  `str` from a method of `self` keeps `self` lent unless the method says `-> str<'static>`; one
  array's elements are one place; a view of a global owner can't be held across a call; a returned
  view borrows all of its argument; `for` can't bind owning elements. History: §2, §1h items 16
  and 31.
- **open: the raw-pointer escape warning doesn't follow view structs** (LD352; a warning only).
  History: §2.
- **open: diagnostics of the lifetime rules.** The "name the lifetime" help on a two-candidate
  method of `impl<'a, 'b>` shadows the `impl`'s `'a`; LT3b's NIT 7; `klc doc --lib`'s `impl`
  anchors come from byte offsets. Status not confirmed. History: §1 (LT1b-2, LT3b).
- **open: small review leftovers of the lifetime batch**: LT2x (two MINORs and NITs), R9H (the
  `clone` help), LT2w-a (MINOR 1 and 2, NIT 2), LT1p-c, LT2u, VBH (pins and comments). Status not
  confirmed. History: §1g.

### Traits and generics

- **open: a method's `where` on its `impl`'s own parameter bounds the whole `impl`** (also through
  `Self` in trait default methods, and `where K: Copy` on one method). Sound, but Rust accepts the
  sibling calls Kl refuses, and refuses the sibling bodies Kl accepts. Post-h2 decision 1 (b):
  left as it is until a later traits milestone. PLAN §78.4; History: "For a later klc fix
  stream", KF14, §1h item 5.
- **open: Rust's blanket `Into` for every `From`** is not Kl's (KF17's option (b)). And `x.into()`
  on a type parameter is allowed by a bound anywhere, not only the function's own (sound; Rust
  accepts it). PLAN §88; History: KF17 and KF18.
- **open: a type's generic function as a value with type arguments** (`S.mk.<i64>`) is refused
  with two errors that contradict each other (KF3 MINOR 3). History: §1h, KF3.
- **open: LD62 is enforced only for pointer, `box` and array-of-pointer elements**: by-value
  `[dyn]F`/`[dyn]S`, generic `[dyn]T` and slices holding view instances are not walked (no unsafe
  route found). A `Type.Slice` arm in `hvi_go` is the follow-up. PLAN §88.3; History: KF17 and
  KF18.
- **open: missing library traits and methods**: `Default`; ordering of sequences, tuples and
  `Option`s of non-integers; a closing `Drop` for `os.File`; `unsafe trait`; iterator
  `ExactSizeIterator`/`size_hint` (so no `rev()` after `enumerate`, `zip`, `take`, `skip`,
  `step_by`; no `rposition`), `flat_map` from the back, `drain`, `cycle`, `fuse`; `Option::take`,
  `as_ref`, `as_mut`; a slice's `clone`; `str.starts_with` as a method (lib/text.kl has the
  functions). History: §2, §1h items 30, 32, 33, 44.
- **open: a struct field named like an `Iterator` method hides the method** (IB17; follow Rust for
  call syntax in a later modules and privacy milestone). History: §2.
- **open: trait objects have no upcasting or downcasting and don't cross into C.** History: §1
  (milestone Y).

### Modules and privacy

- **open: directories of modules (`use a.b`), `pub use`, glob imports, mutual imports.** Modules
  can't use each other in a cycle; module parts (P8b) split one module over files, not this.
  History: §2, §1h items 26 and 41.
- **open: private fields.** Every field of a `pub` struct is visible, so a library type can't keep
  an invariant its `unsafe` code needs; a program can read `it.s` of a borrowing iterator. History:
  §2, §1h item 13.
- **open: methods of a type only in its own module** (module parts relax this within one module).
  History: §1h item 46.

### C interop, floats and the rest

- **open: C interop beyond milestone Q2**: C calling Kl through function values; thread-local C
  variables (`errno`); structs through `...`; a variadic Kl function; a Kl library on bare metal;
  anonymous unions and structs; bitfields in packed structs or of enum types; packed or aligned
  structs by value. History: §2, §3.
- **open: floating point**: `{:E}`, Rust's unstable constants, a faster shortest printer if
  printing floats matters. (`f32`: won't do.) History: §2.
- **open: Kl's limits found by self-hosting**, recorded as costs and worked around in klk. PLAN §6
  items 4 and 8; History: §1h, by item number:
  - 1 to 3: a `str` or a view struct can't be a table's key; no borrowed lookup.
  - 4, 6, 7, 8: no pair-of-pointers `Item`; `()` isn't a type argument; no address of a literal;
    no static call on an explicit generic instance.
  - 9, 10: a field and a method can't share a name; no `for` by value over owners.
  - 11, 15, 39: library code can't rely on `swap_remove`/`clear` being loaded, can't hold its own
    tests' helpers; `v.extend(view)` is refused.
  - 12, 14: `klc` emits every function and struct of every loaded module, so a library addition
    changes the IR of programs that use the module.
  - 17, 28, 46's note: no `[dyn]` literal with elements; `[]` isn't a slice argument.
  - 18, 19, 23: no `include_str`; no 128-bit integers; no `checked_*` methods.
  - 22, 38, 49: no `llvm.lifetime` markers and no `noinline`; frame sizes are worked around by
    calling through function values.
  - 24, 25, 34: no name bindings in `|` patterns; no let-chains.
  - 27, 35, 36, 42, 43: a closure can't borrow what its call borrows writably; `var self` calls
    can't read from `self` in an argument; a match can't look through `&o`; a top-level owner
    can't be viewed across a call; a returned `[dyn]` can't be iterated in place.
  - 29, 40: a local can't have a used module's name or be `null`.
  - 37, 45, 48: no `\u{...}` escape; `&opt` can't be a match scrutinee; no `[dyn]str` of views of
    an argument.
- **open: Kl can't size a thread's stack or pass a function to C** by ordinary means (klk does it
  through `pthread_create` and an `export fn`'s address). History: §1h item 21.

## Compiler

### Acceptance and soundness

- **open: handler rules check exact instances** (WD16's worst case), and a `collect`, `partition`,
  `unzip` or `extend` in a handler is reported inside the library, not at the program's call.
  Status not confirmed. History: §2.
- **open: interrupt-driven tables of callbacks can't be written** (YD38; an accepted design
  limit). History: §1.

### Speed and memory

- **open: quadratic cases**: a `match` of tuples or of a variant's values, and of wide ranges
  (30,000 arms: about 20 s and 8 s); field chains through views (8,000 fields: about 4 s and
  900 MB); long `str` comparison chains (gigabytes); very wide structs and tuples. PLAN §98;
  History: KF19 and D3, KF2.
- **open: the borrow checker's cost on tuples of views** (about n²/2 facts for n views; copies
  multiply it). Accepted by Graham 2026-12-02, to be optimised later. Status not confirmed for
  klk. History: §2 ("TH's compile time").
- **open: a printing that may run user code holds every value across the whole printing**, so
  safe programs such as `print(W { .. }, " ", G)` are refused (WD15/M4). With it: the refusal can
  name the `Debug` impl where `Display` runs, and the `redundant_format` fix is offered where the
  checker then refuses it. PLAN §93; History: KF20.
- **open: `hvi_go`'s walk over enum variants is not memoised** (big view enums: check time about
  doubled from an already quadratic base). History: KF17 and KF18.
- **open: `?` on an `Option` or `Result` lowers with one more tag check than `let ... else`**, and
  `let _ = e` of a value that owns nothing lowers through a slot. Both change the IR, so each is a
  step of its own. PLAN §116, §122.2; History: L5, L8.

### Messages

- **open: `take` of a `str` says "it holds a closure that holds a view"**; it should say a `str`
  is a view. History: §2.
- **open: the number of errors isn't capped** (20 KB of NUL bytes gives 20,000 errors); echoed
  lines don't escape C1 or bidirectional controls, and the cap counts characters, not columns.
  PLAN §135; History: FX1.
- **open: a module's file that isn't UTF-8 is reported without a line and column** (at its `use`,
  in rename, `klc fmt` and `klc doc`); `utf8_error` could give the position. PLAN §98; History:
  KF19 and D3.
- **open: the `TryInto` refusal names the wrong argument.** History: KF17 and KF18.
- **open: "remove the mark" leaves `'a` undeclared** on `struct H<'a> { b: box dyn Show + 'a }`
  (in applyfix-known.txt), and `item_cut` drops comments inside what it deletes. PLAN §84;
  History: KF16.
- **open: some of the checker's quick fixes only lead to the next error** (36 under applyfix's
  any-error rule); a few may deserve a better fix. History: L2 review fix-ups.
- **open: a chained `let_and_return` is never fixed** by `lint --fix`; a hard-linked file is
  refused by `fmt` and `lint --fix`, and an edit saved in the last moment can be lost (the last
  two: not planned). PLAN §131; History: KF21.
- **open: klc's own warnings in library code reach users** (there are none today, and
  lint-repo.sh keeps it so). PLAN §122; History: L8.
- **open: klc's IR names a library type's argument by the program's module names**
  (`$iter.Enumerate` or `iter.Enumerate`); sh6.py's `RENAME_IR_KNOWN` carries the one case. PLAN
  §123.8; History: §2.
- **open: `?` in a template's call of `xs.iter_mut().map(..)` at trait-object elements says "klc
  bug: ... isn't in LT2's audited set"** where it should say "not yet". Status not confirmed.
  History: §1g (LT2u, MINOR 3).

### Inside klk

- **open: the unspilled IR branches in lower.kl** (the `!self.file.is_open()` paths) are reached
  by no build: `lower_ir`'s only caller passes `spill.choose`'s file, which is always open. FX4
  deleted only `spill.none` (the older entry in History: Phase B1 asks for both). PLAN §145.1.
- **open: unused or dead code**: check's `unmet_value` is never called; check `type_base#3` can't
  be reached (`trait_name_expr` in the `TypeArgs` arm is always `None`: was the inner name
  meant?); instcheck's unseeded path has no caller (kept as a guard). PLAN §114, §99; History:
  P8c, Phase B2, Phase B1.
- **open: the `same_heads` fallback in lower.kl has never run in any gate.** History: §6.
- **open: two lint-fix sites are reachable but untested** (attrs `fn_attrs#2` and
  `block_attrs#1`: an attribute close to a lint attribute's name; a test needs new stored
  answers), and check `inherent_const#3` can never print. PLAN §99; History: B2.
- **open: duplicates and misplaced helpers**: modules.kl's own `fnv`; `const_panic` and
  `assoc_panic` twins; `starts_with`/`ends_with`/`contains` in several modules and two different
  `trim_start`s; the `i128_*` helpers belong in ovf.kl; helpers lsp and loans reach in `check`;
  textfmt.kl `lossy` keeps its own copy of the UTF-8 table (for Rust's grouping), and hirio.kl
  `lossy` is a second full copy of it (it could call textfmt.kl's); main.kl `use`s nine modules it never names; `fnv` and `hex16` in `klc` for the tools
  only. PLAN §100, §137, §145.4; History: B2, B3, B4, P8a, KF19 and D3.
- **open: three policies for the same bad UTF-8 bytes**, on purpose (lexer, json.kl `quote`,
  textfmt.kl `lossy`, which has a second copy in hirio.kl). PLAN §145.4; History: KF19 and D3.
- **open: pipeline.kl odds**: `Plan.ide` against `CheckMode.ide` (the names), `Plan.header`
  derivable from `Plan.c_lib`, `LINT_HOOK`'s doc names one installer; the pass labels `r9_walk`
  and `f8walk` are output and keep their names; comments that name retired files (drops.kl's "klc
  bug ... (drops.rs AD35)", graph.kl's header). PLAN §128, §129.8, §125; History: P6, L2, P9,
  Phase B1.
- **open: no check that no stage depends on arena or interner order** (hirio's `--scramble` went);
  it would need a seeded shuffle inside `klc`. History: Phase B1.
- **open: `klc check klk/main.kl`'s peak rose 1.6 MiB at P3**; unexplained, not gated. History:
  Phase B1.

## Lints

- **open: `single_match` stays allowed in klk** (259 hits): `klc lint --fix` has no fix for it (the
  editor offers one). `unused_param` and `needless_range_loop` stay off by default. PLAN §116;
  History: L5.
- **open: false negatives and noise of the four fact lints**: `needless_var` counts a `var self`
  call as a write; `needless_var_self` misses a closure that only reads `self` and a `*T` field
  receiver; a writable view in a field, capture or result counts as a write; `unused_import`
  judges only the roots given, and removing a `use` can change the order of `klc test`'s tests; a
  trait used only through its methods is reported unused (tests/run/parts_shapes: is that
  right?). PLAN §104; History: L3, L5.
- **open: L1b review NITs**: R2, `unused_variable`'s `_name` check refuses fixes too broadly; R4, "remove
  it" offered for a struct pattern's field; R5, `has_effect` ignores a raw-pointer read. History:
  §4.
- **open: a handler or a `test fn` takes no lint attributes** (for Graham: a small language
  change). PLAN §97; History: §4.
- **open: `klc lint` on a program with errors shows klc's warnings unleveled** (kept so by L2), and
  a module's own analysis levels them by the module's `.kllint`. History: §4, L2 review fix-ups.
- **open: the registry's guard and format**: removing a lint from lintnames.kl and registry.txt
  together passes (compare with the merge base); the `Lint` row has no field for a retired lint
  or an alias, which invariant 38 promises. PLAN §141, §145; History: §4, FX4.
- **open: `registry_constants` (lint.kl) misses an untyped or non-`pub` constant** (FX4 review,
  n2). PLAN §145.
- **open: no lints of tests/hw in lint-repo.sh** (its real hits are left: editing a hardware
  program calls for a board run). PLAN §111, §122.4; History: L5.
- **open: one site can't be allowed without moving lines** (`.kllint` is per program; an
  attribute moves `-g` IR). History: L8.
- **open: a lint attribute can't be used in klk** until the seed knows the lint; guide chapter 22
  still says the seed can't read them. History: RS.
- **open: lint time**: each module's own analysis in the editor runs the lint rules; a multi-root
  run analyses the later roots twice. History: L2 review fix-ups, L3.

## Language server

- **open: what the editor tools don't do**: rename of a module (its file), devices or registers;
  quick fixes that aren't mechanical; V-a's wider listing ("View parameters" for types and
  traits, hover on a generic call). History: §4.
- **open: LSP projections of the generic-traits work** (hover, completion, rename, signature help
  and some quick fixes on projections; `klc doc` rule listings). Status not confirmed. History:
  §1f.
- **open: a rename analyses each program twice and reuses no kept analysis**; only a rename is
  cancelled by stopping the worker; a kill during a notification or publish write counts as a
  death. PLAN §132.6, §132.7; History: the RN section.
- **open: abandoning stale analyses**: no cancel point inside the front end; only `didChange` is
  news; `--replay` abandons only under the faults; R6 (debounce) not built. PLAN §130, §134;
  History: R5.
- **open: the ownership stage is slower in the server than in a build** (1.33 to 1.46 s against
  1.13 s on klk/main.kl); the incremental borrow check is deferred and R7b (lazy hover texts)
  dropped unless costs grow. PLAN §118; History: R7.
- **open: memory after an error in a program's file**: decision 9 (b)'s fallback keeps the modules'
  own analyses (about 470 MB against 210 MB); it names items bare and misses errors that depend
  on the program's file. PLAN §92; History: R3. Status not confirmed after R4b.
- **open: cache invalidation gaps**: a symlink retargeted to the same text keeps the stale
  identity (also a module replaced by an identical copy); `read_open` reads a missing file
  twice; a failed analysis records no reads; `check_disk` costs about 6 ms a batch; a disk change
  between a dead worker's last read and the restore is not seen. PLAN §89.6, §112.6; History: R2,
  C3.
- **open: lost edits**: notifications other than the three document ones are dropped silently
  after two deaths; a lost module's stale text is checked by the programs using it; incremental
  sync needs a whole-text change to resynchronise; NIT-1 and NIT-3 of C1 (an extra warning; a
  double `didOpen`). PLAN §102; History: C1.
- **open: watchdog limits**: a stopped probe has no `slow` entry; a stopped notification says "after
  an internal error"; the `slow` entry is keyed by text and target, not program. PLAN §107;
  History: C2.
- **open: module parts in the editor**: `use` completion lists parts; no go to definition on
  `part NAME;`; rename's safety net and R3's fallback have edge cases; `klc build part.kl` builds
  the module. PLAN §110; History: P8b.
- **open: non-8-bit-clean path handling**: in a directory whose name holds byte 0xFF a hover
  answers wrongly. Status not confirmed. History: C3.
- **open: `documentSymbol` lexes the module on each request** (26 ms on check.kl). History: R4b.
- **open: C3 gives a module's analysis back only after asking `program_of` in the restore** (more
  work than needed with several programs open). History: C3.
- **open: paths with no test record** (checked by hand or not at all): a watchdog stop in a
  restore, or of an on-demand restored analysis; a kill landing in a publish's writing and the
  disarming of the watchdog on cancel; a disk change inside a batch before a restored analysis'
  first use; the incremental-sync client; `-g` lines per module part; a disk change to a closed
  part; a fault form of the two-programs session; the cache check under faults (415 of 904
  records differ). PLAN §89.6, §92.6, §102, §107, §110.5, §112.6, §132.
- **open: the generated session for klk/main.kl is too big to store** (more than 10 GB in the Rust
  klc then; status not confirmed). History: SH6s-3.

## Systems and hardware

- **deferred: a native macOS ARM64 target** (steps M0 to M5): planned for later; needs a Mac with
  SSH access and Homebrew's LLVM 21. Includes host detection for Darwin arm64 (today `klc` refuses
  any host but x86_64 and klausscpu) and decision 10 (the Linux library's clock and errno calls
  through runtime helpers), decided at step M0. PLAN §85.6; DECISIONS.md section 6.
- **open: the mock has no blitter, SD, Ethernet, crypto or TRNG, and dispatches no interrupts** on
  the PC. History: §3.
- **open: SVD import**: device descriptions from a device file instead of MMIO_MAP.md. History: §3.
- **open: a variable at a fixed address** (the linker script must leave the memory free). History:
  §3.
- **open: bare metal `every` handlers tick at the gcd of their periods** (its timer has only a
  period register). History: §3.
- **open: raw LR/SC intrinsics** (the atomics cover them). Atomicity against DMA: the hardware has
  none. History: §3.
- **open: ld.lld's "InputSection too large for range extension thunk" prints a garbage offset** (a
  shift for an addition in klausscpu-llvm's lld/ELF/Relocations.cpp; cosmetic, for Graham).
  History: §3.
- **open: `klc build --lib` for klausscpu-linux is not given `-ffunction-sections`**, so an archive
  with more than 1 MiB of code would fail to link. Status not confirmed. History: KF4.

## Tooling and tests

- **open: the two BUILD-INFO gaps**: a `klc` rebuilt by hand without `--build-id` beside a scripted
  klc-tools is checked only by the library digest; build-tools.sh needs a `klc` of D2 or later.
  PLAN §101; History: B4.
- **open: unusedpub.py is not a gate**, and its limits (block comments, `'\''`, one-line
  signatures); `KLC_HOST=bogus klc --help-env` is refused. A `dead_code` lint over `pub` items of
  programs would be the lasting fix. PLAN §139; History: FX2, FX4.
- **open: flaky under load**: lspgold `stress close after 67108864 bytes`; the suite's `a module of
  over 1 MiB of code links` (a 30 s limit); lspnocache `fault watchdog sigstop` (its cause was
  fixed in R5; seen listed as a flake since). PLAN §130.5, §128.3; History: C1 to C3, P6, int13.
- **open: the harness's hang budget of 2 s is tight** on a swapping machine; nothing guards
  `lsp_base.analyze` being given `failed` for quiet analyses. History: C1.
- **open: the props gate's rename sample takes every 4th program by index**, so a new corpus file
  reshuffles it. History: §4.
- **open: `sh6.py onoff` is not run by gates.sh.** PLAN §85.6.
- **open: an added or removed klk module is noticed only by expect's `fmt-repo` records.** History:
  h2prep.
- **open: guide programs are keyed by fence line**, so a line added before one re-keys its
  records. History: L5.

## Checks still to run

- **A full board run of the `klc` of today's main**: running 2026-12-23 on main 6acf13a3 (approved
  by Graham; logs in ~/.cache/kl-fullboard-1223), result to be recorded. None is recorded after
  the post-h2 steps before it (PLAN §128).
- **The supervisor's confirmation that KF19's delta board run is empty by construction** (no
  program's IR or verdict changed). PLAN §103. Status not confirmed.

## Housekeeping

- **deferred: move klk/ to src/ and klk/tools to tools/selfhost/**, "when wanted". PLAN §81.6 item
  5, §85.6.
- **open: rulings for Graham** in [DECISIONS_FOR_GRAHAM.md](DECISIONS_FOR_GRAHAM.md) that are
  still recorded as waiting: the pattern depth guard (in place since KF1, never ruled), and the
  decisions "by Claude, for Graham to review" that no later approval covers. DECISIONS.md
  section 7.
- **parked: SHM2** (lowering the compiler's memory ceiling further). PLAN §45.8.
- **open: old directories that can be deleted**: ~/.cache/kl-sh5-corpus/probes.orig-2026-12-18
  and probes.lst.orig-2026-12-18, and ~/Documents/src/kl-corpus. History: h2prep.
- **open: `bootstrap/build.sh --verify-seed` needs a full clone** (a shallow one stops with the
  command to run); a missing tag is only a note, and a killed run of an older script leaves
  worktrees. PLAN §117; History: RS.
- **note: worktrees in ~/.cache need symlinks** to klausscc, klausscpu-llvm, klausscpu-runtime and
  klaussCPU, or put them next to the checkouts. History: §6.
