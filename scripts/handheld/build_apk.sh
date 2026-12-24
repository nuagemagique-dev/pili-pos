#!/usr/bin/env bash
# Builds the APKs of the waiter app (Sunmi V3H) and checks what is inside.
#
#   scripts/handheld/build_apk.sh           builds the debug and the unsigned release APK, then checks both
#   scripts/handheld/build_apk.sh --check   checks APKs that are already built
#
# A release APK must hold nothing of the simulated payments: no activity, no code, no simulated provider in the
# library. The debug APK is searched for the same words, so a check that finds nothing because it looks badly fails.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out="$root/handheld/app/build/outputs/apk"

if [[ "${1:-}" != "--check" ]]; then
  (cd "$root/handheld" && ./gradlew --console=plain :app:assembleDebug :app:assembleRelease)
fi

python3 -I - "$out/debug/app-debug.apk" "$out/release/app-release-unsigned.apk" <<'PY'
import sys
import zipfile

WORDS = ["SIMULATE_PAYMENT", "SIM_SESSION", "SimulatorActivity"]
LIBRARY = "lib/arm64-v8a/libpos_handheld.so"


def found(path):
    """The simulator words in the manifest, the code and the libraries of an APK (UTF-8 or UTF-16)."""
    hits = set()
    with zipfile.ZipFile(path) as apk:
        names = apk.namelist()
        if LIBRARY not in names:
            sys.exit(f"{path}: no {LIBRARY}")
        if any(n.startswith("lib/") and not n.startswith("lib/arm64-v8a/") for n in names):
            sys.exit(f"{path}: a library for another processor")
        for name in names:
            if name.endswith((".dex", ".so")) or name == "AndroidManifest.xml":
                data = apk.read(name)
                for word in WORDS:
                    if word.encode() in data or word.encode("utf-16-le") in data:
                        hits.add((word, name))
    return hits


debug, release = sys.argv[1:]
missing = set(WORDS) - {word for word, _ in found(debug)}
if missing:
    sys.exit(f"The debug APK lacks {sorted(missing)}: this check would prove nothing")
if hits := found(release):
    sys.exit(f"The release APK contains the simulator: {sorted(hits)}")
print("APK check: ok, no simulated payment in the release")
PY
