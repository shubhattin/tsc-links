//! `GET /api/expenses/{id}/invoice[?download=1]`: the stored invoice file.
//!
//! A plain axum route because the response is raw bytes with their own
//! content type, used directly as an `<img>` / `<iframe>` source. The
//! [`AdminUser`] extractor guards it like the server functions.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use sea_orm::EntityTrait;
use serde::Deserialize;

use crate::server::auth::AdminUser;
use crate::server::entities::expense;
use crate::server::state::AppState;

#[derive(Deserialize)]
pub struct InvoiceQuery {
  /// `1` → `Content-Disposition: attachment` (save instead of view).
  download: Option<String>,
}

pub async fn download(
  State(state): State<AppState>,
  _admin: AdminUser,
  Path(id): Path<i64>,
  Query(query): Query<InvoiceQuery>,
) -> Response {
  let row = match expense::Entity::find_by_id(id).one(&state.db).await {
    Ok(Some(row)) => row,
    Ok(None) => return (StatusCode::NOT_FOUND, "expense not found").into_response(),
    Err(e) => {
      eprintln!("database error: {e}");
      return (StatusCode::INTERNAL_SERVER_ERROR, "database error").into_response();
    }
  };
  let (Some(bytes), Some(mime)) = (row.invoice_blob, row.invoice_mime) else {
    return (StatusCode::NOT_FOUND, "no invoice attached").into_response();
  };
  let disposition = if query.download.as_deref() == Some("1") {
    "attachment"
  } else {
    "inline"
  };
  // Stored names are sanitized on upload, but a non-ASCII name still fails
  // `HeaderValue` parsing: fall back to a bare file name.
  let name = row
    .invoice_name
    .as_deref()
    .map(crate::api::expenses::sanitize_file_name);
  let value = format!(
    "{disposition}; filename=\"{}\"",
    name.as_deref().unwrap_or("invoice")
  );
  let disposition = HeaderValue::from_str(&value).unwrap_or_else(|_| {
    HeaderValue::from_str(&format!("{disposition}; filename=\"invoice\"")).expect("ascii")
  });
  let Ok(content_type) = HeaderValue::from_str(&mime) else {
    return (StatusCode::INTERNAL_SERVER_ERROR, "bad stored content type").into_response();
  };
  let mut headers = HeaderMap::new();
  headers.insert(header::CONTENT_TYPE, content_type);
  headers.insert(header::CONTENT_DISPOSITION, disposition);
  // Uploaded bytes are served from our own origin: never let browsers sniff them.
  headers.insert(
    header::X_CONTENT_TYPE_OPTIONS,
    HeaderValue::from_static("nosniff"),
  );
  headers.insert(
    header::CACHE_CONTROL,
    HeaderValue::from_static("private, no-cache"),
  );
  (headers, bytes).into_response()
}
