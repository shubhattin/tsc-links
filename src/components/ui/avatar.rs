//! Avatar (rust-ui `avatar`, shadcn-svelte classes): image with an initials
//! fallback underneath (shown while loading, or when the image fails).

use leptos::prelude::*;

use super::cn;

#[component]
pub fn Avatar(
  #[prop(into)] image: Option<String>,
  #[prop(into)] alt: String,
  #[prop(into)] fallback: String,
  #[prop(into, optional)] class: String,
) -> impl IntoView {
  let failed = RwSignal::new(false);
  let class = cn(
    "group/avatar relative flex size-8 shrink-0 rounded-full select-none after:absolute after:inset-0 after:rounded-full after:border after:border-border after:mix-blend-darken data-[size=lg]:size-10 data-[size=sm]:size-6 dark:after:mix-blend-lighten",
    &class,
  );
  view! {
    <span data-slot="avatar" data-size="default" class=class>
      <span class="flex size-full items-center justify-center rounded-full bg-muted text-xs text-muted-foreground">
        {fallback}
      </span>
      {image
        .map(|src| {
          view! {
            <img
              src=src
              alt=alt
              referrerpolicy="no-referrer"
              class="absolute inset-0 aspect-square size-full rounded-full object-cover"
              class:hidden=move || failed.get()
              on:error=move |_| failed.set(true)
            />
          }
        })}
    </span>
  }
}
