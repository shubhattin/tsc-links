//! Text input (rust-ui `input`, shadcn-svelte classes).
//!
//! `value` is two-way bound. Other attributes pass through:
//! `<Input value=url attr:type="url" attr:required=true />`.

use leptos::html;
use leptos::prelude::*;

use super::cn;

pub const INPUT_CLASS: &str = "h-8 w-full min-w-0 rounded-2xl border border-transparent bg-input/50 px-2.5 py-1 text-base transition-[color,box-shadow] duration-200 outline-none file:inline-flex file:h-6 file:border-0 file:bg-transparent file:text-sm file:font-medium file:text-foreground placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30 disabled:pointer-events-none disabled:cursor-not-allowed disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 md:text-sm dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40";

#[component]
pub fn Input(
  value: RwSignal<String>,
  #[prop(into, optional)] class: String,
  #[prop(optional)] node_ref: NodeRef<html::Input>,
  /// `aria-invalid` (shows the destructive ring).
  #[prop(into, optional)]
  invalid: Signal<bool>,
) -> impl IntoView {
  view! {
    <input
      data-slot="input"
      class=cn(INPUT_CLASS, &class)
      bind:value=value
      node_ref=node_ref
      aria-invalid=move || invalid.get().then_some("true")
    />
  }
}
