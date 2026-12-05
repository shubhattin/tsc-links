//! Loading placeholder (rust-ui `skeleton`, shadcn-svelte classes).

use leptos::prelude::*;

use super::cn;

#[component]
pub fn Skeleton(#[prop(into, optional)] class: String) -> impl IntoView {
  // `bg-muted` is darker than the background in dark mode, so skeletons looked
  // like holes. Keep it for light mode, use a translucent foreground wash in
  // dark mode instead.
  view! { <div data-slot="skeleton" class=cn("animate-pulse rounded-2xl bg-muted dark:bg-muted-foreground/20", &class)></div> }
}
