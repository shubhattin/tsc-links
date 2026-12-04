//! Better Auth (tsc-users) integration, entirely server side.
//!
//! - [`current_user`]: forwards the browser's `Cookie` header to
//!   `${PUBLIC_BETTER_AUTH_URL}/api/auth/get-session` (memoized per request).
//!   The cookie reaches us because the app is served on a subdomain of the auth
//!   cookie domain (`crossSubDomainCookies`), or on `localhost` in dev.
//! - [`sign_in`] / [`sign_out`]: plain form POSTs. The server calls the auth
//!   server itself and relays its `Set-Cookie` headers (OAuth state cookie on
//!   sign-in, session cookie removal on sign-out) back to the browser. No
//!   client-side auth library is involved.
//! - [`require_admin`]: guard for every page section, shard and procedure that
//!   touches admin data.

use reqwest::header::{COOKIE, HeaderMap as ReqwestHeaders, ORIGIN, SET_COOKIE};
use serde::{Deserialize, Serialize};
use topcoat::{
  Result,
  context::{Cx, context, memoize, try_context},
  router::{
    content::Form,
    error::{forbidden, internal_server_error, unauthorized},
    request::headers,
    response::Response,
    route,
  },
};

use crate::state::AppState;

/// `user` part of the Better Auth `get-session` response (the admin plugin adds `role`).
#[derive(Clone, Debug, Deserialize)]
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

/// Better Auth `get-session` body; the endpoint returns JSON `null` when signed out.
#[derive(Debug, Deserialize)]
struct SessionResponse {
  user: User,
}

fn state(cx: &Cx) -> &AppState {
  context::<AppState>(cx)
}

fn cookie_header(cx: &Cx) -> Option<&str> {
  headers(cx)
    .get(COOKIE)
    .and_then(|v| v.to_str().ok())
    .filter(|v| !v.is_empty())
}

/// The signed-in user, or `None` when signed out. Cached for the request.
///
/// An unreachable auth server is an error (502-style), not "signed out", so a
/// blip never shows the sign-in screen to a signed-in admin.
#[memoize(as_ref)]
pub async fn current_user(cx: &Cx) -> Result<Option<User>> {
  if let Some(user) = dev_fake_admin() {
    return Ok(Some(user));
  }
  let Some(cookie) = cookie_header(cx) else {
    return Ok(None);
  };
  let state = state(cx);
  let res = state
    .http
    .get(format!(
      "{}/api/auth/get-session",
      state.config.better_auth_url
    ))
    .header(COOKIE, cookie)
    .send()
    .await
    .and_then(reqwest::Response::error_for_status)
    .map_err(|e| {
      eprintln!("better auth get-session failed: {e}");
      internal_server_error(e)
    })?;
  // Session refreshes (Better Auth's `updateAge`) come back as Set-Cookie;
  // hand them to `relay_session_cookies` so the browser's cookie is extended.
  if let Some(relay) = try_context::<SessionCookies>(cx) {
    let mut pending = relay
      .0
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner);
    pending.extend(relay_cookies(res.headers()).into_iter().map(|(_, v)| v));
  }
  let body = res
    .json::<Option<SessionResponse>>()
    .await
    .map_err(internal_server_error)?;
  Ok(body.map(|s| s.user))
}

/// `Set-Cookie` values from `get-session`, collected during a request.
#[derive(Default)]
pub struct SessionCookies(std::sync::Mutex<Vec<http::HeaderValue>>);

/// Pathless layer: appends the auth server's session-refresh cookies (if
/// any) to the response. Without it, server-side session lookups would let
/// the browser's session cookie expire even for active users.
pub fn relay_session_cookies<'a>(
  cx: &'a Cx,
  body: topcoat::router::Body,
  next: topcoat::router::Next<'a>,
) -> topcoat::router::LayerFuture<'a> {
  Box::pin(async move {
    let cx = cx.with(SessionCookies::default());
    let mut response = next.run(&cx, body).await?;
    if let Some(relay) = try_context::<SessionCookies>(&cx) {
      let pending = std::mem::take(
        &mut *relay
          .0
          .lock()
          .unwrap_or_else(std::sync::PoisonError::into_inner),
      );
      for value in pending {
        response
          .headers_mut()
          .append(http::header::SET_COOKIE, value);
      }
    }
    Ok(response)
  })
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

/// Guard for admin-only data: 401 when signed out, 403 for non-admins.
///
/// Pages render the sign-in / no-access screens themselves (see
/// [`crate::app::gate`]); shards and procedures, which have their own HTTP
/// endpoints, must call this directly.
pub async fn require_admin(cx: &Cx) -> Result<&User> {
  let user = current_user(cx).await?.as_ref().ok_or_else(unauthorized)?;
  if !user.is_admin() {
    return Err(forbidden().into());
  }
  Ok(user)
}

/// Public origin of this request (`https://links.example.org`), as the browser
/// sees it. Vercel and local dev both send `Host`; Vercel adds
/// `X-Forwarded-Proto`.
pub fn public_origin(cx: &Cx) -> String {
  let headers = headers(cx);
  let header = |name: &str| {
    headers
      .get(name)
      .and_then(|v| v.to_str().ok())
      .map(|v| v.split(',').next().unwrap_or(v).trim().to_owned())
      .filter(|v| !v.is_empty())
  };
  let host = header("x-forwarded-host")
    .or_else(|| header("host"))
    .unwrap_or_else(|| "localhost".to_owned());
  let proto = header("x-forwarded-proto").unwrap_or_else(|| {
    if host.starts_with("localhost") || host.starts_with("127.0.0.1") {
      "http".to_owned()
    } else {
      "https".to_owned()
    }
  });
  format!("{proto}://{host}")
}

