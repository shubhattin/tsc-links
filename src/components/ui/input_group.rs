//! Input group (rust-ui `input_group`, shadcn-svelte classes): an input with
//! leading/trailing addons (icons, text, kbd hints).

use leptos::html;
use leptos::prelude::*;

use super::cn;
use super::input::INPUT_CLASS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AddonAlign {
  #[default]
  InlineStart,
  InlineEnd,
}

#[component]
pub fn InputGroup(#[prop(into, optional)] class: String, children: Children) -> impl IntoView {
  let class = cn(
    "group/input-group relative flex h-8 w-full min-w-0 items-center rounded-2xl border border-transparent bg-input/50 transition-[color,box-shadow] duration-200 outline-none has-[[data-slot=input-group-control]:focus-visible]:border-ring has-[[data-slot=input-group-control]:focus-visible]:ring-3 has-[[data-slot=input-group-control]:focus-visible]:ring-ring/30 has-[[data-slot][aria-invalid=true]]:border-destructive has-[[data-slot][aria-invalid=true]]:ring-3 has-[[data-slot][aria-invalid=true]]:ring-destructive/20 has-[>textarea]:h-auto dark:has-[[data-slot][aria-invalid=true]]:ring-destructive/40 has-[>[data-align=inline-start]]:[&>input]:pl-1.5 has-[>[data-align=inline-end]]:[&>input]:pr-1.5",
    &class,
  );
  view! {
    <div data-slot="input-group" role="group" class=class>
      {children()}
    </div>
  }
}

#[component]
pub fn InputGroupAddon(
  #[prop(optional)] align: AddonAlign,
  #[prop(into, optional)] class: String,
  children: Children,
) -> impl IntoView {
  let (align_attr, align_class) = match align {
    AddonAlign::InlineStart => (
      "inline-start",
      "pl-2 has-[>button]:ml-[-0.3rem] has-[>kbd]:ml-[-0.15rem] order-first",
    ),
    AddonAlign::InlineEnd => (
      "inline-end",
      "pr-2 has-[>button]:mr-[-0.3rem] has-[>kbd]:mr-[-0.15rem] order-last",
    ),
  };
  let class = cn(
    &format!(
      "h-auto gap-2 py-1.5 text-sm font-medium text-muted-foreground group-data-[disabled=true]/input-group:opacity-50 **:data-[slot=kbd]:rounded-2xl **:data-[slot=kbd]:bg-muted-foreground/10 **:data-[slot=kbd]:px-1.5 [&>svg:not([class*='size-'])]:size-4 flex cursor-text items-center justify-center select-none {align_class}"
    ),
    &class,
  );
  view! {
    <div data-slot="input-group-addon" data-align=align_attr role="group" class=class>
      {children()}
    </div>
  }
}

#[component]
pub fn InputGroupText(#[prop(into, optional)] class: String, children: Children) -> impl IntoView {
  let class = cn(
    "flex items-center gap-2 text-sm text-muted-foreground [&_svg]:pointer-events-none [&_svg:not([class*='size-'])]:size-4",
    &class,
  );
  view! { <span class=class>{children()}</span> }
}

/// The input inside an [`InputGroup`] (two-way bound to `value`).
#[component]
pub fn InputGroupInput(
  value: RwSignal<String>,
  #[prop(into, optional)] class: String,
  #[prop(optional)] node_ref: NodeRef<html::Input>,
  #[prop(into, optional)] invalid: Signal<bool>,
) -> impl IntoView {
  let class = cn(
    INPUT_CLASS,
    &cn(
      "min-w-0 flex-1 rounded-none border-0 bg-transparent shadow-none ring-0 focus-visible:ring-0 aria-invalid:ring-0 dark:bg-transparent",
      &class,
    ),
  );
  view! {
    <input
      data-slot="input-group-control"
      class=class
      bind:value=value
      node_ref=node_ref
      aria-invalid=move || invalid.get().then_some("true")
    />
  }
}
