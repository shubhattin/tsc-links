//! Vercel function: every non-static path is rewritten here (vercel.json).
//!
//! `build.sh` builds this binary, bundles its Topcoat assets into
//! `dist/assets`, and vercel.json ships that directory with the function
//! (`includeFiles`). axum only adapts the Topcoat router (a tower service) to
//! `vercel_runtime`'s `VercelLayer`.

use tower::ServiceBuilder;
use tsc_links::AssetSource;
use vercel_runtime::Error;
use vercel_runtime::axum::VercelLayer;

#[tokio::main]
async fn main() -> Result<(), Error> {
  let state = tsc_links::init_state()
    .await
    .map_err(|e| -> Error { Box::new(std::io::Error::other(e)) })?;
  let router = tsc_links::router(state, AssetSource::Directory("dist/assets"));

  let app = axum::Router::new().fallback_service(topcoat::router::tower::TowerService::new(router));
  let app = ServiceBuilder::new().layer(VercelLayer::new()).service(app);
  vercel_runtime::run(app).await
}
