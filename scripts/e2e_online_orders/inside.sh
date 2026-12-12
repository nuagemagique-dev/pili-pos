#!/usr/bin/env bash
# The run itself (scripts/e2e_online_orders.sh): a fresh database with
# the seed menu, the fake pili-api, the FDM and printer mocks, Xvfb and
# tauri-driver, then the suite. Inside the container by default; the
# --native mode of the outer script sets the paths below.
set -euo pipefail
T="${E2E_BIN_DIR:-/cargo-target/release}"
WORK="${E2E_WORK:-/work}"
LOGS="${E2E_LOGS:-/logs}"
SRC="${E2E_SRC:-/src}"
export PILI_POS_DATA_DIR="${E2E_DATA_DIR:-/tmp/pili-online-orders}"
export DISPLAY="${E2E_DISPLAY:-:99}" GDK_BACKEND=x11
rm -rf "$PILI_POS_DATA_DIR" "$LOGS/app" && mkdir -p "$PILI_POS_DATA_DIR" "$LOGS"
# pos.json names the token file under /work: point it at $WORK.
sed "s|/work/|$WORK/|" "$WORK/pos.json" >"$PILI_POS_DATA_DIR/pos.json"
export PILI_POS_CONFIG="$PILI_POS_DATA_DIR/pos.json"
pids=()
# The app's database and its own log, kept for a look after the run.
trap 'cp -r "$PILI_POS_DATA_DIR" "$LOGS/app"; kill "${pids[@]}" 2>/dev/null || true' EXIT
"$T/pili-pos" --init-db --seed "$SRC/ui/e2e/fixtures/seed_online_orders.sql"
"$T/pos-pili-api-mock" seed-menu "$PILI_POS_DATA_DIR/pos.db"

"$T/pos-pili-api-mock" --listen 127.0.0.1:3001 --token-file "$WORK/pili-api.token" \
    >"$LOGS/pili-api-mock.log" 2>&1 &
pids+=($!)
"$T/pos-fdm-mock" >"$LOGS/fdm-mock.log" 2>&1 &
pids+=($!)
"$T/pos-printer-mock" >"$LOGS/printer-mock.log" 2>&1 &
pids+=($!)
Xvfb "$DISPLAY" -screen 0 1920x1080x24 >"$LOGS/xvfb.log" 2>&1 &
pids+=($!)
tauri-driver --port 4444 >"$LOGS/tauri-driver.log" 2>&1 &
pids+=($!)
for _ in $(seq 1 30); do
    curl -sf http://127.0.0.1:4444/status >/dev/null &&
        curl -sf http://127.0.0.1:3001/mock/health >/dev/null &&
        curl -sf http://127.0.0.1:8081/mock/control >/dev/null &&
        curl -sf http://127.0.0.1:9180/jobs >/dev/null && break
    sleep 1
done

cd "$SRC/ui"
TAURI_DRIVER_URL=http://127.0.0.1:4444 PILI_POS_BINARY="$T/pili-pos" \
    PILI_API_MOCK_URL=http://127.0.0.1:3001 FDM_MOCK_URL=http://127.0.0.1:8081 \
    PRINTER_JOBS_URL=http://127.0.0.1:9180 PILI_POS_DB="$PILI_POS_DATA_DIR/pos.db" \
    node --test --test-reporter=spec e2e/real-binary/online_orders.test.mjs
