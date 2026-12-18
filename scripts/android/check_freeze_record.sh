#!/usr/bin/env bash
# ─────────────────────────────────────────────────────────────────
# pili-pos - Android freeze record check (review finding P9)
#
# check_android_frozen.sh compares the tree with the freeze tag, which lives
# only on the release machine. This check needs no tag and runs in CI: it reads
# the frozen path list of check_android_frozen.sh (--list) and fails when a
# commit range changes a frozen path (an input of the :app release APK) without
# also changing the freeze record, docs/android/ANDROID_FREEZE.md. So every
# change of the certified APK inputs is written down next to the freeze it
# leaves, and a silent drift from the frozen build cannot pass CI.
#
# Usage: scripts/android/check_freeze_record.sh --base COMMIT [--head COMMIT]
#   HEAD defaults to HEAD. The range is BASE..HEAD (git diff BASE HEAD).
# Exit: 0 no frozen path changed, or the record changed with them;
#       1 frozen paths changed without the record;
#       2 bad usage, unknown commit, or the path list could not be read.
# ─────────────────────────────────────────────────────────────────
set -euo pipefail
export LC_ALL=C
export PATH="$HOME/.cargo/bin:$PATH"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
cd "$ROOT"

RECORD=docs/android/ANDROID_FREEZE.md

base=""
head=HEAD
while [[ $# -gt 0 ]]; do
    case "$1" in
    --base)
        base="${2:?--base needs a commit}"
        shift
        ;;
    --head)
        head="${2:?--head needs a commit}"
        shift
        ;;
    -h | --help)
        sed -n '2,/^set -euo/p' "${BASH_SOURCE[0]}" | sed '$d; s/^# \{0,1\}//'
        exit 0
        ;;
    *)
        echo "unknown argument: $1" >&2
        exit 2
        ;;
    esac
    shift
done

[[ -n "$base" ]] || {
    echo "--base is required" >&2
    exit 2
}
base_sha="$(git rev-parse -q --verify "$base^{commit}" 2>/dev/null)" || {
    echo "unknown commit: $base" >&2
    exit 2
}
head_sha="$(git rev-parse -q --verify "$head^{commit}" 2>/dev/null)" || {
    echo "unknown commit: $head" >&2
    exit 2
}

specs=()
list="$(bash scripts/android/check_android_frozen.sh --list)" || {
    echo "x could not read the frozen path list (check_android_frozen.sh --list)" >&2
    exit 2
}
while IFS= read -r s; do [[ -n "$s" ]] && specs+=("$s"); done <<<"$list"
[[ ${#specs[@]} -gt 0 ]] || {
    echo "x the frozen path list is empty" >&2
    exit 2
}

range="$(git rev-parse --short "$base_sha")..$(git rev-parse --short "$head_sha")"
changed="$(git diff --name-only "$base_sha" "$head_sha" -- "${specs[@]}")"
if [[ -z "$changed" ]]; then
    echo "no frozen path changed in $range"
    exit 0
fi

if [[ -n "$(git diff --name-only "$base_sha" "$head_sha" -- "$RECORD")" ]]; then
    echo "frozen paths changed in $range, with an update of $RECORD:"
    printf '  %s\n' $changed
    exit 0
fi

echo "x frozen paths (inputs of the Android release APK) changed in $range without an update of $RECORD:" >&2
printf '  %s\n' $changed >&2
echo "  Record the change in $RECORD (section \"Changes after the freeze\"), or revert it." >&2
exit 1
