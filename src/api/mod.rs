//! Server functions (`#[server]`), shared DTOs and the error type.
//!
//! Each server function has a fixed `endpoint` (`/api/<endpoint>`), so its
//! URL doesn't depend on where the crate was compiled: Vercel builds the WASM
//! bundle and the server binary in separate steps. Admin-only functions call
//! [`auth::require_admin`] first.

pub mod auth;
pub mod error;
pub mod expenses;
pub mod links;
