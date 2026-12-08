# Build the drafting window for browsers and webviews (ADR 0025).
# Windows twin of build-wgpu-web.sh; writes crates/ses-wgpu-web/pkg/.
#
# Needs once:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version 0.2.130 --locked
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
cargo build -p ses-wgpu-web --target wasm32-unknown-unknown --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
wasm-bindgen --target web --no-typescript `
  --out-dir crates/ses-wgpu-web/pkg `
  target/wasm32-unknown-unknown/release/ses_wgpu_web.wasm
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if (Get-Command wasm-opt -ErrorAction SilentlyContinue) {
  wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int `
    -o crates/ses-wgpu-web/pkg/ses_wgpu_web_bg.wasm `
    crates/ses-wgpu-web/pkg/ses_wgpu_web_bg.wasm
}
Get-ChildItem crates/ses-wgpu-web/pkg
