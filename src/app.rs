//! Module-routed pages. `module_router!()` maps this module to `/`:
//!
//! - `/`: links admin ([`home`])
//! - `/expenses`: expense tracking ([`expenses`])
//! - `/{slug}`: public short-link redirects ([`slug`])
//!
//! Form endpoints (`/auth/*`, `/theme`), procedures and shards live in
//! [`crate::features`] / [`crate::views`] and are registered by `.discover()`.

pub mod expenses;
pub mod slug;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use topcoat::{
  Result,
  asset::{AssetBundle, RouterBuilderAssetExt},
  context::Cx,
  cookie::CookieLayer,
  router::{
    Body, LayerFn, LayerFuture, Next, Path, Router, RouterBuilderDiscoverExt, Slot,
    error::NotFoundError, layout, module_router, page, query_params,
  },
  runtime::{Event, RuntimeLayer, signal},
  tailwind,
  view::{View, component, view},
};

use crate::components::app_header::{Section, app_header};
use crate::components::auth_screens::{no_access, sign_in_card};
use crate::components::toast::{Toast, toaster};
use crate::features::auth::{User, current_user};
use crate::features::theme::theme;
use crate::state::AppState;
use crate::utils::cache::LinkCache;
use crate::utils::config::EnvConfig;
use crate::views::links::links_section;

