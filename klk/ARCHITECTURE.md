# klk architecture

klk is the Kl compiler written in Kl. It builds, checks, runs and tests Kl programs, and a second
program built from the same sources, `klc-tools`, holds the formatter, the documentation
generator, the language server and the compiler's own debug checks. This note says how the
pieces fit, what each stage promises the next one, and where to start when you change something.
It is written for someone who has never seen the Rust compiler klk was ported from, and doesn't
need it.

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
| `klc` | klk/main.kl | `build`, `run`, `test`, `check`, hidden dumps (`dump-ast`, `dump-hir`, `dump-ide`, `stage`), the usage | `klc build klk/main.kl` |
| `klc-tools` | klk/tools.kl | `fmt`, `doc`, `test --doc`, `gen-board`, `lsp`, and any command given `--self-check` | `klc build klk/tools.kl` |

The split exists to keep the compiler small. `klc` is what runs on the board (the memory ceiling of
the self build is a ratchet in klk/tools/peak-ceiling.txt), so it never loads the tools' modules.
The tools program shares the front end and the checker with the compiler by `use`, not by copying:
klk/pipeline.kl is the one place where the compiler's commands are made of passes, and
klc-tools calls the same functions.

`klc` finds `klc-tools` beside its own executable and hands it any command in the tools' set
(main.kl `is_tool` decides; `run_tools` runs the child with the arguments as given, sets
`KLC_TOOLS_PARENT` to its own pid so the child dies with it, and `KLC_TOOLS_VERSION` to
`libtext.VERSION`; a `klc-tools` built with another embedded library refuses to run). A child killed
by a signal kills `klc` with the same signal, so a caller sees one program.

What lives where:

- Compiler only (klk/main.kl and what it `use`s): lexer, parser, modules, merge, collect, names,
  check and its helpers, the ownership stages, mono, instcheck, lower, debuginfo, build, cheader,
  testrun, pipeline, the hidden dumps.
