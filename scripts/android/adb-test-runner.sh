#!/usr/bin/env bash
# Cargo's runner for x86_64-linux-android tests (CARGO_TARGET_X86_64_LINUX_ANDROID_RUNNER): pushes the test binary and the
# C++ runtime it links to the emulator, runs it there with the same arguments, and exits with its exit code.
set -euo pipefail
bin="$1"
shift
dir=/data/local/tmp/pyxee-tests
adb shell "mkdir -p $dir"
adb push -q "$bin" "$dir/" > /dev/null
if [ -n "${ANDROID_NDK_HOME:-}" ]; then
  adb push -q "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/x86_64-linux-android/libc++_shared.so" "$dir/" > /dev/null
fi
# The audio fixtures the tests read (pyxee_audio::test_fixtures), pushed once per run.
fixtures="$(cd "$(dirname "$0")/../.." && pwd)/crates/audio/tests/fixtures"
if [ "$(adb shell "[ -d $dir/fixtures ] && echo yes" | tr -d '\r')" != "yes" ]; then
  adb push -q "$fixtures" "$dir/" > /dev/null
fi
name="$(basename "$bin")"
args=""
for a in "$@"; do args="$args '${a//\'/\'\\\'\'}'"; done
# `adb shell` passes the remote exit code on (adb 1.0.32 and later).
adb shell "cd $dir && chmod 755 '$name' && TMPDIR=$dir HOME=$dir LD_LIBRARY_PATH=$dir PYXEE_TEST_FIXTURES=$dir/fixtures RUST_BACKTRACE=1 './$name' $args"