/// Where the Topcoat asset bundle (CSS, runtime script) lives at runtime.
pub enum AssetSource {
  /// `assets/` next to the executable (`topcoat dev`, `topcoat asset bundle`).
  NextToExecutable,
  /// A bundle directory, resolved against the executable's directory first and
  /// then the working directory (Vercel ships it via `includeFiles`).
  Directory(&'static str),
}

impl AssetSource {
  fn load(self) -> AssetBundle {
    match self {
      Self::NextToExecutable => AssetBundle::load().expect("asset bundle next to the executable"),
      Self::Directory(dir) => {
        let exe_dir = std::env::current_exe()
          .ok()
          .and_then(|p| p.parent().map(|p| p.join(dir)));
        for candidate in exe_dir.into_iter().chain([PathBuf::from(dir)]) {
          if candidate.join("manifest.toml").is_file() {
            return AssetBundle::load_dir(&candidate).expect("load asset bundle");
          }
        }
        panic!("asset bundle `{dir}` not found (run build.sh / topcoat asset bundle)");
      }
    }
  }
}

/// Load env, then connect Postgres and Redis concurrently (cold starts matter
/// on Vercel). Redis failures only disable the cache.
pub async fn init_state() -> std::result::Result<AppState, String> {
  let _ = dotenvy::dotenv();
  let _ = dotenvy::from_filename(".env.local");

  let config = EnvConfig::from_env()?;
  let database_url = std::env::var("PG_DATABASE_URL")
    .map_err(|_| "PG_DATABASE_URL must be set: missing environment variable".to_string())?;

  let (db, cache) = tokio::join!(
    crate::utils::db::connect(&database_url),
    LinkCache::connect(config.redis_url.as_deref()),
  );
  let db = db.map_err(|e| format!("failed to connect to database: {e}"))?;

  let http = reqwest::Client::builder()
    .timeout(Duration::from_secs(10))
    .build()
    .map_err(|e| format!("failed to build HTTP client: {e}"))?;

  Ok(AppState {
    db,
    cache,
    http,
    config: Arc::new(config),
  })
}

/// The application router.
pub fn router(state: AppState, assets: AssetSource) -> Router {
  module_router!()
    .discover()
    .with(state)
    .assets(assets.load())
    .layer(LayerFn::new(None::<&Path>, not_found_page))
    .layer(LayerFn::new(
      None::<&Path>,
      crate::features::auth::relay_session_cookies,
    ))
    .layer(CookieLayer::new())
    // Register the runtime after the application layers so reruns use them too.
    .layer(RuntimeLayer::new())
    .build()
}

/// Unmatched paths (e.g. `/a/b`) get the same HTML 404 page as unknown
/// slugs. Pathless (registered with `LayerFn::new(None, ..)`), so it also
/// wraps routing misses, which arrive as a `NotFoundError`.
fn not_found_page<'a>(cx: &'a Cx, body: Body, next: Next<'a>) -> LayerFuture<'a> {
  Box::pin(async move {
    match next.run(cx, body).await {
      Err(e) if e.is::<NotFoundError>() => Ok(slug::not_found_response()),
      other => other,
    }
  })
}

#[layout]
async fn root(cx: &Cx, slot: Slot<'_>) -> Result<impl View> {
  let theme = theme(cx);
  Ok(view! {
    <!DOCTYPE html>
    <html lang="en" class=(theme.html_class()) style=(theme.color_scheme())>
        <head>
            <meta charset="utf-8">
            <meta name="viewport" content="width=device-width, initial-scale=1">
            <meta name="robots" content="noindex">
            <title>"Links"</title>
            <link rel="icon" href="/favicon.svg" type="image/svg+xml">
            <link rel="stylesheet" href=(tailwind::stylesheet!())>
            topcoat::runtime::script()
            topcoat::dev::script()
        </head>
        <body
            @keydown=$(|e: Event| {
                // `/` focuses the page's search box (unless already typing).
                if e.key == "/" {
                    if !e.ctrl_key {
                        if !e.meta_key {
                            if !e.alt_key {
                                // `${e}` wraps the DOM event in `.inner`.
                                let _js = raw!(
                                    "(() => { const ev = ${e}.inner; if (ev.target?.closest?.('input, textarea, select, [contenteditable=\"true\"], dialog[open]')) return; const s = document.querySelector('[data-search]'); if (s) { ev.preventDefault(); s.focus(); } })()",
                                    (),
                                );
                            }
                        }
                    }
                }
            })
        >
            (slot)
        </body>
    </html>
})
}

/// Who is looking at an admin page.
pub enum Gate<'a> {
  SignedOut,
  NoAccess(&'a User),
  Admin(&'a User),
}

/// Resolve the session for a page (pages render the sign-in / no-access
/// screens themselves instead of erroring).
pub async fn gate(cx: &Cx) -> Result<Gate<'_>> {
  Ok(match current_user(cx).await?.as_ref() {
    None => Gate::SignedOut,
    Some(user) if user.is_admin() => Gate::Admin(user),
    Some(user) => Gate::NoAccess(user),
  })
}

#[query_params]
pub struct AuthQuery {
  sign_in_error: Option<String>,
}

/// Initial toast for a page: the sign-in error flag set by `/auth/sign-in`.
pub fn initial_toast(cx: &Cx) -> Toast {
  match query_params::<AuthQuery>(cx) {
    Ok(q) if q.sign_in_error.is_some() => Toast::initial_error(
      "Sign-in failed",
      "Could not reach the sign-in provider. Try again.",
    ),
    _ => Toast::default(),
  }
}

/// Page frame shared by `/` and `/expenses`: header, main column, toaster.
#[component]
pub async fn page_shell(
  cx: &Cx,
  user: Option<&User>,
  section: Section,
  #[default("max-w-3xl")] width: &str,
  child: topcoat::view::Child<'_>,
) -> Result<impl View> {
  Ok(view! {
    <div class="flex min-h-svh flex-col">
        app_header(user: user, section: section)
        <main
            class=(topcoat::view::class!("mx-auto w-full flex-1 px-4 py-8 sm:py-12", width))
        >
            (child)
        </main>
    </div>
})
}

#[page]
pub async fn home(cx: &Cx) -> Result<impl View> {
  let gate = gate(cx).await?;
  let initial = initial_toast(cx);
  let toast = signal(cx, move || initial);
  let user = match gate {
    Gate::SignedOut => None,
    Gate::NoAccess(u) | Gate::Admin(u) => Some(u),
  };

  Ok(view! {
    page_shell(
        user: user,
        section: Section::Links,
        match gate {
            Gate::SignedOut => {
                sign_in_card()
            }
            Gate::NoAccess(user) => {
                no_access(user: user)
            }
            Gate::Admin(_) => {
                links_section(toast: &toast)
            }
        }
    )
    toaster(toast: &toast)
})
}
