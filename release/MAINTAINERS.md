# Release procedure

**CI** checks pull requests and pushes to `main`. **Release builds** uses those checks to package Linux and Windows x86_64 candidates from `h0ek/certtally`. These workflows have read-only repository permissions. Keep both lockfiles tracked.

## Build and verify candidates

Use a dedicated [age identity](https://github.com/FiloSottile/age) stored outside the repository and backed up separately from the signing keys. Configure only its public recipient as the repository Actions variable `CERTTALLY_CANDIDATE_RECIPIENT`. Signed-in readers can download workflow artifacts from a public repository, so the workflow uploads encrypted executables and small build receipts. The recipient alone permits encryption. Decryption requires the private identity.

```sh
umask 077
age-keygen -o "$AGE_IDENTITY"
age-keygen -y "$AGE_IDENTITY" |
  gh variable set CERTTALLY_CANDIDATE_RECIPIENT --repo h0ek/certtally
```

Dispatch **Release builds** from `main` for private acceptance testing. A canonical version tag starts the same build from its exact commit. Use `vMAJOR.MINOR.PATCH` for stable releases. Add `-alpha.N`, `-beta.N`, or `-rc.N` for prereleases. Tags must match all Rust, npm and Tauri versions and pass the production pin and catalogue checks. The in-app updater follows stable releases. Install later prereleases manually.

Choose one successful run for both platforms and record the run ID, attempt, source commit and GitHub archive digests. Use encrypted local storage for the download and staging directories. Set `RUN`, `TAG`, `COMMIT`, `DOWNLOADS`, `STAGING`, and `AGE_IDENTITY` to their reviewed values. The two directories should be empty before use.

```sh
set -e
REPO=h0ek/certtally
gh api "repos/$REPO/actions/runs/$RUN" > "$DOWNLOADS/run.json"
ATTEMPT=$(gh api "repos/$REPO/actions/runs/$RUN" --jq .run_attempt)
gh api "repos/$REPO/actions/runs/$RUN/artifacts" --jq '.artifacts[] | [.name,.digest] | @tsv'
gh run download "$RUN" --repo "$REPO" --dir "$DOWNLOADS" --pattern "certtally-*-attempt-$ATTEMPT"
version=${TAG#v}
for platform in linux-x86_64 windows-x86_64; do
  case "$platform" in linux-*) extension=AppImage ;; *) extension=exe ;; esac
  filename="certtally-$version-$platform.$extension"
  test ! -e "$STAGING/$filename"
  age --decrypt --identity "$AGE_IDENTITY" --output "$STAGING/$filename" \
    "$DOWNLOADS/certtally-$platform-attempt-$ATTEMPT/$filename.age"
done
chmod +x "$STAGING/certtally-$version-linux-x86_64.AppImage"
node scripts/candidate-provenance.mjs verify "$DOWNLOADS/run.json" "$TAG" "$COMMIT" "$DOWNLOADS" "$STAGING"
```

For a manual build from `main`, use `review` instead of `verify` in the last command. If a platform build fails, rerun the full workflow with `gh run rerun "$RUN" --repo "$REPO"` so both receipts come from the same attempt. A manual build can prepare acceptance before tag approval. Repeat the relevant checks on new bytes after tagging.

## Prepare and approve a draft

Report the proposed commit, CI, test and licensing results before creating the tag. After approval, tag that commit and push the tag. Use the successful tag run and prepare `THIRD-PARTY-LICENSES.tar.gz` for its exact executables. Use a clean checkout of the exact tag. Keep the release notes and staging directory outside the checkout.

The Windows portable EXE is distributed without Authenticode for stable releases and prereleases. Microsoft Defender SmartScreen may warn about it, and Smart App Control may block it. The Ed25519 manifest covers the exact bytes of both executables. It provides CertTally release verification independently of Windows publisher verification.

Windows links the Visual C++ runtime dynamically. Keep the redistributable installer and its DLLs out of the release. Review the exact executable's DLL imports and any CRT startup objects when checking Windows redistribution. Test under a normal account with the Microsoft x64 runtime installed. [Microsoft runtime downloads](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)

After native acceptance and license review, sign the manifest offline. Return to the connected checkout to create the draft:

```sh
node scripts/release-signing.mjs sign "$STAGING" "$TAG" "$UPDATE_PRIVATE_KEY"
node scripts/release-build.mjs prepare "$STAGING" "$TAG"
./scripts/draft-release.sh "$TAG" "$STAGING" "$RELEASE_NOTES" "$RUN"
```

The helper checks the exact remote tag, successful workflow and current build attempt, artifact receipts, signed executable hashes, executable headers and required license archive. It creates a draft with the two executables, `certtally-release.json`, `certtally-release.sig`, `SHA256SUMS`, and `THIRD-PARTY-LICENSES.tar.gz`. It sets the prerelease flag from the tag and refuses a tag with an existing draft or release. If upload stops partway through, inspect the existing draft before adding any missing assets.

Download the staged assets for review. Run `node scripts/release-signing.mjs verify DIRECTORY TAG` and `(cd DIRECTORY && sha256sum -c SHA256SUMS)`. Compare the draft with the approved artifact list and review the notes. Publish only after final approval. Keep prereleases off the stable update channel. Set a stable release as latest when approved. Use a new version to fix published bytes. GitHub supplies the source archives.

## Signing keys

Create the catalogue and update keys independently on an offline machine in encrypted storage outside the source checkout. Use restrictive permissions and record each public fingerprint separately. Back up the encrypted private keys to separate offline media, store their passphrases separately and test that the backup can recover the expected public fingerprint. GitHub Actions requires only the age public recipient. Keep both signing keys and the age private identity offline.

On an offline Linux machine, set `KEYS` to a private directory on encrypted storage and run the following commands once after approval:

```sh
umask 077
for role in catalogue update; do
  test ! -e "$KEYS/$role.encrypted.pem" || exit 1
  openssl genpkey -algorithm ED25519 -aes-256-cbc -out "$KEYS/$role.encrypted.pem" || exit 1
  openssl pkey -in "$KEYS/$role.encrypted.pem" -pubout -out "$KEYS/$role.public.pem" || exit 1
  openssl pkey -pubin -in "$KEYS/$role.public.pem" -outform DER | sha256sum
done
node scripts/catalogue-signing.mjs pin "$KEYS/catalogue.public.pem"
node scripts/release-signing.mjs pin "$KEYS/update.public.pem"
```

For a new catalogue signature, update `templates/trust/catalog-release.json` with an increased generation and a current UTC validity interval of up to 90 days. Rebuild the catalogue with `node scripts/build-template-index.mjs`. In an offline shell with `set -o pipefail`, pass the decrypted key directly to the signer and verify the result:

```sh
openssl pkey -in "$KEYS/catalogue.encrypted.pem" |
  node scripts/catalogue-signing.mjs sign /dev/stdin
node scripts/catalogue-signing.mjs --release-check
```

For a release manifest, use `openssl pkey -in "$KEYS/update.encrypted.pem" | node scripts/release-signing.mjs sign "$STAGING" "$TAG" /dev/stdin` in the same offline shell. Commit only the public pins and signed catalogue files. Keep the decryption passphrases and private keys out of terminal arguments and logs.

## Native acceptance

- Verify the SHA-256 of the exact files under test. Run the AppImage on Fedora and Debian with FUSE and without `APPIMAGE_EXTRACT_AND_RUN`. Test launch from Gear Lever and the installed desktop entry. Record the distro version and the launch method.
- On x86_64 Windows, check the executable with `Get-FileHash -Algorithm SHA256` and compare against the verified manifest. Run the downloaded portable file under a normal account with WebView2. Record any SmartScreen warning or Smart App Control block with Windows protections enabled.
- Use a disposable OS account or VM snapshot on both platforms. Open the app, create a profile, attach a file, restart and reopen the attachment. Create a ZIP backup and restore it into a new profile. For migration, make a profile in the previous build, close it and open the new build. Check that it opens the profile under the new path and retains the old copy. For a separate conflict test, seed both locations before startup and check that both are preserved.
- For updates, use an isolated signed test setup, and verify the available download, integrity rejection after a byte change, successful replacement and recovery while retaining the tested profile and attachments. Use the verified previous executable and the profile backup for recovery. Record the exact supported update pair and the failure exercised.

## Rotating and recovering trust keys

For a planned rotation, independently verify the outgoing and incoming public fingerprints with both maintainers. Keep the two signing roles separate. Supply the exact outgoing hex pin and the incoming public Ed25519 PEM to the relevant signing tool in an offline reviewed checkout.

```sh
node scripts/release-signing.mjs rotate EXPECTED_OLD_HEX NEW_PUBLIC.pem
node scripts/catalogue-signing.mjs rotate EXPECTED_OLD_HEX NEW_PUBLIC.pem
```

Run only the command for the role being rotated. A transition application embeds the new pin. For update-key rotation only, add a reviewed `release/trust/transition.json` containing the exact bridge tag and the previous independently authenticated stable tag, for example `{"tag":"v2.1.0","previous":"v2.0.0"}`. The signing and draft tools verify ancestry and read the outgoing public pin from that tag. Sign this one manifest with the outgoing private key. Sign subsequent manifests with the new update key. For catalogue rotation, ship the transition app before serving the catalogue signed by the new key. Increment catalogue generation, verify expiry, and retain the existing anti-replay checkpoints. Test both sides of the transition with isolated fixtures.

If a private key is lost or compromised, withdraw the affected distribution and identify the last independently verified release. For an update-key compromise, distribute a recovery build through an independently authenticated channel with a separately verified hash and publisher identity. An old installation cannot establish revocation of its own pinned authority from that authority alone. For a catalogue-key compromise, ship its replacement through the trusted application update channel. Preserve profiles and backups throughout recovery. Resume distribution after native verification of the newly pinned build.

## Dependency and redistribution review

Record the npm and Cargo lockfile SHA-256 values and the RustSec database revision. Review target-specific dependencies and their relationship to the application for each outstanding advisory.

The Linux build receipt includes `ubuntu-packages.tsv` with the binary package name and version followed by the source package name and version. Match the AppImage contents to this list. It also includes packages used only on the runner.

Record the SHA-256 of each exact executable. Extract the AppImage and inventory its files, including the runtime, shared libraries, helpers and libraries bundled by native dependencies. On Windows, inspect the executable and inventory the dependencies built into it. Identify the originating package and version, applicable licenses and corresponding source for each distributed component. Compare those results with [the source dependency inventory](../THIRD_PARTY_NOTICES.md). Add the required copyright notices, license texts and source or relinking materials to the distribution, with a verified access path for recipients. Confirm that all required material is available before publication.

The release workflow pins checkout, setup-node and upload-artifact to full commits and disables the package-manager cache. Review the upstream action definitions and runner runtime when changing a pin. Perform the signing steps only after native QA has accepted the exact staged candidates.
