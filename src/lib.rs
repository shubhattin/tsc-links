//! tsc-links: short links + expense tracking, one Topcoat app.
//!
//! - [`app`]: the module-routed pages (`/`, `/expenses`, `/{slug}` redirects).
//! - [`features`]: server-side logic (auth, links, expenses), called from pages,
//!   shards and procedures.
//! - [`components`]: Topcoat UI components (copied in by `topcoat ui add`) plus
//!   a few app-specific ones.
//! - [`entities`] / [`utils`]: SeaORM models and infrastructure (DB, Redis, ids).

pub mod app;
pub mod components;
pub mod entities;
pub mod features;
pub mod state;
pub mod utils;
pub mod views;

pub use app::{AssetSource, init_state, router};
