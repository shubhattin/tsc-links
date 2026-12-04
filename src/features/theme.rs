//! Light / dark / system color scheme, stored in a cookie and applied on the
//! server (`<html class>`), so pages never flash the wrong theme.
//!
//! `System` renders no class: `styles.css` then follows
//! `prefers-color-scheme` on its own (see the `dark` custom variant there).

use serde::Deserialize;
use topcoat::{
  Result,
  context::Cx,
  cookie::{Cookie, Cookies, SameSite, cookies, time::Duration},
  router::{content::Form, error::SeeOther, error::see_other, route},
};

const COOKIE: &str = "theme";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
  #[default]
  System,
  Light,
  Dark,
}

impl Theme {
  pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

  pub fn slug(self) -> &'static str {
    match self {
      Self::System => "system",
      Self::Light => "light",
      Self::Dark => "dark",
    }
  }

  pub fn label(self) -> &'static str {
    match self {
      Self::System => "System",
      Self::Light => "Light",
      Self::Dark => "Dark",
    }
  }

  fn parse(raw: &str) -> Option<Self> {
    Self::ALL.into_iter().find(|t| t.slug() == raw)
  }

  /// Class for `<html>`; `None` lets CSS follow the OS preference.
  pub fn html_class(self) -> Option<&'static str> {
    match self {
      Self::System => None,
      Self::Light => Some("light"),
      Self::Dark => Some("dark"),
    }
  }

  /// Native control / scrollbar colors.
  pub fn color_scheme(self) -> &'static str {
    match self {
      Self::System => "color-scheme: light dark",
      Self::Light => "color-scheme: light",
      Self::Dark => "color-scheme: dark",
    }
  }
}

/// The request's theme preference (cookie), `System` by default.
pub fn theme(cx: &Cx) -> Theme {
  cookies(cx)
    .get(COOKIE)
    .and_then(|c| Theme::parse(c.value()))
    .unwrap_or_default()
}

#[derive(Deserialize)]
pub struct ThemeForm {
  theme: String,
  return_to: Option<String>,
}

/// `POST /theme` (form: `theme`, `return_to`): store the preference and go back.
#[route(POST "/theme")]
pub async fn set_theme(cx: &Cx, Form(form): Form<ThemeForm>) -> Result<SeeOther> {
  if let Some(theme) = Theme::parse(&form.theme) {
    let jar = cookies(cx);
    if theme == Theme::System {
      jar.remove(Cookie::build((COOKIE, "")).path("/").build());
    } else {
      jar.add(
        Cookie::build((COOKIE, theme.slug()))
          .path("/")
          .http_only(true)
          .same_site(SameSite::Lax)
          .max_age(Duration::days(365))
          .build(),
      );
    }
  }
  let back = match form.return_to.as_deref() {
    Some(path) if path.starts_with('/') && !path.starts_with("//") => path,
    _ => "/",
  };
  Ok(see_other(back))
}
