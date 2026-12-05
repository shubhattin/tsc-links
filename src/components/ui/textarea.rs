//! Textarea (rust-ui `textarea`, shadcn-svelte classes).

use leptos::prelude::*;

use super::cn;

#[component]
pub fn Textarea(value: RwSignal<String>, #[prop(into, optional)] class: String) -> impl IntoView {
  let class = cn(
    "flex field-sizing-content min-h-16 w-full resize-none rounded-2xl border border-transparent bg-input/50 px-2.5 py-2 text-base transition-[color,box-shadow] duration-200 outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 md:text-sm dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40",
    &class,
  );
  view! { <textarea data-slot="textarea" class=class bind:value=value></textarea> }
}
