#!/usr/bin/env bash
# ─────────────────────────────────────────────────────────────────
# pili-pos - the waiter handheld is not in the certified binaries (plan D13)
#
# The `cargo tree` (normal and build dependencies, every target) of
#   root:         pos-engine --no-default-features --features cert
#   root:         pili-pos (the Linux shell), default features
#   android/rust: pos-ffi, default features
# must contain none of the handheld crates, and no crate of these trees may
# have a `handheld` feature on. The same trees with the feature on must
# contain them: otherwise the check itself is broken.
#
# Usage: scripts/handheld/check_isolation.sh
# Exit: 0 isolated, 1 a handheld crate or feature found, or cargo failed.
# ─────────────────────────────────────────────────────────────────
set -euo pipefail
export LC_ALL=C
export PATH="$HOME/.cargo/bin:$PATH"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
CRATES='pos-lan|pos-lan-types|pos-softpos|pos-handheld|rcgen'
failed=0

# tree DIR ARGS...: one package per line, `name version features`.
tree() {
    local dir="$1"
    shift
    (cd "$ROOT/$dir" && cargo tree --locked "$@" -e normal,build --target all \
        --prefix none --no-dedupe -f '{p} [{f}]')
}

# The lines that name a handheld crate, or a crate with a handheld feature on.
handheld_lines() {
    grep -E "^($CRATES) v|[][,]handheld(-simulator)?[],]" | sort -u || true
}

absent() {
    local label="$1" out found
    shift
    out="$(tree "$@")" || { echo "cargo tree failed: $label" >&2; exit 1; }
    [[ -n "$out" ]] || { echo "empty tree: $label" >&2; exit 1; }
    found="$(handheld_lines <<<"$out")"
    if [[ -n "$found" ]]; then
        printf 'FAIL %s contains handheld code:\n%s\n' "$label" "$found"
        failed=1
    else
        echo "ok   $label: no handheld code"
    fi
}

# present LABEL CRATE DIR ARGS...
present() {
    local label="$1" crate="$2" out
    shift 2
    out="$(tree "$@")" || { echo "cargo tree failed: $label" >&2; exit 1; }
    if handheld_lines <<<"$out" | grep -q "^$crate v"; then
        echo "ok   $label: $crate found (control)"
    else
        echo "FAIL $label: $crate not found, the check does not see it"
        failed=1
    fi
}

absent "pos-engine cert" . -p pos-engine --no-default-features --features cert
absent "pili-pos" . -p pili-pos
absent "pos-ffi" android/rust -p pos-ffi
present "pos-engine cert,handheld" pos-lan-types . -p pos-engine --no-default-features --features cert,handheld
present "pos-ffi handheld" pos-lan android/rust -p pos-ffi --features handheld
present "pos-ffi handheld" rcgen android/rust -p pos-ffi --features handheld

exit "$failed"
