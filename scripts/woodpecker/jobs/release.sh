# The release (#1714), one stage per Woodpecker step, picked by RELEASE_STAGE. `plan` decides and
# opens the draft; the Linux stages build into the pipeline's release directory on the agent; the
# Mac uploads its own package to the draft; `publish` checks every asset, adds SHA256SUMS, publishes.
# A dispatch (manual) builds everything versioned `<version>-dev.<sha>` and publishes nothing.
# Sourced by run.sh; bash 3.2, since the `macos` stage runs on the Mac.

: "${RELEASE_STAGE:?the step sets RELEASE_STAGE}"
release_dir="${HOMELAB_CI_CACHE:?}/postio/release/${CI_COMMIT_SHA}-${CI_PIPELINE_NUMBER:-0}"
syft_version=1.57.2

export GITHUB_EVENT_NAME=$WP_EVENT GITHUB_SHA=$CI_COMMIT_SHA
export GITHUB_REPOSITORY=${CI_REPO:-dlapiduz/postio}

plan_get() { sed -n "s/^$1=//p" "$release_dir/plan.env" | tail -n 1; }

# The Mac shares no disk with the Linux agent, so it re-asks the same deterministic question.
release_load_plan() {
    if [ ! -f "$release_dir/plan.env" ]; then
        mkdir -p "$release_dir"
        scripts/release-plan.sh > "$release_dir/plan.env"
    fi
    VERSION=$(plan_get version)
    TAG=$(plan_get tag)
    if [ "$(plan_get build)" != true ]; then
        echo "not a release: nothing to do"
        return 1
    fi
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

# anchore/sbom-action is syft; pinned by version and checksum like the repo's other CI tools.
release_syft() {
    local os bin sum tmp
    case "$(uname -s)" in
        Darwin) os=darwin_arm64; sum=38afbcc03a9d9afac2d7572432fd2c435e051e03930582ea90f4710ffb515224 ;;
        *) os=linux_amd64; sum=ad92bd3ec1b94a3df01d4d0aec199afa9c42b72e86da436ff5f837914d32706b ;;
    esac
    bin="$HOME/.local/bin/syft-$syft_version"
    if [ ! -x "$bin" ]; then
        tmp=$(mktemp -d)
        curl -fsSL -o "$tmp/syft.tgz" \
            "https://github.com/anchore/syft/releases/download/v$syft_version/syft_${syft_version}_$os.tar.gz"
        echo "$sum  $tmp/syft.tgz" | sha256 -c - >/dev/null
        tar -xzf "$tmp/syft.tgz" -C "$tmp" syft
        mkdir -p "$HOME/.local/bin"
        mv "$tmp/syft" "$bin"
        rm -rf "$tmp"
    fi
    "$bin" scan dir:. --quiet --exclude './target/**' --exclude './macos/build/**' \
        -o "spdx-json=$1"
}

stage_plan() {
    mkdir -p "$release_dir"
    git remote get-url origin >/dev/null 2>&1 || git remote add origin "$CI_REPO_CLONE_URL"
    if [ "${RELEASE_SKIP_SUITE:-false}" = true ]; then
        scripts/release-plan.sh --skip-suite | tee "$release_dir/plan.env"
    else
        scripts/release-plan.sh | tee "$release_dir/plan.env"
    fi
    [ "$(plan_get build)" = true ] || return 0
    python3 scripts/release-variants.py check
    VERSION=$(plan_get version)
    python3 scripts/release-variants.py matrix flatpak --version "$VERSION" > "$release_dir/flatpaks.json"
    python3 scripts/release-variants.py matrix tarball --version "$VERSION" > "$release_dir/tarballs.json"


    [ "$(plan_get publish)" = true ] || return 0
    TAG=$(plan_get tag)
    local draft notes=docs/releases/$VERSION.md
    draft=$(gh release view "$TAG" --json isDraft --jq .isDraft 2>/dev/null || echo none)
    case "$draft" in
        false) die "$TAG is already published. Refusing to change it." ;;
        true) echo "reusing the draft for $TAG" ;;
        *)
            # The notes are settled at publish, which has the history to draft them.
            [ -s "$notes" ] || notes=/dev/null
            if [ "$(plan_get prerelease)" = true ]; then
                gh release create "$TAG" --draft --prerelease --target "$GITHUB_SHA" --title "$TAG" \
                    --notes-file "$notes"
            else
                gh release create "$TAG" --draft --target "$GITHUB_SHA" --title "$TAG" \
                    --notes-file "$notes"
            fi
            ;;
    esac
}

