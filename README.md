# tsc-links

Short links (`/{slug}` redirects) and an admin UI for links and monthly
expenses. One Rust crate built with [Topcoat](https://github.com/tokio-rs/topcoat):
server-rendered pages, Topcoat UI components on the shadcn theme in
`styles.css`, and Better Auth (tsc-users) handled on the server.

## Layout

| Path | What |
| --- | --- |
| `src/app.rs`, `src/app/` | Routes (module tree = URL tree): `/`, `/expenses`, `/{slug}` |
| `src/views/` | Page bodies, procedures (server functions) and form posts |
| `src/features/` | Server logic: auth, links, expenses, theme, flash toasts |
| `src/components/` | Topcoat UI components (`topcoat ui add …`) plus app components |
| `src/entities/`, `src/utils/` | SeaORM models, DB / Redis / id helpers |
| `migration/` | SeaORM migrations (`cargo run -p migration -- up`) |
| `api/vercel.rs` | Vercel function entry point |
| `tools/asset-bundle/` | Bundles Topcoat assets from a built binary (used by `build.sh`) |
| `public/` | Static files served by Vercel's CDN (favicon, robots.txt) |

## Local development

```sh
cp .env.example .env.local   # fill in PG_DATABASE_URL, PUBLIC_BETTER_AUTH_URL, …
cargo install topcoat-cli --version 0.12.1 --locked
topcoat dev --bin main       # builds, bundles assets, serves http://127.0.0.1:5779, reloads
```

Sign-in needs the tsc-users auth server on `PUBLIC_BETTER_AUTH_URL`. For UI
work without it, debug builds accept `DEV_FAKE_ADMIN=1`.

Format with `topcoat fmt --rustfmt` (formats Rust and the `view!` macro bodies).

## Assets

Tailwind CSS (compiled from `styles.css` by `build.rs`), the Topcoat runtime
script and icons are Topcoat *assets*: the binary only records asset ids, and
the files live in a separate bundle directory (`manifest.toml` + content-hashed
files). They are not embedded in the binary. The app serves them under
`/_topcoat/assets/*` with `Cache-Control: immutable`.

- `topcoat dev` / `topcoat asset bundle --bin main` write the bundle to
  `target/<profile>/assets/`, next to the executable.
- The Vercel function loads it from `dist/assets/` (see below).

A bundle must come from the same build as the binary that serves it.

## Deployment (Vercel)

`vercel.json` routes every path that is not a file in `public/` to the Rust
function `api/vercel.rs`. Vercel's Rust builder runs `build.sh` first, then
`cargo build --release --bin vercel` (a no-op by then):

1. `build.sh` builds `target/release/vercel` and runs `tools/asset-bundle` on it,
   writing `dist/assets/`.
2. `includeFiles: "dist/assets/**"` ships that bundle inside the function.

To reproduce the deployed artifacts locally:

```sh
./build.sh            # → target/release/vercel + dist/assets/
```

Pushes to `main` deploy production through the Vercel GitHub integration;
`vercel deploy` creates a preview from the working tree.
