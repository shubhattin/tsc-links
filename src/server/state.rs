//! Shared application state.
//!
//! - `db`: SeaORM Postgres pool.
//! - `cache`: Redis slug → URL cache (no-op when `REDIS_URL` is unset/unreachable).
//! - `http`: shared HTTP client (Better Auth calls).
//! - `config`: validated env config ([`EnvConfig`]).
//!
//! axum handlers take it as `State<AppState>`; server functions read it from
//! Leptos context ([`app_state`]), where `leptos_routes_with_context` puts it.

use crate::server::cache::LinkCache;
use crate::server::config::EnvConfig;
use crate::server::db::DbPool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
  pub db: DbPool,
  pub cache: LinkCache,
  pub http: reqwest::Client,
  pub config: Arc<EnvConfig>,
  pub leptos: leptos::config::LeptosOptions,
}

impl axum::extract::FromRef<AppState> for leptos::config::LeptosOptions {
  fn from_ref(state: &AppState) -> Self {
    state.leptos.clone()
  }
}

/// App state inside a server function or during SSR.
pub fn app_state() -> AppState {
  leptos::prelude::expect_context::<AppState>()
}
