# The docs site (ADR 0011): site/ at `/` and the mdBook reference at `/docs/`, pushed as a single
# commit to the gh-pages branch that GitHub Pages serves. It trusts the checked-in generated
# references; the docs check on pull requests catches drift.
wp_need_gh
mdbook_version=0.5.4

# Pinned so a new mdbook release cannot change the deployed rendering.
if ! mdbook --version 2>/dev/null | grep -qw "v$mdbook_version"; then
    cargo install mdbook --locked --version "$mdbook_version" --force
fi

section "build the book"
mdbook build docs/book

site=$WP_TREE/target/pages-site
rm -rf "$site"
mkdir -p "$site/docs"
cp -r site/. "$site/"
cp -r docs/book/book/. "$site/docs/"
# A branch-served site goes through Jekyll unless told not to, which hides `_`-prefixed paths.
touch "$site/.nojekyll"

section "publish to gh-pages"
cd "$site" || die "no site at $site"
git init --quiet
git checkout --quiet -b gh-pages
git add -A
git -c user.name="postio-ci" -c user.email="ci@example.com" commit --quiet \
    -m "Deploy ${CI_COMMIT_SHA:0:9}"
# The token rides in a header, never in a URL a log could print.
auth=$(printf 'x-access-token:%s' "$GH_TOKEN" | base64 | tr -d '\n')
git -c "http.https://github.com/.extraheader=AUTHORIZATION: basic $auth" \
    push --quiet --force "https://github.com/${CI_REPO:-dlapiduz/postio}.git" gh-pages
echo "deployed ${CI_COMMIT_SHA:0:9} to gh-pages"
