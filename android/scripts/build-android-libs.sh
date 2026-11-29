#!/usr/bin/env bash
# Builds libflick_ffi.so for every Android ABI and drops it where Gradle packages it.
# Needs the Android NDK (ANDROID_NDK_HOME) and: rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
set -euo pipefail
cd "$(dirname "$0")/../.."
command -v cargo-ndk >/dev/null || cargo install cargo-ndk --locked
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 \
  -o android/app/src/main/jniLibs \
  build -p flick-ffi --release

# Copy libc++_shared.so from NDK if available
if [ -n "${ANDROID_NDK_HOME:-}" ] && [ -d "$ANDROID_NDK_HOME" ]; then
  ndk_lib="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt"
  sysroot=$(find "$ndk_lib" -name "sysroot" -type d | head -n 1)
  if [ -n "$sysroot" ]; then
    cp -f "$sysroot/usr/lib/aarch64-linux-android/libc++_shared.so" "android/app/src/main/jniLibs/arm64-v8a/" 2>/dev/null || true
    cp -f "$sysroot/usr/lib/arm-linux-androideabi/libc++_shared.so" "android/app/src/main/jniLibs/armeabi-v7a/" 2>/dev/null || true
    cp -f "$sysroot/usr/lib/x86_64-linux-android/libc++_shared.so" "android/app/src/main/jniLibs/x86_64/" 2>/dev/null || true
  fi
fi
