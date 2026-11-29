# Contributing

CertTally accepts reports and changes for its certification tracker, documentation, and template catalogue. You do not need to know JSON to propose a certification.

## Issues and security reports

Use the [bug report](https://github.com/h0ek/certtally/issues/new?template=bug_report.yml) for reproducible problems and the [feature request](https://github.com/h0ek/certtally/issues/new?template=feature_request.yml) to describe a use case and a possible improvement. Use the [certification and catalogue form](https://github.com/h0ek/certtally/issues/new?template=certification_template.yml) to propose a new certification, update a policy, report information that may be out of date, or suggest an activity template. Keep private records, certificate numbers, databases, backups, documents, credentials, and local paths out of public issues.

Use the private reporting process for suspected vulnerabilities. [Security policy](SECURITY.md)

## Certification and activity templates

The catalogue supports two template types, certification requirements and activity defaults. The catalogue in this repository currently includes certification templates.

Read [templates/FORMAT.md](templates/FORMAT.md) and the relevant [pack schema](templates/schema/pack-v2.schema.json) before editing a template. Existing examples are in [templates/examples/](templates/examples/). Source packs live in `templates/certifications/` or `templates/activities/`. The catalogue builder validates source metadata and duplicate `id` and `revision` pairs. The Rust parser and tests validate the pack structure and domain rules. CI checks that the generated catalogue index and content-addressed packs match the sources.

For certification rules, fees, credit requirements, renewal cycles, and policy dates, cite official issuer or provider pages. Mark unconfirmed values as unknown. Include an effective date when the provider specifies one. The current schema can represent an expiry type, renewal cycle in months, a credit unit, annual and cycle totals, annual period, fee amount and cadence, fee scope, conditional fee options, renewal anchor, and described alternative routes. Describe any provider-specific credit-category caps in the issue with their official source so a maintainer can review them.

Published template `id` and `revision` pairs are immutable. To correct a published template, add a higher revision with an appropriate `effective_on` date. Keep prior revisions and generated content-addressed packs so users and cached catalogue indexes can still resolve them. Never change the content under an existing pair. The database retains imported revisions and selects policy by its effective date, so a new policy revision does not rewrite a user's historical records. A maintainer reviews the official sources and signs approved online catalogue changes. Contributors do not need signing keys.

For a source pack update, regenerate and review the public catalogue files with:

```sh
node scripts/build-template-index.mjs
node scripts/build-template-index.mjs --check
```

Do not generate or add a signature using a private key. Catalogue signing is a maintainer release step after the change and sources have been reviewed.

## Pull requests and checks

Keep changes focused. Explain their effect, link a related issue, and include official policy references for catalogue changes. Preserve existing IDs, revisions, user data, security checks, and release signing. Do not include real user records, private certificates, backups, local paths, or private keys.

Install the locked dependencies with `npm ci`, then run the checks relevant to your change:

```sh
npm run check
npm test
node scripts/build-template-index.mjs --check
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

For the full desktop build and integration checks on the published catalogue or a maintainer-signed change, use `bash scripts/check.sh`. Include the generated index and content-addressed packs in catalogue changes. CI checks their integrity and history and runs JSON Schema validation. The Rust parser applies the domain rules. Maintainers verify the official sources before signing and merging catalogue changes.

A pull request does not require production signatures or access to secrets. See the [pull request template](.github/PULL_REQUEST_TEMPLATE.md) for the information to include.
