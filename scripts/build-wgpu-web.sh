#!/usr/bin/env sh
# Build the drafting window for browsers and webviews (ADR 0025).
#
# Writes crates/ses-wgpu-web/pkg/ (committed, so a normal `cargo build` of
# the server and desktop app needs no wasm toolchain). Run it after
# changing ses-units, ses-view, ses-shapes, ses-draw, ses-wgpu or ses-wgpu-web, and commit pkg/.
#
# Needs once:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version 0.2.130 --locked
set -eu
cd "$(dirname "$0")/.."
cargo build -p ses-wgpu-web --target wasm32-unknown-unknown --release
wasm-bindgen --target web --no-typescript \
  --out-dir crates/ses-wgpu-web/pkg \
  target/wasm32-unknown-unknown/release/ses_wgpu_web.wasm
# Smaller download when binaryen is installed; fine without.
if command -v wasm-opt >/dev/null 2>&1; then
  wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int \
    -o crates/ses-wgpu-web/pkg/ses_wgpu_web_bg.wasm \
    crates/ses-wgpu-web/pkg/ses_wgpu_web_bg.wasm
fi
ls -l crates/ses-wgpu-web/pkg
