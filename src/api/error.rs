//! The error type of every server function.
//!
//! Messages are user-facing: the UI shows them in toasts and error states.

use leptos::server_fn::codec::JsonEncoding;
use leptos::server_fn::error::{FromServerFnError, ServerFnErrorErr};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ApiError {
  #[error("Not signed in")]
  Unauthenticated,
  #[error("Admin access required")]
  Forbidden,
  /// Invalid input, conflicts, missing rows: the message says what's wrong.
  #[error("{0}")]
  Invalid(String),
  /// Database or upstream failure (details are only logged).
  #[error("{0}")]
  Internal(String),
  /// Transport-level failure (network, (de)serialization).
  #[error("{0}")]
  Transport(String),
}

impl ApiError {
  pub fn invalid(msg: impl Into<String>) -> Self {
    Self::Invalid(msg.into())
  }
}

impl FromServerFnError for ApiError {
  type Encoder = JsonEncoding;

  fn from_server_fn_error(value: ServerFnErrorErr) -> Self {
    let msg = match value {
      ServerFnErrorErr::Request(e) => format!("Network error: {e}"),
      ServerFnErrorErr::Response(e) => format!("Bad response: {e}"),
      other => other.to_string(),
    };
    Self::Transport(msg)
  }
}

#[cfg(feature = "ssr")]
impl From<sea_orm::DbErr> for ApiError {
  fn from(e: sea_orm::DbErr) -> Self {
    eprintln!("database error: {e}");
    Self::Internal("Database error".to_owned())
  }
}

#[cfg(feature = "ssr")]
impl From<crate::server::auth::AuthRejection> for ApiError {
  fn from(r: crate::server::auth::AuthRejection) -> Self {
    use crate::server::auth::AuthRejection;
    match r {
      AuthRejection::Unauthenticated => Self::Unauthenticated,
      AuthRejection::Forbidden => Self::Forbidden,
      AuthRejection::CrossSite => Self::Invalid("Cross-site request refused".to_owned()),
      AuthRejection::Unavailable => Self::Internal("Auth service unavailable".to_owned()),
    }
  }
}

pub type ApiResult<T> = Result<T, ApiError>;
