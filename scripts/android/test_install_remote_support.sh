#!/usr/bin/env bash
# Tests of install_remote_support.sh with a fake adb: what it refuses, and that it then installs nothing.
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$HERE/install_remote_support.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir "$WORK/bin"
cat >"$WORK/bin/adb" <<'ADB'
#!/usr/bin/env bash
shift 2
echo "$*" >>"$FAKE_LOG"
case "$*" in
    get-state) echo device ;;
    "shell pm path dev.nuagemagique.pilipos") [[ -n "${FAKE_TILL:-}" ]] ;;
    "shell pm path "*) exit 1 ;;
    "shell dumpsys user") echo "${FAKE_RESTRICTIONS:-none}" ;;
    "shell dumpsys package "*) echo "android.permission.WRITE_SECURE_SETTINGS: granted=true" ;;
esac
ADB
chmod +x "$WORK/bin/adb"
export PATH="$WORK/bin:$PATH" FAKE_LOG="$WORK/log"
FAILED=0

# expect NAME EXIT_CODE TEXT COMMAND...: the exit code, the text, and no install unless it succeeds.
expect() {
    local name="$1" code="$2" text="$3" out rc
    shift 3
    : >"$FAKE_LOG"
    out="$("$@" 2>&1)"; rc=$?
    if [[ $rc -ne $code || "$out" != *"$text"* ]] || { [[ $code -ne 0 ]] && grep -q "^install" "$FAKE_LOG"; }; then
        echo "FAIL $name (exit $rc): $out"; FAILED=1
    else
        echo "ok   $name"
    fi
}

echo "not RustDesk" >"$WORK/other.apk"
expect "usage" 2 "usage:" "$SCRIPT"
expect "no till app" 1 "install the till app first" "$SCRIPT" S1 "$WORK/other.apk"
export FAKE_TILL=1
expect "in the kiosk" 1 "before dpm set-device-owner" env FAKE_RESTRICTIONS=no_install_apps "$SCRIPT" S1 "$WORK/other.apk"
expect "missing file" 1 "no such file" "$SCRIPT" S1 "$WORK/none.apk"
expect "another apk" 1 "SHA-256 differs" "$SCRIPT" S1 "$WORK/other.apk"

# The same script with the pin of the stand-in file: the whole way through.
if command -v sha256sum >/dev/null; then PIN="$(sha256sum "$WORK/other.apk")"; else PIN="$(shasum -a 256 "$WORK/other.apk")"; fi
sed "s/^SHA256=.*/SHA256=\"${PIN%% *}\"/" "$SCRIPT" >"$WORK/pinned.sh"
expect "installs and grants" 0 "Next: dpm set-device-owner" bash "$WORK/pinned.sh" S1 "$WORK/other.apk"
grep -q "pm grant dev.nuagemagique.pilipos android.permission.WRITE_SECURE_SETTINGS" "$FAKE_LOG" || { echo "FAIL no grant"; FAILED=1; }
grep -q "appops set --uid com.carriez.flutter_hbb PROJECT_MEDIA allow" "$FAKE_LOG" || { echo "FAIL no screen capture"; FAILED=1; }
exit $FAILED
