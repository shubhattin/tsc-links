# AGENTS.md

Notes for anyone (human or agent) changing this repo. The README covers what
the app is and how to run it; this file covers conventions and the quirks
found while building it.

## Stack

- One Rust crate on [Topcoat](https://github.com/tokio-rs/topcoat) **0.12.1**
  (pinned). Topcoat's `main` branch has breaking changes since that release:
  read docs and source at the `v0.12.1` tag, not `main`. Its `llms.txt` is a
  good API overview.
- SeaORM 2 on Postgres, Redis slug cache, Better Auth (tsc-users) for auth.
- Rust toolchain pinned to 1.100 (`rust-toolchain.toml`; Topcoat needs ≥ 1.99).

## Where things go

- `src/app.rs` + `src/app/`: the module tree **is** the URL tree
  (`module_router!()`). Keep page functions here; nothing else.
- `src/views/`: page bodies, procedures (`#[procedure]`), form-post routes.
- `src/features/`: server logic with no markup (DB, auth, validation).
- `src/components/`: Topcoat UI components (copied in by `topcoat ui add`,
  tracked in `components.toml`) plus app components (`toast`, `copy_button`,
  `app_header`, …). Registry components may be edited, but
  `topcoat ui update` will then merge with conflict markers.
- `styles.css` is the old shadcn theme, not Topcoat's stock theme: don't
  overwrite it with `topcoat ui init` / `topcoat ui update --theme`. Its dark
  tokens exist twice (`.dark` and the `prefers-color-scheme` block for the
  System theme); keep both in sync.
- New top-level paths (pages or form routes) must be added to `RESERVED` in
  `src/utils/slug.rs`, or a short link could shadow them.

## Commands

```sh
topcoat dev --bin main               # dev server on 127.0.0.1:5779 with reload
cargo test --lib                     # unit tests
cargo clippy --workspace --all-targets
topcoat fmt --rustfmt                # the formatter (see below)
./build.sh                           # reproduce the Vercel artifacts
```

Running `target/debug/main` directly needs a matching bundle first:
`topcoat asset bundle --bin main`.

## Formatting

- Use **`topcoat fmt --rustfmt`**: it runs rustfmt and then formats `view!`,
  `attributes!` and other macro bodies.
- Plain `cargo fmt` disagrees with it on macro bodies. Running `cargo fmt`
  after `topcoat fmt` undoes the macro formatting, so don't gate on
  `cargo fmt --check`.
- `topcoat fmt --check` keeps flagging `src/components/avatar.rs` even right
  after formatting (formatter not idempotent there). Ignore it.

## Runtime expressions (`$(…)`) quirks

The expression language is a typed subset of Rust (checked against "surrogate"
types), translated to JS. What bit us:

- **No `&&` / `||`.** Use nested `if`: `if a { b } else { false }`.
- **No `let _ = …`.** Only plain identifiers: `let _js = …`.
- **`raw!` as a statement needs a Rust fallback**, otherwise it lowers to
  `panic!()` and breaks the next statement: `let _js = raw!("js…", ());`.
- **Inside `raw!` JS, `${x}` is a runtime wrapper, not a JS value.** Strings:
  read with `${s}.toString()`, return a string as
  `new (${s}.constructor)(…)`. Events: the DOM event is `${e}.inner`.
- **`.read()` on a record's `bool`/integer field gives a reference** that
  won't type-check in conditions or comparisons. Use `.get().field` for those;
  `.read().text.to_owned()` is fine for strings.
- Integer literals default to `usize` surrogates: `pick_year.get() - 1i32`
  for an `i32` signal.
- `String::contains` wants `&str`: write `hay.contains(query.trim())`.
- Tuples render as their elements concatenated, which is how dynamic `:href`
  / `:src` values are built: `("/expenses/", id, "/invoice")`. Every branch
  of an `if` must produce the same tuple shape.
- Event closures: `@click=$(|_e: Event| …)`; async ones may `.await`
  procedures. A procedure's `Err` can't be inspected in the browser, so
  procedures return `Result<Result<T, String>>` and the inner `Err` carries
  the user-facing message.

## `view!` quirks

- Boolean attributes need a value: `required=""`, `disabled=""`.
- Temporaries passed to component props (e.g. `Some(&format!(…))`) don't
  live long enough: hoist them into a `let` before `Ok(view! { … })`.
- `:value=$(sig.get())` sets the live value whenever the signal changes; plain
  `value=` is only a default. For a server-truth checkbox use
  `:checked=(Expr::from(x).dynamic())`.

## Data flow patterns

- **Refresh after a write:** components read a `version` signal on the server
  (`let _ = version.get();`). After a procedure succeeds, the handler calls
  `version.increment()`, which re-renders the page on the server (signals keep
  their values).
- **Toasts:** a `Toast` record signal per page, rendered by `toaster`. Bump
  `seq` on every new toast; the CSS animation restarts on parity change.
- **File uploads** can't go through procedures. Bills are native multipart
  forms posted to `/expenses/create` and `/expenses/update`, which redirect
  back and pass the result through the `flash` cookie. Those routes raise
  `BodyLimit` (default 2 MiB) to the 4 MiB invoice cap plus overhead.
- **Navigation loading state:** `month_link` (expenses) sets
  `data-loading` on `#expenses-month` from a `raw!` click handler; CSS
  (`group-data-[loading]/month:`) swaps the content for a skeleton. The
  server's HTML never has the attribute, so the morph on commit clears it
  and SSR never shows the skeleton. Don't use a signal for this: signal
  values are sent with the navigation request and would render the skeleton
  on the server.
- **Shared UI state:** the expenses page passes signal handles around in plain
  structs (`ExpenseUi`) and destructures them inside components, because
  expressions can only capture plain identifiers.

## Router quirks

- Routing misses reach layers as `Err(NotFoundError)`, not a 404 response,
  and only *pathless* layers see them. A `#[layer]` inside `src/app.rs` gets
  path `/`, so pathless layers are registered with
  `LayerFn::new(None::<&Path>, f)` (see `not_found_page`,
  `relay_session_cookies`).
- `query_params::<T>(cx)?` fails to compile in pages (the error borrows
  `cx`); `match` on it instead.
- `path_param!(x: T else not_found)` still returns a `Result`: `*x(cx)?`.
- Procedures, shards and form routes have their own HTTP endpoints and skip
  page guards: **every one must call `require_admin(cx)`**.
- Cookies (theme, flash, relayed auth cookies) must be set before the response
  starts streaming: do it at the top of the handler.

## Auth

- `current_user` is memoized per request and forwards the browser cookie to
  `${PUBLIC_BETTER_AUTH_URL}/api/auth/get-session`. Its refresh `Set-Cookie`
  headers are relayed by the pathless `relay_session_cookies` layer.
- Sign-in / sign-out are form posts. Rust calls Better Auth with an `Origin`
  header and relays its `Set-Cookie` (cookie domain `.thesanskritchannel.org`
  in production).
- Debug builds accept `DEV_FAKE_ADMIN=1` (every request is an admin);
  release builds compile it out.
- Locally, tsc-users runs on `localhost:5188` (`bun run dev` in that repo).

## Domain conventions

- Money is integer minor units (paise / cents); format and parse with the
  helpers in `features/expenses.rs`, never floats.
- "Today" and the current month use IST (`+05:30`), not the server's UTC.

## Assets

- Tailwind CSS (compiled from `styles.css` by `build.rs`), the Topcoat runtime
  script and icons are Topcoat *assets*. The binary only records asset ids; the
  files live in a bundle directory (`manifest.toml` + content-hashed files)
  served at `/_topcoat/assets/*` with immutable caching. Not embedded.
- `topcoat dev` / `topcoat asset bundle --bin main` write the bundle to
  `target/<profile>/assets/`; the Vercel function loads `dist/assets/`.
- A bundle must come from the same build as the binary that serves it.

## Deployment (Vercel)

- Pushes to `main` deploy production (GitHub integration). `vercel deploy`
  makes a preview from the working tree.
- `build.sh` runs before Vercel's own `cargo build --release --bin vercel`. It
  builds the binary and runs `tools/asset-bundle` to write `dist/assets/`,
  which `includeFiles` ships with the function.
- `api/vercel.rs` adapts `Router::handle` to `vercel_runtime` directly and
  streams response bodies through a channel (Topcoat's body is `!Sync`). No
  axum.
- `vercel.json` needs an explicit `/` rewrite: `/:path*` does not match the
  root. Files in `public/` are served by the CDN before the rewrite.
- Previews are behind Vercel Authentication: probe them with
  `vercel curl <path> --deployment <url>` (this adds a protection-bypass
  secret to the project the first time).
- Sign-in cannot work on `*.vercel.app` previews: the auth cookies belong to
  `.thesanskritchannel.org`.
- Preview env vars point at a different database than production.

## Local gotchas

- Without a reachable Redis, startup waits ~3s for the connection timeout
  (the cache is then disabled).
- Stop the dev server with `pkill -x main`. `pkill -f '<pattern>'` can match
  the invoking shell's own command line.
