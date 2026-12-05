//! Auth server functions. Sign-in and sign-out go through the server, which
//! calls Better Auth itself and relays its `Set-Cookie` headers, so the
//! browser needs no auth client library.

use leptos::prelude::*;
use serde::{Deserialize, Serialize};

#[cfg(feature = "ssr")]
use crate::api::error::ApiError;
use crate::api::error::ApiResult;

/// `user` of Better Auth's `get-session` response (the admin plugin adds `role`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
  pub id: String,
  #[serde(default)]
  pub name: String,
  #[serde(default)]
  pub email: String,
  pub image: Option<String>,
  pub role: Option<String>,
}

impl User {
  /// Better Auth's admin plugin stores roles as a comma-separated string.
  pub fn is_admin(&self) -> bool {
    has_admin_role(self.role.as_deref())
  }

  /// Up to two initials for the avatar fallback.
  pub fn initials(&self) -> String {
    let source = if self.name.trim().is_empty() {
      &self.email
    } else {
      &self.name
    };
    let initials: String = source
      .split_whitespace()
      .filter_map(|part| part.chars().next())
      .take(2)
      .collect();
    if initials.is_empty() {
      "?".to_owned()
    } else {
      initials.to_uppercase()
    }
  }
}

fn has_admin_role(role: Option<&str>) -> bool {
  role.is_some_and(|r| r.split(',').any(|r| r.trim() == "admin"))
}

/// The admin making this server-function call (401 / 403 otherwise).
///
/// Runs the [`AdminUser`](crate::server::auth::AdminUser) axum extractor on the
/// request `Parts` that leptos_axum provides as context. **Every server
/// function that touches admin data calls this first.**
#[cfg(feature = "ssr")]
pub async fn require_admin() -> ApiResult<User> {
  use axum::extract::FromRequestParts;
  let state = crate::server::state::app_state();
  let mut parts = expect_context::<http::request::Parts>();
  let crate::server::auth::AdminUser(user) =
    crate::server::auth::AdminUser::from_request_parts(&mut parts, &state).await?;
  Ok(user)
}

/// The signed-in user (`None` when signed out).
#[server(endpoint = "auth/session")]
pub async fn get_session() -> ApiResult<Option<User>> {
  use axum::extract::FromRequestParts;
  let state = crate::server::state::app_state();
  let mut parts = expect_context::<http::request::Parts>();
  let crate::server::auth::CurrentUser(user) =
    crate::server::auth::CurrentUser::from_request_parts(&mut parts, &state).await?;
  Ok(user)
}

#[cfg(feature = "ssr")]
fn relay_cookies(values: Vec<http::HeaderValue>) {
  let response = expect_context::<leptos_axum::ResponseOptions>();
  for value in values {
    response.append_header(http::header::SET_COOKIE, value);
  }
}

/// Same-origin path to return to after sign-in (`/expenses?month=…`), never
/// an absolute or protocol-relative URL.
pub fn safe_return_path(raw: &str) -> &str {
  if raw.starts_with('/') && !raw.starts_with("//") && !raw.contains('\\') {
    raw
  } else {
    "/"
  }
}

/// Body of Better Auth's `POST /api/auth/sign-in/social`. Field names are
/// explicit: Better Auth expects `callbackURL` (not serde's camelCase
/// `callbackUrl`) and silently falls back to its own base URL otherwise.
#[cfg(feature = "ssr")]
#[derive(Serialize)]
struct SocialSignInBody<'a> {
  provider: &'a str,
  #[serde(rename = "callbackURL")]
  callback_url: &'a str,
  #[serde(rename = "errorCallbackURL")]
  error_callback_url: &'a str,
  #[serde(rename = "disableRedirect")]
  disable_redirect: bool,
}

