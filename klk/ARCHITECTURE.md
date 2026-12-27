# klk architecture

klk is the Kl compiler written in Kl. It builds, checks, runs and tests Kl programs, and a second
program built from the same sources, `klc-tools`, holds the formatter, the documentation
generator, the language server and the compiler's own debug checks. This note says how the
pieces fit, what each stage promises the next one, and where to start when you change something.
It is written for someone who has never seen the Rust compiler klk was ported from, and doesn't
need it: that compiler was retired at h2 (SELF_HOSTING_PLAN §85), and klk is the only klc.

Start also with GLOSSARY.md (what the step codes mean) and ../DECISIONS.md (decisions that still bind).
Companion documents: SELF_HOSTING_PLAN.md (history and decisions, by step code), KL_LANGUAGE_PLAN.md
(the language, its rules and their design notes), and each module's header comment (`klk/NAME.kl`,
the first lines of the file), which says what the module does, what it relies on, and its
invariants. Step codes in parentheses (SH5h, LT2x, KF9) are only references into those plans.

Contents

1. The two programs
2. The pipeline, from source to executable
3. The data that flows between stages
4. The ownership and borrow stages
5. Monomorphization and lowering
6. The language server's process model
7. Bootstrap, the embedded library, and how klk builds itself
8. The test hooks
9. Cross-stage invariants
10. Where to start

## 1. The two programs

| program | main file | commands | built as |
|---|---|---|---|
| `klc` | klk/main.kl | `build`, `run`, `test`, `check`, the usage | `klc build klk/main.kl` |
| `klc-tools` | klk/tools.kl | `fmt`, `doc`, `test --doc`, `gen-board`, `lsp`, `lint`, the hidden dumps (`dump-ast`, `dump-hir`, `dump-ide`, `check --fixes`, `build --dump-at` and its `--sh5` section), and any command given `--self-check` | `klc build klk/tools.kl` |

The split exists to keep the compiler small. `klc` is what runs on the board (the memory ceiling of
the self build is a ratchet in klk/tools/peak-ceiling.txt), so it never loads the tools' modules.
The tools program shares the whole compiler by `use`, not by copying: klk/pipeline.kl is the one
place where the compiler's commands are made of passes, and klc-tools calls the same functions.

`klc` finds `klc-tools` beside its own executable and hands it any command in the tools' set
(main.kl `is_tool` decides, with pipeline.kl `is_dump` for the dumps; `run_tools` runs the child with the arguments as given, sets
`KLC_TOOLS_PARENT` to its own pid so the child dies with it, and `KLC_TOOLS_VERSION` to
`libtext.VERSION` and its build ID; a `klc-tools` built with another embedded library refuses to
run, and so does one built from other sources than a `klc` whose build ID isn't "": D2,
SELF_HOSTING_PLAN §101, and section 7). A child killed
by a signal kills `klc` with the same signal, so a caller sees one program.

What lives where:

- `klc` (klk/main.kl and what it `use`s, transitively: 66 modules): the whole compiler: the front
  end, names, the checker, the ownership stages, mono, instcheck, lower, debuginfo, build,
  cheader, testrun and pipeline; and buildid (its build ID, D2).
- `klc-tools` (klk/tools.kl, 107 modules): every module of `klc` but main.kl (it reaches them by
  `use`, through the tools' own modules and pipeline.kl), plus the tools-only modules: the hidden
  dumps (dumpcmd, which runs them; dump, the syntax tree's printer; dumphir, names' table and hook
  A; dumpide, the language server's index; hirio, the program at hooks B to D), klfmt (the
  formatter), doc, docb, markdown (Markdown and Kl's colouring in HTML), dochtml, dochtml_data, docfs, docmain, doctest (`klc doc`, `klc test
  --doc`), genboard (`gen-board`), lsp, the lsp_* family and super (the language server and its
  supervisor), unicode (the language server's character tables), json, selfcheck (the debug
  checks), lint, lint_rules, lint_fix and lint_scope (`klc lint`, SELF_HOSTING_PLAN §86 and §90;
  invariant 37). lintnames.kl, the registry of lints (one table: each lint's constant, name,
  group, default level, fix and summary; LINTREG, SELF_HOSTING_PLAN §141) that attrs.kl checks
  `#[allow(NAME)]` against and the checker names its own warnings from, is in both (a leaf:
  invariant 38).
- textfmt.kl is in both: `lossy`, `dstr`, `escaped` and `diagnostics` serve the compiler (an
  argument or path shown as the Rust klc showed it, match witnesses, `check --diag-keys`) and the
  printers; `fnv` and `hex16` (a digest) serve only the tools and the dumps (dump, lsp_base, dumphir,
  hirio, dumpcmd), and are kept here beside the other text helpers (P4 split dump.kl into
  textfmt.kl and the printers, which stay in dump.kl).
- targets.kl is in both: the table of the targets klc builds for (name, processor, hosted or not,
  default `--mmio`, LLVM layout and triple) and the only place that says what a target's name means
  (SELF_HOSTING_PLAN §150). A new target is a row and, for a new processor, a variant of `Arch`,
  whose matches in lower.kl then don't compile until each says what it does. A leaf (it uses only
  `os`).
- trimtext.kl is in both: its `trim` helpers serve the text around a place (quick fixes and
  messages in names.kl, check.kl and moves.kl) and `doc` (markdown.kl, doc.kl, doctest.kl). It uses
  nothing (P7: the compiler loaded all of markdown.kl for these helpers before).

