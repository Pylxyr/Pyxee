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
# Two engine tests measure timing and can miss under load (dev:docs/engine.md): a failed run is run once more, and only a
# second failure counts.
run_tests() {
  cargo test --workspace --exclude xtask --locked --target x86_64-linux-android --no-fail-fast 2>&1 | tee "$1"
  return "${PIPESTATUS[0]}"
}
if ! run_tests "$out/rust-tests.txt"; then
  echo "::warning::Rust tests failed on the emulator; running them once more."
  run_tests "$out/rust-tests-again.txt" || status=1
fi

adb install -r -g crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk || exit 1
adb shell mkdir -p /sdcard/Music/PyxeeCheck
adb push "$songs"/*.ogg /sdcard/Music/PyxeeCheck/
adb shell content call --method scan_volume --uri content://media --arg external_primary
adb shell monkey -p dev.pyxee.app -c android.intent.category.LAUNCHER 1
# A hard limit: whatever hangs in the check, the job goes on to collect the logs.
if ! timeout 900 node "$driver/emulator-check.mjs" "$out"; then
  status=1
  # The app's own log lines, in the job's log (the artifact has all of it).
  pid="$(adb shell pidof dev.pyxee.app | tr -d '\r')"
  [ -n "$pid" ] && adb logcat -d --pid="$pid" | tail -n 200
fi
adb logcat -d > "$out/logcat.txt"
exit "$status"
