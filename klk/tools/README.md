# klk/tools

The tools that build, check and gate klk, the Kl compiler (klk/*.kl). Since h2 (SELF_HOSTING_PLAN
§85) there is one klc: `bootstrap/build.sh` builds `build/klc` and `build/klc-tools` from the seed,
and every tool here takes build/klc by default (`--klc K`, `--compiler K` or `$KLC` to pick
another). The Rust klc's answers are the stored ones in tests/expect; the tools that compared klk
with it went at h2.

## The merge gate

`klk/tools/gates.sh` runs every gate below with one klc and prints a summary; exit 0 iff every gate
passed. It takes about an hour on a busy machine. It needs only the repository, build/klc and
cargo (for the suite, tests/Cargo.toml):

    klk/tools/gates.sh

`GATES_CARGO` names the cargo command the suite gate runs (default `cargo`). On a shared machine,
wrap the run in its locks and limits. On the development machine these are helper scripts of its own,
in ~/.cache and not in the repository (optional elsewhere): `kl-heavy.sh` (a systemd scope with a
memory cap), the `kl-oracle-full.lock` flock (one whole-corpus run at a time) and
`kl-cargo-slot.sh` (at most two cargo test runs):

    timeout 3h ~/.cache/kl-heavy.sh flock -o ~/.cache/kl-oracle-full.lock \
        env GATES_CARGO="$HOME/.cache/kl-cargo-slot.sh cargo" klk/tools/gates.sh

On a Mac it runs every gate too, on programs built for the Mac (tests/expect/README,
tests/macos-skip.txt, SELF_HOSTING_PLAN §157).

gates.sh takes no lock itself: its caller must (above). `--only G,G`, `--skip G,G` and `--quick`
(every 10th job of the stored-answer gates) narrow it: a narrowed run is not a merge gate. `--log
DIR` keeps each gate's output; `--no-probes` leaves the probe corpus out and says so. DIR/summary.txt
records the run (removed at its start, written as it exits): the tree judged (treeid.py: head,
dirty, worktree digest, sources), the flags, each gate PASS, FAIL or SKIP, the warnings and gates.sh's
exit status; refactor_check.py refuses a summary that isn't a whole run of the tree under test
(SELF_HOSTING_PLAN §87.6).

| gate | tool | what it judges |
|---|---|---|
| build-info | gates.sh | build/klc and klc-tools are from this tree's sources (BUILD-INFO), not a fast developer build (`build fast`), the binaries BUILD-INFO records (sha256) with the sources' digest as their build ID (D2); and `klc` loads no tool module or dump printer (`dump-ast --modules klk/main.kl`, ARCHITECTURE invariant 13) |
| corpus | frozen.py --ensure-corpus | the probe corpus is the archived one (tests/frozen) |
| expect | expect.py | the repository's corpus: status, diagnostics, IR digests, run output, fmt, doc, the command line (tests/expect/*.txt, tests/ir.sums) |
| lint | expect.py --only lint,lintfix | `klc lint` on tests/lint (its `// lint:` marks) and the corpus; tests/lint's `--fix` on copies (checks, formatted, a fixed point) (tests/expect/lint-*.txt, lintfix-*.txt) |
| lintrepo | lint-repo.sh | the repository is lint-clean: `klc lint -D warnings` over klk (klk/.kllint), examples, tests/libtests and the guide's programs (docs/guide/.kllint), and no lint attribute in klk/*.kl (SELF_HOSTING_PLAN §111) |
| lintrun | expect.py --only lintrun | each run program with `klc lint --fix -W all` applied still gives its stored `run` record (tests/expect/lintrun-*.txt) |
| unitgold | unitgold.py | the Rust checker unit tests' programs at hook D (tests/expect/unit-*.txt) |
| unittests | `klc test klk/main.kl`, `klk/tools.kl`; expect_test.py | klk's own `test fn`s; that expect.py stores no record of a program that fails its own lines (§171) |
| lspgold | lspgold.py | the language server: stored sessions, generated sessions, faults, several open documents sharing modules (`multidoc`) (tests/expect/lsp-*.txt) |
| lspnocache | lspgold.py --nocache | the same records with the server's analysis cache off (KLK_LSP_NOCACHE=1, SELF_HOSTING_PLAN §89), but the fault and batch records whose spec counts analyses: the cache changes no answer |
| frozen | frozen.py | the Rust klc's answers on the probes and on generated mutants (tests/expect/frozen-*.txt) |
| selfcheck | stages.py selfcheck | every corpus program under `--self-check` |
| props | sh6.py sessions, sh6.py props, sh6.py onoff (every 10th program) | rename keeps the IR, fmt is idempotent and keeps the tokens, no crash on broken text, the language server's kept analyses answer every request and publish as fresh ones do (`cache`, KLK_LSP_CACHECHECK=1, §89), and the recorder of the language server changes no diagnostic (`onoff`, invariant 15) |
| applyfix | sh6.py applyfix | every quick fix applied leaves no new error (applyfix-known.txt) |
| fixedpoint | fixedpoint.sh --dumps | klk built by klc builds klk to the same IR, then itself (stage 3); the dumps equal (klc-tools' since P4: klk/tools.kl is built by klc beside klk1, §100); peak-ceiling.txt |
| suite | `cargo test --manifest-path tests/Cargo.toml` | tests/suite.rs against `$KLC` |

## Stored answers

expect.py, unitgold.py, lspgold.py and frozen.py share gold.py's update rules. A run prints each
record that changed; nothing is written unless asked:

- `--update KEY...` stores the named records only. Use it: each stored change is one you read.
- `--update-all` stores a run's new records (narrow it with `--only`, `--match`); it refuses
  when a stored record would change, or past 50 new ones, unless `--force`: a blanket update
  can't bless a regression unread.
- `--against K0` runs another klc (the merge base's build, say) on each changed record and shows
  both answers as text, so a digest's change can be judged.
- `lspgold.py --explain [--allow CLASS,...] [--accept-base SESSION=REASON]...` classifies the
  language server's changed records (family, a fault spec's death points, documents), checks that
  each fault or batch session's base record is unchanged, or (`--accept-base`, with `--against
  K0`) that its change is a named, explained one and every changed fault record of the session
  shows that change and nothing else, and that no death point stops being exercised (its spec
  list recomputed with K0 and K under --against; without it the check is weak, as it says), and
  exits 3 for a change outside the step's classes (SELF_HOSTING_PLAN §87, §87.6). With `--respec`,
  a respecced session's records that the base change doesn't explain pass only when `--moved FILE`
  lists them, each read (R4b's: r4b-moved.txt, §123.8).

A change to a stored answer is a behaviour change: say why in the commit. tests/expect/README
says how to read the records.

## The tools

| tool | use |
|---|---|
| gates.sh | the merge gate, above |
| refactor_check.py | the refactor gate: gates.sh run under the corpus lock (taken unless a caller holds it), its summary checked (this tree, a whole run, its exit status; any new commit, even a docs-only one, invalidates a log: run the gates on the commit to be merged), its differences classified (only fmt records of edited files may change, as a formatted file's would; each tool's count line reconciled, so nothing else hides behind them), `--comments-only` (the tokens of every changed .kl file the same; other files listed for review; lib/ doc comments flagged user-visible), `--speed` (klc check, U, the self-build against the base's build) (§87) |
| expect_test.py | expect.py's tests, with a stand-in for klc: a program that fails its own lines is reported and its record refused, also with --force or named (§171) |
| refactor_check_test.py | refactor_check.py's tests: the A1 review's repros (a stale or partial summary, an allowed difference hiding a property failure) and the summary, count and fmt rules (§87.6) |
| irnorm.py | the normalising IR diff for a code move (P8c, §121): two `--emit-ll` outputs compared with the functions sorted by name, the numbered constants and helpers (`@.str.N`, `@.loc.N`, `@kl.drop.N`, ...) named by their contents, and the places in the files `--mask` names masked |
| rename_p9b.py | P9b's module renames (SELF_HOSTING_PLAN §133) applied to any tree: the three files, every `use` line, qualified name and comment naming them, the library regions' unit tests and records, fmt-repo's keys; re-runnable (a renamed tree is left as it is), so an integration merging a branch written before P9b takes the branch's side and runs it again; `--check` lists what it would change |
| treeid.py | the tree a gates run judges (head, dirty, worktree digest, sources): gates.sh records it, refactor_check.py compares it |
| build-tools.sh | a `klc` and `klc-tools` pair built from this tree with a BUILD-INFO (the sources' digest, each binary's sha256) and the sources' digest as the pair's build ID (`--build-id`: klc-tools refuses a klc from other sources, D2, SELF_HOSTING_PLAN §101); `--fast`: the developer build at `-O0` (about 7 s a program against about 56 s, but several times slower to run), for edit-and-test only, refused by gates.sh and fixedpoint.sh (BUILD-INFO `build fast`; §96) |
| fixedpoint.sh | the fixed point: klc builds klk, klk builds klk (`--quick`, `--dumps`, `--checked`, `--all`) |
| expect.py, unitgold.py, lspgold.py, frozen.py, gold.py | stored answers, above |
| stages.py | `selfcheck`; `fixedpoint-selftest` (fixedpoint.sh fails a perturbed klk); the corpus's programs (`corpus`, `jobs_of`, `probe_jobs`) for the other tools |
| sh6.py | `props`, `onoff` (recording on against off: `dump-ide` against `dump-ide --off`, `check --record --diag-keys` against `check --diag-keys`), `applyfix`, `sites` (regenerates sh6-sites.txt from klk's sources after edits that move klk's lines, and checks each key is at one place, its own: ARCHITECTURE invariant 15; `--count` for klk's reach), `sessions` (the session generator) |
| sh6_compl.py | the completion sessions lspgold.py stores |
| ownmut.py | `gen`: the ownership mutants frozen.py stores |
| oracle.sh, oracle.py | the front end (`dump-ast`, `dump-hir --sigs`, hook A) of a new klk against a klc's, on the whole corpus and mutants: a front-end change against the build before it |
| edge.py, sigs.py, hirform.py, tags.py | oracle.py's edge programs and comparisons |
| libpin.py | writes klk/libtext.kl, the embedded library; `--check` |
| unicode_tables.rs, esc_ranges.rs | generate klk/unicode.kl and debugesc.kl's ranges from rustc's char tables (`rustc -O`, no crate) |
| unicode_check.sh | klk/unicode.kl against Rust on every scalar value |
| r4a_parity.py | R4a (§120) and R4b (§123): the language server's answers about a module of an open program, its own analysis against its program's, on the corpus's multi-module programs and the multidoc and decision 9 (b) stand-ins, classified (same, order, view, richer, poorer, location, other, error; R4b's `range` and `range+view`: an outline differing in its symbols' ranges alone); since R4b with `--klc-today K0/klc` (required since FX4), a base build (R4a's prototype's `KLK_LSP_R4A=1` is gone); `--program P --module U --every N` for klk's own; not a gate |
| r4b_classify.py | R4b (§123): lspgold's changed records classified, each message pair of K0's and K's full outputs (`lspgold.py --against K0 --raw-out FILE`) by r4a_parity.py's classes, plus `notify` and `lines`; `--key-list` gives the keys by class for `--update KEY...` |
| matchbench.py | `klc check` timed on `match`es of many arms (11 shapes, 100 to 60,000 arms), `--base K0` comparing the outputs byte for byte (KF19, §98) |
| matchfuzz.py | random `match`es (the KF19 review's generators), two compilers' `klc check` compared byte for byte; with step-trace, limit and low-`IX_MIN` builds of klk (its docstring), the evidence of §98.5 and §98.9; not a gate |
| unusedpub.py | klk's `pub` items no other module uses (module parts count as their module): `unused` (delete it), `local` (drop `pub`, unless a pub item shows the type: the compiler says so), `tool-` when a tool, test or document names it; text, not the compiler's index, so it errs on the side of keeping (FX2, §139); not a gate |
| frames.py, stackmin.sh, spilltest.sh | klk's stack frames, its least stack per input, the spill file's hygiene |
| board-run.sh, board-stage3.sh | the fixed point on the KlaussCPU board |
| klpaths.py | the repository and the default klc, for every tool; `pair_problem`: a klc's klc-tools is beside it and the pair is its BUILD-INFO's (and this tree's, if asked), checked by unitgold.py, oracle.py, tags.py and sh6.py, whose dumps are klc-tools' (§101) |

Data: applyfix-known.txt, peak-ceiling.txt, sh5-corpus.lst (the probe corpus's digests),
sh6-sites.txt and sh6-unreached.txt (the ide and fix site map), r4a-sites.txt (the language server's
places that assume the document is file 0, by what R4b must do: §120.5), r4b-moved.txt (R4b's moved
fault deaths, lspgold `--moved`: §123.8), compl-progs/, fail-probes/,
stage-edge/ (corpus programs: build-other, lsp-gen and lsp-live records; the `klc stage` runner they
were written for went at P3, §96).
