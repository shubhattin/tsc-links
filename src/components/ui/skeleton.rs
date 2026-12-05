//! Loading placeholder (rust-ui `skeleton`, shadcn-svelte classes).

use leptos::prelude::*;

use super::cn;

#[component]
pub fn Skeleton(#[prop(into, optional)] class: String) -> impl IntoView {
  // In dark mode `bg-muted` is darker than the background and cards, so
  // skeletons looked like holes; a faint foreground wash reads as a
  // placeholder there.
  view! { <div data-slot="skeleton" class=cn("animate-pulse rounded-2xl bg-muted dark:bg-foreground/10", &class)></div> }
}
