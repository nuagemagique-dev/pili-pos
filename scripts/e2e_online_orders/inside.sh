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
# The fixed ports of the run (fake pili-api, FDM, printer and its jobs,
# tauri-driver): a process left from an earlier run would answer the
# readiness probes in place of this run's mocks.
port_in_use() { (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null; }
busy=()
for port in 3001 8081 9100 9180 4444; do
    port_in_use "$port" && busy+=("$port")
done
if ((${#busy[@]})); then
    echo "x port(s) already in use: ${busy[*]} (an earlier run still alive?)" >&2
    exit 1
fi

rm -rf "$PILI_POS_DATA_DIR" "$LOGS/app" && mkdir -p "$PILI_POS_DATA_DIR" "$LOGS"
# pos.json names the token file under /work: point it at $WORK.
sed "s|/work/|$WORK/|" "$WORK/pos.json" >"$PILI_POS_DATA_DIR/pos.json"
export PILI_POS_CONFIG="$PILI_POS_DATA_DIR/pos.json"
pids=()
names=()
# A process and everything it started (tauri-driver starts
# WebKitWebDriver, which starts the app), children first.
kill_tree() {
    local child
    for child in $(pgrep -P "$1" 2>/dev/null); do
        kill_tree "$child"
    done
    kill "$1" 2>/dev/null || true
}
cleanup() {
    local pid
    for pid in "${pids[@]}"; do
        kill_tree "$pid"
    done
    # An app the driver left behind (reparented, so out of the trees).
    pkill -f "^$T/pili-pos( |\$)" 2>/dev/null || true
    sleep 1
    for pid in "${pids[@]}"; do
        kill -9 "$pid" 2>/dev/null || true
    done
    pkill -9 -f "^$T/pili-pos( |\$)" 2>/dev/null || true
}
# The app's database and its own log, kept for a look after the run.
trap 'cp -r "$PILI_POS_DATA_DIR" "$LOGS/app"; cleanup' EXIT
"$T/pili-pos" --init-db --seed "$SRC/ui/e2e/fixtures/seed_online_orders.sql"
"$T/pos-pili-api-mock" seed-menu "$PILI_POS_DATA_DIR/pos.db"

start() {
    local name="$1"
    shift
    "$@" >"$LOGS/$name.log" 2>&1 &
    pids+=($!)
    names+=("$name")
}
start pili-api-mock "$T/pos-pili-api-mock" --listen 127.0.0.1:3001 --token-file "$WORK/pili-api.token"
start fdm-mock "$T/pos-fdm-mock"
start printer-mock "$T/pos-printer-mock"
start xvfb Xvfb "$DISPLAY" -screen 0 1920x1080x24
start tauri-driver tauri-driver --port 4444

# Every started process still running, else exit with its log.
check_alive() {
    local i
    for i in "${!pids[@]}"; do
        if ! kill -0 "${pids[$i]}" 2>/dev/null; then
            echo "x ${names[$i]} exited early, see $LOGS/${names[$i]}.log:" >&2
            tail -n 20 "$LOGS/${names[$i]}.log" >&2 || true
            exit 1
        fi
    done
}
ready=0
for _ in $(seq 1 30); do
    check_alive
    if curl -sf http://127.0.0.1:4444/status >/dev/null &&
        curl -sf http://127.0.0.1:3001/mock/health >/dev/null &&
        curl -sf http://127.0.0.1:8081/mock/control >/dev/null &&
        curl -sf http://127.0.0.1:9180/jobs >/dev/null; then
        ready=1
        break
    fi
    sleep 1
done
check_alive
if ((!ready)); then
    echo "x the mocks or tauri-driver were not ready after 30 s, logs in $LOGS" >&2
    exit 1
fi

cd "$SRC/ui"
TAURI_DRIVER_URL=http://127.0.0.1:4444 PILI_POS_BINARY="$T/pili-pos" \
    PILI_API_MOCK_URL=http://127.0.0.1:3001 FDM_MOCK_URL=http://127.0.0.1:8081 \
    PRINTER_JOBS_URL=http://127.0.0.1:9180 PILI_POS_DB="$PILI_POS_DATA_DIR/pos.db" \
    node --test --test-reporter=spec e2e/real-binary/online_orders.test.mjs
