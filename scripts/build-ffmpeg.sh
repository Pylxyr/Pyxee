#!/usr/bin/env bash
# Builds the minimal static FFmpeg (libavformat/avcodec/swresample/avutil) that Pyxee links in-process.
# Usage: scripts/build-ffmpeg.sh <install-prefix> [work-dir]
#
# One script for Linux (tested in CI-less sandboxes), Windows (MSYS2 bash with the MSVC tools on
# PATH, PYXEE_FF_TOOLCHAIN=msvc; `cargo xtask ffmpeg` sets this up) and Android (cross-compiled with
# the NDK: PYXEE_FF_TARGET=<Rust target triple>, PYXEE_FF_NDK=<NDK folder>, PYXEE_FF_API=<minimum API
# level>; `cargo xtask ffmpeg --target <triple>` sets this up). LGPL only: no --enable-gpl, no
# --enable-nonfree, no external libraries. Audio decode only: no programs, filters, devices, network.
set -euo pipefail

# Pinned by commit, not tag: a tag can move, a commit cannot.
FFMPEG_TAG="n8.1.4"
FFMPEG_COMMIT="b591b1fc0f69af869a2462963b96ef8aeeb456b6"
FFMPEG_URL="https://github.com/FFmpeg/FFmpeg.git"

prefix="${1:?usage: build-ffmpeg.sh <install-prefix> [work-dir]}"
# FFmpeg's configure stops with a long message when these are missing; say it up front (Linux: apt install nasm make).
# nasm assembles the x86 code; an ARM build (Android) uses the compiler's own assembler.
tools="make git"
case "${PYXEE_FF_TARGET:-x86}" in aarch64-* | armv7-*) ;; *) tools="nasm $tools" ;; esac
for tool in $tools; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "error: '$tool' is required to build FFmpeg but was not found on PATH." >&2
    exit 1
  fi
done
work="${2:-}"
# MSYS2: turn Windows paths (D:/repo/...) into MSYS ones (/d/repo/...), which configure and make handle best.
if command -v cygpath >/dev/null 2>&1; then
  prefix="$(cygpath -u "$prefix")"
  if [ -n "$work" ]; then work="$(cygpath -u "$work")"; fi
fi
work="${work:-${prefix}.build}"
src="$work/src"
mkdir -p "$prefix" "$work"

flags=(
  --disable-everything --disable-autodetect --disable-programs --disable-doc
  --disable-avdevice --disable-avfilter --disable-swscale --disable-network
  --disable-debug --disable-shared --enable-static --enable-pic
  --enable-avcodec --enable-avformat --enable-avutil --enable-swresample
  # HTTP stays in Rust (HttpRangeSource feeds libavformat through callbacks), so no protocols at all.
  --enable-demuxer=matroska,mov,ogg,mp3,flac,wav,aac,aiff
  --enable-parser=opus,aac,mpegaudio,flac,vorbis
  --enable-decoder=opus,aac,mp3float,flac,vorbis,alac,pcm_s16le,pcm_s16be,pcm_s24le,pcm_s24be,pcm_s32le,pcm_s32be,pcm_f32le,pcm_f64le,pcm_u8
)
# Optional, for a build that runs on the machine that made it (the Arch package): decode with this CPU's own
# instructions, e.g. PYXEE_FF_MARCH=native or x86-64-v3. Unset, nothing changes (the Windows installer never sets it).
if [ -n "${PYXEE_FF_MARCH:-}" ]; then
  flags+=("--extra-cflags=-O3 -march=${PYXEE_FF_MARCH}")
