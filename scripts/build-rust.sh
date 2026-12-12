#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
cd "$ROOT"
case "${1:-}" in device) BIN=xiaoai-device;; audio) BIN=xiaoai-audio-client;; *) echo 'Usage: sh scripts/build-rust.sh device|audio' >&2;exit 2;; esac
export CARGO_ZIGBUILD_CACHE_DIR=${CARGO_ZIGBUILD_CACHE_DIR:-$ROOT/target/toolchain-cache}
export ZIG_GLOBAL_CACHE_DIR=${ZIG_GLOBAL_CACHE_DIR:-$ROOT/target/zig-global-cache}
export ZIG_LOCAL_CACHE_DIR=${ZIG_LOCAL_CACHE_DIR:-$ROOT/target/zig-local-cache}
command -v zig >/dev/null 2>&1 || { echo 'Missing Zig.' >&2;exit 1; }
command -v cargo-zigbuild >/dev/null 2>&1 || { echo 'Missing cargo-zigbuild.' >&2;exit 1; }
if [ -d "$ROOT/target/toolchain-cache/zig-lib-$(zig version)" ]; then
  export ZIG_LIB_DIR=${ZIG_LIB_DIR:-$ROOT/target/toolchain-cache/zig-lib-$(zig version)}
fi
case "${2:-xiaomi}" in
  xiaomi) RUST_TARGET=armv7-unknown-linux-gnueabihf.2.25; ELF_TARGET=armv7-unknown-linux-gnueabihf ;;
  rk3308) [ "$BIN" = xiaoai-device ] || exit 2; RUST_TARGET=aarch64-unknown-linux-musl; ELF_TARGET=$RUST_TARGET ;;
  *) echo 'Unknown speaker build profile' >&2; exit 2 ;;
esac
cargo +1.96.0 zigbuild --release --locked --target "$RUST_TARGET" -p "$BIN" --bin "$BIN"
python3 scripts/check-elf.py "target/$ELF_TARGET/release/$BIN"