stage_suite() {
    release_load_plan || return 0
    if [ "$(plan_get suite)" != run ]; then
        echo "suite: skipped ($(plan_get suite))"
        return 0
    fi
    # release.yaml waits for the nightly workflow of this pipeline when there is one; green there is
    # the same suite and storyboards on this commit, the answer release-await-nightly.sh waited for.
    local nightly
    nightly=$(GH_TOKEN=${GITHUB_TOKEN:-} gh api "repos/$GITHUB_REPOSITORY/commits/$GITHUB_SHA/status" \
        --jq ".statuses[] | select(.context == \"${RELEASE_NIGHTLY_CONTEXT:-ci/woodpecker/nightly}\") | .state" \
        2>/dev/null | head -n 1) || nightly=""
    if [ "$nightly" = success ]; then
        echo "suite: a green nightly already ran the full suite on $GITHUB_SHA"
        return 0
    fi
    scripts/install-nextest.sh
    # Through the flake-retry script: a target that fails once is retried alone, twice blocks.
    section "release gate: full suite"
    dbus-run-session -- scripts/test-with-flake-retry.sh ci-full
    section "doctests"
    dbus-run-session -- cargo test --workspace --doc
    section "storyboard passes"
    cargo build -p postio-extract-helper --bin postio-extract-helper
    dbus-run-session -- scripts/test-with-flake-retry.sh ci-storyboards postio-gtk
}

stage_flatpak() {
    release_load_plan || return 0
    local venv=$HOMELAB_CI_CACHE/postio/flatpak-venv out=$WP_TREE/target/flatpak
    mkdir -p "$release_dir/assets" "$out"
    flatpak remote-add --user --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
    if [ ! -x "$venv/bin/python" ]; then
        python3 -m venv "$venv"
        "$venv/bin/pip" install --quiet aiohttp PyYAML tomlkit
    fi
    # Flatpak builds offline, so crates are pinned by checksum; generated, never committed.
    "$venv/bin/python" flatpak/flatpak-cargo-generator.py Cargo.lock -o flatpak/cargo-sources.json

    jq -c '.[]' "$release_dir/flatpaks.json" | while read -r row; do
        local manifest app_id asset sbom runtime sdk paths path
        manifest=$(jq -r .manifest <<<"$row")
        app_id=$(jq -r .app_id <<<"$row")
        asset=$(jq -r .asset <<<"$row")
        sbom=$(jq -r .sbom <<<"$row")
        section "flatpak: $app_id"
        runtime=$(jq -r '.runtime + "//" + (."runtime-version"|tostring)' "$manifest")
        sdk=$(jq -r '.sdk + "//" + (."runtime-version"|tostring)' "$manifest")
        flatpak install --user -y --noninteractive flathub "$runtime" "$sdk"
        # The manifest builds from a copy with no .git, so the commit (app.rs's COMMIT) rides in env.
        jq --arg commit "$(git rev-parse --short=9 HEAD)" \
            '."build-options".env.POSTIO_COMMIT = $commit' "$manifest" > "$out/manifest.json"
        mv "$out/manifest.json" "$manifest"
        # The state dir outlives the checkout's `git clean`: it is the warm part of a Flatpak build.
        flatpak-builder --user --disable-rofiles-fuse --force-clean \
            --state-dir="$HOMELAB_CI_CACHE/postio/flatpak-builder-state" \
            --install-deps-from=flathub --repo="$out/repo" "$out/build-dir" "$manifest"
        # A manifest that stops installing one of these still builds; packaging.rs holds the lists.
        case "$app_id" in
            dev.postio.Postio)
                paths="files/bin/postio files/bin/postio-mcp
                    files/share/applications/dev.postio.Postio.desktop
                    files/share/metainfo/dev.postio.Postio.metainfo.xml" ;;
            dev.postio.PostioTui) paths="files/bin/postio-tui files/bin/postio-mcp" ;;
            *) die "no list of what $app_id carries" ;;
        esac
        for path in $paths; do
            [ -e "$out/build-dir/$path" ] || die "the $app_id build has no $path"
        done
        flatpak build-bundle "$out/repo" "$release_dir/assets/$asset" "$app_id" \
            --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo
        release_syft "$release_dir/assets/$sbom"
        ls -lh "$release_dir/assets/$asset"
    done
}

stage_tarball() {
    release_load_plan || return 0
    mkdir -p "$release_dir/assets"
    jq -c '.[]' "$release_dir/tarballs.json" | while read -r row; do
        local asset sbom profile package bin readme dir
        asset=$(jq -r .asset <<<"$row")
        sbom=$(jq -r .sbom <<<"$row")
        profile=$(jq -r .profile <<<"$row")
        package=$(jq -r .package <<<"$row")
        bin=$(jq -r .bin <<<"$row")
        readme=$(jq -r .readme <<<"$row")
        section "tarball: $asset"
        cargo build --profile "$profile" -p "$package" --bin "$bin"
        dir="target/tarballs/${asset%.tar.zst}"
        rm -rf "$dir"
        mkdir -p "$dir"
        install -m755 "target/$profile/$bin" "$dir/"
        # Binaries shipped beside it, each under its own profile (#1824).
        jq -r '(.also // [])[] | "\(.profile) \(.package) \(.bin)"' <<<"$row" |
            while read -r p pkg b; do
                cargo build --profile "$p" -p "$pkg" --bin "$b"
                install -m755 "target/$p/$b" "$dir/"
            done
        cp "$readme" "$dir/README.md"
        tar --zstd -C "$(dirname "$dir")" -cf "$release_dir/assets/$asset" "$(basename "$dir")"
        release_syft "$release_dir/assets/$sbom"
        ls -lh "$release_dir/assets/$asset"
    done
}