/// Same-origin path to return to after sign-in (`/expenses?month=…`), never
/// an absolute or protocol-relative URL.
fn safe_return_path(raw: Option<&str>) -> &str {
  match raw {
    Some(path) if path.starts_with('/') && !path.starts_with("//") && !path.contains('\\') => path,
    _ => "/",
  }
}

#[derive(Debug, Deserialize)]
pub struct SignInForm {
  provider: String,
  return_to: Option<String>,
}

/// Body of Better Auth's `POST /api/auth/sign-in/social`. Field names are
/// explicit: Better Auth expects `callbackURL` (not serde's camelCase
/// `callbackUrl`) and silently falls back to its own base URL otherwise,
/// which landed users on the auth server after signing in.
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

#[derive(Deserialize)]
struct SocialSignInResponse {
  url: String,
}

/// `Set-Cookie` headers from an auth-server response, ready to relay.
fn relay_cookies(from: &ReqwestHeaders) -> http::HeaderMap {
  let mut out = http::HeaderMap::new();
  for value in from.get_all(SET_COOKIE) {
    if let Ok(value) = http::HeaderValue::from_bytes(value.as_bytes()) {
      out.append(http::header::SET_COOKIE, value);
    }
  }
  out
}

fn see_other(location: &str, mut headers: http::HeaderMap) -> Result<Response> {
  let location = http::HeaderValue::from_str(location).map_err(internal_server_error)?;
  headers.insert(http::header::LOCATION, location);
  headers.insert(
    http::header::CACHE_CONTROL,
    http::HeaderValue::from_static("no-store"),
  );
  let mut response = Response::new(topcoat::router::Body::empty());
  *response.status_mut() = http::StatusCode::SEE_OTHER;
  *response.headers_mut() = headers;
  Ok(response)
}

/// `POST /auth/sign-in` (form: `provider`, `return_to`): start social sign-in.
///
/// Asks the auth server for the provider's authorization URL, relays the OAuth
/// state cookie it sets (scoped to the shared cookie domain, so the auth
/// server's callback sees it), and redirects the browser to the provider.
#[route(POST "/auth/sign-in")]
pub async fn sign_in(cx: &Cx, Form(form): Form<SignInForm>) -> Result<Response> {
  let return_path = safe_return_path(form.return_to.as_deref());
  if !matches!(form.provider.as_str(), "google" | "github") {
    return see_other(return_path, http::HeaderMap::new());
  }
  let origin = public_origin(cx);
  let callback = format!("{origin}{return_path}");
  let error_callback = format!(
    "{origin}{return_path}{}sign_in_error=1",
    if return_path.contains('?') { '&' } else { '?' }
  );
  let state = state(cx);
  let result = state
    .http
    .post(format!(
      "{}/api/auth/sign-in/social",
      state.config.better_auth_url
    ))
    .header(ORIGIN, &origin)
    .json(&SocialSignInBody {
      provider: &form.provider,
      callback_url: &callback,
      error_callback_url: &error_callback,
      disable_redirect: true,
    })
    .send()
    .await
    .and_then(reqwest::Response::error_for_status);
  let res = match result {
    Ok(res) => res,
    Err(e) => {
      eprintln!("better auth sign-in/social failed: {e}");
      return see_other(&error_callback, http::HeaderMap::new());
    }
  };
  let cookies = relay_cookies(res.headers());
  match res.json::<SocialSignInResponse>().await {
    Ok(body) => see_other(&body.url, cookies),
    Err(e) => {
      eprintln!("better auth sign-in/social: unexpected response: {e}");
      see_other(&error_callback, http::HeaderMap::new())
    }
  }
}

/// `POST /auth/sign-out`: end the Better Auth session and return home.
#[route(POST "/auth/sign-out")]
pub async fn sign_out(cx: &Cx) -> Result<Response> {
  let Some(cookie) = cookie_header(cx) else {
    return see_other("/", http::HeaderMap::new());
  };
  let origin = public_origin(cx);
  let state = state(cx);
  let res = state
    .http
    .post(format!(
      "{}/api/auth/sign-out",
      state.config.better_auth_url
    ))
    .header(COOKIE, cookie)
    .header(ORIGIN, &origin)
    .json(&serde_json::json!({}))
    .send()
    .await;
  let cookies = match res {
    Ok(res) if res.status().is_success() => relay_cookies(res.headers()),
    Ok(res) => {
      eprintln!("better auth sign-out returned {}", res.status());
      http::HeaderMap::new()
    }
    Err(e) => {
      eprintln!("better auth sign-out failed: {e}");
      http::HeaderMap::new()
    }
  };
  see_other("/", cookies)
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
      safe_return_path(Some("/expenses?month=2026-10")),
      "/expenses?month=2026-10"
    );
    assert_eq!(safe_return_path(Some("//evil.com")), "/");
    assert_eq!(safe_return_path(Some("https://evil.com")), "/");
    assert_eq!(safe_return_path(Some("/\\evil.com")), "/");
    assert_eq!(safe_return_path(None), "/");
  }
}
