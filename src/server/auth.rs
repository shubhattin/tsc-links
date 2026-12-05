//! Better Auth (tsc-users) sessions on the server, as axum extractors.
//!
//! - [`CurrentUser`] / [`AdminUser`] are `FromRequestParts<AppState>`
//!   extractors. axum routes take them as handler arguments; server functions
//!   run them through [`crate::api::auth::require_admin`], which feeds them the
//!   request `Parts` that leptos_axum keeps in context.
//! - The session lookup forwards the browser's `Cookie` header to
//!   `${PUBLIC_BETTER_AUTH_URL}/api/auth/get-session`. The cookie reaches us
//!   because the app is served on a subdomain of the auth cookie domain
//!   (`crossSubDomainCookies`), or on `localhost` in dev.
//! - [`session_layer`] (on every Leptos route: pages and server functions)
//!   memoizes the lookup for the request and relays Better Auth's
//!   session-refresh `Set-Cookie` headers. It resolves the session *before*
//!   the handler runs, because streamed SSR sends headers before page
//!   resources finish.

use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tokio::sync::OnceCell;

use crate::api::auth::User;
use crate::server::state::AppState;

/// Better Auth `get-session` body; the endpoint returns JSON `null` when signed out.
#[derive(Debug, Deserialize)]
struct SessionResponse {
  user: User,
}

/// Why an auth extractor refused the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthRejection {
  /// No session (401).
  Unauthenticated,
  /// Signed in, but not an admin (403).
  Forbidden,
  /// Mutating request from another site (403).
  CrossSite,
  /// The auth server could not be reached (502). Never treated as "signed
  /// out", so a blip doesn't show the sign-in screen to a signed-in admin.
  Unavailable,
}

impl IntoResponse for AuthRejection {
  fn into_response(self) -> Response {
    let (status, msg) = match self {
      Self::Unauthenticated => (StatusCode::UNAUTHORIZED, "not authenticated"),
      Self::Forbidden => (StatusCode::FORBIDDEN, "admin access required"),
      Self::CrossSite => (StatusCode::FORBIDDEN, "cross-site request refused"),
      Self::Unavailable => (StatusCode::BAD_GATEWAY, "auth service unavailable"),
    };
    (status, msg).into_response()
  }
}

/// Per-request session state, inserted into request extensions by
/// [`session_layer`]. Extensions are cloned into the `Parts` that Leptos keeps
/// in context, so every extractor run in the request shares this `Arc`.
#[derive(Default)]
pub struct SessionMemo {
  user: OnceCell<Result<Option<User>, AuthRejection>>,
  cookies: Mutex<Vec<HeaderValue>>,
}

impl SessionMemo {
  async fn resolve(
    &self,
    state: &AppState,
    headers: &HeaderMap,
  ) -> Result<Option<User>, AuthRejection> {
    self
      .user
      .get_or_init(|| lookup_session(state, headers, Some(self)))
      .await
      .clone()
  }

  fn take_cookies(&self) -> Vec<HeaderValue> {
    std::mem::take(&mut *self.cookies.lock().unwrap_or_else(PoisonError::into_inner))
  }
}

fn cookie_header(headers: &HeaderMap) -> Option<&str> {
  headers
    .get(header::COOKIE)
    .and_then(|v| v.to_str().ok())
    .filter(|v| !v.is_empty())
}

/// One `get-session` round trip. Refresh cookies go to `memo` when given.
async fn lookup_session(
  state: &AppState,
  headers: &HeaderMap,
  memo: Option<&SessionMemo>,
) -> Result<Option<User>, AuthRejection> {
  if let Some(user) = dev_fake_admin() {
    return Ok(Some(user));
  }
  let Some(cookie) = cookie_header(headers) else {
    return Ok(None);
  };
  let res = state
    .http
    .get(format!(
      "{}/api/auth/get-session",
      state.config.better_auth_url
    ))
    .header(header::COOKIE, cookie)
    .send()
    .await
    .and_then(reqwest::Response::error_for_status)
    .map_err(|e| {
      eprintln!("better auth get-session failed: {e}");
      AuthRejection::Unavailable
    })?;
  // Session refreshes (Better Auth's `updateAge`) come back as Set-Cookie;
  // without relaying them the browser's session would expire for active users.
  if let Some(memo) = memo {
    memo
      .cookies
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .extend(set_cookies(res.headers()));
  }
  let body = res.json::<Option<SessionResponse>>().await.map_err(|e| {
    eprintln!("better auth get-session: unexpected response: {e}");
    AuthRejection::Unavailable
  })?;
  Ok(body.map(|s| s.user))
}

/// `Set-Cookie` values of an auth-server response, ready to relay.
pub fn set_cookies(from: &reqwest::header::HeaderMap) -> Vec<HeaderValue> {
  from
    .get_all(reqwest::header::SET_COOKIE)
    .iter()
    .filter_map(|v| HeaderValue::from_bytes(v.as_bytes()).ok())
    .collect()
}

