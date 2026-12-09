#!/usr/bin/env bash
# What android.yml's `emulator` job runs once the emulator is up: the Rust tests built for x86_64-linux-android (through
# adb-test-runner.sh), then the debug app with two songs on the phone, driven by emulator-check.mjs.
#   on-emulator.sh <songs-dir> <driver-dir> <out-dir>
set -uo pipefail
songs="$1"
driver="$2"
out="$3"
mkdir -p "$out"
status=0

eval "$(scripts/android/ndk-env.sh x86_64-linux-android)"
adb shell rm -rf /data/local/tmp/pyxee-tests
export CARGO_TARGET_X86_64_LINUX_ANDROID_RUNNER="$PWD/scripts/android/adb-test-runner.sh"
cargo test --workspace --exclude xtask --locked --target x86_64-linux-android --no-fail-fast 2>&1 | tee "$out/rust-tests.txt"
[ "${PIPESTATUS[0]}" -eq 0 ] || status=1

adb install -r -g crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk || exit 1
adb shell mkdir -p /sdcard/Music/PyxeeCheck
adb push "$songs"/*.ogg /sdcard/Music/PyxeeCheck/
adb shell content call --method scan_volume --uri content://media --arg external_primary
adb shell monkey -p dev.pyxee.app -c android.intent.category.LAUNCHER 1
node "$driver/emulator-check.mjs" "$out" || status=1
adb logcat -d > "$out/logcat.txt"
exit "$status"
