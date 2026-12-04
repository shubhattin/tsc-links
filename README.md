# tsc-links

Short links (`/{slug}` redirects) plus an admin UI for links and monthly
expenses. One Rust crate built with [Topcoat](https://github.com/tokio-rs/topcoat):
server-rendered pages, with sign-in through the Better Auth server (tsc-users).

Conventions, quirks and deployment details for contributors are in
[AGENTS.md](AGENTS.md).

## Run locally

```sh
cp .env.example .env.local   # fill in PG_DATABASE_URL, PUBLIC_BETTER_AUTH_URL, …
cargo install topcoat-cli --version 0.12.1 --locked
topcoat dev --bin main       # http://127.0.0.1:5779, rebuilds on change
```

Migrations: `cargo run -p migration -- up`.

## Deploy

Pushes to `main` deploy to Vercel. Vercel runs `build.sh`, which builds the
function binary (`api/vercel.rs`) and its asset bundle (`dist/assets/`: CSS,
runtime JS, icons). Run `./build.sh` to produce the same artifacts locally.
