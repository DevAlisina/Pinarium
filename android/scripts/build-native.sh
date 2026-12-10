#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
output="${1:?JNI output directory required}"
ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-}}"
: "${ndk:?Set ANDROID_NDK_HOME to the Android NDK directory}"
toolchain="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
core="target/aarch64-linux-android/release/libpinarium.so"
test -f "$core"
mkdir -p "$output/arm64-v8a"
cp "$core" "$output/arm64-v8a/libpinarium.so"
"$toolchain/aarch64-linux-android23-clang" -std=c11 -O2 -fPIC -shared \
    -Wall -Wextra -Werror -Wl,--no-undefined -Wl,-z,max-page-size=16384 \
    -Iinclude android/pinarium/src/main/cpp/pinarium_jni.c \
    -L"$output/arm64-v8a" -lpinarium \
    -Wl,-soname,libpinarium_jni.so -o "$output/arm64-v8a/libpinarium_jni.so"
"$toolchain/llvm-strip" --strip-unneeded "$output/arm64-v8a/libpinarium_jni.so"
for library in "$output/arm64-v8a/"*.so; do
    "$toolchain/llvm-readelf" -lW "$library" | python3 -c '
import sys
segments = [int(line.split()[-1], 16) for line in sys.stdin if line.strip().startswith("LOAD ")]
if not segments or min(segments) < 16384:
    raise SystemExit("ELF LOAD segments must be aligned to at least 16 KiB")
'
done
