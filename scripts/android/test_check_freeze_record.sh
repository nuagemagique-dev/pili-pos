#!/usr/bin/env bash
# Self-test of scripts/android/check_freeze_record.sh. Works in a temporary
# clone of the current commit (the real repository is never changed):
#   empty range                                        -> 0
#   edit of an android/app/src/main file               -> 1
#   the same edit with an update of ANDROID_FREEZE.md  -> 0
#   edit of a crates/pos-engine file                   -> 1
#   edit of an android/app/src/test file               -> 0 (not an APK input)
#   edit of a ui/ file                                 -> 0 (Linux only)
#   edit of android/rust/Cargo.lock                    -> 1
#   no --base                                          -> 2
#   unknown --base                                     -> 2
# Needs cargo (cargo tree --offline, through check_android_frozen.sh --list)
# and the cached dependencies of android/rust.
set -uo pipefail
export LC_ALL=C
export PATH="$HOME/.cargo/bin:$PATH"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

fails=0
clone="$TMP/clone"
git clone -q --no-hardlinks "$ROOT" "$clone" || { echo "FAIL clone"; exit 1; }
cd "$clone" || exit 1
git config user.email test@example.invalid
git config user.name test
# The scripts under test are the working copies, so uncommitted edits are tested.
cp "$ROOT/scripts/android/check_freeze_record.sh" "$ROOT/scripts/android/check_android_frozen.sh" scripts/android/
git add scripts/android && git commit -q --allow-empty -m "scripts under test"
base="$(git rev-parse HEAD)"

run() { # <name> <want exit> [script arguments...]
    local name="$1" want="$2" got out
    shift 2
    out="$(bash scripts/android/check_freeze_record.sh "$@" 2>&1)"
    got=$?
    if [[ "$got" -eq "$want" ]]; then
        echo "PASS $name"
    else
        echo "FAIL $name (exit $got, want $want)"
        echo "$out" | tail -n 12 | sed 's/^/     /'
        fails=$((fails + 1))
    fi
}

# commit_edit <file>...: appends a comment line to each file and commits.
commit_edit() {
    local f
    for f in "$@"; do
        case "$f" in
        *.lock | *.toml | *.md) echo "# edit" >>"$f" ;;
        *) echo "// edit" >>"$f" ;;
        esac
    done
    git add -- "$@" && git commit -q -m edit
}

main_file="$(git ls-files 'android/app/src/main' | grep '\.kt$' | head -n 1)"
test_file="$(git ls-files 'android/app/src/test' | grep '\.kt$' | head -n 1)"
engine_file="$(git ls-files 'crates/pos-engine/src' | grep '\.rs$' | head -n 1)"
ui_file="$(git ls-files 'ui/src' | grep '\.ts$' | head -n 1)"
[[ -n "$main_file" && -n "$test_file" && -n "$engine_file" && -n "$ui_file" ]] || { echo "FAIL sample files"; exit 1; }

run empty-range 0 --base "$base"

commit_edit "$main_file"
run edit-app-main 1 --base "$base"
commit_edit docs/android/ANDROID_FREEZE.md
run edit-app-main-with-record 0 --base "$base"

git reset -q --hard "$base"
commit_edit "$engine_file"
run edit-engine 1 --base "$base"

git reset -q --hard "$base"
commit_edit "$test_file"
run edit-app-test 0 --base "$base"

git reset -q --hard "$base"
commit_edit "$ui_file"
run edit-ui 0 --base "$base"

git reset -q --hard "$base"
commit_edit android/rust/Cargo.lock
run edit-ffi-lock 1 --base "$base"

run no-base 2
run unknown-base 2 --base 0123456789abcdef0123456789abcdef01234567

if [[ $fails -eq 0 ]]; then
    echo "all passed"
else
    echo "$fails failed"
    exit 1
fi
