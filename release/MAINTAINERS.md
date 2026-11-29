# Release procedure

The **CI** workflow runs on pull requests and pushes to `main`. **Release builds** reuses those checks and packages native Linux and Windows x86_64 candidates for `h0ek/certtally`. Both workflows have read-only repository permissions. Signing stays outside CI.

While the repository is private, dispatch **Release builds** from a reviewed branch to package candidates. Stable `vMAJOR.MINOR.PATCH` tags also trigger the workflow and must match the Cargo workspace, npm package and lockfile, and Tauri versions. The in-app updater and signed release helper accept stable tags. Keep `Cargo.lock` and `package-lock.json` tracked throughout packaging.

## Source publication, alpha testing and stable releases

- Publish the reviewed source from a fresh Git history. This starts CI on `main` and requires no tag, binary, or signing key.
- Use a controlled environment for candidate builds. Workflow artifacts in a public repository can be downloaded by signed-in readers, so the current packaging workflow only uploads candidates while the repository is private. Keep prepublication build output in private storage. Run the intended platform tests and complete the license review for the exact binaries before distribution.
- The draft helper and in-app updater accept stable tags. A public GitHub alpha prerelease requires a separately reviewed and approved publication procedure. Keep the stable tag, signature and update checks in place.

## Stable release

Before distributing executables, complete the native platform tests, dependency review, security review and artifact-specific license review. For a signed stable release, configure both independent Ed25519 public keys, sign a current catalogue index, and commit only public material. Review the action pins and dependencies. Enable protected release tags and immutable releases on GitHub. Hosted runner images, system packages and build toolchains can change between runs.

Take both candidates from the same successful run for the reviewed tag into a clean directory outside the checkout. Record the run ID, the commit SHA and the digest of each uploaded archive before unpacking it. The only executable release assets are:

- `certtally-<version>-linux-x86_64.AppImage`
- `certtally-<version>-windows-x86_64.exe`

Windows requires WebView2. Linux requires a compatible host and AppImage runtime support. Build artifacts are not published releases or signed updates.

Sign and timestamp the Windows executable with the approved Authenticode provider, retaining the canonical name. Verify the publisher identity, chain and timestamp on native Windows. Test the final AppImage and signed EXE before signing their exact bytes with the offline update key. Do not modify either file afterward. A manifest signature is independent of Authenticode and does not guarantee SmartScreen reputation.

From a clean checkout of the exact stable tag, with `STAGING`, `TAG`, `UPDATE_PRIVATE_KEY`, `RELEASE_NOTES` and `TRUSTED_CA_BUNDLE` set to the external directory, stable tag, external Ed25519 private PEM, reviewed release notes and trusted CA bundle respectively:

```sh
node scripts/release-signing.mjs sign "$STAGING" "$TAG" "$UPDATE_PRIVATE_KEY"
node scripts/release-build.mjs prepare "$STAGING" "$TAG"
./scripts/draft-release.sh "$TAG" "$STAGING" "$RELEASE_NOTES" "$TRUSTED_CA_BUNDLE"
```

The private key must remain outside the repository and CI. The CA bundle must contain appropriate trusted code-signing and timestamp roots, obtained independently of the downloaded binaries. The draft helper requires current GitHub CLI and osslsigncode. It checks the remote tag object, signatures, hashes, executable headers, checksum file and Authenticode chain before uploading exactly the five named assets. It does not publish. If any verification fails, investigate rather than bypass it. Native Windows publisher and timestamp verification remains a separate required manual gate.

Review the draft and its downloaded assets using `node scripts/release-signing.mjs verify DIRECTORY TAG`; verify the checksum file and test actual downloads. Publish the draft as latest only after acceptance. Never replace published binaries or re-sign different bytes under the same stable tag. Issue a new version instead. GitHub automatically supplies its source archives in addition to the five explicit release assets. Gear Lever users can match `certtally-*-linux-x86_64.AppImage` (stable regex: `^certtally-\d+\.\d+\.\d+-linux-x86_64\.AppImage$`); external update managers are not assumed to verify CertTally's detached signature.

## Signing keys

Create the catalogue and update keys independently on an offline machine in encrypted storage outside the source checkout. Use restrictive permissions and record each public fingerprint separately. Back up the encrypted private keys to separate offline media, store their passphrases separately and test that the backup can recover the expected public fingerprint. Keep Authenticode signing in its approved provider or hardware-backed store. GitHub Actions builds need neither private Ed25519 key nor the Authenticode credential.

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
- On x86_64 Windows, check `Get-FileHash -Algorithm SHA256 .\certtally.exe` and `Get-AuthenticodeSignature .\certtally.exe`, then run the portable file under a normal user account with WebView2. Check the signer and timestamp on the exact distributed EXE.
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

Record the SHA-256 of each exact executable. Extract the AppImage and inventory its files, including the runtime, shared libraries, helpers and libraries bundled by native dependencies. On Windows, inspect the executable and inventory the dependencies built into it. Identify the originating package and version, applicable licenses and corresponding source for each distributed component. Compare those results with [the source dependency inventory](../THIRD_PARTY_NOTICES.md). Add the required copyright notices, license texts and source or relinking materials to the distribution, with a verified access path for recipients. Confirm that all required material is available before publication.

The release workflow pins checkout, setup-node and upload-artifact to full commits and disables the package-manager cache. Review the upstream action definitions and runner runtime when changing a pin. Perform the signing steps only after native QA has accepted the exact staged candidates.
