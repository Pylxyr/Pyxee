#!/usr/bin/env bash
# Prints the environment cargo needs to build for an Android target with the NDK, as `export` lines for `eval` or
# `$GITHUB_ENV` lines with `--github-env`: the C and C++ compilers the build scripts use (bundled SQLite, the decoder
# shim, Signalsmith Stretch, ring, aws-lc), the archiver and the linker. The app's Gradle build sets these itself
# (`android/engine/build.gradle.kts`); this is for `cargo clippy`, `cargo test` and the like.
# Usage: scripts/android/ndk-env.sh <aarch64-linux-android|armv7-linux-androideabi|x86_64-linux-android> [--github-env]
set -euo pipefail

target="${1:?usage: ndk-env.sh <target triple> [--github-env]}"
api="${PYXEE_ANDROID_API:-26}"
ndk="${ANDROID_NDK_HOME:-${NDK_HOME:-${ANDROID_NDK_ROOT:-}}}"
if [ -z "$ndk" ] || [ ! -d "$ndk/toolchains/llvm" ]; then
  echo "error: set ANDROID_NDK_HOME to the Android NDK" >&2
  exit 1
fi
bin="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
case "$target" in
  aarch64-linux-android) clang="aarch64-linux-android$api-clang" ;;
  armv7-linux-androideabi) clang="armv7a-linux-androideabi$api-clang" ;;
  x86_64-linux-android) clang="x86_64-linux-android$api-clang" ;;
  *) echo "error: not an Android target: $target" >&2; exit 1 ;;
esac
under="${target//-/_}"
upper="$(printf '%s' "$under" | tr '[:lower:]' '[:upper:]')"
vars=(
  "LIBCLANG_PATH=$bin/../lib"
  "BINDGEN_EXTRA_CLANG_ARGS=--target=${clang%-clang} --sysroot=$bin/../sysroot"
  "CC_$under=$bin/$clang"
  "CXX_$under=$bin/$clang++"
  "AR_$under=$bin/llvm-ar"
  "CARGO_TARGET_${upper}_LINKER=$bin/$clang"
)
for v in "${vars[@]}"; do
  if [ "${2:-}" = "--github-env" ]; then
    printf '%s\n' "$v"
  else
    printf 'export %q\n' "$v"
  fi
done