Hidden commands (`dump-ast`, `dump-hir`, `dump-ide`, `build --dump-at` and its `--sh5` section,
`check --diag-keys`, `--fixes`, `--record`) were built as comparison tooling against the Rust
compiler. Since h2 the stored expected results (section 8) are the reference. P3 (SELF_HOSTING_PLAN
§96) deleted what only the retired comparison forms used: `klc stage drops|mono|lower|own`,
`dump-hir --raw --from-dump` and `--scramble` (hirio.kl's reader of klc's dumps), ownstage.kl's
replay of klc's runs (`cfg_runs`) with cfgdump.kl, and `--diag-keys`' harness lines (its `key`
lines stay). What is left is used by stored records and tools (unitgold.py's hook D dump and
`sh5|` section, `fixedpoint.sh --dumps`, `sh6.py onoff` and `sites`, oracle.py's front-end dumps).
P4 (SELF_HOSTING_PLAN §100) moved the dumps into klc-tools: `dump-ast`, `dump-hir`, `dump-ide`,
`check --fixes` and `build --dump-at` (with `--sh5`) run there (dumpcmd.kl), the callers
unchanged (`klc` forwards them, as it does `fmt`), their output byte for byte what `klc` printed.
The compiler's passes print a dump only through pipeline.kl's hooks (`DUMP_RAW`, `SH5_A`, `SH5_B`,
`SH5_SECTION`, `CHECK_DUMP`), which dumpcmd.kl sets and which are None in `klc`. `check
--diag-keys` and `--record` stay in `klc` (sh6.py `onoff`; `--diag-keys` prints with textfmt.kl).

## 2. The pipeline, from source to executable

The real order is in klk/pipeline.kl, in one place: `drive(plan)` (P6, SELF_HOSTING_PLAN §128).
It runs `front` (everything up to and including the checker and its whole-program follow-ups:
`checked_parts`, then `after_parts`: `linux_library_uses`, expand, recviews, contexts), the
bridge, the walks of views, hook B, the ownership stages and mono, to hook D. A `Plan` says what
differs between the commands: the program (a path, or a text given; `Plan.begun`, a program its
caller checked through `checked_parts`), the recorder (`record`, `sites`, `module_ok`,
`context`), one analysis's module state (`ide`, `all_libs`), the editor's records after hook B
(`hover`), the lint pass (`lint`), `--sh5`'s section, `--lib`'s header, whether the bridge's bugs
end the run at once, the hook whose program comes back (`prog_at`: B, C or D) and what is kept (the
type tables, the modules, the flowing set). `drive` gives back a `Driven`: where it stopped
(`STOP_FRONT`, `STOP_BRIDGE`, `STOP_B`, `STOP_C`, `STOP_D`), the diagnostics in one list, and what
the plan kept. The commands are wrappers: `compile_link` (`klc build`, `run`, `test`, and
klc-tools' doc tests; the lowering and link after hook D are its own), `check_file` (`klc check`,
`dump-ide`, `check --fixes`), `analyze_text_m` (the language server's analysis and `klc lint`)
and `flowing_of` (`klc doc`'s store-effect notes). Each stage below is one module family.

```
source text
  |  modules.kl          loads the files a program `use`s and the embedded library (libtext.kl),
  |    lexer.kl            each file's tokens, at the file's base in one position space
  |    parser.kl           ast.kl: arenas of nodes, one Ast for every module of the program
  |  merge.kl            one tree; every item named by a key; qualified names resolved
  |  collect.kl          names: structs, enums, functions and their regions (regions.kl),
  |    names.kl, traits.kl, device.kl, attrs.kl, cabi.kl, cdata.kl, dynobj.kl; types.kl interns
  |  check.kl            each function body checked: hir.kl (typed tree), diagnostics
  |    cover.kl, expand.kl (call edges), regcheck.kl, instreg.kl     (called from the checker)
  |    plainargs.kl (LT2's sets, also mono's and instcheck's), listtext.kl (small helpers)
  v  hook A: all bodies checked, then the AST is dropped
  |  pipeline.checked_parts  callonly.kl, viewparams.kl: verdicts, obligations, the mixed rule
  |  contexts.linux_library_uses, expand.kl (operation edges, the expansive-cycle test),
  |  recviews.kl, contexts.kl (the handler rules)    (an error ends `klc build` here, before
  |                                                   the bridge)
  |  pipeline.bridge      the checker's state becomes a `hir.Program`
  |  inplaceparams.kl, addrviews.kl whole-program walks of views (see section 4)
  v  hook B               (cheader.kl writes the `--lib` header here)
  |  ownstage.run_checked hoist, exit numbers, call regions; holders.own_run on every function;
  |                        then per function graph.kl (control-flow graph), drops.analyse and
  |                        the borrow check (moves.kl, loans.kl, boxviews.kl); xpart pass 2; flow
  |                        passes (flow.kl); drops.apply
  v  hook C: drop plans applied to the tree
  |  mono.kl             instances of generic functions; instcheck.kl on the admitted ones;
  |                        contexts.handler_checks
  v  hook D
  |  lower.kl            LLVM IR text (debuginfo.kl for `-g`, C calls and `export fn` wrappers)
  |  build.kl            clang and ld.lld, the runtime (klrt.c, embedded), `--lib` archive
  v  executable / library / .ll
```

Hooks A to D are the points where the hidden `--dump-at` form (klc-tools', through pipeline.kl's
`DUMP_RAW`) can stop and print the program. They are not extension points: there is nothing to register.

### 2.1 Front end

lexer.kl turns bytes into tokens; parser.kl builds an `Ast` (ast.kl). The AST has no pointers. Every
`Expr`, `Stmt`, `Pattern`, `TypeExpr` and `Block` is an element of an arena named by its index (an
`i64`), lists are runs of ids in a shared pool, and names and literal bytes are symbols
(symtab.kl). A node copies as a value, and one `Ast` holds every module of the program, with all
files sharing one position space so that a `Span` (diag.kl) alone names a place in any file.

modules.kl loads the program's files (`use NAME;` finds NAME.kl beside the importing file, else the
library; `use geo.shapes;` finds geo/shapes.kl from there, `use super.util;` ../util.kl, never the
library) and the library, lexing and parsing each as it is read (`load_files`). A module's name is
its path from the program's directory with dots (`geo.shapes`), whatever the file that uses it calls
it. The library text is embedded in the executable (libtext.kl): no library is read from the disk,
so a `klc` is one self-contained file. merge.kl joins the modules
into a single tree: each item gets a key (`f`, `m.f`, a method `Type::f`, an `impl`'s `impl#N::f`),
`use m.{a}` lists become imports, and every qualified name is checked and replaced by its key.

### 2.2 Names

collect.kl and names.kl resolve everything that is not a function body: struct and enum
definitions and layouts, function and method signatures, constants and globals, traits and
`impl`s with their bound instances, `dyn` dispatch tables (dynobj.kl), devices and registers
(device.kl), attributes (attrs.kl), and the C view of types (cabi.kl, cdata.kl). Types are interned
in `Tys` (types.kl): a type is an id, equal ids are equal types, and lists of types are interned
cons cells. The result is `names.Names`, which the checker owns until the bridge: the bridge
moves its type table into the `hir.Program`, and the rest is dropped.

### 2.3 Check

The checker, module `check`, is the large one (about 30,100 lines): check.kl and twelve module
parts, split by domain (P8c, SELF_HOSTING_PLAN §121; check.kl's header lists them, and each
`// ---- ... ----` section header starts with its domain's word):

| file | lines | holds |
|---|---|---|
| check.kl | 3,291 | the `use`s and `part` lines; the state types (`Ck`, `Fs`, `Frame`, `Done`, ...), the entry, the functions, locals, the item-level passes, the handlers', associated constants' and closures' bodies; the top-level variables, array lengths, `give_lens`, constant folding's environment, a type's inherent constants |
| check_exprs.kl | 3,918 | types expected and found, conversions, literals, blocks and statements, control flow, `if`, indexing and slicing, arrays, struct literals, tuples and labelled blocks, range values, `Option` and `Result`, variants as values |
| check_ops.kl | 2,207 | operators on built-in types and, through the `ops` traits, the program's (indexing and `op=` too); `as`, an integer to a C-like enum, the number types' items, f64's tables, `box e`, `size_of` |
| check_places.kl | 1,957 | places: what can be written, read-only views, assignment, `&`, `*`, `alloc`, fields, places a view can't take |
| check_calls.kl | 2,804 | `f(...)`, built-ins and arguments, C variadic arguments, `assert`; trait objects (`DynOutlined`, coercions to `dyn`, calls through a trait object) |
| check_methods.kl | 2,732 | `x.m(...)` and `T.f(...)`, receivers, the vector's and built-in receivers' methods, trait method calls, `Trait.m(...)`, type arguments written, no method `m` |
| check_closures.kl | 1,678 | the closure expression, its captures, struct and body function; calls of closures and `Fn`-bounded values |
| check_iter.kl | 2,965 | `for`, `into_iter` and the adapters, `Option`'s and `Result`'s combinators, `collect`, a range's fields and methods |
| check_patterns.kl | 2,279 | patterns, `match` and its coverage, `if let`, `while let`, let-else |
| check_traits.kl | 2,463 | bounds and their messages and fixes, a function's own `where`, `Into` by `From`, trait functions as values, qualified paths, `ambiguous` |
| check_infer.kl | 2,454 | generic calls, type arguments, admissions (LT2w, R3′, R9), instances, generic traits' candidates, the expansive-cycle edges |
| check_machine.kl | 1,348 | device registers, consuming reads, `wait until`, `critical`, atomics, `interrupt` and `every` handlers |
| check_devtype.kl | 131 | values of a `device type`: their registers (the value is kept in a hidden local, `RegAccess.base`), a declared device as a value |
| check_ready.kl | 340 | registers with a `when` rule: `wait REG`, its `within`, `wait REG = v;` |
| check_mock.kl | 242 | the arguments of `mock`'s functions: a register or a field by its name, and times, `20 ms` (§166) |

A part has no `use`s (check.kl's serve all), and its items come after check.kl's in the
checker's order, in the `part` lines' order (so in klk's IR too).

`check.check` walks every function, constant and global initialiser with a checker `Ck` that owns the `Names`, the diagnostics and the arenas of the
typed tree (`hir.Hir`), and a per-function state `Fs`. It produces the typed tree: every
expression has a type, every method call is resolved to a function or a trait method, every
binding has a mode, coercions are explicit. Generic bodies are checked once, against their bounds.
Helper modules called from check.kl: cover.kl (the match usefulness algorithm, over hash-consed
pattern nodes; a `match`'s rows indexed by their heads, KF19), expand.kl (the checker records the generic call edges, `call_edges` and
`trait_edges`, for the expansive-cycle test after hook A), regcheck.kl (consuming register reads,
and which `wait until` conditions only an interrupt handler can change), instreg.kl (`classes_t`,
the region classes of a callee's type parameters), and two leaves moved out of the checker (P8a,
SELF_HOSTING_PLAN §137), which check.kl imports by name (`use plainargs.{...}`, `use
listtext.{...}`), so its parts call them as before: plainargs.kl (LT2's audited sets of library
templates that may take a plain view, `lt2_params`, `lt2_r9`, `pa_w_ok`'s W rows, and the tests on
such an argument's type, `pa_drop_code`, `pa_w_ok`, `pa_hidden_owner`; mono.kl, instcheck.kl and
selfcheck.kl use it, not `check` directly; they still reach `check` through contexts, viewparams, graph, ownstage, pipeline and loans) and listtext.kl (small helpers on lists and ASCII text the parts
share: `i64_in`, `copy_i64s`, `starts_with`, `contains`, `trim_both`, `was_were`, ...).

After every body is checked (hook A) and the AST is dropped, `front_rec` runs the checks that need
all bodies: pipeline.kl `checked_parts` (callonly.kl `analyse`, which type parameters are only
called or only returned, by a fixpoint over calls, and `impls_keep`; viewparams.kl `check_views`;
callonly.kl `check_obligations`; viewparams.kl `mixed_in`), then contexts.kl
`linux_library_uses`, expand.kl (`operation_edges`, `expansion`: a cycle of generic calls whose
type arguments grow is refused), recviews.kl `recursive_views` (recursive view types) and, when
there is no error, contexts.kl `contexts` (what code in an interrupt or `every` handler may do).
regcheck.kl is called by check.kl during the bodies, boxviews.kl belongs to the ownership stages
(holders.kl, loans.kl), and regions.kl to collect.

### 2.4 Bridge

`pipeline.bridge` takes the checker's finished state and builds the `hir.Program` that all later
stages read. Before it is called, a diagnostic of error severity from the checker or its
follow-ups ends the run there (pipeline.kl `drive`, `STOP_FRONT`: `klc build` renders the
diagnostics, and every other command stops there too), so no ownership stage runs on a refused
program. The `Program`
carries `admitted`, the records of what the checker let pass with a plain view where the ownership
stages would otherwise refuse (section 9, invariant 8), and `last_call_id` (invariant 35).

The bridge fails closed on a state the checker should never leave, as a hard internal error
(`bridge_bugs`: `error: internal error in klc: bridge REASON (please report this)`, exit 70, as
the lowering's own): `sh5-admitted` (a call or function value with a plain-view or `()` type
argument and no admission record, invariant 8), `unchecked-function` and `unchecked-global` (an
item the checker gave no result), `error-type` (an error type in a signature or a local with no
error reported) and `test-missing`. `klk check` stops at once (`Plan.bugs_at_once`); `klc build`
and `klc test` after the walks of views (`--dump-at B` and `--sh5`'s section come before the bugs only
when the walks found an error; otherwise the header and the bugs come first, exit 70, no dump); the
editor's analysis stops at the bridge and is the one klc gives when its checker
panics (lsp_base.kl `FAILED` at 0:0, no index), and the server goes on. `KLK_BRIDGE_FAULT=REASON`
(hidden) makes the bridge report REASON, for the tests of these paths.
(Until SH6s-3 the checker could leave a function "pending", and every later stage had a matching
pending path, refusing with exit 3; that machinery is gone, and these guards are what is left of
it.)

## 3. The data that flows between stages

- `ast.Ast` (ast.kl): the syntax tree; arenas; symbols for names. Written by parser.kl and rewritten
  in place by merge.kl; freed once the checker is done (invariant 28).
- `diag.Source`, `Span`, `Diags` (diag.kl): all source texts share one offset space; every stage
  appends `Diag`s; `render_all` formats them with file, line, column and a caret. `Diag.fixes` carries
  quick fixes for the language server (never rendered).
- `types.Tys` (types.kl): the interned type table. Everything that mentions a type holds an id.
- `names.Names` (names.kl): items, signatures, traits, impls, the module table, the ide index
  `rec`.
- `hir.Hir` / `hir.Program` (hir.kl): the typed tree in arenas (expression, statement, pattern,
  arm ids), functions (`Func`), verdicts of the whole-program checks, the admitted calls, and
  interned drop plans. hirio.kl writes a textual form of it (`build --dump-at`'s raw dump; its
  reader went at P3).
- `graph.Bd` (graph.kl): per-function control-flow graph with events (moves, uses, borrows) that
  drops.kl, moves.kl and loans.kl each read.
- `mono.MonoOut` (mono.kl): the program with all instances made, and `prog.reached`, a flag per
  function: lower.kl lowers the reached functions in id order.

Arena discipline matters everywhere: ids are stable, nothing is keyed by an address, and tables
are keyed by id or symbol (a few records are keyed by span, `admitted.boxed_views`: invariants 10
and 36). That is what lets the same input produce the same bytes (invariant 12).

## 4. The ownership and borrow stages

Kl has owners (values that drop), views (second-class references), and a borrow check that is
decided per function from a control-flow graph. The stages, in order, after the bridge:

1. `inplaceparams.kl` and `addrviews.kl`, two whole-program walks run by pipeline.kl after the bridge.
   inplaceparams (when `Program.admitted.closures` is not empty): in an admitted
   closure's body, each R9 parameter (a view of an item that is itself a view) may only be read in
   place. addrviews (when `Program.f8` is set): finds every function's F8 views flow-insensitively
   (fills `Program.f8_locals` and `f8_fns`) and refuses one used outside the allowed positions. A
   walk's error skips the borrow check (the ownership run still runs) and refuses the program.
2. `ownstage.run_checked` (ownstage.kl), in this fixed order: `hoist.hoist_lends`,
   `drops.number_exits`, `instreg.fill_call_regions`; `holders.own_run` on every function with a
   body (which owners hold what; any error stops the borrow check); `held_classes`; then, for each
   function in id order, the graph builder `graph.Bd.build`, `drops.analyse` (moves and the parts
   surely not held, over the graph in reverse post-order) and the borrow check (`check_run`:
   moves.kl `moves_run`, loans.kl `Loans`, moves.kl `escape_warnings` and `overwrites`). Then the
   xpart set (functions that store across a parameter's parts) is closed under direct calls and
   their callers are checked again (pass 2), then LT1+'s flow passes (`flow_passes`, flow.kl). The
   flowing set grows as functions are visited (moves.kl `s_insert`/`s_has`), so function order in
   the loop is part of the result.
3. When no error was found, `drops.apply` writes each function's plans into the typed tree (its
   private `decide` merges each owner's plans by exit) (hook C).
4. In mono (`lt2u_checks`), instcheck.kl rechecks the admitted instances, those whose type
   arguments give them a plain view and whose template is not the library's, as concrete code
   (`shapes`, then `own_borrow`, seeded with the whole program's xpart and flowing sets). After
   `parts_too_large`, `contexts.handler_checks` applies the handler rules (what a handler drops,
   which language calls it makes) to the instances, then, if they found nothing, its part races.kl's
   `races`: the updates and whole-array accesses of `shared` variables the main program may not make
   outside `critical` (only with a `shared` variable, or in a program with tasks). In a program with tasks its
   part taskrules.kl's `task_rules` come next: updates lost across a wait, and klc's own warnings on tasks.
   Last of all, in its part ready.kl, `ready`: each access of a register with a `when` rule must follow a look
   that still counts (a walk of the function in the order it runs; only of functions with such an access).
   mocktests.kl, another part of it, finds the tests that use the library `mock`
   (`Program.mock_tests`), and what they and the closures given to `mock.after` may change (§166).

holders.kl is the ownership analysis of one function's values (what an owner holds, which
parameters a result may view). loans.kl is the loan state over the graph and the checks that
refuse (a loan outliving its owner, a write while loaned, a view escaping).

## 5. Monomorphization and lowering

mono.kl makes one instance per `(function, type arguments)`, once, in a deterministic order, from
every non-generic function and global initialiser (`instantiate`); `reached` then marks what is
lowered (the closure over calls, function values and vtable slots from the non-generic free
functions, the tests under `klc test`, `impl_fns` and the globals). It substitutes types in a copy
of the template's typed tree, copies the drop plans, builds vtables for `dyn`, and names each
instance with `type_name` from structured parts; `unique_symbols` renames any that still collide.
instcheck.kl rechecks the admitted instances (those with a plain-view type argument) against the
ownership rules as concrete code.

constfold.kl folds a constant (a global's or an associated constant's initial value, a constant
index, an array length) into a tree of literals, for the checker and for mono: its `fold_const` is a provided method
of the trait `ConstEnv`, which `Ck` (the checker's tree while bodies are checked) and `Mono` (the
program's tree after it) implement with a few accessors. It is compiled once for each (static
dispatch, no `dyn`), so both fold by the same code.

lower.kl writes LLVM IR as text, function by function (a spill file keeps memory down, spill.kl).
Conventions: all `alloca`s in the entry block, scalars as SSA values, aggregates by address and
`llvm.memcpy`, Kl functions `internal` and named `kl.NAME`, an aggregate argument a pointer to the
caller's copy, an aggregate result through a hidden first pointer, integer arithmetic wrapping.
`--checked` adds a runtime check before every access through a pointer or view (`kl.rt.check`)
and a checked allocator (runtime/klrt.c). debuginfo.kl numbers metadata nodes for `-g`. cabi.kl
decides which types may cross to C (the checker's half); lower.kl classifies them (`c_sig`,
cabi.rs's classifier ported) and `c_decl_parts` turns that into IR parameter lists for `extern
fn` declarations and calls and `export fn` wrappers; cheader.kl (called by pipeline.kl at hook B)
writes the C header for `--lib`.

build.kl runs clang (hosted targets, or the `klausscpu-clang` wrapper), or clang plus ld.lld with
the runtime's start-up code and picolibc (bare metal), and the archive step for `--lib`. testrun.kl
runs a `klc test` executable with limits and prints the report.

## 6. The language server's process model

`klc-tools lsp` is two cooperating processes, because Kl has no unwinding: a panic or crash in the
checker would otherwise end a session that should survive it.

- The supervisor (super.kl) owns the client's side: it reads stdin framed as LSP
  (`Content-Length`), relays the worker's replies, keeps a compacted log of the session's
  state-changing messages (`initialize`, `didOpen`, `didChange`, `didClose`, configuration), and
  starts the worker. Writes both ways don't block; SIGPIPE is ignored.
- The worker (`klc-tools lsp --worker`, lsp.kl and lsp_server.kl) is the real server: open documents,
  analyses, the diagnostics published after each batch of messages. It reads a batch whole before
  handling it, and answers a request that a `$/cancelRequest` later in the same batch names
  (ids compared as JSON values) with RequestCancelled (-32800), without analysing anything; it
  still marks and reports that message (`M`, `S`), so the supervisor's counts are unchanged.
  `initialize` and `shutdown` are never cancelled. `--replay` does the same per logged batch. It reports what it is doing to
  the supervisor on a control descriptor (fd 3): `B` ready for a batch, `M` a message starts, `A "URI"`
  an analysis starts, `S {...}` the state (dirty, analysed and failed documents), `P` a publish
  starts, `X` exit. The full protocol is the header of super.kl.
- When the worker dies, the supervisor reads the last state to know what it was doing: in a request
  it answers with the server's error, in an analysis it poisons that document (its analysis is the
  failed one) and gives the request again, in a publish it gives the batch's end again without
  repeating notifications. Then it starts a worker with `--again`, gives it the log (`replay`, silent)
  and a `restore` (the dirty flags and made analyses of the last `S`). Too many deaths in a minute
  end the server.
- The restore is lazy (C3, SELF_HOSTING_PLAN §112): each good analysis' end (`a`) carries its
  reads, program and context, which the supervisor keeps per document and gives in the restore;
  the new worker gives an analysis back without making it when its reads find the same now and
  (a module's) `program_of` chooses the same program and context (lsp_server.kl
  `restore_analyses`), and makes it at its first use, told `R` as the restore's, so a death there
  poisons that document (told `A` instead when its module's program or context changed since:
  the eager restore's analysis would have been remade there). Until then `changed` and `check_disk`
  judge it by those reads as a made analysis, and at its first use a read that changed since the
  batch's `check_disk` marks every document dirty (the eager restore's analysis would have been
  found stale by the next batch's), so every answer and publish is the eager restore's, that
  publish perhaps a batch sooner. A poisoned, lost or stopped document, one whose reads, program or
  context changed, or one at another text or target than its carried analysis', is analysed in
  the restore as before.
- A death in a notification (no analysis under way) gives it again once; a second death drops it
  (C1, SELF_HOSTING_PLAN §102). A dropped didChange leaves its document `lost`: the worker keeps its
  last text, its analysis is the failed one saying the edit was lost, and it is published with that
  alone, until a whole-text didChange. A dropped didOpen leaves the document unknown to the worker
  (`lost_open`): each request about it is answered with an error until a didOpen, or a whole-text
  didChange, which opens it (under full sync the next keystroke: logged as a didOpen of no text and
  the change). Each is told the client once (`window/showMessage`; not when the next message of
  the batch gives the whole text at once), and the supervisor gives both lists in every restore.
  No edit is made from a text the server knows is not the client's: formatting a lost document
  answers none, no code action edits a lost document, and a rename or prepareRename that would
  edit one (or one whose didOpen was lost) is refused (lsp_server.kl `lost_at`). A dropped didClose
  is applied to the log (the next worker never opens the document) and its empty publish is the
  supervisor's. The fault `notify:METHOD[:N]` (lsp_log.kl) kills the worker there.
- A watchdog (C2, SELF_HOSTING_PLAN §107) stops a worker that makes no progress: while it has a
  batch, each step (from the dispatch or its last control line) has a budget, `KLK_LSP_WATCHDOG`
  or the client's `initializationOptions.watchdogSeconds` (VS Code's `kl.watchdogSeconds`;
  seconds, 0 off), else the larger of 60 s and 10 times the document's last good analysis (the
  worker's `a` line gives each one's time), and off on a KlaussCPU host. Past it the supervisor
  kills the worker (SIGKILL, by PID) and recovers as from a death, but an analysis it stopped is
  failed at that text ("klc's checker took more than N s on this file and was stopped") with no
  new attempt until the document's text changes (the `slow` list, keyed by the digest the `A`
  line carries, in every restore), and a request it stopped is answered -32803 ("klc lsp
  stopped `METHOD` after N s"). The harnesses run with the watchdog off but for its own
  fixtures (the `hang:N` and `hang:METHOD[:N]` faults, a SIGSTOPped worker).
- An analysis is `pipeline.analyze_text` (front end, checker, ownership stages and mono, `drive`'s
  run as `klc check`'s, with the ide recorder on; the program's modules are read from the open
  documents first, modules.kl `READ_HOOK`, set by lsp_base.kl `analyze`); ide.kl is the index the checker fills while it runs (definitions, types, scopes, hover
  lines).
- Analyses are kept until an edit can change them (R2, exact invalidation; SELF_HOSTING_PLAN §89).
  An analysis depends on its document's text, the target, every path its loader looked up (its
  `reads`: what it found there, in an open document or on the disk, or nothing; paths compared as
  `same_file` does), the program `program_of` chose for a module with that program's other
  modules (`program`, `context`), and the open documents its requests read (`open`). Opening,
  changing or closing a document drops its own analysis, each analysis that read its file and
  would now find something else there, and every failed one (lsp_server.kl `changed`); the disk
  files read are read again at each batch's start (`check_disk`); a module's program is chosen
  again, and `open` refreshed, at the first use after a change (`analysed`). Every document is
  still published after each change, so a kept analysis gives the same bytes.
- A module of an open program is not analysed to publish (R3, lazy publish; SELF_HOSTING_PLAN
  §92): its diagnostics are those its program's analysis shows on it, then those of the analyses
  of the other open programs and of modules of no open program, in their URIs' order (the first
  copy of a key kept). Its own analysis (a module checked with its program's other modules as
  `context`, a whole-program analysis) is made for a request about it, and read by `publish` only
  for the fallback below. So an edit in a module redoes its program's analysis alone, and what is
  published doesn't depend on which requests were asked. Before R3 every document was analysed
  to publish, and a module's sibling analyses added what their module-rooted view saw (a
  duplicate that can't see the program's items, a generic instance's maker named from the
  sibling, a cycle through the program's file); Graham's decision 9 (a) took the program's view
  (SELF_HOSTING_PLAN §92.3).
- The fallback (decision 9 (b), SELF_HOSTING_PLAN §92.8 and §92.10): an error stops the
  checker's later phases for every module of the program (pipeline.kl `Analyzed.reached` and
  `ends`: the front end, the ownership check, the borrow check, then mono's own steps, each a
  gate), so while the program's file has, say, an unknown name, its analysis can't show a
  module's borrow errors. When the program's analysis stopped before its last phase with its
  pre-mono errors in the program's file alone (lsp_base.kl `falls_back`) and shows no error in a
  module (`hides`), `publish` analyses that module on its own and shows that analysis'
  diagnostics in the module's own text of the phases after the program's last, on it, after its
  program's. It is skipped when another program's analysis, or a module of no open program's,
  shows all the module has, and starts after the last phase any of them reached: so nothing
  is shown twice (the module's own analysis names its items bare, `Cell`, where the program's
  name them `m1.Cell`). The extra analyses are made only then, and kept (they don't read the
  program's file) until the module or what it reads changes.
- A publish's analysis that is stale before it is sent is abandoned (R5, SELF_HOSTING_PLAN §130;
  on P6, §134): while the worker has a batch, the supervisor tells it of each didChange that comes
  for the next batch (`{"op":"news","u":URI}` after the batch's end, once a document a batch). An
  analysis a publish makes asks, before it starts (with its document's path and those its last
  analysis read) and at pipeline.kl's `CANCEL_HOOK` (lsp_base.kl `analyze_asking`; `Plan.cancel`)
  at its cancel points in `stages` (after the front end; after the walks and hook B; after each
  function of the ownership stages, ownstage.kl `STOP_HOOK`; after the ownership stages; with the
  paths it has looked up), whether such an edit of a file it reads is waiting (lsp_server.kl
  `stale`); if so the run ends (`STOP_ABANDONED`, `Analyzed.abandoned`) and is dropped whole, never
  partly read (`a -`), the publish ends before its first notification, and every dirty document,
  also one that doesn't read the edited file, is published by the next batch. Only a publish's
  analyses: never one a request (or a probe, a restore, the cache check) makes, nor a lost,
  stopped or poisoned document's. So answers don't change, only when a publish comes and how many
  analyses are made. `CANCEL_HOOK` and `STOP_HOOK` are None in `klc` and `klc lint`, and
  `Plan.cancel` false, as invariant 14's hooks are.
- Rename's analyses of the programs before its edits (lsp_base.kl `probe_names`) stop before the
  ownership stages when nothing is refused yet (pipeline.kl `NAMES_ONLY`, `STOP_NAMES`): the index
  has every use by then. lsp_rename.kl `verify_with` analyses the edited program in full, and the
  one before the edits too when the edited one has an error, to compare the two.
- `KLK_LSP_NOCACHE=1` drops every analysis at every change, as before R2: lspgold.py `--nocache`
  (gate lspnocache) runs the stored sessions so, and `KLK_LSP_CACHECHECK=1` answers each request
  and publish twice, from the kept analyses and with every analysis dropped (sh6.py props, part
  `cache`). The one input not recorded is a module's identity through a symlink (modules.kl
  `identity`, lsp_base.kl `canonical`'s memo): a link retargeted to a file with the same text
  keeps the stale identity, as before R2 and under `KLK_LSP_NOCACHE=1` (OPEN_ITEMS_HISTORY, R2 review
  follow-ups). Request families are in lsp_hover, lsp_nav, lsp_complete (+ lsp_complete_traits),
  lsp_symbols, lsp_tokens, lsp_sig, lsp_rename (+ its part lsp_rename_mod: modules, their files,
  devices), lsp_fix and lsp_qfix, with shared helpers in
  lsp_base, lsp_common, lsp_iter, lsp_lifetimes, lsp_traits, and lsp_log (session logs and the
  fault injection `KLK_LSP_FAULT` used by the tests).
- `klc-tools lsp --replay FILE` runs a session log through the server in one process.

## 7. Bootstrap, the embedded library, and how klk builds itself

- libtext.kl is generated by klk/tools/libpin.py from lib/*.kl and runtime/klrt.c. It carries each
  text, its digest and size, and one `VERSION` digest. Never edit it. `libpin.py --check` fails
  if it is stale; fixedpoint.sh runs that first.
- bootstrap/ holds the seed: klc-seed.bc.xz (LLVM bitcode of a compiler for each hosted target plus the
  runtime klrt.c.xz), the SEED record (commits, LLVM versions, digests) and build.sh. build.sh
  builds from the seed with no other compiler: `c0` = clang on the seed; `c1` = c0 builds klk/main.kl;
  `c2` = c1 builds klk/main.kl; the fixed point is IR from c1 equal to IR from c2 at each target, byte
  for byte. It then builds klc-tools with c2 and installs both. reseed.sh makes a new seed;
  `build.sh --verify-seed` rebuilds each seed from its source commit (seed 1's with the Rust klc
  of the git tag seed-1, built by cargo in a checkout of the tag or given as `--rust-klc`; a later
  seed's with the previous seed's chain at its commit, the tag seed-N) and the newest from itself.
- **The seed chain** (RS, SELF_HOSTING_PLAN §117, §161): seed 1 (the Rust klc's IR of klk at f921a91),
  then seed 2 (klk's own IR at the RS source commit, with module parts, P8b),
  then seed 3 (300cb5c9, with `pub` on fields, PF1, and an arm64-macos part). bootstrap/ holds the
  newest seed only; an older one is in git at the next seed's source commit, where
  `--verify-seed` reads it. c1 is built by the seed, so klk/*.kl may use only what the newest
  seed's compiler reads: a language feature klk wants needs a merge that adds it, then a reseed.
- klk/tools/fixedpoint.sh is the day-to-day form of the same check: klc builds klk (stage 1), klk
  builds klk (stage 2), and stage 2's IR must equal the IR of the klc that built stage 1 (`--klc`,
  default build/klc) at each hosted target (`--quick` stops
  there; without it stage 3 must equal stage 2 and the executables must be equal). `--dumps` also
  compares the program at hooks B, C and D (the dumps are klc-tools', so klk1's come from
  klk/tools.kl built by klc beside it: P4). A peak-memory ratchet (peak-ceiling.txt) fails the
  gate if the self build needs more than the recorded ceiling.
- build-tools.sh builds a matching `klc` and `klc-tools` pair with a `BUILD-INFO` (the sources'
  digest, and each binary's sha256), because `klc` runs `klc-tools` from its own directory.
- **The pair's build ID** (D2, SELF_HOSTING_PLAN §101): bootstrap/build.sh (c2 and klc-tools, not
  c1 nor the IR it compares), build-tools.sh and tools/build-board-klc.sh build both halves with
  the hidden `klc build --build-id DIGEST`, the sources' digest, which modules.kl gives the program
  as the module `buildid` (`pub let ID: str = "DIGEST";`, in place of klk/buildid.kl, whose `ID`
  is ""). `klc` passes `VERSION ID` in `KLC_TOOLS_VERSION`, and klc-tools refuses a non-empty ID
  that isn't its own, so a pair with one half rebuilt from other sources fails at its first
  forwarded command. A klc built without the flag (fixedpoint.sh's klk1, oracle.sh's klk) is
  checked by its library alone, as before. The tools that judge a klc's dumps (unitgold.py,
  oracle.py, tags.py, sh6.py) also check the pair against its BUILD-INFO (klpaths.py
  `pair_problem`), and gates.sh's build-info gate the sha256s and the build ID.
- **The fast developer build** (D1, SELF_HOSTING_PLAN §96): `build-tools.sh --out DIR --fast`
  builds the pair at `-O0` (klc in about 7 s against about 56 s at -O2). It runs several times
  slower (`klc check klk/main.kl` about 7 s against about 2 s), so it is for edit-and-test of
  small programs and tests/run only, never for the gates or the fixed point: its BUILD-INFO says
  `build fast`, and gates.sh (the build-info gate) and fixedpoint.sh refuse it.

- klk's own modules never carry a lint attribute (`#[allow(NAME)]`, `#[warn]`, `#[deny]`;
  SELF_HOSTING_PLAN §90): seed 1 refused every one but `#[allow(all_zero_drop)]` on a type, and
  any attribute on a method, an `impl` or a trait; a later seed reads them but knows only the lints of
  its day, so a seed could still fail to build klk/main.kl's modules. klk's lint levels go in a `.kllint` file (`klk/.kllint`, with
  `attributes no`, which makes `klc lint` refuse a lint attribute there), never in attributes;
  otherwise each lint added after a seed would need a new seed before klk could name it.
- **klk is lint-clean** (L5, SELF_HOSTING_PLAN §111): `klc lint -D warnings klk/main.kl
  klk/tools.kl` reports nothing, under klk/.kllint (`single_match`, which has no `--fix`, allowed
  (L6, §116); libtext.kl, unicode.kl and debugesc.kl skipped as generated). klk/tools/lint-repo.sh
  checks it, with examples, tests/libtests, the guide's programs and the embedded library (`klc
  lint --lib`, L8, §122), as gates.sh's `lintrepo` gate.
  After an edit, `klc lint --fix klk/main.kl klk/tools.kl` makes the mechanical fixes (an unused
  `use`, a `var` that needn't be one, ...), which change klk's IR but not what klc does; what has
  no fix (dead code, code after an endless `loop`) is removed by hand. Removing a `use` can reorder
  klk's modules (and so its IR and `klc test klk/main.kl`'s order), and unload a module only if
  nothing in it adds to the program (`unused_import` keeps a `use` whose module has a `test fn`, an
  `impl` for another module's type or a handler); L5's 161 removals left both programs' module sets
  as they were.

Consequence: klk's own source is also its own largest test program. A change that alters how klk
compiles klk shows at once as an IR difference. Output must never depend on an address, the time,
or anything else that is not a function of the source and the command line (Kl's hash tables
iterate in insertion order, so their order is such a function: invariant 12).

## 8. The test hooks

1. Stored expected results, tests/expect (written with klk/tools/expect.py, explained in
   tests/expect/README): for the repository's corpus (tests/run, tests/fail, tests/hw, tests/lsp,
   examples, the guide's programs, the klk edge programs), records of the status, the whole of the
   diagnostics, the IR's FNV-1a digest, run output, `fmt`, `doc` and `test --doc` output, the
   command line's usage and errors. `expect.py --compiler K` checks any compiler (default
   build/klc) and prints each difference; `--update KEY...` stores what it gives for the records
   named, and `--against K0` shows what another klc gives for each difference (review
   `git diff tests/expect tests/ir.sums` first); `--only`/`--match` narrow. A difference in any
   record is a behaviour change. The golden dumps of the checker's unit-test programs are
   tests/expect/unit-*.txt (programs in tests/unit/programs.txt), written and checked by
   klk/tools/unitgold.py (`unitgold.py check --compiler K`, `--update KEY...`), not by expect.py.
2. `--self-check` (selfcheck.kl): any compiler command given the flag runs in `klc-tools` with the
   compiler's debug checks on (the typed tree's consistency at hook points, graph and loan
   invariants, a mono recheck). A failed check prints `self-check: WHAT` and exits 70. The passes
   reach the checks through hooks (`hir.SC_AT`, `graph.SC_GRAPH`, `loans.SC_LOANS`, `mono.SC_MONO`,
   and `holders.SC_OWNING` while the mono recheck runs) that are None in `klc`: off, each is one
   load and branch. A few one-line checks are inline under `diag.SELF_CHECK` (invariant 14).
   `KLK_SELFCHECK_TRACE` reports which checks ran, so a check that never meets its case shows.
3. `klc test klk/main.kl` and `klc test klk/tools.kl` run the unit tests written in the klk modules
   themselves (`test fn`s in hir, types, wide, paths, pipeline, diag, ovf, device,
   textfmt, symtab, lower, machine, ownstage, regcheck, debugesc, lexer, parser, and, in klc-tools
   only, hirio, klfmt, json, docfs, dochtml, doctest, unicode). The lexer's and the parser's
   (UT1, SELF_HOSTING_PLAN §142) go through test helpers at the end of each file, `Lexer`'s and
   `Parser`'s functions named `ut_`, so a test states the tokens, the tree (a prefix form) or the
   diagnostics as text. Test code is checked in every build, so it must not change a normal
   build's IR:
   - no helper as a top-level function: each is lowered. An inherent method is lowered only
     when something kept calls it; a trait-impl method always is (mono.kl `reached` keeps every
     `impl_fns` entry), so test code adds no `impl Trait`;
   - no type or generic instance that test code meets first: every type the checker interns is
     declared, in the order met, so a struct, a tuple, an array type or an `.iter()` of a new
     element type in a test adds lines, and one that normal code also makes, but later in check
     order, moves them.

   Nothing enforces this: the fixed point compares two builds of the same sources, tests
   included, and no gate builds without them. After adding `test fn`s to a module that normal
   builds compile, check it by hand: with the same klc, `klc build --emit-ll --target T`
   klk/main.kl and klk/tools.kl at each target, from the tree with the tests and from the same
   tree with them (and their helpers) removed; the IR must be byte-identical (UT1 and FX3,
   SELF_HOSTING_PLAN §142.4, §143).
4. The fixed point and `--dumps` (section 7).
5. The Rust klc's answers on generated and outside inputs, stored: lspgold.py (the language
   server's sessions) and frozen.py (the probe corpus; mutants of programs, of the formatter's and
   the Markdown inputs; gen-board). sh6.py keeps the forms that judge one klc (`props`, `onoff`,
   `applyfix`) and the site map (`sites`, below); stages.py keeps `selfcheck` (every corpus
   program under `--self-check`) and `fixedpoint-selftest`. The forms that compared klk with the
   Rust klc went at h2.
6. klk/tools/gates.sh runs these with build/klc alone, and the suite: it is the merge gate
   (klk/tools/README.md lists the tools).
7. `klc fmt --check klk/*.kl` must report nothing: the formatter must leave every klk source
   unchanged (expect.py's `fmt-repo` records record this for every .kl file in the repository).

A rule for comment-only and line-moving edits to klk/*.kl: klk/tools/sh6-sites.txt lists
klk/F.kl:LINE for each ide and fix site; regenerate it with `sh6.py sites` and check that the diff
is only those line numbers (invariant 15). expect.py's fmt-repo records of .kl files only say `same`, so they
change only if the formatter would change the file (run `klc fmt --check klk/*.kl`). Changing a
generated file's header (libtext.kl, unicode.kl) means changing its generator (libpin.py,
unicode_tables.rs); debugesc.kl's header is hand-written (esc_ranges.rs prints only the ranges).
docb.kl and dochtml_data.kl were transcribed from the Rust klc's tables; since h2 they are the
master copies, edited by hand.

**Environment variables and test switches** (FX2, SELF_HOSTING_PLAN §139). `klc --help-env`
(main.kl `HELP_ENV`) prints the same list for a user; `klc --help` names it in its last line.
Keep the three in step when a variable is added: this table, `HELP_ENV`, and the reader's own
comment. A switch is read where it acts (a bare `os.getenv` at the site below), not gathered in
one module, so that `klc` without it costs one lookup.

The switches for klc's own tests change what klc does, so nothing but a test sets them. Most are on when set to any value, even empty or `0` (`KLK_PHASES=0` turns it on); only the three language-server ones, `KLK_LSP_NOCACHE`, `KLK_LSP_CACHECHECK` and `KLK_LSP_STATS`, read `env_on` (lsp_server.kl), for which empty and `0` are off. `KLC_OPEN_FIELDS` is off for those too. The `=1` below is the usual value:

| switch | read in | what it does | set by |
|---|---|---|---|
| `KLK_BRIDGE_FAULT=REASON` | pipeline.kl `bridge` | the bridge reports REASON as if a guard had failed, so the internal error's paths (build, check, test, the editor) run | tests/suite.rs, tests/lsp/mod.rs |
| `KLK_EXPR_SHIFT=N` | ast.kl `expr_shift` | the syntax tree's expression chunks are 2^N (4 to 20; default 16): no output changes, only the memory | by hand (stages.py's retired `chunks` form) |
| `KLK_PHASES=1` | pipeline.kl `phase`, `phase_note` | each phase's end, the clock and VmRSS/VmHWM (without /proc: `ru_maxrss`) on stderr (SH4-4's memory measurements) | fixedpoint.sh (stage 2), by hand |
| `KLC_NO_I_LIBS=1`, `KLC_NO_J_LIBS=1` | pipeline.kl, dumpcmd.kl, doc.kl, genboard.kl (modules.kl `Env.no_i`, `no_j`) | the loader leaves out milestone I's modules (ops, num, fixed, iter), or J's library regions (libregions.kl: the iterator methods that take closures) | oracle.py's loader forms; `KLC_NO_J_LIBS` also tests/unitmisc.rs |
| `KLC_OPEN_FIELDS=1` | collect.kl `private_fields`: `collect` (names.kl `Names.closed_fields`) and doc.kl `Set.closed` | fields are not private: any module may name them, and `pub` on one does nothing, as before the flag day (PF3, SELF_HOSTING_PLAN §161). For programs that can't be edited; not in `HELP_ENV`. The language server and `klc doc` follow it | frozen.py; a test's `// klc-env:` (suite.rs, expect.py, lspgold.py, sh6.py) |
| `KLK_LINT_SPOIL=NAME` | lint.kl `round_fixes` | `lint --fix`: each file's first fix of lint NAME gets a stray `@`, so it fails and the others must still go in | tests/lint (`// lint-env:`) |
| `KLK_LINT_PROBE=1` | lint.kl `round_fixes` | `lint --fix` also applies the editor's probe fixes (`single_match`'s and `question_mark`'s `match` form) | tests/lint |
| `KLK_LINT_PAUSE=1` | lint.kl | `lint --fix` waits for a line on stdin before it writes | expect.py (`lint --fix` never damages the file: KF21, §131) |
| `KLK_LINT_TIMES=1` | lint.kl | each root's analysis and rule times on stderr | by hand |
| `KLK_LSP_FAULT=SPEC,...` | lsp_log.kl `Faults`, `super_fault` | the language server's worker fails where each SPEC says (`analysis:N`, `request:METHOD[:N]`, `write:METHOD[:N]`, `stale`, `answered`, `probe`, `cancel-late`; lsp_log.kl's header) | lspgold.py, sh6.py |
| `KLK_LSP_NOCACHE=1` | lsp_server.kl `Server.new` | every analysis is dropped at every change (the server before R2) | gates.sh's `lspnocache` |
| `KLK_LSP_CACHECHECK=1` | lsp_server.kl `Server.new` | each publish and request is made twice, from the kept analyses and fresh, and a difference reported | sh6.py `props` (`cache`) |
| `KLK_LSP_STATS=1` | lsp_server.kl `Server.new` | a line on stderr for each publish's analysis given up (R5) | lspgold.py |
| `KLK_SELFCHECK_TRACE=1` | selfcheck.kl `install` | with `--self-check`, which checks ran | stages.py `selfcheck` |
| `KLK_PINNED` | pipeline.kl, dumpcmd.kl | nothing (as `--pinned`, kept for scripts) | old scripts |

The variables a user may set: `KLC_HOST` (main.kl, tools.kl, build.kl, doctest.kl), `KLC_CLANG`,
`KLC_KLAUSSCPU_CLANG`, `KLAUSSCPU_LLVM_BIN`, `KLC_AR` and `KLC_KLAUSSCPU_RUNTIME` (build.kl;
on a Mac `KLC_CLANG` defaults to PATH's clang, else /usr/bin/clang),
`KLC_KLAUSSCC` (testrun.kl; default target/release/klausscc of the klausscc checkout beside the kl checkout, else `klausscc` on PATH), `KLK_LIB` (modules.kl and its callers, as `--libdir`), `TMPDIR`
(the scratch directory for every `klc-` temporary directory, lib/process.kl `tmp_dir`: absolute paths only, else /tmp; also spill.kl's, as `--spill-dir`, and the language server's last fallback in lsp_base.kl `library_dir`), `PATH` (build.kl `llvm_bin`, on the board: the first directory with a `clang`), and for the language server `KLC_LSP_LOG` and `KLC_LSP_LOG_MAX`
(lsp_log.kl), `KLK_LSP_WATCHDOG` (super.kl) and `XDG_CACHE_HOME`/`HOME` (lsp_base.kl
`library_dir`). klc sets `KLC_TOOLS_PARENT` and `KLC_TOOLS_VERSION` for klc-tools (section 1)
and `KLC_TEST` for a test program (testrun.kl, klrt.c).

## 9. Cross-stage invariants

Each entry says what must stay true, where it is established, where it is relied on, and what a
violation looks like. The references name klk modules; the plans' wording is in KL_LANGUAGE_PLAN.md
(sections quoted).

1. **Every local keeps its own stack slot for the whole function.**
   Established: lower.kl (all `alloca`s are in the entry block, one per local, none reused, no
   `llvm.lifetime` markers). Relied on: the borrow check (graph.kl, loans.kl) accepts a view of a block's
   local that owns nothing after the block ends, since the storage is still there; a local that
   drops at the block's end is refused there. A later optimisation that shares or marks slots
   makes valid programs read dead storage. Guard: tests/run/vareview_core_b34d.kl checks that a later
   block's local does not reuse the slot. (KL_LANGUAGE_PLAN VA34.)

2. **A view-typed value with no tracked source carries the "untracked" loan, unless it is static.**
   Established: graph.kl `Bd.expr`: in an active function (`Bd.active_fn`, LT2x's T1-T4), a
   view-like value whose kind gave no source (`expr_kind`) gets `untracked()`'s loan, unless
   `static_view` says it is static (literals, function references, associated constants, layout
   constants, register reads) (LD587). Relied on: loans.kl and the escape checks, which read loans
   from the graph's events. A new expression form that yields a view needs a case in graph.kl
   `expr_kind`. Without one it is treated as untracked in an active function (conservative) and has
   no loan at all elsewhere (an unchecked view).

3. **A generic item's type argument is storable unless the checker admitted it; a box holds no view
   unless the checker admitted it.**
   Established: names.kl `type_arg_ok` (types.kl `storable_arg`: no `()`, `!` or view-like type),
   called on written type arguments (names.kl, traits.kl) and at calls and literals (check.kl).
   (The built-in `Option`, `Result` and tuples are not generic items: they may hold `()` or a view,
   and are then views themselves.) The checker's exceptions: a read-only plain view written as a
   type argument of a program's own generic struct or enum; the plain views a call, function value
   or generic literal may take (`admit_param`, `admit_own`, `admit_value`, recorded in
   `Program.admitted`: invariant 8); `()` for a result that only an `FnOnce` bound names, and view
   closures for `Fn`-bounded parameters (J's and V-a's obligations, checked after hook A by
   callonly.kl `check_obligations`). The box rule is checked at every instance by mono.kl
   `dyn_nodes`/`no_view_boxed`, on each `box` and owning `dyn` coercion: a view-like content (a
   static `str`, an LT-S element and the checker's `admitted.boxed_views` aside) is refused, as a
   user error in an instance of a program's template given a plain view, else as `klc bug: a box
   holds a view`. Alignment is not part of the rule: a non-generic `#[repr(align(N))]` struct may be
   a type argument (names.kl's note at the generic-`#[repr]` refusal), and the heap takes
   over-aligned types (tests/run/heap_aligned.kl). Relied on: the borrow check, which follows a view only through parameters, locals and temporaries, so a
   view stored in a box or behind a generic item's `T` would outlive its loan unchecked; instcheck.kl
   rechecks the admitted instances for that reason.

4. **No type parameter and no abstract instance reaches lower.kl; every function a lowered function
   refers to is lowered.** Established: mono.kl `instantiate` (instances from every non-generic
   function and every global's initialiser) and `reached` (the functions to lower: the closure over
   calls, function values and vtable slots from the non-generic free functions, the tests under
   `klc test`, `impl_fns` and the globals). Relied on: lower.kl, which lowers exactly `p.reached`
   and does not substitute. A type parameter that reaches it exits 70 ("a type parameter, an
   erased type or an error reached lowering"), and a call to an unlowered function is an undefined
   symbol that clang refuses. A new place that holds a function reference (a table, a vtable, a
   handler) must be followed by `reached`.

5. **Instances are made once, in a deterministic order, with unique symbol names.**
   Established: mono.kl: instances are memoised in `insts`, keyed by the template and its interned
   type-argument list; names come from `instance_symbol`/`inst_name` via types.kl `type_name`
   (`Form.Symbol`/`Form.Linkage`: built from structured parts, never parsed back, no spaces);
   `unique_symbols` then renames any group of reached functions that still collides. Relied on:
   lower.kl's symbol table, debuginfo (metadata numbers follow the order), the fixed point (IR byte
   equality) and tests/expect IR digests.

6. **An instance's view sources are its template's, unless it has an `Own` admission.**
   Established: hir.kl `sources_of`/`call_sources`. An `Own`-admitted instance's regions are
   computed per instance by instreg.kl `inst_regions` into `Program.inst_regions`
   (`fill_call_regions` before the graphs; mono.kl `check_instances` for the instances it checks);
   otherwise a signature routed by its lifetimes gives its regions' sources; otherwise, for a
   trait `impl` method, the trait declaration's, unless only the `impl` makes the result a view.
   Relied on, and these must agree: graph.kl at calls (`call_sources`, `raw_sources_of`),
   holders.kl (`own_run`), ownstage.kl (`held_classes`), and loans.kl `returned` (the one-input
   rule on a function's own return). instcheck.kl reaches them through holders.kl and graph.kl.

7. **Exit numbers, hoisted lends and call regions exist before any graph is built, and drop
   plans are applied to the tree before mono copies it.** Established: `ownstage.run_checked`'s
   order (`hoist_lends`, `number_exits`, `fill_call_regions`, then the graphs) and `drops.apply`
   (hook C). Relied on: graph.kl and drops.kl (exits by number), mono.kl (copies plans into
   instances). Reordering these calls still compiles: graphs built before `hoist_lends` or
   `fill_call_regions` give wrong borrow-check results (the builder reads the hoisted lends and
   `inst_regions`), and a plan applied after mono is missing from every instance (lowered as "no
   drop": a leak). Plans are applied only when the ownership stages found no error.

8. **The checker records the plain-view admissions it makes (`Program.admitted`); later stages
   only read them.** Established: check.kl at each admission, `pipeline.bridge` (the `exempt`
   calls, the closure records, `last_call_id`), and instcheck.kl `shapes` (fresh call ids above
   `last_call_id` for the admitted set's calls, invariant 35). Relied on: holders.kl, graph.kl,
   inplaceparams.kl, boxviews.kl, instreg.kl and mono.kl (`boxed_views`, `lt2u_admitted`). `pipeline.bridge`'s
   `admitting` fails closed: a call or function value with a plain-view or `()` type argument and
   no record is an internal error (`bridge sh5-admitted`, exit 70; section 2.4). A new admission rule in the checker
   needs its record, or the bridge refuses programs that used to build.

9. **Drop plans are interned: plans are equal exactly when their ids are.** Established: hir.kl
   `Hir.plan` (the `plans` arena and `plan_index`, keyed by `PlanNode`). Relied on: drops.kl
   `decide` (from `apply`), which groups each owner's points by exit and treats two plan ids as two
   plans; mono copies the ids unchanged. A plan built outside `Hir.plan` makes equal plans
   unequal: `decide` falls back to a whole drop with write-backs (different drop code and
   different IR).

10. **Ids are stable indexes; nothing is keyed by an address.** Established: the ast.kl, hir.kl
    and types.kl arenas only append; an id is never reused or renumbered. The AST's storage is
    released (per body by `ast.Exprs.release`, then whole after the checker, invariant 28), and its
    ids are meaningless after that. Relied on: every table in drops, mono, graph, loans, the ide
    index, and cover.kl's hash-consed pattern nodes (`tried` keys built from node ids). A few
    tables are keyed by a span instead (`admitted.boxed_views`, invariant 36). A pass that
    compacts or renumbers an arena breaks every table that holds an id from before.

11. **All files share one position space.** Established: diag.kl `Source.add` (each file's
    `base`, with one byte of gap after the file before it); modules.kl's `lex_file` lexes each file
    at its base, and `ModInfo.base` records it. Relied on: every `Span` in every stage, diag
    rendering (`Source.file_at`/`locate`), lsp locations. A node built for generated code must carry
    the span of a real source place: any offset renders, so a made-up span points at an unrelated
    file and line.

12. **Output is a function of the source and the command line, never of addresses, timing or the
    environment.** Established by every stage. Tables are keyed by ids and symbols (invariant 10),
    and Kl's `collections` tables iterate in insertion order (lib/collections.kl), so their order is
    a function of the operations (`remove` is a swap-remove: the last entry moves). Relied on: the
    fixed point (stage 2's IR equals stage 1's builder's byte for byte, then stage 3 equals stage 2),
    tests/expect digests, and reproducible diagnostics: `diag.render_all` prints them stably
    sorted by source offset, with ties in the order the passes reported them. A value derived from
    an address, the clock or the environment that feeds output is a bug even when every test
    passes today. (Under `-g`, debuginfo records the compilation directory.)

13. **The compiler never loads a tool module or a dump's printer, and klc-tools' command set
    equals `is_tool`.** Established: main.kl's `use` list and pipeline.kl's (no klfmt, doc*, lsp*,
    lint*, selfcheck, nor dumpcmd, dump, dumphir, dumpide, hirio: the printers are reached only
    through pipeline.kl's dump hooks, None in `klc`, P4) and `is_tool`, whose dumps are pipeline.kl
    `is_dump`, the rule tools.kl's dispatch (dumpcmd.kl `run`) uses too. Checked: gates.sh's
    build-info gate (`klc dump-ast --modules klk/main.kl` names none of the tools' modules, nor a
    printer; SELF_HOSTING_PLAN §101). Relied on: the memory
    ceiling (peak-ceiling.txt) and the board's capacity; a command added to tools.kl without
    `is_tool` is unreachable from `klc`, and one added to `is_tool` without tools.kl exits with the
    tools' usage. A dump `klc` kept would have no printer: pipeline.kl `no_printer`, an internal
    error (exit 70).

14. **Debug checks are hooks that are None in `klc`.** Established: selfcheck.kl `install`
    (klc-tools only, from tools.kl) sets `hir.SC_AT`, `mono.SC_MONO`, `graph.SC_GRAPH`,
    `loans.SC_LOANS` and `diag.SELF_CHECK`; `mono_recheck` sets `holders.SC_OWNING` while it runs.
    Relied on: the passes call a hook if it is set (`graph.SC_GRAPH` is also called from loans.kl).
    A few one-line checks sit in place under `if diag.SELF_CHECK` (false in `klc`): lower, loans,
    graph, mono, instcheck, ownstage, addrviews, check. A check of any size belongs behind a hook:
    inlined, it lands in `klc`'s IR and memory.

15. **The ide recorder only records.** Established: each reporting site is written `if g.rec.on {
    ide.use_(&g.rec, ...) }` (or another ide.kl reporter); graph.kl's hover notes are recorded under
    `graph.REC` into `graph.NOTES`. A report may compute, but may change only the index. Relied on:
    every checker path, which gives the same result with recording on or off (checked by `sh6.py
    onoff`). Each site passes a key literal `KIND/MODULE:FUNCTION#K` (the klk module, the Kl
    function the site is in, and K telling that function's sites of one KIND apart), which
    `dump-ide` and `--fixes` print; each key is at one place. klk/tools/sh6-sites.txt lists the keys
    and their places, generated from klk's sources by `sh6.py sites`, which fails on a key at two
    places or not at its place (a site moved to another function, or a new site given another's
    key): give it its function's next free K.

16. **`libtext.kl` is exactly the library: modules.kl's `LIBRARY_NAMES`, prelude.kl, slice.kl and
    runtime/klrt.c.** Established: klk/tools/libpin.py (generated; `--check` fails if it is stale
    or if a lib/*.kl is not embedded). Relied on: modules.kl (reads the library only from it),
    `klc-tools`'s `KLC_TOOLS_VERSION` check (with the build ID when `klc` has one, D2), bootstrap/build.sh and fixedpoint.sh (both refuse a
    stale libtext.kl), tests/ir.sums (library code is in every program's IR). Edit lib/ (a new file
    also needs its name in `LIBRARY_NAMES`) and regenerate; then expect klk's own IR and
    tests/ir.sums to change. The seed needs no change.

17. **C parameter lists are built once and consumed in order.** Established: lower.kl `c_sig`
    (cabi.rs's classification, ported into lower.kl) and `c_decl_parts`: an `sret` pointer first
    when the result is indirect, then one entry per scalar or indirect parameter and one per direct
    part. Relied on: `c_declare`, `c_call` and `export_wrapper`, which take their IR parameter
    lists from it in order. cheader.kl writes the C prototypes separately, from cabi.kl's type
    rules; they agree with the IR only through the C ABI, so a change to the classification must be
    checked against both.

18. **Deep recursion has stack for it, or does not recurse.** Established: stacklimit.kl. `run`
    puts klk on a thread of its own with up to a 256 MB stack (klc's size). Only if no thread can be
    had does klk stay on the main thread and `raise` its soft limit to min(hard, 128 MB),
    `restore`d (pipeline.kl) before clang and the programs under test run. `height_for` sizes the
    parser's height limit (`parser.set_height`, from main.kl and tools.kl) to the stack klk got, so a
    too-deep expression is refused at parse time, and every later recursive stage (checker, graph
    builder, lower's match recursion) is bounded by it; tested by klk/tools/stage-edge/deep*.kl and
    chain*.kl. Walks that are not bounded that way (mono's instance copy, for one) use an explicit
    stack instead, because a chain of 16,384 nodes is legal. A new recursive stage must do one or
    the other, or a long chain overflows the stack before a diagnostic.

19. **The formatter leaves klk's sources unchanged.** Established: klfmt.kl (idempotent, comments
    kept byte for byte). Relied on: `klc fmt --check klk/*.kl`, expect.py's fmt-repo records. Any edit to
    a .kl file, including a comment, must be formatted before it is committed.

20. **Character tables match the toolchain whose text they reproduce.** Established: debugesc.kl
    (generated by klk/tools/esc_ranges.rs) and unicode.kl (generated, header included, by
    klk/tools/unicode_tables.rs), both from the char tables of the rustc that built the Rust
    compiler (the generators need only rustc). Relied on: debugesc by textfmt.kl's `{:?}`-style escaping (match-witness diagnostics,
    the dumps); unicode by the language server (lsp_*.kl, super.kl: trimming, white space,
    lower-casing). klfmt.kl does not use it. Regenerate both when the toolchain changes, and check
    unicode.kl with klk/tools/unicode_check.sh.

21. **Type equality is id equality.**
    Established: types.kl `Tys.node`, the hash-consing table. `Tys.mk` and the helpers (`ptr`,
    `slice`, `cons`, `list`, ...) all go through it, and nothing else pushes to `nodes`. Relied on:
    every stage that compares types, memoises on one, or keys a table by one (checker, mono instance
    keys, lowering's layout caches). A type built another way makes two equal types unequal and
    mono makes two instances of one function.

22. **The order of the trait steps in `collect` is fixed.**
    Established: collect.kl `collect` (for example the language-item traits before the bound
    instances, `dispatch` after the `impl` heads). Relied on: traits.kl's steps, each of which reads
    tables the one before it filled. Moving a step compiles and fails on the first program that
    uses the table it needs.

23. **A dyn vtable's slot order is `dynobj.slots`.**
    Established: dynobj.kl. Relied on: check.kl (a call through a `dyn` records its slot index),
    mono.kl (fills each vtable's slots by index), lower.kl (lays the table out and indexes it) and
    contexts.kl. All must take the order from `slots`, which must depend on the `dyn` type alone.

24. **The contextual words keep fixed symbol ids.**
    Established: symtab.kl `Syms.new` interns `WORDS` first, in order, so each word has the id of
    its `W_*` constant; every `Syms` must come from `Syms.new`. Relied on: parser.kl (and check.kl,
    mono.kl, klfmt.kl), which compare an identifier's symbol id with `W_*` (`pub`, `impl`, `self`,
    `Some`, `iter`, ...). The reserved keywords (`fn`, `let`, `if`, ...) are not symbols: lexer.kl
    `keyword` makes them `Tok` variants. A word inserted in the middle of `WORDS` without
    renumbering makes every later `W_*` name another word; `words_have_their_ids` checks only three
    ids and the count.

25. **Blanked library regions keep their byte offsets and line ends.**
    Established: libregions.kl `blank`. Relied on: every span and diagnostic after the loader, since the
    library's text is one source among the program's files (modules.kl replaces a file's text in
    place after later files already have their bases).

26. **hoist.kl rewrites in place: a node it moves goes to a new id, and its old id holds what
    replaced it.** Established: hoist.kl `rewrite`. The moved value's kind is copied to a fresh id;
    the old id becomes the `lent$` local, and the leaf becomes the new block. Relied on: hoist's own
    id-keyed sets made before a rewrite (`inner`, `skip`, `reads`, `let_values`), which then answer
    for the replacement, as klc's address-keyed sets do. Exit numbers, call regions and graphs are
    made after `hoist_lends` and see only the rewritten tree; `Program.admitted` is keyed by call
    id, which the moved node's kind keeps. A pass that moved a node without leaving its replacement
    at the old id would detach every id taken earlier. (mono.kl does not move nodes: it copies a
    template's tree to new ids for an instance and rewrites nodes of the copy in place.)

27. **A non-literal array length is worked out by a checker, never by names.**
    Established: during collect, names.kl `array_len` calls `g.len_hook`, which the caller of
    `collect.collect` sets to `check.len_hook` (pipeline.kl, main.kl, doc.kl, genboard.kl). That
    hook runs a checker of its own and leaves its typed tree and constants in `check.PRE` for the
    next `new_ck`. The hook's checker clears `g.len_hook` while it runs, and `check.check` as it
    starts; from then on a checker fills `len_given` itself before it resolves a type (`give_lens`;
    the hook's own checker too, for a length met inside the one it is working out, as klc's
    `array_len` nests a FnChecker), and a bound's lengths as names reaches them
    (`resolve_bound_ck`, names' `len_ask`); the index records and diagnostics made working a
    length out are kept aside (`len_recs`, ide.kl `rec_cut`; `len_diags`) and put back when names
    reads it (`rec_put`; into the `Diags` names is given then), where klc's nested FnChecker makes
    them. Relied on: names.kl `array_len` (reads `len_given`,
    then the hook; a length neither gives is a klk bug: `internal error in klc: names array-len`,
    exit 70) and the checker proper, which takes `PRE`. A process that collects a
    second program must call `check.clear_pre` first (`klc doc`, `build_text`, `ide_begin`).

28. **The AST is freed once the checker is done; later stages hold no AST ids.**
    Established: pipeline.kl `front` (phase "ast", once `check.check` has checked every body);
    a body's expressions go even earlier, as the checker finishes each function (ast.kl
    `Exprs.release`). Relied on: every pass from `checked_parts` on (an index into the freed arena
    panics). A pass that needs syntax must take what it needs first.

29. **The walks of views run before the ownership stages.**
    Established: pipeline.kl `stages` (called by `drive`) runs `inplaceparams.r9_walk` (when `p.admitted.closures` is not
    empty) and `addrviews.walk` (when `p.f8`) after the bridge and before `ownstage.run_checked`. Relied on: holders.kl (`holder_info` reads `f8_locals` and `Program.f8_fn`,
    which reads `f8_fns`), ownstage.kl (`Program.f8_enter` around each function's analysis), and
    through them the graph builder. r9_walk fills nothing: its errors make `run_checked` skip the
    borrow check. Without addrviews the graphs are wrong rather than missing.

30. **The whole-program checks' verdicts travel in `Program.verdicts` and `Program.view_verdicts`.**
    Established: pipeline.kl `checked_parts` (callonly, viewparams, obligations) computes them
    (called by `front`, and by doc.kl, which checks its program itself and gives it to `drive` as
    `Plan.begun`), and `stages` (called by `drive`) copies them into the `Program` after the bridge: the one place every
    command's passes run (P6, SELF_HOSTING_PLAN §128). Relied on: mono.kl (`is_call_only`,
    `is_result_only`, the view verdicts, `mixed_in`) reads them for instances. A command that ran
    the passes its own way would have to copy them too: add a `Plan` field instead.

31. **The worker's control lines and the supervisor's parser change together.**
    Established: lsp.kl's worker loop (`B`, `M`, `P`, `p`, `X`, and `S` from
    `lsp_server.Server.state_line`), lsp_server.kl `Server.tell` (`A`, `R`, `a`) and `Server.mark`
    (`Klk-Mark` frames on fd 1), and lsp_log.kl `probe_start`/`probe_end` (`Q N`, `q`). Relied on:
    super.kl, which parses them to decide what a death interrupted. Probe numbers (`Q N`) are per
    request (lsp.kl resets them).

32. **An analysis for the language server captures what bodies would hide.**
    Established: `lsp_server.Server.new` sets `pipeline.LSP_FRONT_HOOK` to `lsp_symbols.outline`,
    which `front_rec` calls after merge and before collect. `outline` calls `lsp_base.capture`,
    which keeps in `FRONT` the module, the modules and names, a copy of the tree without its
    expression arena, and the loop labels found by walking the main document's bodies then;
    `outline` puts the outline in `lsp_base.SYMBOLS`. `lsp_base.analyze` takes both. Relied on:
    every request that reads `a.m`, `a.mm`, `a.tree`, `a.sy` or `a.labels` (lsp_lifetimes.kl,
    lsp_rename.kl); none may read a body's expressions from `a.tree`. Without `Server.new`, `FRONT`
    stays None and those fields are empty. A type id is valid only with the type table of the
    analysis that made it (probe analyses have their own).

33. *(Deleted at P7, SELF_HOSTING_PLAN §99: the compiler's `trim` helpers moved from markdown.kl
    to trimtext.kl, which uses nothing, so markdown.kl is the tools' alone. The number is kept so
    that the invariants after it keep theirs.)*

34. **Module-level `var`s are per process, not per compilation.** Several carry state from one
    compilation to the next in the same process: `check.PRE`, `libregions.ALL`, `graph.GQUIET`,
    `graph.REC`/`NOTES`, `modules.READ_HOOK`, `modules.BOARD_GIVEN`/`BOARD_TEXT`,
    `pipeline.LSP_FRONT_HOOK`, `pipeline.LINT_HOOK`/`LINT_FRONT_HOOK`, `lint_rules.FOUND`/`TIME_MS`,
    `lint_scope.SCOPES`, `lint.WARNED`
    (on purpose: a `.kllint` warning is printed once per `klc lint`),
    `lsp_base.FRONT`/`SYMBOLS`/`OPEN`, `lsp_log.PROBES`. Established:
    whoever runs several compilations resets or
    restores them: `ide_begin`/`ide_end` (`libregions.ALL`, `graph.GQUIET`, `REC`, `NOTES`,
    `check.clear_pre`; pipeline.kl `drive` with `Plan.ide`, which also leaves `graph.GQUIET` as it
    found it in every run), `check.clear_pre` in `build_text` and doc.kl, doc.kl saving and restoring
    `libregions.ALL`, lsp_base `analyze` setting `OPEN` and `READ_HOOK` around the analysis and taking
    `FRONT`/`SYMBOLS`, genboard clearing `BOARD_*`, lsp.kl resetting the probe count per request, lint.kl
    `analyze` setting `LINT_HOOK` and `LINT_FRONT_HOOK` and clearing `FOUND` and `SCOPES` around each
    analysis, and taking them.
    Relied on: the language server,
    `klc doc`, `test --doc`. A new global left set leaks into the next analysis.

35. **Every call node has a call id, from one program-wide counter.** Established: check.kl
    `call_id` (`Names.call_ids`, from 1; 0 is none), at each call the checker builds; the bridge
    stores the last as `Program.last_call_id`; instcheck.kl `shapes` gives the admitted set's calls
    fresh ids above it and moves `last_call_id` up. Instances made by mono keep their template's
    call ids, so an id names a call of the template, shared by its copies. Relied on: the
    `admitted` records keyed by call id (`calls`, `own`, `exempt`, `w_calls`) and the bridge's
    `admitting`. A pass that makes a call node that needs a record must give it a fresh id above
    `last_call_id`, and move `last_call_id`.

36. **Span-keyed records need unique, preserved spans.** `admitted.boxed_views` is keyed by a span
    `(lo, hi)`. Established: check.kl, which records the span of the operand of each boxed view it
    admits (a `box dyn` coercion's). Relied on: mono.kl `dyn_nodes`, graph.kl `active_fn` and boxviews.kl `active_basic`.
    Hoist and mono's copies must keep each such expression's span, and two such expressions must not
    share one, or an admission is lost or given to another expression.

37. **Lints only read.** Established: pipeline.kl `drive` calls `LINT_HOOK` with `Plan.lint` (the
    analysis', `analyze_text_m`; None in
    `klc`, as invariant 14's hooks are; lint.kl sets it in klc-tools around each analysis) at hook B, after the
    walks of views and before `ownstage.run_checked` consumes the program, with the program, the
    index and the sources as `*const` views; lint_rules.kl writes only its own `FOUND`. Relied
    on: `klc lint`'s diagnostics being `klc check`'s plus the lints (a rule that changed the
    program would change what the ownership stages and mono see), and `build`, `run`, `test` and
    `check` being unchanged by L1a. A rule reads the program's own files only (`texts_lib` marks
    the library's), skips functions the compiler made (a `$` in the name: `test$NAME`), and reads
    the source text where the typed tree hides the syntax (an `if let` is a `match`, `while let`
    a `loop`, a `?` a `match`). The lint attributes' scopes come the same way: `LINT_FRONT_HOOK`
    (lint_scope.kl `front`) reads the merged module's `attributed` list, read-only, before the
    checker (L1b). `klc` changes only in what it accepts: the lint attributes on items, methods,
    `impl`s and traits, checked against lintnames.kl (no IR changes).

38. **The registry of lint names is append-only, one table, and a leaf.** Established:
    klk/lintnames.kl (no `use`; LINTREG, SELF_HOSTING_PLAN §141: the only list of lints, each
    row its named constant's, which every other module uses, never a bare number),
    tests/lint/registry.txt and expect.py's `lint-cli --names` record (the stored lines must stay
    the registry's first lines, in order), lintnames.kl's `test fn table_rows` (each row is its
    constant's) and lint.kl's `registry_files` (registry.txt and the guide's tables of lints say
    what the table says). Relied on: a program that names a lint in `#[allow(NAME)]` keeps
    building with every later klc (`klc build` refuses an unknown name), and `klc` loads no
    tool's module through it (invariant 13). A lint that goes stays as retired; a rename keeps
    the old name as an alias (the table has no column for either yet: "Adding a lint", section
    10). The numbers are internal (`Diag.lint`, `Found.lint`, the levels): every output names the
    lint. Cost: klc carries the table with its one-line summaries (about 2 KB), which only
    klc-tools reads (`--list`, the editor's completion).
39. **klk, lib/, examples, tests/libtests and the guide's programs are lint-clean.**
    Established: L5 (SELF_HOSTING_PLAN §111), lib/ by L8 (§122, `klc lint --lib`, with no
    allowance): klk/.kllint and docs/guide/.kllint list the only allowances, and
    klk/tools/lint-repo.sh (gates.sh's `lintrepo`) runs `klc lint -D warnings` over them. Relied
    on: a new warning there is a regression the gate names, so a change fixes it (`klc lint
    --fix`; for lib/ by hand, then klc rebuilt) or argues for an allowance in a `.kllint`, never in
    an attribute in klk (§7). tests/run, tests/fail and tests/hw are outside it (odd on purpose;
    the `lint` records cover them).
40. **Every place that resolves a field's written name asks `Ck.field_visible`.** Established: PF1
    (SELF_HOSTING_PLAN §148): check_places.kl `field_access`, check_exprs.kl `struct_lit` (through
    `closed_lit`, but for a union), check_patterns.kl `struct_pattern` and check_ops.kl `layout`
    (`offset_of`), the four that record a `Def.Field`; check_methods.kl `path_call_on` and traits.kl
    `impl_clashes` ask so that a hidden field doesn't hide a method (nor does a private one that
    can't be called, `Tys.called`: SELF_HOSTING_PLAN §165; `field_called_too` refuses the call of a
    type's own method that would call the field as well). Relied on: nothing after the
    checker, which works on field numbers; a missed place lets a program name a private field, and
    nothing worse. A new form that names a field needs the call, and a case in
    tests/fail/private_fields. The tools ask the same rule, `names.field_open_in` (PF2, §155):
    lsp_common.kl `field_seen` for a position in the editor (completion, rename, the fixes);
    `klc doc` goes by the declaration's `pub` alone.

## 10. Where to start

### Adding a language feature

1. Write the example first: a program in tests/run (output in its `// out:` comments), and one in
   tests/fail if the feature has a refusal (the expected message in `// error:` style comments, as the
   neighbouring files do).
2. Syntax: ast.kl (a node kind), lexer.kl if there is a token, parser.kl, then dump.kl so
   `dump-ast` prints it, and klfmt.kl so `fmt` keeps it (add it to tests/fmt).
3. Names: merge.kl if it has a name that must be resolved, collect.kl / names.kl if it declares
   something, types.kl if it is a new type form.
4. Check: check.kl and its parts (find the nearest existing form with `grep -n 'ExprKind.Foo' klk/check*.kl`), hir.kl for its typed
   form, cover.kl if it is a pattern. Decide its ownership behaviour: what it moves, what it borrows,
   whether it makes views (graph.kl cases and invariant 2, holders.kl, hir.kl `sources_of`).
5. Mono and lower: mono.kl if it contains types or calls (invariants 4 and 5); lower.kl for the IR;
   debuginfo.kl for `-g`.
6. Tools: doc generation (doc.kl, dochtml.kl) and the language server (ide.kl hooks, lsp_hover,
   lsp_complete, lsp_tokens) if the feature is visible there.
7. Library: if it needs new library text, edit lib/, then run `klk/tools/libpin.py`.
8. Gates: `expect.py` (read each difference, `--against K0` for the digested ones, then
   `--update KEY...` only for the records you meant to change; SELF_HOSTING_PLAN §81.7),
   `fixedpoint.sh --quick --dumps`, `klc fmt --check klk/*.kl`, `klc test klk/main.kl`.

### Adding a lint

1. The registry, klk/lintnames.kl (LINTREG, SELF_HOSTING_PLAN §141): a constant at the end of the
   list (the next number), `COUNT` one more, and its row at the end of `TABLE`: name, group,
   default level, `own` (true for a warning the checker makes), `fix` (true if `--fix` applies a
   fix) and a one-line summary (`klc: ` first for one of klc's own). Never insert or reorder: the
   order is `--names`'s, append-only (invariant 38).
2. Its `--explain` text: a row at the end of lint.kl's `EXPLAIN` (what it flags, why, an example).
3. The rule: in lint_rules.kl, add the constant to its `use lintnames.{...}` and push `Found`s
   with it (a fix's edits in the `Diag`, `auto` when `--fix` may apply it). One of klc's own
   warnings instead: `Diag.lint_warning(lintnames.NAME, ...)` where the checker finds it.
   Optional hooks, by lint, where the new one needs them: lsp_base.kl `unnecessary` if the editor
   should grey out its code (an unused or unreachable thing); lint.kl's editor-only fix probes
   (`editor_end`'s `probes`, `round_fixes`' `probe`: `single_match`, `question_mark`) if its fix
   is offered by the editor but not applied by `--fix`; lint.kl `dropped`, whose special case
   (`needless_var_self`) judges a fix that can make another of the lint's diagnostics appear.
4. The records: its line at the end of tests/lint/registry.txt (as `klc lint --names` prints
   it), its row in the guide's table (docs/guide/22-editing-and-debugging.md: the rules' or klc's
   own warnings'), a tests/lint program with its `// lint:` marks (and `// lint-run` if it has a
   fix). `klc test klk/tools.kl` (`registry_files`) fails until registry.txt and the guide agree
   with the table; expect.py then shows the new records (`lint-cli --list`, `--names`, its
   `--explain`, its tests/lint files) for `--update`.
5. klk and the repository stay lint-clean (invariant 39): `klc lint -D warnings klk/main.kl
   klk/tools.kl` and lint-repo.sh; a lint that fires there is fixed or argued for in a `.kllint`.

Retiring or renaming a lint (invariant 38: a retired one is accepted and never reported, a
rename keeps the old name as an alias) needs a column the table does not have yet: today a
retired row would still show in `--list` and need its `EXPLAIN` and guide rows, and an alias
would be a second lint with a level of its own. Design it with the first one.

### Fixing a checker bug

1. Reduce to a program of a few lines. Put it in tests/fail (a wrong refusal or a missing one) or
   tests/run (a wrong result).
2. Find the stage that decides: run `klc check` for the diagnostic; `klc build FILE.kl --dump-at B`
   (or C, D) prints the program at that hook, to see whether the checker's output is wrong; `klc --self-check build`
   (through klc-tools) prints `self-check: WHAT` if an invariant is broken. The message text is
   grepped in klk/check*.kl; the code just above it is the rule.
3. Fix it there, not in a later stage that compensates.
4. Check the cross-stage invariants of section 9 that mention the module you touched.
5. Add the program to the corpus, then `expect.py --update KEY...` for exactly the new records
   (or `--update-all --match FILE`), and
   run `expect.py` again with the compiler built from the change.

### Finding things

- A diagnostic's text: `grep -n 'part of the message' klk/*.kl` (check.kl and its parts for most; names for items;
  cover.kl for matches; loans.kl and moves.kl for borrow errors; drops.kl for moves).
- Where an expression kind is handled: `grep -n 'ExprKind.Name'` over check*.kl, graph.kl, mono.kl,
  lower.kl, dump.kl, hirio.kl, holders.kl; every one is a stage that needs a case.
- Which stage a message came from: `klc check --diag-keys` lists each diagnostic, then a `key`
  line naming the pass that made it.
