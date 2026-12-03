#!/usr/bin/env bash
set -Eeuo pipefail
[[ $# -eq 4 ]] || { printf 'Usage: %s TAG SIGNED_DIRECTORY NOTES_FILE APPROVED_RUN_ID\n' "$0" >&2; exit 2; }
tag=$1
directory=$(realpath -- "$2")
notes=$(realpath -- "$3")
run=$4
repository=h0ek/certtally
cd -- "$(git rev-parse --show-toplevel)"
[[ $run =~ ^[1-9][0-9]*$ && -d $directory && -f $notes && -s $notes ]]
for tool in node cargo gh git tar; do command -v "$tool" >/dev/null; done
channel=$(node scripts/release-build.mjs classify "$tag")
[[ -z $(git status --porcelain --untracked-files=normal) ]] || { printf 'Clean tagged checkout required\n' >&2; exit 1; }
git ls-files --error-unmatch Cargo.lock package-lock.json >/dev/null
commit=$(git rev-parse HEAD)
[[ $commit == "$(git rev-parse --verify "refs/tags/$tag^{commit}")" ]] || { printf 'Checkout must match the release tag\n' >&2; exit 1; }
local_tag=$(git rev-parse "refs/tags/$tag")
remote_tag=$(gh api --hostname github.com "repos/$repository/git/ref/tags/$tag" --jq '.object.sha')
[[ $local_tag == "$remote_tag" ]] || { printf 'Remote tag does not match local tag\n' >&2; exit 1; }
existing=$(gh api --hostname github.com --paginate "repos/$repository/releases" --jq '.[].tag_name')
if grep -Fxq -- "$tag" <<< "$existing"; then
    printf 'A draft or release already exists for this tag. Review it on GitHub.\n' >&2
    exit 1
fi

proof=$(mktemp -d)
trap 'rm -rf -- "$proof"' EXIT
gh api --hostname github.com "repos/$repository/actions/runs/$run" > "$proof/run.json"
attempt=$(node --input-type=module -e '
  import { readFileSync } from "node:fs";
  import { verifyCandidateRun } from "./scripts/candidate-provenance.mjs";
  const [file, tag, commit] = process.argv.slice(1);
  console.log(verifyCandidateRun(JSON.parse(readFileSync(file, "utf8")), tag, commit, true).attempt);
' "$proof/run.json" "$tag" "$commit")
gh run download "$run" --repo "$repository" --dir "$proof" \
    --name "certtally-linux-x86_64-receipt-attempt-$attempt" \
    --name "certtally-windows-x86_64-receipt-attempt-$attempt"

node scripts/candidate-provenance.mjs review "$proof/run.json" "$tag" "$commit" "$proof" "$directory"
GITHUB_REF="refs/tags/$tag" node scripts/release-build.mjs prepare "$directory" "$tag"
tar -tzf "$directory/THIRD-PARTY-LICENSES.tar.gz" >/dev/null

version=${tag#v}
flags=(--latest=false)
if [[ $channel == prerelease ]]; then flags+=(--prerelease); fi
gh release create --repo "$repository" --verify-tag --draft "${flags[@]}" --title "CertTally $version" --notes-file "$notes" -- "$tag" \
    "$directory/certtally-$version-linux-x86_64.AppImage" \
    "$directory/certtally-$version-windows-x86_64.exe" \
    "$directory/certtally-release.json" "$directory/certtally-release.sig" \
    "$directory/THIRD-PARTY-LICENSES.tar.gz" "$directory/SHA256SUMS"
printf 'Draft created. Review and verify downloaded assets before publishing.\n'
