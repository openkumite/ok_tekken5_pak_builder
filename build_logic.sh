#!/bin/sh
# Also run from build.rs. Use a separate target directory to avoid the parent Cargo process's lock.
set -eu
cd "$(dirname "$0")"
rustup target add wasm32-wasip1 >/dev/null 2>&1 || true
export CARGO_TARGET_DIR="$PWD/target/logic"
# The engine runs WebAssembly vectors. They pose the fighters and the crowds.
CARGO_ENCODED_RUSTFLAGS="$(printf -- '--remap-path-prefix=%s=~\037-Ctarget-feature=+simd128' "$HOME")" cargo build --locked --profile dist --target wasm32-wasip1 -p tekken5_pak
built="$CARGO_TARGET_DIR/wasm32-wasip1/dist/tekken5_pak.wasm"
mkdir -p logic
cmp -s "$built" logic/tekken5.wasm || cp "$built" logic/tekken5.wasm
