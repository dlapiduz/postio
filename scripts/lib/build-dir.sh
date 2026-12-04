# A tree's cargo build directory when `build-dir` puts its units outside the tree, as
# `~/.cargo/config.toml` does on the Linux box: dropping `target/` alone there leaves about 85% of the
# tree's build behind (2026-12-04). Prints nothing when the units live in the tree's own `target/`,
# or when the directory does not carry cargo's CACHEDIR.TAG.
# Sourced, not executed.

build_dir_of() { # <tree>
    local tree dir
    tree="$(cd "$1" 2>/dev/null && pwd -P)" || return 0
    dir=$(cd "$tree" && env -u RUSTUP_TOOLCHAIN cargo metadata --no-deps --offline --format-version 1 2>/dev/null \
        | python3 -c 'import json, sys; print(json.load(sys.stdin).get("build_directory") or "")' 2>/dev/null) \
        || return 0
    case "$dir" in "" | / | "$HOME" | "$tree" | "$tree"/*) return 0 ;; esac
    case "$tree" in "$dir"/*) return 0 ;; esac
    [ -f "$dir/CACHEDIR.TAG" ] || return 0
    printf '%s\n' "$dir"
}