/// Start social sign-in: returns the provider's authorization URL for the
/// browser to open. The OAuth state cookie Better Auth sets is relayed (it is
/// scoped to the shared cookie domain, so the auth server's callback sees it).
/// After the provider, the browser lands back on `return_to`.
#[server(endpoint = "auth/sign-in")]
pub async fn sign_in(provider: String, return_to: String) -> ApiResult<String> {
  #[derive(Deserialize)]
  struct SocialSignInResponse {
    url: String,
  }
  if !matches!(provider.as_str(), "google" | "github") {
    return Err(ApiError::invalid("Unknown sign-in provider"));
  }
  let state = crate::server::state::app_state();
  let parts = expect_context::<http::request::Parts>();
  let origin = crate::server::auth::public_origin(&parts.headers);
  let return_path = safe_return_path(&return_to);
  let callback = format!("{origin}{return_path}");
  let sep = if return_path.contains('?') { '&' } else { '?' };
  let error_callback = format!("{origin}{return_path}{sep}sign_in_error=1");
  let res = state
    .http
    .post(format!(
      "{}/api/auth/sign-in/social",
      state.config.better_auth_url
    ))
    .header(reqwest::header::ORIGIN, &origin)
    .json(&SocialSignInBody {
      provider: &provider,
      callback_url: &callback,
      error_callback_url: &error_callback,
      disable_redirect: true,
    })
    .send()
    .await
    .and_then(reqwest::Response::error_for_status)
    .map_err(|e| {
      eprintln!("better auth sign-in/social failed: {e}");
      ApiError::Internal("The sign-in service is unavailable".to_owned())
    })?;
  let cookies = crate::server::auth::set_cookies(res.headers());
  let body = res.json::<SocialSignInResponse>().await.map_err(|e| {
    eprintln!("better auth sign-in/social: unexpected response: {e}");
    ApiError::Internal("The sign-in service returned an unexpected response".to_owned())
  })?;
  relay_cookies(cookies);
  Ok(body.url)
}

/// End the Better Auth session (its cookie-clearing headers are relayed).
#[server(endpoint = "auth/sign-out")]
pub async fn sign_out() -> ApiResult<()> {
  let state = crate::server::state::app_state();
  let parts = expect_context::<http::request::Parts>();
  let Some(cookie) = parts.headers.get(http::header::COOKIE).cloned() else {
    return Ok(());
  };
  let origin = crate::server::auth::public_origin(&parts.headers);
  let res = state
    .http
    .post(format!(
      "{}/api/auth/sign-out",
      state.config.better_auth_url
    ))
    .header(reqwest::header::COOKIE, cookie.as_bytes())
    .header(reqwest::header::ORIGIN, &origin)
    .json(&serde_json::json!({}))
    .send()
    .await
    .map_err(|e| {
      eprintln!("better auth sign-out failed: {e}");
      ApiError::Internal("The sign-in service is unavailable".to_owned())
    })?;
  if !res.status().is_success() {
    eprintln!("better auth sign-out returned {}", res.status());
    return Err(ApiError::Internal("Sign-out failed".to_owned()));
  }
  relay_cookies(crate::server::auth::set_cookies(res.headers()));
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn admin_role_parsing() {
    assert!(has_admin_role(Some("admin")));
    assert!(has_admin_role(Some("user, admin")));
    assert!(!has_admin_role(Some("user")));
    assert!(!has_admin_role(Some("administrator")));
    assert!(!has_admin_role(None));
  }

  #[cfg(feature = "ssr")]
  #[test]
  fn social_sign_in_uses_better_auth_field_names() {
    let body = serde_json::to_value(SocialSignInBody {
      provider: "google",
      callback_url: "https://links.example.org/expenses",
      error_callback_url: "https://links.example.org/expenses?sign_in_error=1",
      disable_redirect: true,
    })
    .unwrap();
    assert_eq!(body["callbackURL"], "https://links.example.org/expenses");
    assert_eq!(
      body["errorCallbackURL"],
      "https://links.example.org/expenses?sign_in_error=1"
    );
    assert_eq!(body["disableRedirect"], true);
  }

  #[test]
  fn return_paths_stay_on_site() {
    assert_eq!(
      safe_return_path("/expenses?month=2026-10"),
      "/expenses?month=2026-10"
    );
    assert_eq!(safe_return_path("//evil.com"), "/");
    assert_eq!(safe_return_path("https://evil.com"), "/");
    assert_eq!(safe_return_path("/\\evil.com"), "/");
  }
}
