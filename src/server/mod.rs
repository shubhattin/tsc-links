//! Server-only code (`ssr` feature): state, Better Auth extractors, the
//! database, the Redis cache and the axum routes that aren't Leptos.

pub mod auth;
pub mod cache;
pub mod config;
pub mod db;
pub mod entities;
pub mod id;
pub mod init;
pub mod invoice;
pub mod redirect;
pub mod state;
