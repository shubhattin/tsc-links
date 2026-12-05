//! Startup: env, connections, and the axum router (shared by the local
//! server in `src/main.rs` and the Vercel function in `api/vercel.rs`).
//!
//! axum owns only what Leptos can't express:
//! - `/{slug}`: public short-link redirects ([`super::redirect`]).
//! - `GET /api/expenses/{id}/invoice`: invoice bytes ([`super::invoice`]).
//! - The fallback: static files (`/pkg/*`, `/favicon.svg`; in production
//!   Vercel's CDN serves them first) and the plain 404 page.
//!
//! Everything else (pages and `/api/*` server functions) is registered by
//! `leptos_routes_with_context`, behind [`super::auth::session_layer`].

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use leptos::config::{Env, LeptosOptions};
use leptos_axum::{LeptosRoutes, generate_route_list};
use tower::ServiceExt;
use tower_http::services::ServeDir;

use crate::app::{App, shell};
use crate::server::cache::LinkCache;
use crate::server::config::EnvConfig;
use crate::server::state::AppState;

/// Output name in `[package.metadata.leptos]`. Vercel compiles the server
/// with plain `cargo build`, so the env var cargo-leptos sets may be missing.
const OUTPUT_NAME: &str = "tsc_links";

/// cargo-leptos' hash file from the Vercel build (`scripts/vercel-build.sh`),
/// shipped with the function by `includeFiles` in `vercel.json`. Relative to
/// the working directory, like `site-root`.
const VERCEL_HASH_FILE: &str = "target/vercel/hash.txt";

fn leptos_options() -> LeptosOptions {
  let mut options = leptos::config::get_configuration(None)
    .map(|c| c.leptos_options)
    .unwrap_or_else(|_| LeptosOptions::builder().output_name(OUTPUT_NAME).build());
  if options.output_name.is_empty() {
    options.output_name = OUTPUT_NAME.into();
  }
  if !cfg!(debug_assertions) {
    options.env = Env::PROD;
  }
  // The Vercel build content-hashes the `/pkg/*` file names, so a browser
  // never runs a cached JS glue file against a newer WASM (Cloudflare gives
  // JS and CSS a 4-hour browser TTL, but not .wasm: the page then rendered
  // and never hydrated). Leptos looks for the hash file next to the
  // executable, which Vercel doesn't control; an absolute path replaces
  // that. Under cargo-leptos (which always sets `LEPTOS_HASH_FILES`) the
  // configured behavior stands.
  if std::env::var_os("LEPTOS_HASH_FILES").is_none()
    && let Ok(path) = std::path::absolute(VERCEL_HASH_FILE)
    && path.is_file()
  {
    options.hash_files = true;
    options.hash_file = path.to_string_lossy().into();
  }
  options
}

/// Load env, then connect Postgres and Redis concurrently (cold starts matter
/// on Vercel). Redis failures only disable the cache.
pub async fn init_state() -> Result<AppState, String> {
  let _ = dotenvy::dotenv();
  let _ = dotenvy::from_filename(".env.local");

  let config = EnvConfig::from_env()?;
  let database_url = std::env::var("PG_DATABASE_URL")
    .map_err(|_| "PG_DATABASE_URL must be set: missing environment variable".to_string())?;

  let (db, cache) = tokio::join!(
    crate::server::db::connect(&database_url),
    LinkCache::connect(config.redis_url.as_deref()),
  );
  let db = db.map_err(|e| format!("failed to connect to database: {e}"))?;

  let http = reqwest::Client::builder()
    .timeout(Duration::from_secs(10))
    .build()
    .map_err(|e| format!("failed to build HTTP client: {e}"))?;

  Ok(AppState {
    db,
    cache,
    http,
    config: Arc::new(config),
    leptos: leptos_options(),
  })
}

/// The whole app as one axum router.
pub fn router(state: AppState) -> Router {
  let routes = generate_route_list(App);
  let options = state.leptos.clone();
  let leptos = Router::<AppState>::new()
    .leptos_routes_with_context(&state, routes, || {}, move || shell(options.clone()))
    .route_layer(axum::middleware::from_fn_with_state(
      state.clone(),
      crate::server::auth::session_layer,
    ));

  Router::new()
    .merge(leptos)
    .route(
      "/api/expenses/{id}/invoice",
      get(crate::server::invoice::download),
    )
    .route("/{slug}", get(crate::server::redirect::redirect))
    .route("/{slug}/", get(crate::server::redirect::redirect))
    .fallback(static_or_not_found)
    // Invoice uploads are the largest bodies (4 MiB + multipart overhead).
    .layer(tower_http::limit::RequestBodyLimitLayer::new(
      crate::api::expenses::INVOICE_MAX_BYTES + 256 * 1024,
    ))
    .with_state(state)
}

/// A file from the site root (`target/site`), or the 404 page.
pub async fn static_or_not_found(State(state): State<AppState>, req: Request<Body>) -> Response {
  let root = state.leptos.site_root.to_string();
  match ServeDir::new(root).oneshot(req).await {
    Ok(res) if res.status() != StatusCode::NOT_FOUND => res.into_response(),
    _ => crate::server::redirect::not_found_page(),
  }
}
