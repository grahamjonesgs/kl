#!/usr/bin/env bash
# Install the Kl VS Code extension: copy editors/vscode to
#   ~/.vscode/extensions/local.kl-language-<version>
# and, when ~/.vscode-server/extensions exists (Remote-SSH), to
#   ~/.vscode-server/extensions/local.kl-language-<version>
# after removing any local.kl-language-* already there (a symlink is removed
# as a link; what it points to is left alone). Then reload the VS Code window.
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

SRC=$(cd "$(dirname "$0")/vscode" && pwd -P)
[ -f "$SRC/package.json" ] || { echo "no $SRC/package.json" >&2; exit 1; }
if command -v python3 >/dev/null 2>&1; then
  VERSION=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["version"])' "$SRC/package.json")
else
  VERSION=$(sed -n 's/^ *"version": *"\([^"]*\)".*/\1/p' "$SRC/package.json" | head -n 1)
fi
[ -n "$VERSION" ] || { echo "cannot read the version from $SRC/package.json" >&2; exit 1; }
NAME=local.kl-language-$VERSION

run() {
  echo "  $*"
  if [ "$DRY" = 0 ]; then "$@"; fi
}

install_into() {
  local dir=$1 old
  echo "$dir:"
  if [ ! -d "$dir" ]; then run mkdir -p "$dir"; fi
  for old in "$dir"/local.kl-language-*; do
    if [ -L "$old" ]; then
      run rm -f -- "$old"            # the link only (no trailing slash, no -r)
    elif [ -d "$old" ]; then
      if [ "$(cd "$old" && pwd -P)" = "$SRC" ]; then
        echo "  $old is the source tree itself; not touching it" >&2
        exit 1
      fi
      run rm -rf -- "$old"
    elif [ -e "$old" ]; then
      run rm -f -- "$old"
    fi
  done
  run cp -R -- "$SRC" "$dir/$NAME"
  # Where this checkout's klc is, for when kl.klcPath is the default and
  # there is no klc on PATH.
  if [ -n "$KLC" ]; then
    echo "  record klc: $KLC"
    if [ "$DRY" = 0 ]; then
      printf '{ "klc": "%s" }\n' "$KLC" > "$dir/$NAME/kl-install.json"
    fi
  fi
}

# This checkout's klc (release, else debug), if built.
ROOT=$(cd "$SRC/../.." && pwd -P)
KLC=
for k in "$ROOT/target/release/klc" "$ROOT/target/debug/klc"; do
  if [ -x "$k" ]; then KLC=$k; break; fi
done
[ -n "$KLC" ] || echo "note: no klc built in $ROOT/target; build it (cargo build --release) or set kl.klcPath"
case "$KLC" in *'"'*|*'\'*) KLC= ;; esac   # not representable as is in JSON

[ "$DRY" = 1 ] && echo "dry run: nothing is changed"
install_into "$HOME/.vscode/extensions"
if [ -d "$HOME/.vscode-server/extensions" ]; then
  install_into "$HOME/.vscode-server/extensions"
fi
echo "installed $NAME; reload the VS Code window (Command Palette: Developer: Reload Window)"
