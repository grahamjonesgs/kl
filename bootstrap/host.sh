# bootstrap/host.sh: what the build scripts ask of the machine they run on, x86_64 Linux or a Mac
# (arm64). Sourced, never run: by bootstrap/build.sh and reseed.sh, klk/tools/build-tools.sh,
# fixedpoint.sh, lint-repo.sh and gates.sh (SELF_HOSTING_PLAN §157). It uses nothing a Mac with
# Apple's command-line tools lacks: /bin/bash there is 3.2 (no `declare -A`, no `mapfile`, and with
# `set -u` an empty array's "${A[@]}" is an error), and it has no xz, no nproc, no setsid and no
# GNU time.

# HOST: the target klc's programs for this machine have; "" on a machine klc isn't built on.
case "$(uname -s) $(uname -m)" in
    "Linux x86_64") HOST=x86_64-linux ;;
    "Darwin arm64") HOST=arm64-macos ;;
    *) HOST= ;;
esac

on_mac() { [ "$HOST" = arm64-macos ]; }

# ir_targets TREE: the hosted targets, whose IR of klk/main.kl the builds and the fixed point
# compare, that TREE's klc knows: arm64-macos since MAC1 (a tree before it: a seed's commit that
# --verify-seed rebuilds with this script).
ir_targets() {
    if grep -qs '"arm64-macos"' "$1/klk/targets.kl"; then
        echo "x86_64-linux klausscpu-linux arm64-macos"
    else
        echo "x86_64-linux klausscpu-linux"
    fi
}

# limit_memory KIB: at most KIB of address space from here on, and no core files. (macOS has no
# such limit, `ulimit -v` fails there: only no core files.)
limit_memory() {
    ulimit -c 0
    on_mac || ulimit -v "$1"
}

# sha256: standard input's, in hex. (An older macOS may have shasum only.)
sha256() {
    if command -v sha256sum > /dev/null; then sha256sum; else shasum -a 256; fi | cut -d' ' -f1
}

# unxz_cat FILE.xz: FILE on standard output.
unxz_cat() {
    if command -v xz > /dev/null; then
        xz -dc "$1"
    else
        python3 -c 'import lzma, shutil, sys
shutil.copyfileobj(lzma.open(sys.argv[1]), sys.stdout.buffer)' "$1"
    fi
}

# cpus: how many processors there are.
cpus() {
    if on_mac; then sysctl -n hw.logicalcpu; else nproc; fi
}

# timed FILE SECONDS CMD...: CMD, stopped after SECONDS; its status. FILE's last line is then its
# time in seconds and its peak resident memory in KiB. (A Mac without `timeout`, as
# older ones are, runs CMD without the limit.)
timed() {
    local file=$1 secs=$2 rc
    shift 2
    if ! on_mac; then
        /usr/bin/time -f '%e %M' -o "$file" timeout --foreground "$secs" "$@"
        return
    fi
    if command -v timeout > /dev/null; then set -- timeout --foreground "$secs" "$@"; fi
    /usr/bin/time -l -o "$file.all" "$@"
    rc=$?
    awk '$2 == "real" { sub(",", ".", $1); t = $1 } /maximum resident set size/ { m = int($1 / 1024) }
        END { print t + 0, m + 0 }' "$file.all" > "$file"
    rm -f "$file.all"
    return $rc
}
