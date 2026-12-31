#!/usr/bin/env bash
# Publishes the version in Cargo.toml, in two steps:
#   bash installer/release.sh build        GitHub tests, builds and leaves a draft release
#   bash installer/release.sh <notes.md>   checks the draft's installer, signs the update and publishes
# The second one runs on the computer that has the signing key, which never goes to GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
step=${1:?usage: release.sh build | release.sh <notes.md>}
repo=caionunespn/doca
key=${DOCA_KEY:-$HOME/.doca/chave-de-publicacao.txt}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

fail() { echo "release: $1" >&2; exit 1; }
grep -q "#define Version \"$version\"" installer/doca.iss || fail "doca.iss is not at $version"
git fetch -q origin main
[ -z "$(git status --porcelain)" ] || fail "there are uncommitted changes"
commit=$(git rev-parse HEAD)
[ "$commit" = "$(git rev-parse origin/main)" ] || fail "this is not GitHub's main"

if [ "$step" = build ]; then
  ! gh release view "v$version" -R "$repo" >/dev/null 2>&1 || fail "v$version already exists, published or as a draft"
  gh workflow run installer.yml -R "$repo" --ref main
  echo "Follow it at https://github.com/$repo/actions/workflows/installer.yml"
  exit
fi

[ -s "$step" ] || fail "no notes in $step"
[ -s "$key" ] || fail "no key in $key"
[ "$(gh release view "v$version" -R "$repo" --json isDraft -q .isDraft)" = true ] || fail "v$version is not a draft; run first: release.sh build"

folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
name=Doca-Setup-$version.exe
gh release download "v$version" -R "$repo" -p "$name" -D "$folder"
# Only what our workflow built, on GitHub, from exactly this commit of main gets through.
gh attestation verify "$folder/$name" -R "$repo" --signer-workflow "$repo/.github/workflows/installer.yml" \
  --source-ref refs/heads/main --source-digest "$commit" --deny-self-hosted-runners
# Every installed Doca looks for the update by this file name.
cargo run -q --locked -p doca-update --example sign -- release "$(cygpath -m "$key")" "$version" "$(cygpath -m "$folder/$name")" > "$folder/atualizacao.txt"
gh release upload "v$version" "$folder/atualizacao.txt" -R "$repo" --clobber
gh release edit "v$version" -R "$repo" --notes-file "$step" --draft=false --latest
