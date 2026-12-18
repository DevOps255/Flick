#!/usr/bin/env bash
# Regenerates the Kotlin bindings after changing crates/flick-ffi.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -p flick-ffi --features cli
case "$(uname -s)" in
  Darwin) library="${CARGO_TARGET_DIR:-target}/debug/libflick_ffi.dylib" ;;
  MINGW*|MSYS*|CYGWIN*) library="${CARGO_TARGET_DIR:-target}/debug/flick_ffi.dll" ;;
  *) library="${CARGO_TARGET_DIR:-target}/debug/libflick_ffi.so" ;;
esac
cargo run -q -p flick-ffi --features cli --bin uniffi-bindgen -- generate \
  --library "$library" --language kotlin \
  --out-dir android/app/src/main/java
