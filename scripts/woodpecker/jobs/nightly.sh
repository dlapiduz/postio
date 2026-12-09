# Work worth doing daily and after every merge, off the merge path: coverage floors, the workspace
# docs and clippy (pull requests lint only the crates their diff reaches), the full suite with
# doctests, Focus's storyboard passes, and build metrics. One warm build runs them in turn. Manual
# runs may narrow with ONLY (a subset of: coverage doc clippy tests doctests) and pick the suite's
# profile with PROFILE.
. scripts/woodpecker/scheduled.sh

# One nightly at a time: a schedule firing during the post-merge run waits for it, then finds
# nothing new. Everything here but the timed GTK run is niced: batches' feedback comes first.
if command -v flock >/dev/null 2>&1; then
    exec 8>"${HOMELAB_CI_CACHE:?}/postio/nightly.lock"
    flock 8
fi
if ! wp_anything_new nightly --rerun-failed; then
    return 0
fi

only=" ${ONLY:-coverage doc clippy tests doctests} "
profile=${PROFILE:-ci-full}
results=$(wp_results_dir nightly)
scripts/install-nextest.sh

nightly_coverage() {
    rustup component add llvm-tools-preview
    if ! cargo llvm-cov --version 2>/dev/null | grep -qw 0.9.0; then
        cargo install cargo-llvm-cov --locked --version 0.9.0 --force
    fi
    # Coverage roughly doubles test wall-clock, so only the crates in coverage-floors.json are gated.
    nice -n 19 scripts/coverage.sh
}

nightly_doc() {
    # Denying warnings makes rustdoc's link checking mean something (#96).
    RUSTDOCFLAGS="-D warnings -A rustdoc::private_intra_doc_links" \
        nice -n 19 cargo doc --workspace --no-deps --document-private-items
}

nightly_clippy() {
    nice -n 19 cargo clippy --workspace --all-targets -- -D warnings
    nice -n 19 scripts/clippy-alone.sh
}

# profile.ci-full holds out cache_pressure; the flake-retry script retries a failure alone (#886).
nightly_tests() {
    local failed="$results/failed-tests.txt"
    POSTIO_FAILED_TESTS_FILE=$failed nice -n 19 dbus-run-session -- \
        scripts/test-with-flake-retry.sh "$profile" ""
    # The frontends' merge-path cases get the 20 s a GTK window may take, timed the way the gtk
    # workflow times them (their own run, on the agent's timed lock), not inside the niced suite.
    local package
    for package in postio-gtk postio-widgets; do
        # Built outside the timed lock: the suite above built the workspace's feature set, not this.
        nice -n 19 cargo nextest run --profile ci --no-run -p "$package"
        wp_timed dbus-run-session -- scripts/test-with-flake-retry.sh ci "$package"
        wp_budget target/nextest/ci/junit-run.xml 20
    done
}

# nextest does not run doctests and does not say so (#1440).
nightly_doctests() {
    nice -n 19 dbus-run-session -- cargo test --workspace --doc
}

nightly_storyboards() {
    wp_storyboards scripts/test-with-flake-retry.sh ci-storyboards postio-gtk --test focus_suite
}

# `cargo bloat` reads the symbol table the linker shim strips; sizes stay comparable with history.
nightly_metrics() {
    local out="$results/build-metrics"
    export POSTIO_KEEP_SYMBOLS=1
    cargo build --release --timings \
        -p postio-gtk --bin postio \
        -p postio-mcp --bin postio-mcp \
        -p postio-extract-helper --bin postio-extract-helper
    cargo build --profile release-tui -p postio-tui --bin postio-tui
    command -v cargo-bloat >/dev/null 2>&1 || cargo install --locked cargo-bloat
    command -v cargo-llvm-lines >/dev/null 2>&1 || cargo install --locked cargo-llvm-lines
    rm -rf "$out" && mkdir -p "$out"
    cargo bloat --release --crates -n 40 -p postio-gtk --bin postio > "$out/bloat-postio.txt"
    cargo bloat --release --crates -n 40 -p postio-mcp --bin postio-mcp > "$out/bloat-postio-mcp.txt"
    cargo bloat --profile release-tui --crates -n 40 -p postio-tui --bin postio-tui \
        > "$out/bloat-postio-tui.txt"
    cargo llvm-lines -p postio-session --lib | head -n 60 > "$out/llvm-lines-postio-session.txt"
    cargo llvm-lines -p postio-gtk --lib | head -n 60 > "$out/llvm-lines-postio-gtk.txt"
    cp target/cargo-timings/cargo-timing.html "$out/" 2>/dev/null || true
    OUT=$out python3 - <<'PY'
import json
import os
import tomllib
from collections import Counter
from pathlib import Path

bins = {
    "postio": Path("target/release/postio"),
    "postio-mcp": Path("target/release/postio-mcp"),
    "postio-extract-helper": Path("target/release/postio-extract-helper"),
    "postio-tui": Path("target/release-tui/postio-tui"),
}
sizes = {name: path.stat().st_size for name, path in bins.items() if path.is_file()}
pkgs = tomllib.loads(Path("Cargo.lock").read_text(encoding="utf-8")).get("package", [])
counts = Counter(p["name"] for p in pkgs)
duplicates = sorted(name for name, n in counts.items() if n > 1)
report = {
    "cargo_lock_packages": len(pkgs),
    "cargo_lock_duplicate_crates": len(duplicates),
    "duplicate_crates": duplicates,
    "binary_bytes": sizes,
}
Path(os.environ["OUT"], "build-metrics.json").write_text(
    json.dumps(report, indent=2) + "\n", encoding="utf-8"
)
print(f"Cargo.lock packages: {len(pkgs)} ({len(duplicates)} duplicate crate names)")
for name, size in sizes.items():
    print(f"{name:24} {size / (1024 * 1024):8.2f} MiB  {size:,} bytes")
PY
    echo "metrics kept in $out"
}

case "$only" in *" coverage "*) wp_part "coverage floors" nightly_coverage ;; esac
case "$only" in *" doc "*) wp_part "cargo doc" nightly_doc ;; esac
case "$only" in *" clippy "*) wp_part "clippy" nightly_clippy ;; esac
case "$only" in *" tests "*) wp_part "full suite ($profile)" nightly_tests ;; esac
case "$only" in *" doctests "*) wp_part "doctests" nightly_doctests ;; esac
wp_part "storyboard passes" nightly_storyboards
wp_part "build timings and binary sizes" nightly_metrics
wp_finish nightly
