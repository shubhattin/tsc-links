//! Separator (rust-ui `separator`, shadcn-svelte classes).

use leptos::prelude::*;

use super::cn;

#[component]
pub fn Separator(
  #[prop(optional)] vertical: bool,
  #[prop(into, optional)] class: String,
) -> impl IntoView {
  let class = cn(
    "shrink-0 bg-border data-horizontal:h-px data-horizontal:w-full data-vertical:w-px data-vertical:self-stretch",
    &class,
  );
  view! {
    <div
      data-slot="separator"
      role="separator"
      data-orientation=if vertical { "vertical" } else { "horizontal" }
      class=class
    ></div>
  }
}
