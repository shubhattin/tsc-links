# tsc-links

Short links (`/{slug}` redirects) plus an admin UI for links and monthly
expenses. One Rust crate: [Leptos](https://leptos.dev) (SSR + hydration) on
axum, with [rust-ui](https://leptos.rust-ui.com) components and
[leptos-fetch](https://docs.rs/leptos-fetch) for data. Sign-in goes through
the Better Auth server (tsc-users).

Conventions, quirks and deployment details for contributors are in
[AGENTS.md](AGENTS.md).

## Run locally

```sh
cp .env.example .env.local        # fill in PG_DATABASE_URL, PUBLIC_BETTER_AUTH_URL, …
cargo install cargo-leptos --locked
cargo leptos watch --split        # http://127.0.0.1:5779, rebuilds on change
```

Migrations: `cargo run -p migration -- up`.

## Deploy

Pushes to `main` deploy to Vercel. `scripts/vercel-build.sh` builds the
browser bundle (WASM, JS, CSS) into `target/site`, which Vercel serves as
static files; Vercel's Rust builder compiles the server function
(`api/vercel.rs`).
