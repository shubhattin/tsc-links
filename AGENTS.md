# AGENTS.md

Notes for anyone (human or agent) changing this repo. The README covers what
the app is and how to run it; this file covers conventions and the quirks
found while building it.

## Stack

- One Rust crate: **Leptos 0.8** (full SSR + hydration) on **axum 0.8**
  through `leptos_axum`. Built with **cargo-leptos 0.3** (server binary +
  WASM bundle + Tailwind CSS).
- **leptos-fetch 0.4** (TanStack-Query-like cache) in front of the server
  functions. It's used on purpose, as a testbed for query keys, caching and
  invalidation.
- UI primitives come from **rust-ui** (https://leptos.rust-ui.com, `ui add`,
  see `ui_config.toml`), restyled with the old shadcn-svelte class strings.
- SeaORM 2 on Postgres, Redis slug cache, Better Auth (tsc-users) for auth.
- Stable Rust 1.100 (`rust-toolchain.toml`, with the wasm32 target). Don't
  add crates that enable `leptos/nightly` (rust-ui's `leptos_ui` and `icons`
  do, which is why their bits are vendored, see below).

## Layout

- `src/app.rs`: HTML shell, `App`, routes. New top-level routes must be added
  to `RESERVED` in `src/utils/slug.rs`, or a short link could shadow them.
- `src/pages/`: route components. `/expenses` is a **lazy route**
  (`#[lazy_route]`): `cargo leptos build --split` puts its code in a separate
  WASM chunk. Hydration uses `hydrate_lazy`.
- `src/api/`: `#[server]` functions and the DTOs both sides share.
  `ApiError` (`api/error.rs`) is the error type of every server function;
  its messages are shown to users.
- `src/queries.rs`: leptos-fetch query scopes (one per list).
- `src/components/`: app components; `components/ui/` is the primitive
  layer (rust-ui based).
- `src/server/` (`ssr` only): state, auth extractors, DB entities, Redis,
  and the axum routes that aren't Leptos.
- `src/utils/`: shared by server and browser (slug rules, money/month
  helpers, SSR-safe browser helpers).

## Features and cfgs

- `ssr` is a **default** feature because Vercel's Rust builder runs a plain
  `cargo build --release --bin vercel`. cargo-leptos builds the WASM with
  `lib-default-features = false` + `hydrate`.
- Server-only code goes behind `#[cfg(feature = "ssr")]`; browser-only code
  (web_sys, timers, localStorage) behind `#[cfg(feature = "hydrate")]`.
  Effects only run in the browser, but `on_cleanup` also runs on the server:
  never touch `document()` there unguarded.
- Check both sides:
  `cargo check --lib` and
  `cargo check --lib --no-default-features --features hydrate --target wasm32-unknown-unknown`.

## axum vs Leptos

- axum owns only what Leptos can't express (`src/server/init.rs`):
  `/{slug}` redirects, `GET /api/expenses/{id}/invoice` (raw bytes), and the
  fallback (static files from `target/site`, then the plain 404 page).
- Everything else is pages and server functions registered by
  `leptos_routes_with_context`, wrapped in `server::auth::session_layer`.
- **Server function URLs are fixed** with `#[server(endpoint = "…")]`
  (`/api/<endpoint>`). Without it the URL includes a hash of the build
  directory, and Vercel builds the WASM and the server separately.
- `.cargo/config.toml` sets `LEPTOS_OUTPUT_NAME` for every build: Leptos
  picks the WASM file name (`tsc_links.wasm` vs `tsc_links_bg.wasm`) from it
  at compile time.

## Auth

- `server::auth::{CurrentUser, AdminUser}` are axum `FromRequestParts`
  extractors. axum routes take them as arguments; server functions call
  `api::auth::require_admin()`, which runs `AdminUser` on the request `Parts`
  leptos_axum keeps in context. **Every admin server function calls it
  first**: the page gate (`AdminGate`) is UX only.
- `AdminUser` also refuses cross-site writes (`Sec-Fetch-Site`), since the
  auth cookies are `SameSite=None`.
- `session_layer` memoizes the Better Auth `get-session` lookup per request
  (an `Arc` in request extensions, shared with the cloned `Parts`) and
  relays its session-refresh `Set-Cookie` headers. It resolves the session
  *before* the handler, because streamed SSR sends headers early.
- Sign-in / sign-out are server functions: the server calls Better Auth with
  an `Origin` header and relays its cookies through `ResponseOptions`.
  Better Auth wants `callbackURL` / `errorCallbackURL` spelled exactly so.
- Debug builds accept `DEV_FAKE_ADMIN=1` (every request is an admin);
  release builds compile it out. Locally, tsc-users runs on
  `localhost:5188` (`bun run dev` in that repo).

## Data flow (leptos-fetch)

- Read with `client.resource(scope, || key)` inside `Suspense`/`Transition`.
  Resources load during SSR and hydrate from the streamed cache.
- After a write, patch the cache with the row the server returns
  (`update_query`), or invalidate (`invalidate_query`,
  `invalidate_query_scope` for every month). Optimistic updates: patch first,
  roll back on error (link toggle).
- Prefetch with `prefetch_query` (the month arrows do it on hover).
- Sign-out clears the whole client (`client.clear()`).

## Leptos quirks hit here

- **Component-local state inside a re-rendered list dies on refetch.** When
  a resource refetches, the view is rebuilt onto the old DOM, and the old
  event listeners keep pointing at the old (disposed) signals, so clicks
  silently do nothing. Render such lists with a keyed `<For>` (the expense
  cards are keyed by their content, links by `(id, updated_at, enabled)`).
- Comparisons in attribute values need braces:
  `disabled={move || a >= b}` (a bare `>` ends the tag in `view!`).
