//! In-app 404 (unknown client-side routes). Unknown paths requested from the
//! server get the plain 404 page from `server::redirect` instead.

use leptos::prelude::*;

use crate::components::ui::button::{ButtonLink, ButtonVariant};

#[component]
pub fn NotFound() -> impl IntoView {
  #[cfg(feature = "ssr")]
  if let Some(response) = use_context::<leptos_axum::ResponseOptions>() {
    response.set_status(http::StatusCode::NOT_FOUND);
  }
  view! {
    <main class="grid min-h-svh place-items-center p-6 text-center">
      <div class="max-w-md">
        <p class="text-7xl leading-none font-bold tracking-tighter text-primary">"404"</p>
        <h1 class="mt-4 text-lg font-semibold">"This page doesn't exist"</h1>
        <p class="mt-2 text-sm text-muted-foreground">"Check the address and try again."</p>
        <ButtonLink href="/" variant=ButtonVariant::Outline class="mt-6">
          "Go home"
        </ButtonLink>
      </div>
    </main>
  }
}
