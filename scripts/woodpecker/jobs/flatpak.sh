# Asks Flathub, installing nothing, whether every ref the manifests name exists. Gated here, not by
# a path filter, so the check always reports; an empty file list checks.
if [ -s "$WP_CHANGED" ] && ! grep -q '^flatpak/' "$WP_CHANGED"; then
    echo "no change under flatpak/"
    return 0
fi
flatpak remote-add --user --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
scripts/flatpak-refs-check.py flatpak/dev.postio.Postio.json flatpak/dev.postio.PostioTui.json
