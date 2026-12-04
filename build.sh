#!/usr/bin/env bash
# Run by Vercel's Rust builder before it compiles `api/vercel.rs`
# (`cargo build --release --bin vercel`, which is then a no-op).
#
# Builds the function binary, then bundles the Topcoat assets it references
# (Tailwind CSS, runtime script) into dist/assets. vercel.json ships that
# directory with the function via `includeFiles`. The bundle must come from
# the same binary that is deployed, so both steps use the release build.
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"

cargo build --release --bin vercel
rm -rf dist/assets
cargo run --quiet -p asset-bundle -- target/release/vercel dist/assets
ls -la dist/assets