- A `ViewFn` prop renders once; wrap it (`{move || value.run()}`) to make
  it reactive.
- Values captured by `ChildrenFn` (dialog bodies, `Show` children) must be
  `Copy`: wrap strings in `StoredValue`.
- `requestAnimationFrame` is paused in background tabs: the floating
  panels and dialog focus use short `set_timeout`s instead.
- Hydration must match: anything that depends on the browser (theme choice,
  `location.host`) is computed the same way on both sides
  (`utils::browser::current_host`) or set in an effect after hydration.
- Hydration keeps the server's attributes. `subscribe_is_fetching` can be
  `true` while SSR renders (on Vercel it is), and the browser's signal then
  stays `false`: the refresh button was stuck disabled and spinning. Wrap
  fetch-state UI in `utils::browser::after_hydration`.
- `Suspense` shows its fallback again on every refetch; `Transition` only
  before its first render. The admin gate and the expenses month content
  are `Transition`s (a gate `Suspense` blanked the page on refresh). For a
  skeleton on uncached keys only (a new month), use `subscribe_is_loading`:
  it is `true` only while a key with no cached value loads.

## UI primitives (`components/ui`)

- Class strings are the old shadcn-svelte ("rhea") ones, so the app looks
  like the SvelteKit version. `style/tailwind.css` holds the old theme
  tokens plus shadcn's custom variants (`data-open:`, `data-checked:`, …).
- rust-ui's interactive components (dialog, dropdown, popover, select,
  switch, sonner) keep their own state or use inline `<script>`s. Here they
  are **controlled**: `open`/`checked` signals plus callbacks.
- Overlays portal to `<body>`. `dialog::use_layer` keeps a stack so Escape
  closes only the innermost overlay and scroll stays locked while any modal
  is open. Floating panels are `position: fixed` next to their trigger.
- `clx!` is vendored from rust-ui's `leptos_ui` (`ui/macros.rs`). Icons come
  from `icondata_lu` through `ui/icon.rs`.
- `ui add <name>` writes rust-ui's original component into
  `src/components/ui/<name>.rs`. Adding a component that already exists
  overwrites the adapted version, so add new ones only and adapt them the
  same way (classes, controlled state, stable imports).

## Domain conventions

- Money is integer minor units (paise / cents); format and parse with the
  helpers in `utils/expenses.rs`, never floats. Only ₹ is summed; billed
  USD/EUR amounts are per-bill reference values.
- "Today" and the current month use IST (`+05:30`) on both sides.
- `/expenses` URLs are canonical: the current month and the default filter
  (`billed`) have no params; other shapes are rewritten with `replace`.
- Invoices are `bytea` in Postgres (TOAST already compresses them with lz4;
  app-level gzip/brotli was measured and isn't worth it yet). The preview
  dialog shows PDFs in an `<iframe>` where the browser has an inline viewer
  (desktop) and draws them with pdf.js elsewhere (phones: Chrome on Android
  only offers "Open"). pdf.js is vendored in `public/vendor/pdfjs-<version>/`
  and called through `js_sys` (`components/expenses/invoice.rs`): to upgrade,
  add a new versioned folder and change `BASE`, never overwrite in place
  (Cloudflare caches `.js`/`.mjs` in browsers for hours).

## Commands

```sh
cargo leptos watch --split          # dev server on 127.0.0.1:5779 with reload
cargo leptos build --release --split
cargo test --lib                    # unit tests (ssr side)
cargo clippy --workspace --all-targets
cargo fmt --all
cargo run -p migration -- up        # migrations
```

cargo-leptos needs the `tailwindcss` standalone CLI on `PATH` if it was
installed without its download feature (Arch's package): get it from the
Tailwind releases.

## Deployment (Vercel)

- Pushes to `main` deploy production (GitHub integration). `vercel deploy`
  makes a preview from the working tree.
- `scripts/vercel-build.sh` (the `buildCommand`) installs rustup and a
  prebuilt cargo-leptos, then runs
  `cargo leptos build --release --split --frontend-only` into `target/site`,
  the static output directory (`/pkg/*`, favicon, robots). Vercel's CDN
  serves those before the rewrites.
- Vercel's Rust builder then compiles `api/vercel.rs` (`vercel_runtime`'s
  axum layer around the same router). `includeFiles` ships
  `target/site/pkg/__wasm_split_manifest.json`, which SSR reads to preload
  the lazy chunk.
- `/pkg/*` file names are content-hashed in the Vercel build
  (`LEPTOS_HASH_FILES=true`). Cloudflare sits in front and gives `.js`/`.css`
  a 4-hour browser TTL but not `.wasm`, so with fixed names a browser could
  run a cached `tsc_links.js` against a newer `tsc_links.wasm` after a
  deploy: the page rendered but never hydrated. The script copies
  cargo-leptos' `target/release/hash.txt` to `target/vercel/hash.txt`
  (shipped by `includeFiles`); `server::init::leptos_options` points Leptos
  at it, and the shell links the CSS with `HashedStylesheet`. Local dev
  stays unhashed.
- `vercel.json` needs an explicit `/` rewrite: `/:path*` does not match the
  root.
- `vercel_runtime` buffers responses, so streamed SSR arrives in one piece
  on Vercel (it still works, just without early flushes).
- Previews are behind Vercel Authentication: probe them with
  `vercel curl <path> --deployment <url>`.
- Sign-in cannot work on `*.vercel.app` previews: the auth cookies belong to
  `.thesanskritchannel.org`.
- Preview env vars point at a different database than production.

## Local gotchas

- Without a reachable Redis, startup waits ~3s for the connection timeout
  (the cache is then disabled).
- Stop a dev server started outside cargo-leptos with `pkill -x main`.
