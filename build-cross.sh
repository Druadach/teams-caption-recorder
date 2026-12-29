#!/usr/bin/env bash
# Cross-compile both Windows binaries from Linux (needs target + mingw-w64).
set -euo pipefail
cd "$(dirname "$0")"
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
rustup target add x86_64-pc-windows-gnu >/dev/null
cargo test
cargo build --release --target x86_64-pc-windows-gnu
mkdir -p dist
cp target/x86_64-pc-windows-gnu/release/teams-caption-recorder.exe dist/
cp target/x86_64-pc-windows-gnu/release/teams-caption-watchdog.exe dist/
ls -la dist/*.exe
