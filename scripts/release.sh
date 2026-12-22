#!/bin/sh
# Make a release: set the version in package.json, tauri.conf.json and
# Cargo.toml (and Cargo.lock), commit, tag and push. GitHub Actions then
# builds the release and puts it on downloads.ikondesoft.com (docs/RELEASING.md).
#
#   pnpm release 0.4.3
set -eu

version="${1:-}"
case "$version" in
  [0-9]*.[0-9]*.[0-9]*) ;;
  *) echo "Usage: pnpm release <version>, for example: pnpm release 0.4.3" >&2; exit 1 ;;
esac
tag="v$version"

cd "$(dirname "$0")/.."
if [ "$(git rev-parse --abbrev-ref HEAD)" != main ]; then
  echo "Releases are made from main." >&2; exit 1
fi
if [ -n "$(git status --porcelain)" ]; then
  echo "Commit or put aside your changes first; the release commit holds only the version." >&2; exit 1
fi
git fetch --quiet --tags origin
if git rev-parse --quiet --verify "refs/tags/$tag" >/dev/null; then
  echo "$tag already exists. Choose the next version." >&2; exit 1
fi
if [ "$(git rev-parse HEAD)" != "$(git rev-parse origin/main)" ]; then
  echo "main differs from GitHub's main: pull or push first." >&2; exit 1
fi

current=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' package.json | head -1)
echo "Version $current -> $version"
sed -i.bak "s/^  \"version\": \"$current\",\$/  \"version\": \"$version\",/" package.json src-tauri/tauri.conf.json
sed -i.bak "s/^version = \"$current\"\$/version = \"$version\"/" src-tauri/Cargo.toml
rm -f package.json.bak src-tauri/tauri.conf.json.bak src-tauri/Cargo.toml.bak
(cd src-tauri && cargo metadata --format-version 1 >/dev/null)

# The same check the release workflow makes, before anything is pushed.
for f in package.json src-tauri/tauri.conf.json; do
  grep -q "^  \"version\": \"$version\",\$" "$f" || { echo "$f wasn't updated." >&2; exit 1; }
done
grep -q "^version = \"$version\"\$" src-tauri/Cargo.toml || { echo "Cargo.toml wasn't updated." >&2; exit 1; }

git commit --quiet -am "Release $version"
git tag "$tag"
git push --quiet origin main "$tag"
echo "Pushed $tag. When the Release workflow on GitHub has finished, $tag is live for downloads and updates (downloads.ikondesoft.com)."