/// Middleware for Leptos routes: memoize the session for the request and
/// append any session-refresh cookies to the response.
pub async fn session_layer(
  State(state): State<AppState>,
  mut req: Request,
  next: Next,
) -> Response {
  let memo = Arc::new(SessionMemo::default());
  req.extensions_mut().insert(memo.clone());
  if cookie_header(req.headers()).is_some() || dev_fake_admin().is_some() {
    // Errors are remembered in the memo and surface where the user is needed.
    let _ = memo.resolve(&state, req.headers()).await;
  }
  let mut response = next.run(req).await;
  for value in memo.take_cookies() {
    response.headers_mut().append(header::SET_COOKIE, value);
  }
  response
}

/// Local UI testing without a running auth server: with `DEV_FAKE_ADMIN=1`,
/// debug builds treat every request as a signed-in admin. Compiled out of
/// release builds (Vercel), so it can never apply in production.
fn dev_fake_admin() -> Option<User> {
  if !cfg!(debug_assertions) || std::env::var("DEV_FAKE_ADMIN").as_deref() != Ok("1") {
    return None;
  }
  Some(User {
    id: "dev-admin".to_owned(),
    name: "Dev Admin".to_owned(),
    email: "dev@localhost".to_owned(),
    image: None,
    role: Some("admin".to_owned()),
  })
}

/// Cookie auth means the browser attaches credentials to cross-site requests
/// too (auth cookies are `SameSite=None`). Writes must come from our own page:
/// browsers send `Sec-Fetch-Site` on every fetch, so anything other than
/// `same-origin` on a mutating method is refused.
fn is_cross_site_write(method: &Method, headers: &HeaderMap) -> bool {
  if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
    return false;
  }
  headers
    .get("sec-fetch-site")
    .and_then(|v| v.to_str().ok())
    .is_some_and(|site| site != "same-origin" && site != "none")
}

/// The signed-in user, or `None` when signed out.
pub struct CurrentUser(pub Option<User>);

impl FromRequestParts<AppState> for CurrentUser {
  type Rejection = AuthRejection;

  async fn from_request_parts(
    parts: &mut Parts,
    state: &AppState,
  ) -> Result<Self, Self::Rejection> {
    let user = match parts.extensions.get::<Arc<SessionMemo>>().cloned() {
      Some(memo) => memo.resolve(state, &parts.headers).await?,
      None => lookup_session(state, &parts.headers, None).await?,
    };
    Ok(Self(user))
  }
}

/// A signed-in admin. Also refuses cross-site writes.
pub struct AdminUser(pub User);

impl FromRequestParts<AppState> for AdminUser {
  type Rejection = AuthRejection;

  async fn from_request_parts(
    parts: &mut Parts,
    state: &AppState,
  ) -> Result<Self, Self::Rejection> {
    if is_cross_site_write(&parts.method, &parts.headers) {
      return Err(AuthRejection::CrossSite);
    }
    match CurrentUser::from_request_parts(parts, state).await? {
      CurrentUser(Some(user)) if user.is_admin() => Ok(Self(user)),
      CurrentUser(Some(_)) => Err(AuthRejection::Forbidden),
      CurrentUser(None) => Err(AuthRejection::Unauthenticated),
    }
  }
}

/// Public origin of a request (`https://links.example.org`), as the browser
/// sees it. Vercel and local dev both send `Host`; Vercel adds
/// `X-Forwarded-Proto`.
pub fn public_origin(headers: &HeaderMap) -> String {
  let host = public_host(headers);
  let proto = header_value(headers, "x-forwarded-proto").unwrap_or_else(|| {
    if host.starts_with("localhost") || host.starts_with("127.0.0.1") {
      "http".to_owned()
    } else {
      "https".to_owned()
    }
  });
  format!("{proto}://{host}")
}

/// `links.example.org` (with port, if any).
pub fn public_host(headers: &HeaderMap) -> String {
  header_value(headers, "x-forwarded-host")
    .or_else(|| header_value(headers, "host"))
    .unwrap_or_else(|| "localhost".to_owned())
}

fn header_value(headers: &HeaderMap, name: &str) -> Option<String> {
  headers
    .get(name)
    .and_then(|v| v.to_str().ok())
    .map(|v| v.split(',').next().unwrap_or(v).trim().to_owned())
    .filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn cross_site_writes_are_refused() {
    let mut headers = HeaderMap::new();
    assert!(!is_cross_site_write(&Method::POST, &headers));
    headers.insert("sec-fetch-site", "same-origin".parse().unwrap());
    assert!(!is_cross_site_write(&Method::POST, &headers));
    headers.insert("sec-fetch-site", "cross-site".parse().unwrap());
    assert!(is_cross_site_write(&Method::DELETE, &headers));
    assert!(!is_cross_site_write(&Method::GET, &headers));
    headers.insert("sec-fetch-site", "same-site".parse().unwrap());
    assert!(is_cross_site_write(&Method::PATCH, &headers));
  }

  #[test]
  fn origin_from_headers() {
    let mut headers = HeaderMap::new();
    headers.insert("host", "localhost:5779".parse().unwrap());
    assert_eq!(public_origin(&headers), "http://localhost:5779");
    headers.insert("x-forwarded-host", "links.example.org".parse().unwrap());
    headers.insert("x-forwarded-proto", "https".parse().unwrap());
    assert_eq!(public_origin(&headers), "https://links.example.org");
  }
}
