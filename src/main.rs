//! Local server: `cargo leptos watch` (or `cargo leptos serve`).
//!
//! cargo-leptos builds the WASM bundle and CSS into `target/site` and sets
//! `LEPTOS_SITE_ADDR` (127.0.0.1:5779, from `[package.metadata.leptos]`).

use tokio::net::TcpListener;

type DynError = Box<dyn std::error::Error + Send + Sync>;

#[tokio::main]
async fn main() -> Result<(), DynError> {
  let state = tsc_links::server::init::init_state().await?;
  let addr = state.leptos.site_addr;
  let app = tsc_links::server::init::router(state);

  let listener = TcpListener::bind(&addr).await?;
  eprintln!("listening on http://{}", listener.local_addr()?);
  axum::serve(listener, app).await?;
  Ok(())
}
