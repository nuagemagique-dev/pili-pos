#!/usr/bin/env bash
# Run the POS against the program of the Pili FDM instead of the mock FDM.
#
#   scripts/pili_fdm_tests.sh                     # every suite that uses LossyFdm
#   scripts/pili_fdm_tests.sh fdm_failures        # only these suites
#
# Needs a checkout of pili-fdm (private): PILI_FDM_DIR, ../pili-fdm by
# default. Its `fdm-service` is built, then started by each test on a free
# port of this machine with its own empty data directory
# (crates/pos-engine-testkit/src/fdm_drop.rs). Nothing leaves the machine.
# With PILI_FDM_BIN set, that program is used and nothing is built.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if [[ -z "${PILI_FDM_BIN:-}" ]]; then
    software="${PILI_FDM_DIR:-$ROOT/../pili-fdm}/software"
    if [[ ! -f "$software/Cargo.toml" ]]; then
        echo "✗ no pili-fdm checkout at ${software%/software} (set PILI_FDM_DIR)" >&2
        exit 1
    fi
    (cd "$software" && env -u CARGO_TARGET_DIR cargo build --bin fdm-service)
    PILI_FDM_BIN="$(cd "$software" && pwd)/target/debug/fdm-service"
fi
export PILI_FDM_BIN
echo "→ FDM: $PILI_FDM_BIN"

suites=("$@")
if [[ ${#suites[@]} -eq 0 ]]; then
    while IFS= read -r file; do
        suites+=("$(basename "$file" .rs)")
    done < <(grep -lE 'LossyFdm|use_lossy_fdm' crates/pos-engine/tests/*.rs)
fi

args=()
for suite in "${suites[@]}"; do
    args+=(--test "$suite")
done
cargo test -p pos-engine --no-fail-fast "${args[@]}"