fi
# Android: the same libraries, cross-compiled with the NDK's clang for the app's minimum API level. The configure
# flags above are unchanged; these only say what to build for and with what.
if [ -n "${PYXEE_FF_TARGET:-}" ]; then
  ndk="${PYXEE_FF_NDK:?PYXEE_FF_NDK must name the Android NDK folder}"
  api="${PYXEE_FF_API:?PYXEE_FF_API must name the minimum Android API level}"
  case "$(uname -s)" in
    Linux) host_tag=linux-x86_64 ;;
    Darwin) host_tag=darwin-x86_64 ;;
    # make hands the compiler's path to sh, which would eat a Windows path's backslashes.
    MINGW* | MSYS*) host_tag=windows-x86_64; ndk="$(cygpath -u "$ndk")" ;;
    *) echo "error: no NDK toolchain for $(uname -s)" >&2; exit 1 ;;
  esac
  ndk_bin="$ndk/toolchains/llvm/prebuilt/$host_tag/bin"
  case "$PYXEE_FF_TARGET" in
    aarch64-linux-android) arch=aarch64; cpu=armv8-a; clang="aarch64-linux-android$api-clang"; extra=(--enable-neon) ;;
    # ARMv7 with NEON: every armeabi-v7a device Android 8.0 runs on has it.
    armv7-linux-androideabi) arch=arm; cpu=armv7-a; clang="armv7a-linux-androideabi$api-clang"; extra=(--enable-neon --enable-thumb) ;;
    x86_64-linux-android) arch=x86_64; cpu=x86-64; clang="x86_64-linux-android$api-clang"; extra=() ;;
    *) echo "error: no Android FFmpeg build for $PYXEE_FF_TARGET" >&2; exit 1 ;;
  esac
  if [ ! -x "$ndk_bin/$clang" ]; then
    echo "error: $ndk_bin/$clang not found (is $ndk an NDK of API level $api or later?)" >&2
    exit 1
  fi
  flags+=(
    --enable-cross-compile --target-os=android --arch="$arch" --cpu="$cpu"
    --cc="$ndk_bin/$clang" --ar="$ndk_bin/llvm-ar" --nm="$ndk_bin/llvm-nm"
    --ranlib="$ndk_bin/llvm-ranlib" --strip="$ndk_bin/llvm-strip"
    "${extra[@]}"
  )
  # configure also checks a compiler for the build machine. MSYS2 has none, and nothing this build makes runs on the
  # build machine, so the target clang (with its own headers) is enough to pass that check.
  case "$(uname -s)" in MINGW* | MSYS*) flags+=(--host-cc="$ndk_bin/$clang") ;; esac
fi
if [ "${PYXEE_FF_TOOLCHAIN:-}" = "msvc" ]; then
  flags+=(--toolchain=msvc)
  # cl with no flag links the static C runtime (LIBCMT), while Rust and the C shim link the dynamic one (MSVCRT).
  # Mixed, the linker warns (LNK4098) and the process carries two C runtimes. Build FFmpeg against the dynamic one too.
  flags+=("--extra-cflags=-MD")
  # MSYS2's coreutils `link.exe` would shadow the MSVC linker (FFmpeg's documented MSVC setup moves it aside).
  if [ -f /usr/bin/link.exe ]; then mv /usr/bin/link.exe /usr/bin/link.exe.bak; fi
fi

stamp="$(printf '%s\n' "$FFMPEG_COMMIT" "${flags[@]}" | sha256sum | cut -d' ' -f1)"
if [ -f "$prefix/pyxee-ffmpeg.stamp" ] && [ "$(cat "$prefix/pyxee-ffmpeg.stamp")" = "$stamp" ]; then
  echo "FFmpeg already built at $prefix (flags and commit unchanged)"
  exit 0
fi

# A source folder left by an earlier run (a restored CI cache of target/ keeps one) can be at another commit: start over
# from the pinned one instead of stopping. The check below still refuses anything that is not that exact commit.
if [ -d "$src/.git" ] && [ "$(git -C "$src" rev-parse HEAD 2>/dev/null || true)" != "$FFMPEG_COMMIT" ]; then
  echo "note: $src is not at the pinned commit; fetching it again"
  rm -rf "$src" "$work/obj"
fi
if [ ! -d "$src/.git" ]; then
  git clone --depth 1 --branch "$FFMPEG_TAG" "$FFMPEG_URL" "$src"
fi
got="$(git -C "$src" rev-parse HEAD)"
if [ "$got" != "$FFMPEG_COMMIT" ]; then
  echo "error: FFmpeg source is at $got, expected $FFMPEG_COMMIT. Delete $src and retry." >&2
  exit 1
fi

# FFmpeg's make recompiles an object only when its source or a header changes, never when the compiler flags do. Objects
# left by a build with other flags would be archived beside the new ones (an MSVC build with -MD that still holds -MT
# objects, or -march=native code in a generic build). So objects compiled with other flags, or with none recorded, are
# thrown away; an interrupted build with the same flags keeps its objects and carries on.
objstamp="$work/obj/pyxee-flags.stamp"
if [ -d "$work/obj" ] && [ "$(cat "$objstamp" 2>/dev/null || true)" != "$stamp" ]; then
  echo "note: $work/obj was compiled with other flags; compiling everything again"
  rm -rf "$work/obj"
fi
mkdir -p "$work/obj"
echo "$stamp" > "$objstamp"
cd "$work/obj"
"$src/configure" --prefix="$prefix" "${flags[@]}"
# Refuse anything that is not LGPL-only.
if grep -q '^#define CONFIG_GPL 1' config.h || grep -q '^#define CONFIG_NONFREE 1' config.h; then
  echo "error: the build is not LGPL-only" >&2
  exit 1
fi
make -j"$(nproc 2>/dev/null || echo 2)"
make install
echo "$stamp" > "$prefix/pyxee-ffmpeg.stamp"
echo "FFmpeg $FFMPEG_TAG installed to $prefix"
