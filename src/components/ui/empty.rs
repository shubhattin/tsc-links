//! Empty state (rust-ui `empty`, shadcn-svelte classes).

use leptos::prelude::*;

use super::cn;

clx! {Empty, div, "flex w-full min-w-0 flex-1 flex-col items-center justify-center gap-4 rounded-3xl border-dashed p-12 text-center text-balance"}
clx! {EmptyHeader, div, "flex max-w-sm flex-col items-center gap-2"}
clx! {EmptyTitle, div, "text-lg font-medium tracking-tight"}
clx! {EmptyDescription, div, "text-sm/relaxed text-muted-foreground [&>a]:underline [&>a]:underline-offset-4 [&>a:hover]:text-primary"}
clx! {EmptyContent, div, "flex w-full max-w-sm min-w-0 flex-col items-center gap-4 text-sm text-balance"}

/// The icon tile above an empty state's title.
#[component]
pub fn EmptyMedia(#[prop(into, optional)] class: String, children: Children) -> impl IntoView {
  let class = cn(
    "mb-2 flex size-10 shrink-0 items-center justify-center rounded-xl bg-muted text-foreground [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-5",
    &class,
  );
  view! {
    <div data-slot="empty-icon" class=class>
      {children()}
    </div>
  }
}
