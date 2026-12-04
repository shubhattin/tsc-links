//! Public short-link redirects: `GET /{slug}` → `302 Found` to the target.
//!
//! Lookup order: Redis → Postgres (then cached). Missing, disabled or
//! malformed slugs get a small standalone HTML 404 page.

use topcoat::{
  Result,
  context::{Cx, context},
  router::{Body, module_param, response::Response, route},
};

use crate::features::links;
use crate::state::AppState;

module_param!(pub slug);

#[route(GET)]
pub async fn redirect(cx: &Cx) -> Result<Response> {
  let state = context::<AppState>(cx);
  match links::resolve(state, slug(cx)).await {
    Ok(Some(url)) => Ok(found(&url)),
    Ok(None) => Ok(not_found_response()),
    Err(e) => {
      eprintln!("redirect lookup failed for '{}': {e}", slug(cx));
      let mut response = Response::new(Body::from("Internal Server Error"));
      *response.status_mut() = http::StatusCode::INTERNAL_SERVER_ERROR;
      Ok(response)
    }
  }
}

/// `302 Found`: links are editable, so browsers must not cache the hop
/// permanently (no 301/308).
fn found(url: &str) -> Response {
  let mut response = Response::new(Body::empty());
  match http::HeaderValue::from_str(url) {
    Ok(location) => {
      *response.status_mut() = http::StatusCode::FOUND;
      let headers = response.headers_mut();
      headers.insert(http::header::LOCATION, location);
      headers.insert(
        http::header::CACHE_CONTROL,
        http::HeaderValue::from_static("private, max-age=0"),
      );
    }
    Err(_) => {
      *response.status_mut() = http::StatusCode::INTERNAL_SERVER_ERROR;
      *response.body_mut() = Body::from("Invalid redirect target");
    }
  }
  response
}

const NOT_FOUND_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<meta name="robots" content="noindex" />
<title>Link not found</title>
<style>
  :root { color-scheme: light dark; --bg: #faf9f5; --fg: #3d3929; --muted: #83827d; --accent: #c96442; }
  @media (prefers-color-scheme: dark) { :root { --bg: #262624; --fg: #c3c0b6; --muted: #b7b5a9; --accent: #d97757; } }
  * { box-sizing: border-box; }
  body { margin: 0; min-height: 100svh; display: grid; place-items: center; background: var(--bg); color: var(--fg);
    font-family: ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif; padding: 24px; }
  main { text-align: center; max-width: 28rem; }
  .code { font-size: 4.5rem; font-weight: 700; letter-spacing: -0.04em; color: var(--accent); line-height: 1; margin: 0; }
  h1 { font-size: 1.125rem; margin: 1rem 0 0.5rem; }
  p { margin: 0; color: var(--muted); font-size: 0.925rem; line-height: 1.5; }
</style>
</head>
<body>
<main>
  <p class="code">404</p>
  <h1>This link doesn't exist</h1>
  <p>It may have been removed, disabled, or mistyped. Check the address and try again.</p>
</main>
</body>
</html>
"#;

/// HTML 404 for unknown / disabled slugs and any other unmatched path.
pub fn not_found_response() -> Response {
  let mut response = Response::new(Body::from(NOT_FOUND_HTML));
  *response.status_mut() = http::StatusCode::NOT_FOUND;
  let headers = response.headers_mut();
  headers.insert(
    http::header::CONTENT_TYPE,
    http::HeaderValue::from_static("text/html; charset=utf-8"),
  );
  headers.insert(
    http::header::CACHE_CONTROL,
    http::HeaderValue::from_static("public, max-age=60"),
  );
  response
}
