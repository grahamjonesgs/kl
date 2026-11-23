#!/usr/bin/env bash
# Tests of the VS Code extension without VS Code (there is no node here):
# gjs (GNOME's JavaScript) runs the extension's code with stand-ins.
#   1. every .js file compiles;
#   2. unit tests of the pure parts (LSP framing, quoting, the diagnostics
#      parser, tool lookup, task commands) with a fake file system;
#   3. end to end: the extension activated against a stub vscode API with
#      the real klc lsp (target/debug/klc: cargo build first), klc -g
#      builds, klausscc's gdbserver and klausscpu-llvm's lldb and lldb-dap.
# The board's Linux (scp, ssh, lldb-server) is not exercised.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd -P)
EXT=$(cd "$HERE/../vscode" && pwd -P)
command -v gjs >/dev/null || { echo "needs gjs" >&2; exit 2; }
echo "== syntax"
gjs "$HERE/syntax-check.js" "$EXT"/extension.js "$EXT"/src/*.js
echo "== unit"
gjs "$HERE/harness.js" "$EXT" "$HERE/test-pure.js"
gjs "$HERE/harness.js" "$EXT" "$HERE/test-tasks.js"
echo "== end to end"
TMP=$(mktemp -d "${TMPDIR:-/tmp}/kl-e2e.XXXXXX")
trap 'rm -rf "$TMP"' EXIT
KL_E2E_TMP=$TMP timeout 300 gjs "$HERE/e2e-shim.js" "$EXT" "$HERE/e2e.js"
