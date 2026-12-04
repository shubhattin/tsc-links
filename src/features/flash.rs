//! One-shot toast messages across a POST → redirect → GET round trip
//! (the expense forms submit natively, so their result arrives on the next
//! page load). Stored in a short-lived cookie and removed when read.

use serde::{Deserialize, Serialize};
use topcoat::{
  context::Cx,
  cookie::{Cookies, SameSite, cookie_store, cookies, time::Duration},
};

use crate::components::toast::Toast;

const COOKIE: &str = "flash";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Flash {
  kind: String,
  title: String,
  description: String,
}

fn jar(cx: &Cx) -> impl Cookies + '_ {
  cookies(cx)
    .default_path("/")
    .default_http_only(true)
    .default_same_site(SameSite::Lax)
    .default_max_age(Duration::minutes(2))
}

/// Queue a toast for the next page render.
pub fn set(cx: &Cx, kind: &str, title: &str, description: &str) {
  let flash = Flash {
    kind: kind.to_owned(),
    title: title.to_owned(),
    description: description.to_owned(),
  };
  if let Err(e) = cookie_store::<Flash, _>(jar(cx), COOKIE)
    .set(flash)
    .commit()
  {
    eprintln!("could not store flash message: {e}");
  }
}

/// Take the pending toast, if any (clears the cookie).
pub fn take(cx: &Cx) -> Option<Toast> {
  let store = cookie_store::<Flash, _>(jar(cx), COOKIE);
  match store.parse() {
    Ok(Some(store)) => {
      let flash = store.get();
      store.remove();
      Some(Toast {
        seq: 1,
        kind: flash.kind,
        title: flash.title,
        description: flash.description,
      })
    }
    Ok(None) => None,
    Err(_) => {
      cookie_store::<Flash, _>(jar(cx), COOKIE).remove();
      None
    }
  }
}