- Tools only (klk/tools.kl): klfmt (the formatter), unicode (character tables for it), doc, docb,
  dochtml, dochtml_data, docfs, docmain, doctest (`klc doc`, `klc test --doc`), genboard
  (`gen-board`), lsp and the lsp_* family, super (the language server's supervisor), json,
  selfcheck (the debug checks).
- Shared by both: markdown (a leaf the compiler loads for doc-comment trimming, and `doc` renders with), diag, symtab, ast, lexer, parser, modules, merge, jlib, libtext, stacklimit, and
  everything the checker needs when the language server or `doc` analyses a program.

Hidden commands (`dump-ast`, `dump-hir`, `dump-ide`, `stage`, the `hirio` readers, `cfgdump`) were
built as comparison tooling against the Rust compiler. They are scheduled to move out of the
compiler once the stored expected results (section 8) are the only test hook; until then they are
part of main.kl.

## 2. The pipeline, from source to executable

The real order is in klk/pipeline.kl: `front_rec` (everything up to and including the checker
and the walks that follow it), `check_file` (`klc check`), and `compile_link` (`klc build`,
`run`, `test`). Each stage below is one module family.

```
source text
  |  lexer.kl            tokens
  |  parser.kl           ast.kl: arenas of nodes, one Ast for every module of the program
  |  modules.kl          finds the files a program `use`s; the embedded library (libtext.kl)
  |  merge.kl            one tree; every item named by a key; qualified names resolved
  |  collect.kl, names.kl, device.kl, attrs.kl, cabi.kl, cdata.kl, traits.kl, types.kl
  |                      names: structs, enums, functions, traits, impls, devices, types (interned)
  |  check.kl            each function body checked: hir.kl (typed tree), diagnostics
  |    cover.kl            exhaustiveness and unreachable arms of `match`
  |    expand.kl           the expansive generic-cycle test
  |    contexts.kl         rules for interrupt and `every` handlers
  |    callonly.kl, viewparams.kl, lt2x.kl, recviews.kl, regcheck.kl, regions.kl
  |                      checks on closures, view parameters and region labels, after all bodies
  v  hook A: all bodies checked
  |  pipeline.bridge      the checker's state becomes a `hir.Program`
  v  hook B
  |  r9walk.kl, f8walk.kl whole-program walks of views (see section 4)
  |  ownstage.run_checked hoist, exit numbers, call regions, then per function:
  |                        holders (owners), graph.kl (control-flow graph), drops.kl (moves and
  |                        drop plans), moves.kl, loans.kl (the borrow check)
  v  hook C: drop plans applied to the tree
  |  mono.kl + instcheck.kl  instances of generic functions; each instance rechecked
  v  hook D
  |  lower.kl            LLVM IR text (debuginfo.kl for `-g`, cabi/cheader for C interop)
  |  build.kl            clang and ld.lld, the runtime (klrt.c, embedded), `--lib` archive
  v  executable / library / .ll
```

Hooks A to D are the points where the hidden `--dump-at` form and the stage runner can stop and
print the program. They are not extension points: there is nothing to register.

### 2.1 Front end

lexer.kl turns bytes into tokens; parser.kl builds an `Ast` (ast.kl). The AST has no pointers. Every
`Expr`, `Stmt`, `Pattern`, `TypeExpr` and `Block` is an element of an arena named by its index (an
`i64`), lists are runs of ids in a shared pool, and names and literal bytes are symbols
(symtab.kl). A node copies as a value, and one `Ast` holds every module of the program, with all
files sharing one position space so that a `Span` (diag.kl) alone names a place in any file.

modules.kl loads the program's files (`use NAME;` finds NAME.kl beside the importing file, else
the library) and the library. The library text is embedded in the executable (libtext.kl): no
library is read from the disk, so a `klc` is one self-contained file. merge.kl joins the modules
into a single tree: each item gets a key (`f`, `m.f`, a method `Type::f`, an `impl`'s `impl#N::f`),
`use m.{a}` lists become imports, and every qualified name is checked and replaced by its key.

### 2.2 Names

collect.kl and names.kl resolve everything that is not a function body: struct and enum
definitions and layouts, function and method signatures, constants and globals, traits and
`impl`s with their bound instances, `dyn` dispatch tables (dynobj.kl), devices and registers
(device.kl), attributes (attrs.kl), and the C view of types (cabi.kl, cdata.kl). Types are interned
in `Tys` (types.kl): a type is an id, equal ids are equal types, and lists of types are interned
cons cells. The result is `names.Names`, which the checker owns for the rest of the compilation.

### 2.3 Check

check.kl is the large one (about 30,000 lines). `check.check` walks every function, constant and
global initialiser with a checker `Ck` that owns the `Names`, the diagnostics and the arenas of the
typed tree (`hir.Hir`), and a per-function state `Fs`. It produces the typed tree: every
expression has a type, every method call is resolved to a function or a trait method, every
binding has a mode, coercions are explicit. Generic bodies are checked once, against their bounds.
Helper modules called from check.kl: cover.kl (the match usefulness algorithm, over hash-consed
pattern nodes), expand.kl (a cycle of generic calls whose type arguments grow is refused),
contexts.kl (what code in an interrupt or `every` handler may do), instreg.kl (call regions for
instances).

After every body is checked, whole-program checks that need all bodies run: callonly.kl (which
type parameters are only called or only returned, from the templates, by a fixpoint over calls),
viewparams.kl (view parameters and closures), lt2x.kl, recviews.kl (recursive view types) and
regcheck.kl.

### 2.4 Bridge

`pipeline.bridge` takes the checker's finished state and builds the `hir.Program` that all later
stages read. It also decides whether the program can go on: a diagnostic of error severity ends the
compilation here with the diagnostics rendered (diag.kl), before any ownership stage runs. The
`Program` carries `admitted`, the list of calls the checker let pass with a plain view where the
ownership stages would otherwise refuse (section 9, invariant 8).

(The checker used to leave a function "pending" when a part of it was not yet ported, and every
later stage had a matching pending path with a `--trust` mode. Nothing pends any more. That
machinery is being removed on branch sh6s3; if you meet `pend`, `pending` or `trust` in a module,
it is dead.)

## 3. The data that flows between stages

- `ast.Ast` (ast.kl): the syntax tree; arenas; symbols for names. Written by parser.kl and rewritten
  in place by merge.kl.
- `diag.Source`, `Span`, `Diags` (diag.kl): all source texts share one offset space; every stage
  appends `Diag`s; `render_all` formats them with file, line, column and a caret. `Diag.fixes` carries
  quick fixes for the language server (never rendered).
- `types.Tys` (types.kl): the interned type table. Everything that mentions a type holds an id.
- `names.Names` (names.kl): items, signatures, traits, impls, the module table, the ide index
  `rec`.
- `hir.Hir` / `hir.Program` (hir.kl): the typed tree in arenas (expression, statement, pattern,
  arm ids), functions (`Func`), verdicts of the whole-program checks, the admitted calls, and
  interned drop plans. hirio.kl reads and writes a textual form of it (the stage runner and the
  dumps use it).
- `graph.Bd` (graph.kl): per-function control-flow graph with events (moves, uses, borrows) that
  drops.kl, moves.kl and loans.kl each read.
- `mono.MonoOut` (mono.kl): the program with all instances made, and the list in the order they
  are lowered.

Arena discipline matters everywhere: ids are stable, nothing is keyed by an address, and tables
are keyed by id or symbol. That is what lets the same input produce the same bytes (invariant 12).

## 4. The ownership and borrow stages

Kl has owners (values that drop), views (second-class references), and a borrow check that is
decided per function from a control-flow graph. The stages, in order, after the bridge:

1. `r9walk.kl` and `f8walk.kl`: two whole-program walks that find views the later passes cannot
   follow flow-insensitively (a view of a view result at a particular parameter position, and views
   restricted to the direct-call path). A walk's error skips the borrow check and nothing else.
2. `ownstage.run_checked` (ownstage.kl) in this fixed order:
   `hoist.hoist_lends`, `drops.number_exits`, `instreg.fill_call_regions`; then for each function
   `holders.own_run` (which owners hold what), the graph builder `graph.Bd.build`, and
   `drops.analyse` (moves and the parts surely not held, over the graph in reverse post-order) and
   `drops.decide` (each owner's drop plan by exit). The whole program's flow facts (which functions
   flow views, `xpart`, `flowing`) are computed by a fixpoint over the calls between functions, with
   moves.kl `s_insert`/`s_has` for the sets, so function order in the loop is part of the result.
3. `moves.moves_run` (use after move, escape warnings, overwrites) and the borrow check proper in
   loans.kl (`Loans`), reading the same graphs.
4. `drops.apply` writes the decided plans into the typed tree (hook C).
5. After mono, `instcheck` rechecks every instance as if written by hand, and contexts.kl's
   post-mono rules (what a handler drops) run.

holders.kl is the ownership analysis of one function's values (what an owner holds, which
parameters a result may view). loans.kl is the loan state over the graph and the checks that
refuse (a loan outliving its owner, a write while loaned, a view escaping).

## 5. Monomorphization and lowering

mono.kl makes one instance per `(function, type arguments)`, once, in a deterministic order, from
the main function and everything it reaches (and the tests' functions under `klc test`). It
substitutes types in a copy of the template's typed tree, copies the drop plans, builds vtables for
`dyn`, and names each instance with `type_name` from structured parts. instcheck.kl rechecks each
instance against the ownership rules as concrete code, using the template's view sources.

lower.kl writes LLVM IR as text, function by function (a spill file keeps memory down, spill.kl).
Conventions: all `alloca`s in the entry block, scalars as SSA values, aggregates by address and
`llvm.memcpy`, Kl functions `internal` and named `kl.NAME`, an aggregate argument a pointer to the
caller's copy, an aggregate result through a hidden first pointer, integer arithmetic wrapping
(or checked, under `--checked`). debuginfo.kl numbers metadata nodes for `-g`. cabi.kl classifies
C-crossing types, lower.kl's `c_decl_parts` turns that into IR parameter lists for `extern fn` calls
and `export fn` wrappers, and cheader.kl writes the C header for `--lib`.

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
  analyses, the diagnostics published after each batch of messages. It reports what it is doing to
  the supervisor on a control descriptor (fd 3): `B` ready for a batch, `M` a message starts, `A "URI"`
  an analysis starts, `S {...}` the state (dirty, analysed and failed documents), `P` a publish
  starts, `X` exit. The full protocol is the header of super.kl.
- When the worker dies, the supervisor reads the last state to know what it was doing: in a request
  it answers with the server's error, in an analysis it poisons that document (its analysis is the
  failed one) and gives the request again, in a publish it gives the batch's end again without
  repeating notifications. Then it starts a worker with `--again`, gives it the log (`replay`, silent)
  and a `restore` (the dirty flags and made analyses of the last `S`). Too many deaths in a minute
  end the server.
- An analysis is `pipeline.analyze_text` (front end, checker, ownership stages with the ide recorder
  on); ide.kl is the index the checker fills while it runs (definitions, types, scopes, hover
  lines). Request families are in lsp_hover, lsp_nav, lsp_complete (+ lsp_complete_traits),
  lsp_symbols, lsp_tokens, lsp_sig, lsp_rename, lsp_fix and lsp_qfix, with shared helpers in lsp_base,
  lsp_common, lsp_iter, lsp_lifetimes, lsp_traits, and lsp_log (session logs and the fault injection
  `KLK_LSP_FAULT` used by the tests).
- `klc-tools lsp --replay FILE` runs a session log through the server in one process.

## 7. Bootstrap, the embedded library, and how klk builds itself

- libtext.kl is generated by klk/tools/libpin.py from lib/*.kl and runtime/klrt.c. It carries each
  text, its digest and size, and one `VERSION` digest. Never edit it. `libpin.py --check` fails
  if it is stale; fixedpoint.sh runs that first.
- bootstrap/ holds the seed: klc-seed.bc.xz (LLVM bitcode of a compiler for both targets plus the
  runtime klrt.c.xz), the SEED record (commits, LLVM versions, digests) and build.sh. build.sh
  builds from the seed with no other compiler: `c0` = clang on the seed; `c1` = c0 builds klk/main.kl;
  `c2` = c1 builds klk/main.kl; the fixed point is IR from c1 equal to IR from c2 at both targets, byte
  for byte. It then builds klc-tools with c2 and installs both. reseed.sh makes a new seed;
  `build.sh --verify-seed` rebuilds each seed from its source commit.
- klk/tools/fixedpoint.sh is the day-to-day form of the same check: klc builds klk (stage 1), klk
  builds klk (stage 2), and stage 2's IR must equal the reference's at both targets (`--quick` stops
  there; without it stage 3 must equal stage 2 and the executables must be equal). `--dumps` also
  compares the program at hooks B, C and D. A peak-memory ratchet (peak-ceiling.txt) fails the
  gate if the self build needs more than the recorded ceiling.
- build-tools.sh builds a matching `klc` and `klc-tools` pair with a `BUILD-INFO` (the sources'
  digest), because `klc` runs `klc-tools` from its own directory.

Consequence: klk's own source is also its own largest test program. A change that alters how klk
compiles klk shows at once as an IR difference. Output must never depend on the order of a hash
table, an address, or anything else that is not a function of the source.

## 8. The test hooks

1. Stored expected results, tests/expect (written with klk/tools/expect.py, explained in
   tests/expect/README): for the repository's corpus (tests/run, tests/fail, tests/hw, tests/lsp,
   examples, the guide's programs, the klk edge programs), records of the status, the whole of the
   diagnostics, the IR's FNV-1a digest, run output, `fmt`, `doc` and `test --doc` output, the
   command line's usage and errors. `expect.py --compiler K` checks any compiler (default
   target/release/klc) and prints each difference; `--update` stores what it gives (review
   `git diff tests/expect tests/ir.sums` first); `--only`/`--match` narrow. The golden dumps of the
   checker's unit tests are the unit-* files. A difference in any record is a behaviour change.
2. `--self-check` (selfcheck.kl): any compiler command given the flag runs in `klc-tools` with the
   compiler's debug checks on (the typed tree's consistency at hook points, graph and loan
   invariants, a mono recheck). A failed check prints `self-check: WHAT` and exits 70. The passes
   reach the checks through hooks (`hir.SC_AT`, `graph.SC_GRAPH`, `loans.SC_LOANS`, `mono.SC_MONO`)
   that are None in `klc`: off, each is one load and branch. `KLK_SELFCHECK_TRACE` reports which
   checks ran, so a check that never meets its case shows.
3. `klc test klk/main.kl` and `klc test klk/tools.kl` run the unit tests written in the klk modules
   themselves (`test` functions in check, diag, instcheck, ovf, device, dump, doc, hir and others).
4. The fixed point and `--dumps` (section 7).
5. klk/tools/sh6.py (the language server's, fmt's, doc's and cli's harness) and klk/tools/stages.py
   (a pass at a time) are comparison harnesses that need a reference compiler; they are part of the
   history and not needed for ordinary work. Exceptions: `sh6.py sites` and `sh6.py fmt`, below.
6. `klc fmt --check klk/*.kl` must report nothing: the formatter must leave every klk source
   unchanged (expect.py's `fmt-repo` records record this for every .kl file in the repository).

A rule for comment-only and line-moving edits: expect.py's fmt-repo records and klk/tools/sh6-sites.txt
mention line numbers or digests; regenerate with `expect.py --update` and `sh6.py sites`, and check
that the diff is only those.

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

2. **A view-typed value with no tracked source carries the "untracked" loan, unless it is a
   literal.** Established: graph.kl `expr` (the graph builder, `untracked()`) in an active function,
   with `static_view` excluding literals (LD587). Relied on: loans.kl and the escape checks read
   those loans from the graph's events; a value that gets no loan would be an unchecked view.
   Adding an expression form that yields a view needs a case in graph.kl or it silently escapes.

3. **No view, `()`, `!` or over-aligned type is ever a type argument; a box never holds a view.**
   Established: the checker's storable rule for type arguments (check.kl, bounds checked at the
   call), repeated per instance in mono.kl (`no_view_boxed`, invariant 3 of the `dyn` design).
   Relied on: lower.kl (no layout for them as arguments), drops (a box's contents drop).

4. **No type parameter and no abstract instance reaches lower.kl; every instance a lowered
   function calls is lowered.** Established: mono.kl's closure over the instances reached from `main`
   (and the tests). Relied on: lower.kl, which does not substitute and treats a missing instance as a
   compiler bug. A new place that holds a function reference (a table, a vtable, a handler) must
   register it with mono.

5. **Instances are made once, in a deterministic order, with unique symbol names.**
   Established: mono.kl (key `(function, type arguments)`, names from `type_name` built from
   structured parts, never parsed back, no spaces). Relied on: lower.kl's symbol table, debuginfo
   (metadata numbers follow the order), the fixed point (IR byte equality) and tests/expect IR
   digests.

6. **An instance's view sources are its template's.** Established: hir.kl `sources_of` (a call's
   view sources: parameters the result may view; for an instance the template's; for a trait `impl`
   method the trait declaration's, unless only the `impl` makes the result a view). Relied on at three
   places that must agree: the graph builder when it looks at a call, loans.kl when it checks the
   callee's return, instcheck.kl when it rechecks the instance.

7. **Exit numbers, hoisted lends and call regions exist before any graph is built, and drop
   plans are applied to the tree before mono copies it.** Established: `ownstage.run_checked`'s
   order (`hoist_lends`, `number_exits`, `fill_call_regions`, then the graphs) and `drops.apply`
   (hook C). Relied on: graph.kl and drops.kl (exits by number), mono.kl (copies plans into
   instances, so a plan applied later is missing from every instance). Reordering these calls
   compiles and changes only what is dropped.

8. **The checker records the plain-view admissions it makes (`Program.admitted`); the drops and the
   holders only read it.** Established: check.kl (at each admission) and instcheck.kl (instances).
   Relied on: drops.kl, holders.kl; `pipeline.bridge` refuses a checked call that would admit a plain
   view without a record. A new admission rule in the checker needs its record or the bridge refuses
   programs that used to build.

9. **Drop plans are interned: plans are equal exactly when their ids are.** Established: hir.kl
   (`PlanNode` table). Relied on: drops.kl's merges at joins and mono's copies, which compare ids.
   Constructing a plan outside the table makes equal plans unequal and doubles the drop code.

10. **Ids are stable indexes; nothing is keyed by an address.** Established: ast.kl, hir.kl, types.kl
    arenas never reorder or delete. Relied on: every table in drops, mono, graph, loans, the ide
    index and cover.kl's hash-consed pattern nodes (`tried` compares node ids). A pass that
    compacts or renumbers an arena breaks every table that holds an id from before.

11. **All files share one position space.** Established: modules.kl (each module's `base`) and
    diag.kl `Source`. Relied on: every `Span` in every stage, diag rendering, lsp locations.
    A stage that builds a node for generated code must give it a span inside a real file, or a
    diagnostic cannot be rendered.

12. **Output is a function of the source, never of table order or timing.** Established by every
    stage collecting hash-table contents into a list in a defined order before output. Relied on:
    the fixed point (stage 2's IR equals the reference's byte for byte, then stage 3 equals stage
    2), tests/expect digests, reproducible diagnostics order (the order of diagnostics is the
    order of the passes above and the order of functions within one). A new `HashMap` iteration that
    feeds output is a bug even when every test passes today.

13. **The compiler never loads a tool module, and klc-tools' command set equals `is_tool`.**
    Established: main.kl `use` list (no klfmt, doc*, lsp*, selfcheck) and `is_tool`. Relied on:
    the memory ceiling (peak-ceiling.txt) and the board's capacity; a command added to tools.kl
    without `is_tool` is unreachable from `klc`, and one added to `is_tool` without tools.kl exits
    with the tools' usage.

14. **Debug checks are hooks that are None in `klc`.** Established: selfcheck.kl `install` (klc-tools
    only) sets `hir.SC_AT`, `mono.SC_MONO`, `graph.SC_GRAPH`, `loans.SC_LOANS` and `diag.SELF_CHECK`.
    Relied on: the passes call the hook if set. A check inlined into a pass instead of a hook lands in
    `klc`'s IR and memory.

15. **The ide recorder only records.** Established: ide.kl (`if g.rec.on { ide.REPORT(...) }` at each
    hook, a report may compute but may change only the index). Relied on: every checker path, which
    gives the same result with recording on or off (the language server and the compiler share it).
    Each hook passes a site key (`KIND/FILE:FUNCTION#K`) listed in klk/tools/sh6-sites.txt: add or
    remove a hook and regenerate the map with `sh6.py sites`.

16. **`libtext.kl` is exactly lib/*.kl and runtime/klrt.c.** Established: klk/tools/libpin.py
    (generated, `--check`). Relied on: modules.kl (reads the library only from it), `klc-tools`'s
    `KLC_TOOLS_VERSION` check, the bootstrap seed (the seed compiler embeds a library), tests/ir.sums
    (library code is in every program's IR). Edit lib/ and regenerate, then expect klk's own IR and the
    seed to change.

17. **C parameter lists are built once and consumed in order.** Established: lower.kl `c_decl_parts`
    (result first, then one entry per scalar or indirect parameter and one per direct part, from
    cabi.kl's classification). Relied on: `c_call` and `export_wrapper`, which take their IR parameter
    lists from it in order, and cheader.kl, which writes the matching prototypes. Change one of
    them and change all.

18. **Deep recursion has stack for it, or does not recurse.** Established: stacklimit.kl (`raise` to min(hard, 128 MB) at
    start, `restore` before clang and the programs under test run; `height_for` sizes the checker's
    own depth limit). Relied on: the recursive stages (parser, checker, graph builder, lower's match
    recursion), tested by klk/tools/stage-edge/deep*.kl and chain*.kl. The walks over a program's trees (mono's instance copy, for one) use an explicit stack instead,
    because a chain of 16,384 nodes is legal. A new recursive stage must do the same, or a long
    chain overflows the stack before a diagnostic.

19. **The formatter leaves klk's sources unchanged.** Established: klfmt.kl (idempotent, comments
    kept byte for byte). Relied on: `klc fmt --check klk/*.kl`, expect.py's fmt-repo records. Any edit to
    a .kl file, including a comment, must be formatted before it is committed.

20. **Character tables match the toolchain whose text they reproduce.** Established: debugesc.kl
    (generated by klk/tools/esc_ranges.rs with the toolchain that built the reference compiler) and
    unicode.kl (the formatter's and the language server's character tables). Relied on: diagnostics
    that quote a string with `{:?}` escapes and `fmt`'s width of text. Regenerate when the toolchain
    changes.

21. **Type equality is id equality.**
    Established: types.kl `Tys.mk` (every type and every list of types is interned; no constructor
    bypasses it). Relied on: every stage that compares types, memoises on one, or keys a table by
    one (checker, mono instance keys, lowering's layout caches). A type built another way makes two
    equal types unequal and mono makes two instances of one function.

22. **The order of the trait steps in `collect` is fixed.**
    Established: collect.kl `collect` (for example the language-item traits before the bound
    instances, `dispatch` after the `impl` heads). Relied on: traits.kl's steps, each of which reads
    tables the one before it filled. Moving a step compiles and fails on the first program that
    uses the table it needs.

23. **A dyn vtable's slot order is `dynobj.slots`.**
    Established: dynobj.kl. Relied on: mono.kl (builds vtables and call-through-`dyn` nodes with a
    slot index) and lower.kl (indexes the table by it). Both must take the order from `slots`.

24. **Tokens compare by symbol id; the fixed words keep their ids.**
    Established: symtab.kl (`W_*` ids match the order of `WORDS` in `Syms.new`). Relied on: lexer.kl
    and parser.kl, which test keywords by id. Insert a word in the middle of the list and every
    later keyword changes meaning.

25. **Blanked library regions keep their byte offsets and line ends.**
    Established: jlib.kl `blank`. Relied on: every span and diagnostic after the loader, since the
    library's text is one source among the program's files.

26. **A node replaced during a walk keeps its old id as a forward to the new one.**
    Established: hoist.kl and mono.kl (a moved node gets a new id; the old id holds its
    replacement). Relied on: id-keyed tables made before the move (exit numbers, call regions,
    admitted calls) that are read after it.

27. **Array lengths that are not literals are worked out by the checker.**
    Established: check.kl `give_lens` (and `len_hook`, cleared when hook A starts). Relied on:
    collect.kl, which passes a hook for a non-literal length and must not call it after hook A.

28. **The AST is freed after the front end; later stages hold no AST ids.**
    Established: pipeline.kl `front_rec` (phase "ast"). Relied on: every pass from `checked_parts` on
    (an index into the freed arena panics). A pass that needs syntax must take what it needs first,
    as `contexts.ast_marks` does.

29. **The walks of views run before the ownership stages.**
    Established: pipeline.kl calls `r9walk.r9_walk` and `f8walk.walk` before `ownstage.run_checked`
    (and only when nothing refused). Relied on: holders.kl (`through_f8`, `ret_f8`, `param_f8`) and
    graph.kl (`Bd.f8_fn`) read what they fill (`f8_locals`, `f8_fns`); without them the graphs are
    wrong rather than missing.

30. **The whole-program checks run only on a complete checker result, and their verdicts travel in
    `Program.verdicts`.** Established: pipeline.kl `checked_parts` (callonly, viewparams,
    obligations). Relied on: mono.kl (`is_call_only`, `is_result_only`, `mixed_in`) reads the verdicts
    for instances.

31. **The worker's control lines and the supervisor's parser change together.**
    Established: lsp.kl's worker loop, lsp_server.kl `state_line`, lsp_log.kl (the `B M A a R S Q q P
    p X` lines, `Klk-Mark` frames). Relied on: super.kl, which parses them to decide what a death
    interrupted. Probe numbers (`Q N`) are per request.

32. **An analysis for the language server captures what bodies would hide.**
    Established: `lsp_server.Server.new` sets `pipeline.LSP_FRONT_HOOK` to `lsp_symbols.outline`, which
    `front_rec` calls after merge and before collect; `lsp_base.capture` fills the tree and symbols and
    the lifetime labels while bodies still exist. Relied on: every request that reads `a.m`,
    `a.tree`, `a.sy` or `a.labels`. A type id is valid only with the type table of the analysis that
    made it (probe analyses have their own).

33. **markdown.kl stays a leaf.**
    Established: its `use` list (os, text, ascii, paths, spill, diag). Relied on: names.kl, check.kl and
    moves.kl load it for doc-comment trimming, so anything it pulls in joins the compiler.

## 10. Where to start

### Adding a language feature

1. Write the example first: a program in tests/run (output in its `// out:` comments), and one in
   tests/fail if the feature has a refusal (the expected message in `// error:` style comments, as the
   neighbouring files do).
2. Syntax: ast.kl (a node kind), lexer.kl if there is a token, parser.kl, then dump.kl so
   `dump-ast` prints it, and klfmt.kl so `fmt` keeps it (add it to tests/fmt).
3. Names: merge.kl if it has a name that must be resolved, collect.kl / names.kl if it declares
   something, types.kl if it is a new type form.
4. Check: check.kl (find the nearest existing form with `grep -n 'ExprKind.Foo'`), hir.kl for its typed
   form, cover.kl if it is a pattern. Decide its ownership behaviour: what it moves, what it borrows,
   whether it makes views (graph.kl cases and invariant 2, holders.kl, hir.kl `sources_of`).
5. Mono and lower: mono.kl if it contains types or calls (invariants 4 and 5); lower.kl for the IR;
   debuginfo.kl for `-g`.
6. Tools: doc generation (doc.kl, dochtml.kl) and the language server (ide.kl hooks, lsp_hover,
   lsp_complete, lsp_tokens) if the feature is visible there.
7. Library: if it needs new library text, edit lib/, then run `klk/tools/libpin.py`.
8. Gates: `expect.py` (compare with `--update` only for the records you meant to change),
   `fixedpoint.sh --quick --dumps`, `klc fmt --check klk/*.kl`, `klc test klk/main.kl`.

### Fixing a checker bug

1. Reduce to a program of a few lines. Put it in tests/fail (a wrong refusal or a missing one) or
   tests/run (a wrong result).
2. Find the stage that decides: run `klc check` for the diagnostic; `klc dump-hir --raw --at B`
   prints the typed tree to see whether the checker's output is wrong; `klc --self-check build`
   (through klc-tools) prints `self-check: WHAT` if an invariant is broken. The message text is
   grepped in check.kl; the code just above it is the rule.
3. Fix it there, not in a later stage that compensates.
4. Check the cross-stage invariants of section 9 that mention the module you touched.
5. Add the program to the corpus, then `expect.py --update` for exactly the new records, and
   run `expect.py` again with the compiler built from the change.

### Finding things

- A diagnostic's text: `grep -n 'part of the message' klk/*.kl` (check.kl for most; names for items;
  cover.kl for matches; loans.kl and moves.kl for borrow errors; drops.kl for moves).
- Where an expression kind is handled: `grep -n 'ExprKind.Name'` over check.kl, graph.kl, mono.kl,
  lower.kl, dump.kl, hirio.kl, holders.kl; every one is a stage that needs a case.
- Which stage a message came from: `klc check --diag-keys` names each diagnostic's stage.
