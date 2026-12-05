#!/usr/bin/env bash
# Vercel `buildCommand`: builds the browser side (WASM + JS + CSS, with the
# lazily loaded /expenses chunk) into target/site, Vercel's static output
# directory. The server is built afterwards by Vercel's Rust builder
# (`cargo build --release --bin vercel`, `ssr` is a default feature).
#
# Vercel's build image has no Rust: install rustup (rust-toolchain.toml picks
# the toolchain and the wasm32 target) and a prebuilt cargo-leptos, which
# downloads wasm-bindgen, wasm-opt and Tailwind itself. (musl build: the
# image's glibc is too old for the gnu one.)
set -euo pipefail

CARGO_LEPTOS_VERSION=0.3.11

TOOLS="$HOME/.local/bin"
mkdir -p "$TOOLS"
export PATH="$TOOLS:$HOME/.cargo/bin:$PATH"
if ! command -v rustup >/dev/null; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
fi
rustup toolchain install  # the one in rust-toolchain.toml
rustup target add wasm32-unknown-unknown

if ! command -v cargo-leptos >/dev/null || ! cargo-leptos --version | grep -q "$CARGO_LEPTOS_VERSION"; then
  tmp=$(mktemp -d)
  asset="cargo-leptos-x86_64-unknown-linux-musl.tar.gz"
  base="https://github.com/leptos-rs/cargo-leptos/releases/download/v${CARGO_LEPTOS_VERSION}"
  (cd "$tmp" && curl -sSLf -O "$base/$asset" -O "$base/$asset.sha256" && sha256sum --quiet -c "$asset.sha256" 2>/dev/null && tar -xzf "$asset")
  install -m755 "$tmp/cargo-leptos-x86_64-unknown-linux-musl/cargo-leptos" "$TOOLS/cargo-leptos"
fi

rm -rf target/site target/vercel
# Content-hashed `/pkg/*` file names: each deploy gets new URLs, so a browser
# never pairs a cached `tsc_links.js` with a newer `tsc_links.wasm`
# (Cloudflare caches JS/CSS for hours in the browser, not .wasm). The server
# reads the names from the hash file (`server::init::VERCEL_HASH_FILE`).
LEPTOS_HASH_FILES=true cargo leptos build --release --split --frontend-only
install -D -m644 target/release/hash.txt target/vercel/hash.txt
cat target/vercel/hash.txt
ls -la target/site target/site/pkg
