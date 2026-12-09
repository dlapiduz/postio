# Work worth doing daily and after every merge, off the merge path: coverage floors, the workspace
# docs, the full suite with doctests, Focus's storyboard passes, and build metrics. One warm build
# runs them in turn. Manual runs may narrow with ONLY (a subset of: coverage doc tests doctests)
# and pick the suite's profile with PROFILE.
. scripts/woodpecker/scheduled.sh

if ! wp_anything_new nightly --rerun-failed; then
    return 0
fi

only=" ${ONLY:-coverage doc tests doctests} "
profile=${PROFILE:-ci-full}
results=$(wp_results_dir nightly)
scripts/install-nextest.sh

nightly_coverage() {
    rustup component add llvm-tools-preview
    if ! cargo llvm-cov --version 2>/dev/null | grep -qw 0.9.0; then
        cargo install cargo-llvm-cov --locked --version 0.9.0 --force
    fi
    # Coverage roughly doubles test wall-clock, so only the crates in coverage-floors.json are gated.
    scripts/coverage.sh
}

nightly_doc() {
    # Denying warnings makes rustdoc's link checking mean something (#96).
    RUSTDOCFLAGS="-D warnings -A rustdoc::private_intra_doc_links" \
        cargo doc --workspace --no-deps --document-private-items
}

# profile.ci-full holds out cache_pressure; the flake-retry script retries a failure alone (#886).
nightly_tests() {
    local failed="$results/failed-tests.txt"
    POSTIO_FAILED_TESTS_FILE=$failed dbus-run-session -- \
        scripts/test-with-flake-retry.sh "$profile" ""
    # The frontends' merge-path cases get the 20 s a GTK window may take. Uncoloured: escapes in the
    # names matched no case.
    dbus-run-session -- cargo nextest list --profile ci --color never \
        -E 'package(postio-gtk) | package(postio-widgets)' \
        --message-format oneline > target/frontend-merge-path
    scripts/ci-test-budget.py --only target/frontend-merge-path \
        "target/nextest/$profile/junit-run.xml" 20
}

# nextest does not run doctests and does not say so (#1440).
nightly_doctests() {
    dbus-run-session -- cargo test --workspace --doc
}

# The attachment text helper must be built, or a PDF's words are found nowhere (#2178).
nightly_storyboards() {
    cargo build -p postio-extract-helper --bin postio-extract-helper
    dbus-run-session -- scripts/test-with-flake-retry.sh ci-storyboards postio-gtk --test focus_suite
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
case "$only" in *" tests "*) wp_part "full suite ($profile)" nightly_tests ;; esac
case "$only" in *" doctests "*) wp_part "doctests" nightly_doctests ;; esac
wp_part "storyboard passes" nightly_storyboards
wp_part "build timings and binary sizes" nightly_metrics
wp_finish nightly
