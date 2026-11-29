#!/usr/bin/env bash
set -Eeuo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
refresh_cargo_lock=false
if [[ $# -eq 1 && $1 == --refresh-cargo-lock ]]; then
    refresh_cargo_lock=true
elif [[ $# -ne 0 ]]; then
    printf 'Usage: %s [--refresh-cargo-lock]\n' "$0" >&2
    exit 2
fi
mkdir -p .build
log="$PWD/.build/check.log"
: > "$log"
stage="prerequisites"
trap 'rc=$?; printf "FAIL: %s (exit %s)\n" "$stage" "$rc" >&2; tail -n 100 "$log" >&2; printf "Full log: %s\n" "$log" >&2; exit "$rc"' ERR
for tool in node npm cargo rustc pkg-config git; do
    command -v "$tool" >/dev/null || { printf 'Missing tool: %s\n' "$tool" >> "$log"; false; }
done
node -e 'const [a,b]=process.versions.node.split(".").map(Number); if(a<22 || (a===22 && b<12)) throw Error("Node.js 22.12+ required")' >> "$log" 2>&1
pkg-config --exists webkit2gtk-4.1 || { printf 'Missing WebKitGTK 4.1 development files\n' >> "$log"; false; }
export CARGO_TARGET_DIR="$PWD/target"
run() {
    stage="$1"
    shift
    printf '\n=== %s ===\n' "$stage" >> "$log"
    "$@" >> "$log" 2>&1
}
[[ -f Cargo.lock && -f package-lock.json ]] || { printf 'The source checkout must contain both lockfiles.\n' >&2; exit 1; }
run "npm dependencies" npm ci --no-audit --no-fund
run "frontend type check" npm run check
run "frontend tests" npm test
run "Linux desktop integration tests" bash tests/desktop-integration.sh
run "template catalogue integrity" node scripts/build-template-index.mjs --check
run "template catalogue signature" node scripts/catalogue-signing.mjs --check
run "update signing configuration" node scripts/release-signing.mjs --check
run "Rust formatting" cargo fmt --all -- --check
run "frontend production build" npm run build
if [[ $refresh_cargo_lock == true ]]; then
    run "Cargo lockfile refresh" cargo check --workspace --all-targets
fi
run "Rust lint" cargo clippy --locked --workspace --all-targets -- -D warnings
run "Rust tests" cargo test --locked --workspace
run "Linux release binary" npm run tauri build -- --no-bundle --ci -- --locked
stage="binary verification"
test -x target/release/certtally
run "CLI version" target/release/certtally --version
run "CLI help" target/release/certtally --help
printf 'OK: CertTally checks, tests and release build passed.\nBinary: %s/target/release/certtally\nLog: %s\n' "$PWD" "$log"
