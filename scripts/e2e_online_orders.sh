#!/usr/bin/env bash
# Online orders end to end, offline: the real certification binary
# (online orders switched on in pos.json) against the fake pili-api
# (pos-pili-api-mock), pos-fdm-mock and pos-printer-mock, driven over
# WebDriver (WebKitGTK + Xvfb + tauri-driver) through the real UI.
# Nothing leaves the machine: no pili-api order, no FDM signature.
#
#   scripts/e2e_online_orders.sh           # in a Linux container (Docker), from macOS or Linux
#   scripts/e2e_online_orders.sh --native  # on this Linux host: needs Xvfb, WebKitWebDriver
#                                          # (webkit2gtk-driver), tauri-driver, sqlite3, curl, node
#
# Runs ui/e2e/real-binary/online_orders.test.mjs (scripts/e2e_online_orders/inside.sh).
# Logs of the mocks, the driver and the app: target/e2e-online-orders/logs/.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HERE="$ROOT/scripts/e2e_online_orders"
LOGS="$ROOT/target/e2e-online-orders/logs"
NAME=pili-e2e-online-orders
mkdir -p "$LOGS"

# The UI bundle the certification build embeds.
(cd "$ROOT/ui" && npm run build >/dev/null)

if [[ "${1:-}" == "--native" ]]; then
    # The build may rewrite the generated schemas of src-tauri/gen, which
    # this mode then restores from git: refuse rather than drop edits there.
    if [[ -n "$(git -C "$ROOT" status --porcelain -- src-tauri/gen)" ]]; then
        echo "x src-tauri/gen has uncommitted changes; commit or stash them first:" >&2
        git -C "$ROOT" status --short -- src-tauri/gen >&2
        exit 1
    fi
    # A debug build: the cert feature embeds the bundle all the same.
    (cd "$ROOT" && CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo build -q \
        -p pili-pos --no-default-features --features cert)
    (cd "$ROOT" && CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo build -q \
        -p pos-pili-api-mock -p pos-fdm-mock -p pos-printer-mock)
    # The build may touch the generated schemas: never keep that.
    git -C "$ROOT" checkout -q -- src-tauri/gen 2>/dev/null || true
    E2E_BIN_DIR="$ROOT/target/debug" E2E_WORK="$HERE" E2E_LOGS="$LOGS" E2E_SRC="$ROOT" \
        E2E_DATA_DIR="$ROOT/target/e2e-online-orders/data" \
        bash "$HERE/inside.sh"
    exit
fi

docker build -q -t "$NAME" "$HERE" >/dev/null
docker rm -f "$NAME" >/dev/null 2>&1 || true
trap 'docker rm -f "$NAME" >/dev/null 2>&1 || true' EXIT
docker run -d --name "$NAME" \
    -v "$ROOT":/src:ro \
    -v pili-e2e-target:/cargo-target \
    -v pili-e2e-cargo:/usr/local/cargo/registry \
    -v "$HERE":/work:ro \
    -v "$LOGS":/logs \
    -e CARGO_TARGET_DIR=/cargo-target -e CARGO_INCREMENTAL=0 \
    "$NAME" sleep infinity >/dev/null
docker exec -w /src/src-tauri "$NAME" \
    cargo build --release --no-default-features --features cert
docker exec -w /src "$NAME" \
    cargo build --release -p pos-pili-api-mock -p pos-fdm-mock -p pos-printer-mock
docker exec "$NAME" bash /work/inside.sh
