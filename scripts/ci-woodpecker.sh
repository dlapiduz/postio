#!/usr/bin/env bash
# One Woodpecker CI job (`.woodpecker/`), run on the homelab agent's `local` backend. Woodpecker
# checks out into a fresh random directory per workflow; cargo keys its build on the source path, so
# every run there rebuilds every workspace crate. The job runs in a persistent checkout instead.
#
# Usage: scripts/ci-woodpecker.sh checks|rust|storyboards
set -euo pipefail

job=${1:?usage: scripts/ci-woodpecker.sh checks|rust|storyboards}
: "${CI_COMMIT_SHA:?not under Woodpecker}" "${CI_COMMIT_REF:?}" "${CI_REPO_CLONE_URL:?}"
cache=${HOMELAB_CI_CACHE:?the agent exports HOMELAB_CI_CACHE}/postio
mkdir -p "$cache"

# Two slots per job, one per workflow the agent runs at once; the lock is held until this exits.
exec 9>"$cache/$job-1.lock"
if ! flock -n 9; then
    exec 9>"$cache/$job-2.lock"
    echo "slot 1 busy; waiting for slot 2"
    flock 9
    slot=2
else
    slot=1
fi
tree="$cache/$job-$slot"
echo "job $job in $tree"

if [ ! -d "$tree/.git" ]; then
    git clone --quiet --no-checkout "$CI_REPO_CLONE_URL" "$tree"
fi
cd "$tree"
git remote set-url origin "$CI_REPO_CLONE_URL"
git fetch --quiet --no-tags origin "+$CI_COMMIT_REF:refs/ci/head" "+refs/heads/main:refs/remotes/origin/main"
# A pull request moved on since this pipeline started: its own newer pipeline tests that commit.
if [ "$(git rev-parse refs/ci/head)" != "$CI_COMMIT_SHA" ]; then
    git fetch --quiet --no-tags origin "$CI_COMMIT_SHA"
fi
git checkout --quiet --force --detach "$CI_COMMIT_SHA"
# target/ survives: it is the warm build this checkout exists for.
git clean -ffdxq -e /target/

base=""
case "${CI_PIPELINE_EVENT:-}" in
    pull_request) base=$(git merge-base "origin/${CI_COMMIT_TARGET_BRANCH:-main}" HEAD) ;;
    push)
        case "${CI_COMMIT_BRANCH:-}" in
            # A merge group's diff is against the queue's base: every pull request ahead in it.
            gh-readonly-queue/*) base=$(git merge-base origin/main HEAD) ;;
            *) base=${CI_PREV_COMMIT_SHA:-} ;;
        esac
        ;;
esac
changed="$tree/target/ci-changed-files"
mkdir -p target
if [ -n "${base//0/}" ] && git cat-file -e "$base^{commit}" 2>/dev/null; then
    git diff --name-only "$base" HEAD > "$changed"
else
    # An empty list builds everything (scripts/ci-changes.sh, scripts/ci-affected.py).
    : > "$changed"
fi
event=${CI_PIPELINE_EVENT:-push}
[ "$event" = pull_request ] || event=push
echo "changed files: $(wc -l < "$changed")"

mise trust --quiet --yes mise.toml
mise install --quiet --yes
eval "$(mise env --shell bash)"
scripts/install-shims.sh >/dev/null

export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-$(nproc)}
export CARGO_TERM_COLOR=always CARGO_INCREMENTAL=0 RUST_BACKTRACE=1 POSTIO_TEST_PATIENCE=3

declare -A out
read_outputs() {
    local key value
    while IFS='=' read -r key value; do
        [ -n "$key" ] && out[$key]=$value
    done
}
read_outputs < <(scripts/ci-changes.sh "$event" < "$changed")
read_outputs < <(scripts/ci-affected.py < "$changed")

section() { printf '\n=== %s ===\n' "$*"; }

run_checks() {
    section "rustfmt"
    cargo fmt --all --check

    section "repository invariants"
    scripts/install-machete.sh
    scripts/install-cargo-deny.sh
    scripts/install-hakari.sh
    scripts/check.sh

    if [ "$(scripts/ci-tooling-needed.sh "$event" < "$changed")" = yes ]; then
        section "tooling self-tests"
        scripts/run-self-tests.sh --logs "$tree/target/self-test-logs" --skip test-ffi-bindgen.py \
            --skip test-review-bundle-paths.py
    fi

    section "no CI runs the live-server tests"
    flag="--ign""ored"
    if grep -rnE -- "$flag|--run-ign""ored" .github/workflows .woodpecker; then
        echo "CI must not run the ignored tests; they talk to a live mail server." >&2
        exit 1
    fi
}

run_rust() {
    if [ "${out[rust]:-yes}" != yes ]; then
        echo "nothing in this diff reaches a Rust compile"
        return
    fi
    scripts/install-nextest.sh
    local junit=target/nextest/ci/junit.xml

    section "clippy"
    cargo clippy --workspace --all-targets -- -D warnings
    scripts/clippy-alone.sh

    local crates
    crates=$(sed -n 's|^crates/\([^/]*\)/.*|\1|p' "$changed" | sort -u)
    for c in $crates; do
        [ -d "crates/$c" ] || continue
        section "rustdoc: $c"
        RUSTDOCFLAGS="-D warnings -A rustdoc::private_intra_doc_links" \
            cargo doc --no-deps --document-private-items -p "$c"
    done

    # Word splitting of the -p lists is intended.
    # shellcheck disable=SC2086
    if [ -n "${out[test_args]:-}" ]; then
        section "unit tests of the affected crates"
        dbus-run-session -- cargo nextest run --profile ci --no-tests=pass --lib ${out[test_args]} \
            -E "${out[filter]}"
        scripts/ci-test-budget.py "$junit" 10

        section "integration suites of the affected crates"
        dbus-run-session -- cargo nextest run --profile ci --no-tests=pass ${out[test_args]} \
            -E "(${out[filter]}) & not kind(lib)"
    fi
    if [ -n "${out[doc_args]:-}" ]; then
        section "doctests"
        # shellcheck disable=SC2086
        dbus-run-session -- cargo test --doc ${out[doc_args]}
    fi

    section "review bundle self-test"
    CI=true python3 scripts/tests/test-review-bundle-paths.py

    if [ "${out[gtk]:-no}" = yes ]; then
        section "GTK suites"
        # shellcheck disable=SC2086
        dbus-run-session -- cargo nextest run --profile ci ${out[gtk_args]} -E "${out[filter]}"
        scripts/ci-test-budget.py "$junit" 20
        case " ${out[gtk_packages]:-} " in
            *" postio-gtk "*)
                section "registry parity"
                dbus-run-session -- cargo nextest run --profile ci-full -p postio-gtk \
                    --test focus_suite -E 'test(/^registry_parity::/)'
                ;;
        esac
    fi
}

run_storyboards() {
    if [ "${out[storyboards]:-no}" != yes ]; then
        echo "nothing in this diff reaches the storyboard passes"
        return
    fi
    scripts/install-nextest.sh
    section "storyboard passes"
    cargo build -p postio-extract-helper --bin postio-extract-helper
    dbus-run-session -- cargo nextest run -p postio-gtk --test focus_suite --profile ci-storyboards
}

case "$job" in
    checks) run_checks ;;
    rust) run_rust ;;
    storyboards) run_storyboards ;;
    *) echo "unknown job: $job" >&2; exit 2 ;;
esac
