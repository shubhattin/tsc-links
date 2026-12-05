//! tsc-links: short links + expense tracking, as one axum + Leptos app.
//!
//! - [`app`]: HTML shell, root component, routes.
//! - [`pages`], [`components`]: the UI (rust-ui based primitives in
//!   [`components::ui`]).
//! - [`api`]: `#[server]` functions and shared DTOs; [`queries`]: the
//!   leptos-fetch query scopes over them.
//! - [`server`] (`ssr` only): state, auth extractors, database, Redis, and
//!   the axum routes that aren't Leptos (redirects, invoice downloads).
//! - [`utils`]: helpers shared by both sides.

#![recursion_limit = "256"]

pub mod api;
pub mod app;
pub mod components;
pub mod pages;
pub mod queries;
#[cfg(feature = "ssr")]
pub mod server;
pub mod utils;

#[cfg(feature = "hydrate")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn hydrate() {
  console_error_panic_hook::set_once();
  // `hydrate_lazy`: supports the lazily loaded `/expenses` route.
  leptos::mount::hydrate_lazy(app::App);
}
