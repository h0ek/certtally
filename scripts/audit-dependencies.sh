#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
for lockfile in package-lock.json Cargo.lock; do
    if [[ ! -f $lockfile ]]; then
        printf 'Missing %s. Generate and review the lockfiles before auditing.\n' "$lockfile" >&2
        exit 1
    fi
done
for tool in npm cargo cargo-audit; do
    if ! command -v "$tool" >/dev/null; then
        printf 'Missing audit tool: %s\n' "$tool" >&2
        exit 1
    fi
done
npm_status=0
cargo_status=0
npm audit --audit-level=low || npm_status=$?
cargo audit || cargo_status=$?
printf '\nAudit exit status: npm=%s cargo=%s\n' "$npm_status" "$cargo_status"
if (( npm_status != 0 || cargo_status != 0 )); then
    printf 'Review all findings or tool/network errors before release. No automatic fixes applied.\n' >&2
    exit 1
fi
