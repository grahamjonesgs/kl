#!/usr/bin/env bash
# Install the Kl VS Code extension: package editors/vscode as
# target/kl-language-<version>.vsix (editors/make-vsix.py; no node needed)
# and install it with `code --install-extension`. Then reload the VS Code
# window.
#
# VS Code (1.75 and later) loads only the extensions recorded in its
# extensions.json, which the install updates: a folder copied into
# ~/.vscode/extensions by hand is marked obsolete and ignored. So an old
# hand-copied local.kl-language-* folder is moved aside to
# ~/.cache/kl-vscode-old/.
#
# For a Remote-SSH window, install the same .vsix there with the Command
# Palette's "Extensions: Install from VSIX...".
#
#   editors/install-vscode.sh [--dry-run]
set -eu

usage() { echo "usage: $0 [--dry-run]"; }
DRY=0
case "${1:-}" in
  "") ;;
  -n|--dry-run) DRY=1 ;;
  -h|--help) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac

HERE=$(cd "$(dirname "$0")" && pwd -P)
SRC=$HERE/vscode
ROOT=$(cd "$HERE/.." && pwd -P)
[ -f "$SRC/package.json" ] || { echo "no $SRC/package.json" >&2; exit 1; }
VERSION=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["version"])' "$SRC/package.json")
VSIX=$ROOT/target/kl-language-$VERSION.vsix

run() {
  echo "  $*"
  if [ "$DRY" = 0 ]; then "$@"; fi
}

# This checkout's klc: the Kl klc bootstrap/build.sh installs (build/klc), if built. Never
# cargo's target/release/klc or target/debug/klc: the Rust klc, retired at h2 (its binaries
# outlive the merge, target/ being ignored by git; SELF_HOSTING_PLAN §85).
KLC=
if [ -x "$ROOT/build/klc" ]; then KLC=$ROOT/build/klc; fi
[ -n "$KLC" ] || echo "note: no klc built in $ROOT/build; build it (bootstrap/build.sh) or set kl.klcPath"
for old in "$ROOT/target/release/klc" "$ROOT/target/debug/klc"; do
  [ -e "$old" ] && echo "note: $old is the retired Rust klc (before h2); delete it (rm $old)"
done

CODE=${CODE:-code}
command -v "$CODE" >/dev/null 2>&1 || { echo "no \`$CODE\` on PATH (set CODE=/path/to/code)" >&2; exit 1; }

[ "$DRY" = 1 ] && echo "dry run: nothing is changed"
run mkdir -p "$ROOT/target"
run python3 "$HERE/make-vsix.py" "$VSIX" ${KLC:+--klc "$KLC"}

# Hand-copied installs from before (never recorded in extensions.json).
EXT=$HOME/.vscode/extensions
if [ -f "$EXT/extensions.json" ]; then
  for old in "$EXT"/local.kl-language-*; do
    [ -e "$old" ] || continue
    base=$(basename "$old")
    if ! grep -q "\"relativeLocation\":\"$base\"" "$EXT/extensions.json"; then
      run mkdir -p "$HOME/.cache/kl-vscode-old"
      run mv -- "$old" "$HOME/.cache/kl-vscode-old/$base.$(date +%s)"
    fi
  done
fi

run "$CODE" --install-extension "$VSIX" --force
echo "installed local.kl-language $VERSION; reload the VS Code window (Command Palette: Developer: Reload Window)"
