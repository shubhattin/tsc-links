//! Values that differ between SSR and the browser, computed so both render
//! the same markup (no hydration mismatch), plus small browser helpers.

/// `links.example.org` (with port, if any): the request's host during SSR,
/// `location.host` in the browser.
pub fn current_host() -> String {
  #[cfg(feature = "ssr")]
  {
    leptos::prelude::use_context::<http::request::Parts>()
      .map(|parts| crate::server::auth::public_host(&parts.headers))
      .unwrap_or_default()
  }
  #[cfg(not(feature = "ssr"))]
  {
    leptos::prelude::window()
      .location()
      .host()
      .unwrap_or_default()
  }
}

/// `https://links.example.org`.
pub fn current_origin() -> String {
  #[cfg(feature = "ssr")]
  {
    leptos::prelude::use_context::<http::request::Parts>()
      .map(|parts| crate::server::auth::public_origin(&parts.headers))
      .unwrap_or_default()
  }
  #[cfg(not(feature = "ssr"))]
  {
    leptos::prelude::window()
      .location()
      .origin()
      .unwrap_or_default()
  }
}

/// Public short URL of a slug.
pub fn short_url(slug: &str) -> String {
  format!("{}/{slug}", current_origin())
}

/// `links.example.org/slug` (no scheme), for display.
pub fn short_url_display(slug: &str) -> String {
  format!("{}/{slug}", current_host())
}

/// Copy text to the clipboard; `false` when the browser refused.
pub async fn copy_to_clipboard(text: &str) -> bool {
  #[cfg(feature = "hydrate")]
  {
    let promise = leptos::prelude::window()
      .navigator()
      .clipboard()
      .write_text(text);
    wasm_bindgen_futures::JsFuture::from(promise).await.is_ok()
  }
  #[cfg(not(feature = "hydrate"))]
  {
    let _ = text;
    false
  }
}

/// "3 days ago" / "yesterday" / "just now", like `Intl.RelativeTimeFormat`
/// with `numeric: "auto"`.
pub fn time_ago(rfc3339: &str) -> String {
  let Ok(then) = chrono::DateTime::parse_from_rfc3339(rfc3339) else {
    return String::new();
  };
  let seconds = (chrono::Utc::now() - then.with_timezone(&chrono::Utc)).num_seconds() as f64;
  const UNITS: [(&str, f64, &str); 6] = [
    ("year", 365.0 * 86400.0, "last year"),
    ("month", 30.0 * 86400.0, "last month"),
    ("week", 7.0 * 86400.0, "last week"),
    ("day", 86400.0, "yesterday"),
    ("hour", 3600.0, ""),
    ("minute", 60.0, ""),
  ];
  for (unit, size, previous) in UNITS {
    if seconds.abs() >= size {
      let n = (seconds / size).round() as i64;
      return match n {
        1 if !previous.is_empty() => previous.to_owned(),
        1 => format!("1 {unit} ago"),
        n if n > 1 => format!("{n} {unit}s ago"),
        // Future timestamps (clock skew).
        _ => "just now".to_owned(),
      };
    }
  }
  "just now".to_owned()
}

/// `state`, but `false` during SSR and the hydration pass.
///
/// For UI that reflects a query's fetch state (a spinning refresh icon). On
/// the server a resource's fetch can already be running when the markup is
/// rendered (it is on Vercel), so `subscribe_is_fetching` renders `true`.
/// Hydration keeps the server's attributes, while the browser's own signal
/// starts at `false` and never changes, so the button stayed disabled and
/// spinning. Effects only run in the browser after hydration, so both sides
/// render the idle state and the real one takes over from there.
pub fn after_hydration(state: leptos::prelude::Signal<bool>) -> leptos::prelude::Signal<bool> {
  use leptos::prelude::*;
  let hydrated = RwSignal::new(false);
  Effect::new(move |_| hydrated.set(true));
  Signal::derive(move || hydrated.get() && state.get())
}

/// Navigate the whole page (leaves the app, e.g. to an OAuth provider).
pub fn hard_navigate(url: &str) {
  #[cfg(feature = "hydrate")]
  {
    let _ = leptos::prelude::window().location().set_href(url);
  }
  #[cfg(not(feature = "hydrate"))]
  let _ = url;
}

#[cfg(test)]
mod tests {
  use super::time_ago;

  #[test]
  fn relative_times() {
    let ago = |secs: i64| (chrono::Utc::now() - chrono::Duration::seconds(secs)).to_rfc3339();
    assert_eq!(time_ago(&ago(5)), "just now");
    assert_eq!(time_ago(&ago(90)), "2 minutes ago");
    assert_eq!(time_ago(&ago(86400)), "yesterday");
    assert_eq!(time_ago(&ago(3 * 86400)), "3 days ago");
    assert_eq!(time_ago(&ago(8 * 86400)), "last week");
  }
}
