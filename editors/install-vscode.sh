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
# Palette's "Extensions: Install from VSIX...": the extension runs on the
# machine that has the files. Better, run this script in that window's
# terminal, in the remote machine's checkout, so that its klc is recorded.
#
# It runs on Linux and on a Mac (macOS's bash 3.2 and python3).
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

# VS Code's command: $CODE, else `code` on PATH, else on a Mac the one inside the application
# (there it is on PATH only after "Shell Command: Install 'code' command in PATH").
if [ -z "${CODE:-}" ]; then
  CODE=code
  if ! command -v code >/dev/null 2>&1 && [ "$(uname -s)" = Darwin ]; then
    for app in "/Applications/Visual Studio Code.app" "$HOME/Applications/Visual Studio Code.app"; do
      if [ -x "$app/Contents/Resources/app/bin/code" ]; then CODE=$app/Contents/Resources/app/bin/code; break; fi
    done
  fi
fi
if ! command -v "$CODE" >/dev/null 2>&1; then
  echo "no \`$CODE\` on PATH (set CODE=/path/to/code)" >&2
  if [ "$(uname -s)" = Darwin ]; then
    echo "on a Mac: in VS Code's Command Palette, run \"Shell Command: Install 'code' command in PATH\"," >&2
    echo "or set CODE=\"/path/to/Visual Studio Code.app/Contents/Resources/app/bin/code\"" >&2
  fi
  exit 1
fi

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
[ "$DRY" = 1 ] || echo "installed local.kl-language $VERSION; reload the VS Code window (Command Palette: Developer: Reload Window)"