# Ad-hoc signed and not notarized (ADR 0019 Q8). Uploads to the draft itself: the Mac shares no
# disk with the agent that publishes.
stage_macos() {
    release_load_plan || return 0
    local row asset sbom app
    row=$(python3 scripts/release-variants.py matrix macos-app --version "$VERSION" | jq -c '.[0] // empty')
    [ -n "$row" ] || { echo "the variants file ships no macOS app"; return 0; }
    asset=$(jq -r .asset <<<"$row")
    sbom=$(jq -r .sbom <<<"$row")
    app=macos/build/$(jq -r .app <<<"$row")
    section "macOS app"
    scripts/macos-build.sh --release
    scripts/macos-bundle.sh --release
    mkdir -p target/release-assets
    # `ditto`, not `zip`: it keeps the extended attributes and the ad-hoc signature.
    rm -f "target/release-assets/$asset"
    ditto -c -k --keepParent "$app" "target/release-assets/$asset"
    release_syft "target/release-assets/$sbom"
    ls -lh "target/release-assets/$asset"
    if [ "$(plan_get publish)" != true ]; then
        echo "dispatch: kept in $WP_TREE/target/release-assets; nothing published"
        return 0
    fi
    wp_need_gh
    gh release upload "$TAG" "target/release-assets/$asset" "target/release-assets/$sbom" --clobber
}

stage_publish() {
    release_load_plan || return 0
    if [ "$(plan_get publish)" != true ]; then
        echo "dispatch: the Linux packages are in $release_dir/assets; nothing published"
        return 0
    fi
    local assets=$WP_TREE/target/release-assets missing=0 asset draft notes
    rm -rf "$assets"
    mkdir -p "$assets"
    draft=$(gh release view "$TAG" --json isDraft --jq .isDraft 2>/dev/null || echo none)
    [ "$draft" = true ] || die "$TAG has no draft to publish (state: $draft)"
    # The Mac's package is on the draft already; the Linux ones come from this pipeline's builds.
    # An empty draft (no Mac upload yet) is not an error here; the asset check below says what is missing.
    gh release download "$TAG" --dir "$assets" --clobber || echo "the draft has no assets yet"
    rm -f "$assets/SHA256SUMS"
    cp "$release_dir/assets/"* "$assets/"

    section "every package is here"
    for asset in $(python3 scripts/release-variants.py assets --version "$VERSION"); do
        if [ -f "$assets/$asset" ]; then echo "  have $asset"; else echo "missing $asset" >&2; missing=1; fi
    done
    [ "$missing" = 0 ] || die "the release is incomplete; the draft stays a draft"

    (cd "$assets" && sha256sum -- * > SHA256SUMS && cat SHA256SUMS)

    notes="docs/releases/${VERSION}.md"
    if [ ! -s "$notes" ]; then
        git fetch --quiet --tags origin
        # shellcheck source=scripts/lib/release.sh
        . scripts/lib/release.sh
        release_draft_notes "$(release_newest_tag)" > target/release-notes.md
        [ -s target/release-notes.md ] || echo "- Maintenance release" > target/release-notes.md
        notes=target/release-notes.md
    fi
    cat "$notes"

    gh release upload "$TAG" "$assets"/* --clobber
    gh release edit "$TAG" --notes-file "$notes" --draft=false
    echo "published $(gh release view "$TAG" --json url --jq .url)"
}

# SC-004 (docs/archive/specs/005-tui-frontend): beside publish, not before it. A size is a reason
# the next release must shrink, not to withhold this one.
stage_sizes() {
    release_load_plan || return 0
    local dir=$WP_TREE/target/sizes
    rm -rf "$dir"
    mkdir -p "$dir"
    section "terminal binary under half the desktop one"
    cargo build --release -p postio-gtk --bin postio -p postio-extract-helper --bin postio-extract-helper
    tar --zstd -xf "$release_dir/assets/postio-tui-${VERSION}-linux-x86_64.tar.zst" -C "$dir"
    scripts/measure-package-size.sh binaries \
        "$dir/postio-tui-${VERSION}-linux-x86_64/postio-tui" \
        "$dir/postio-tui-${VERSION}-linux-x86_64/postio-extract-helper" \
        -- target/release/postio target/release/postio-extract-helper

    section "terminal Flatpak under two-thirds of the desktop one"
    for bundle in "postio-${VERSION}-linux-x86_64.flatpak" "postio-tui-${VERSION}-linux-x86_64.flatpak"; do
        flatpak install --user -y --noninteractive --reinstall "$release_dir/assets/$bundle"
    done
    scripts/measure-package-size.sh flatpak dev.postio.PostioTui dev.postio.Postio
}

case "$RELEASE_STAGE" in
    plan) wp_need_gh; stage_plan ;;
    suite) stage_suite ;;
    flatpak) stage_flatpak ;;
    tarball) stage_tarball ;;
    macos) stage_macos ;;
    publish) wp_need_gh; stage_publish ;;
    sizes) stage_sizes ;;
    *) die "unknown release stage: $RELEASE_STAGE" ;;
esac
