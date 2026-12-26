#!/usr/bin/env bash
# ─────────────────────────────────────────────────────────────────
# pili-pos - put RustDesk (remote support) on a till, over adb
#
# Usage: scripts/android/install_remote_support.sh SERIAL [RUSTDESK_APK]
#
# Run it at the bench, after `adb install` of the till app and BEFORE `dpm set-device-owner`: the device
# owner blocks installs (no_install_apps). Without RUSTDESK_APK the pinned version is downloaded from
# GitHub. The APK is installed only when its SHA-256 is the pinned one.
#
# Then it grants, once and for good:
#   - WRITE_SECURE_SETTINGS to the till app, which turns RustDesk's accessibility service on and off
#     with a session (without it the technician sees the screen and cannot act);
#   - to RustDesk: the overlay permission, the battery exemption and the screen capture (PROJECT_MEDIA), which
#     let the till start the sharing without showing RustDesk and without Android's question (RS-D7, RS-D8).
#
# It ends with the settings to make by hand in RustDesk (the permanent password is one of them).
#
# RustDesk stays out of reach from the first start of the till as device owner (docs/android/REMOTE_SUPPORT.md).
# Tools: adb, curl, shasum or sha256sum. Exit: 0 done, 1 failure, 2 usage error or missing tool.
# ─────────────────────────────────────────────────────────────────
set -euo pipefail
export LC_ALL=C

VERSION="1.4.9"
SHA256="285b4f0735c000e5155b9a6f087b57744e46c960f4332963f51add1804982102"
URL="https://github.com/rustdesk/rustdesk/releases/download/$VERSION/rustdesk-$VERSION-aarch64-signed.apk"
RUSTDESK="com.carriez.flutter_hbb"

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
    sed -n '2,/^# ──*$/p' "${BASH_SOURCE[0]}" | sed '$d; s/^# \{0,1\}//'
    exit 0
fi
if [[ $# -lt 1 || $# -gt 2 ]]; then
    echo "usage: install_remote_support.sh SERIAL [RUSTDESK_APK]" >&2
    exit 2
fi
SERIAL="$1"
APK="${2:-}"

fail() { echo "install_remote_support: $*" >&2; exit 1; }
on_till() { adb -s "$SERIAL" "$@" </dev/null; }
sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

command -v adb >/dev/null || { echo "install_remote_support: adb not found" >&2; exit 2; }
[[ "$(on_till get-state 2>/dev/null)" == "device" ]] || fail "no device $SERIAL (adb devices)"

TILL=""
for candidate in dev.nuagemagique.pilipos dev.nuagemagique.pilipos.debug; do
    if on_till shell pm path "$candidate" >/dev/null 2>&1; then TILL="$candidate"; break; fi
done
[[ -n "$TILL" ]] || fail "install the till app first"

if on_till shell dumpsys user | grep -q "no_install_apps"; then
    fail "the till is already in the kiosk, which blocks installs: run this before dpm set-device-owner"
fi

if [[ -z "$APK" ]]; then
    WORK="$(mktemp -d)"
    trap 'rm -rf "$WORK"' EXIT
    APK="$WORK/rustdesk.apk"
    curl --fail --location --silent --show-error --output "$APK" "$URL"
fi
[[ -f "$APK" ]] || fail "no such file: $APK"
[[ "$(sha256 "$APK")" == "$SHA256" ]] || fail "$APK is not the pinned RustDesk $VERSION (SHA-256 differs)"

on_till install -r "$APK"
on_till shell pm grant "$TILL" android.permission.WRITE_SECURE_SETTINGS
on_till shell appops set --uid "$RUSTDESK" SYSTEM_ALERT_WINDOW allow
on_till shell appops set --uid "$RUSTDESK" PROJECT_MEDIA allow
# Android writes these two to disk only once in a while: a power cut before that would lose them.
on_till shell appops write-settings
on_till shell dumpsys deviceidle whitelist "+$RUSTDESK" >/dev/null

on_till shell dumpsys package "$TILL" | grep -q "WRITE_SECURE_SETTINGS: granted=true" ||
    fail "WRITE_SECURE_SETTINGS was not granted to $TILL"
cat <<NEXT
RustDesk $VERSION is on $SERIAL, ready for $TILL. Now, in RustDesk on the till:
  1. Settings: "Start on boot" on, "Floating window" off.
  2. Share screen, three dots: "Set permanent password" (a long one, another for each till), then "Use permanent password".
  3. Note the password in the password manager (the ID shows during the first session), never in a chat, a ticket or this repository.
Next: dpm set-device-owner, then restart the till.
NEXT
