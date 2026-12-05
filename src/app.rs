//! The HTML shell, the root component and the routes.
//!
//! Pages render on the server (out-of-order streaming), then hydrate. Data
//! comes from leptos-fetch queries ([`crate::queries`]) over the server
//! functions in [`crate::api`].

use leptos::prelude::*;
use leptos_fetch::QueryClient;
use leptos_meta::{HashedStylesheet, MetaTags, Title, provide_meta_context};
use leptos_router::components::{Route, Router, Routes};
use leptos_router::{Lazy, path};

use crate::components::theme::{THEME_SCRIPT, provide_theme};
use crate::components::ui::toast::{Toaster, provide_toasts};
use crate::pages::expenses::ExpensesPage;
use crate::pages::links::LinksPage;
use crate::pages::not_found::NotFound;

pub fn shell(options: LeptosOptions) -> impl IntoView {
  view! {
    <!DOCTYPE html>
    <html lang="en">
      <head>
        <meta charset="utf-8" />
        <meta name="viewport" content="width=device-width, initial-scale=1" />
        <meta name="robots" content="noindex" />
        // Theme class before first paint (no flash of the wrong theme).
        <script inner_html=THEME_SCRIPT></script>
        <link rel="icon" href="/favicon.svg" type="image/svg+xml" />
        // `/pkg/tsc_links.css`, or its content-hashed name in production.
        <HashedStylesheet options=options.clone() id="leptos" />
        <AutoReload options=options.clone() />
        <HydrationScripts options />
        <MetaTags />
      </head>
      <body class="bg-background font-sans text-foreground antialiased">
        <App />
      </body>
    </html>
  }
}

#[component]
pub fn App() -> impl IntoView {
  provide_meta_context();
  QueryClient::new().provide();
  provide_toasts();
  provide_theme();

  view! {
    <Title text="Links" />
    <Router>
      <Routes fallback=NotFound>
        <Route path=path!("/") view=LinksPage />
        // Route-level code splitting: with `cargo leptos build --split`, the
        // expenses page (dialogs, month picker, invoice viewer) is a separate
        // WASM chunk, loaded when the route is first visited.
        <Route path=path!("/expenses") view={Lazy::<ExpensesPage>::new()} />
      </Routes>
    </Router>
    <Toaster />
  }
}
