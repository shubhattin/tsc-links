//! Loading placeholder (rust-ui `skeleton`, shadcn-svelte classes).

use leptos::prelude::*;

use super::cn;

#[component]
pub fn Skeleton(#[prop(into, optional)] class: String) -> impl IntoView {
  view! { <div data-slot="skeleton" class=cn("animate-pulse rounded-2xl bg-muted", &class)></div> }
}
