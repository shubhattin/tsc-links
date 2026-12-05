//! `/`: the short-link manager.

use leptos::prelude::*;

use crate::components::app_header::AppHeader;
use crate::components::auth::AdminGate;
use crate::components::links::{CreateLinkDialog, LinkList};

#[component]
pub fn LinksPage() -> impl IntoView {
  let creating = RwSignal::new(false);
  view! {
    <div class="flex min-h-svh flex-col">
      <AppHeader />
      <main class="mx-auto w-full max-w-3xl flex-1 px-4 py-8 sm:py-12">
        <AdminGate>
          <LinkList on_add=move |()| creating.set(true) />
          <CreateLinkDialog open=creating />
        </AdminGate>
      </main>
    </div>
  }
}
