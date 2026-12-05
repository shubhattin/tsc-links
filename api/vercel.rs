//! Vercel function: the same axum router as `src/main.rs`, behind
//! `vercel_runtime`'s axum adapter. `vercel.json` rewrites every path that
//! isn't a static file (`/pkg/*`, `/favicon.svg`, …) to this function.

use tower::ServiceBuilder;
use vercel_runtime::Error;
use vercel_runtime::axum::VercelLayer;

#[tokio::main]
async fn main() -> Result<(), Error> {
  let state = tsc_links::server::init::init_state()
    .await
    .map_err(|e| -> Error { Box::new(std::io::Error::other(e)) })?;
  let router = tsc_links::server::init::router(state);

  let app = ServiceBuilder::new()
    .layer(VercelLayer::new())
    .service(router);
  vercel_runtime::run(app).await
}
