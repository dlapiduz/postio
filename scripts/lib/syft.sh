# The SBOM generator the release uses (anchore/sbom-action is syft), pinned by version and checksum
# like the repo's other CI tools. Sourced by the release job and scripts/release-macos-upload.sh.
syft_version=1.57.2

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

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
