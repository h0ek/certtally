#!/usr/bin/env bash
set -Eeuo pipefail
[[ $# -eq 4 ]] || { printf 'Usage: %s TAG SIGNED_DIRECTORY NOTES_FILE TRUSTED_CA_BUNDLE\n' "$0" >&2; exit 2; }
tag=$1
directory=$(realpath -- "$2")
notes=$(realpath -- "$3")
ca=$(realpath -- "$4")
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
[[ $tag =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || { printf 'Expected stable release tag\n' >&2; exit 2; }
[[ -d $directory && -f $notes && -s $notes && -f $ca && -s $ca ]]
for tool in node cargo gh osslsigncode git; do command -v "$tool" >/dev/null; done
[[ -z $(git status --porcelain --untracked-files=normal) ]] || { printf 'Clean tagged checkout required\n' >&2; exit 1; }
git ls-files --error-unmatch Cargo.lock package-lock.json >/dev/null
[[ $(git rev-parse HEAD) == "$(git rev-parse "refs/tags/$tag^{commit}")" ]] || { printf 'Checkout must match the release tag\n' >&2; exit 1; }
local_tag=$(git rev-parse "refs/tags/$tag")
remote_tag=$(gh api --hostname github.com "repos/h0ek/certtally/git/ref/tags/$tag" --jq '.object.sha')
[[ $local_tag == "$remote_tag" ]] || { printf 'Remote tag does not match local tag\n' >&2; exit 1; }
version=${tag#v}
linux="$directory/certtally-$version-linux-x86_64.AppImage"
windows="$directory/certtally-$version-windows-x86_64.exe"
GITHUB_REF="refs/tags/$tag" node scripts/release-build.mjs prepare "$directory" "$tag"
osslsigncode verify -CAfile "$ca" -TSA-CAfile "$ca" -in "$windows"
node scripts/release-signing.mjs verify "$directory" "$tag"
gh release create --repo github.com/h0ek/certtally --verify-tag --draft --title "CertTally $version" --notes-file "$notes" -- "$tag" "$linux" "$windows" "$directory/certtally-release.json" "$directory/certtally-release.sig" "$directory/SHA256SUMS"
printf 'Draft created. Review and verify downloaded assets before publishing.\n'
