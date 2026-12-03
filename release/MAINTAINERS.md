# Release procedure

## Build and accept the candidates

Merge through CI, then dispatch **Release builds** from `main`. It builds the Linux x86_64 AppImage and Windows x86_64 portable EXE and uploads encrypted copies and their receipts. GitHub needs only the public `CERTTALLY_CANDIDATE_RECIPIENT` variable. Keep its private age identity and both Ed25519 keys offline and backed up separately from their passphrases.

Download both encrypted files and receipts from the same successful run and attempt. Check their GitHub archive digests. Decrypt the files in private staging, then verify the exact commit and hashes:

```sh
node scripts/candidate-provenance.mjs review "$DOWNLOADS/run.json" "$TAG" "$COMMIT" "$DOWNLOADS" "$STAGING"
```

Test those exact files on Linux and Windows. Check FUSE and desktop launch on Linux. On Windows, run as a normal user with WebView2 and the Microsoft x64 runtime installed. Keep system protections enabled. Use test profiles to exercise migration, attachments, restart, backup and restore. Test the applicable update and recovery path. Prereleases are installed manually. [Microsoft Visual C++ Redistributable x64](https://aka.ms/vc14/vc_redist.x64.exe)

## Tag and publish the accepted files

Tag the tested commit with a matching version. Use `vMAJOR.MINOR.PATCH` for stable releases and `-alpha.N`, `-beta.N`, or `-rc.N` for prereleases. Tagging does not require another build. If the bytes change, test the replacements before publishing.

Prepare `THIRD-PARTY-LICENSES.tar.gz` with the required notices, licenses, corresponding source and relinking materials for the binaries. The Linux receipt records Ubuntu binary and source package versions. The Windows release contains the portable EXE without Authenticode. Microsoft supplies WebView2 and the Visual C++ runtime separately.

Use a clean checkout of the exact tag. Sign the manifest offline using the existing update key. Keep release notes and staging outside the source tree. Return to the connected checkout to prepare the draft:

```sh
set -o pipefail
openssl pkey -in "$UPDATE_ENCRYPTED_KEY" |
  node scripts/release-signing.mjs sign "$STAGING" "$TAG" /dev/stdin
./scripts/draft-release.sh "$TAG" "$STAGING" "$RELEASE_NOTES" "$RUN"
```

The draft helper checks the local and remote tag, the approved run’s receipts, the signature, executable headers and license archive. Verify the downloaded draft with `node scripts/release-signing.mjs verify DIRECTORY TAG` and `sha256sum -c SHA256SUMS` from that directory. Publish the draft as a prerelease for alpha, beta and RC tags. Mark a stable release as latest when appropriate. Keep published tags and assets intact and fix problems in a new version. GitHub generates the source archives.

## Catalogue signing and key rotation

For a catalogue release, advance the generation in `templates/trust/catalog-release.json` and set a current UTC validity interval of at most 90 days. Keep historical template revisions. Rebuild and sign offline:

```sh
set -o pipefail
node scripts/build-template-index.mjs
openssl pkey -in "$CATALOGUE_ENCRYPTED_KEY" |
  node scripts/catalogue-signing.mjs sign /dev/stdin
node scripts/catalogue-signing.mjs --release-check
```

Use independent catalogue and update keys. Check both fingerprints before using the applicable `rotate EXPECTED_OLD_HEX NEW_PUBLIC.pem` signing command. Commit only public pins and signed catalogue files. For an update-key rotation, add a reviewed `release/trust/transition.json` with the exact bridge tag and last independently verified stable tag. Sign that bridge with the outgoing key and later releases with the new one. For a catalogue-key rotation, ship an application that trusts the new pin before serving the new catalogue. Verify both transitions on test data.

If a signing key is compromised, withdraw the affected distribution. Authenticate a recovery build through an independent channel, verify its hash and publisher identity, and preserve local profiles and backups during recovery.
