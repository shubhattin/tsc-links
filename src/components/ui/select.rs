//! Select (rust-ui `select`, made controlled; shadcn-svelte classes): a
//! trigger that looks like an input and a floating list of [`SelectItem`]s.
//! Arbitrary content (e.g. a search box) may sit above the items.

use leptos::context::Provider;
use leptos::prelude::*;

use super::cn;
use super::icon::{Icon, LuCheck, LuChevronDown};
use super::popover::{Align, Floating};

#[derive(Clone, Copy)]
struct SelectCtx {
  open: RwSignal<bool>,
}

#[component]
pub fn Select(
  open: RwSignal<bool>,
  /// What the trigger shows (the selected value, or a placeholder).
  #[prop(into)]
  value: ViewFn,
  /// `true` while nothing is selected (muted trigger text).
  #[prop(into, optional)]
  placeholder: Signal<bool>,
  #[prop(into, optional)] id: Option<String>,
  #[prop(into, optional)] class: String,
  /// Extra panel classes (e.g. `max-h-80`).
  #[prop(into, optional)]
  content_class: String,
  children: ChildrenFn,
) -> impl IntoView {
  let trigger_class = StoredValue::new(cn(
    "flex h-8 w-fit items-center justify-between gap-1.5 rounded-2xl border border-transparent bg-input/50 px-3 py-2 text-sm whitespace-nowrap transition-[color,box-shadow] duration-200 outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50 data-placeholder:text-muted-foreground cursor-pointer [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4",
    &class,
  ));
  let id = StoredValue::new(id);
  let value = StoredValue::new(value);
  let trigger = ViewFn::from(move || {
    view! {
      <button
        type="button"
        id=id.get_value()
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded=move || open.get().to_string()
        data-placeholder=move || placeholder.get().then_some("")
        class=trigger_class.get_value()
      >
        <span class="flex min-w-0 items-center gap-1.5 truncate">{move || value.read_value().run()}</span>
        <Icon icon=LuChevronDown class="pointer-events-none size-4 text-muted-foreground" />
      </button>
    }
  });
  let panel_class = cn(
    "relative z-50 max-h-80 min-w-36 overflow-x-hidden overflow-y-auto rounded-2xl bg-popover p-1 text-popover-foreground shadow-lg ring-1 ring-foreground/5 duration-100 data-[side=bottom]:slide-in-from-top-2 data-[side=top]:slide-in-from-bottom-2 dark:ring-foreground/10 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95 data-closed:fill-mode-forwards",
    &content_class,
  );
  let children = StoredValue::new(children);
  view! {
    <Floating open align=Align::Start trigger panel_class role="listbox" wrapper_class="w-full *:w-full">
      <Provider value=SelectCtx { open }>{children.read_value()()}</Provider>
    </Floating>
  }
}

#[component]
pub fn SelectItem(
  #[prop(into)] selected: Signal<bool>,
  #[prop(into)] on_select: Callback<()>,
  #[prop(into, optional)] class: String,
  children: Children,
) -> impl IntoView {
  let ctx = use_context::<SelectCtx>();
  let class = cn(
    "relative flex min-h-7 w-full cursor-default items-center gap-2 rounded-xl py-1.5 pr-8 pl-2 text-left text-sm outline-hidden select-none hover:bg-accent hover:text-accent-foreground focus-visible:bg-accent focus-visible:text-accent-foreground [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4",
    &class,
  );
  view! {
    <button
      type="button"
      role="option"
      aria-selected=move || selected.get().to_string()
      class=class
      on:click=move |_| {
        on_select.run(());
        if let Some(ctx) = ctx {
          ctx.open.set(false);
        }
      }
    >
      <span class="pointer-events-none absolute right-2 flex size-4 items-center justify-center">
        <Show when=move || selected.get()>
          <Icon icon=LuCheck class="pointer-events-none" />
        </Show>
      </span>
      <span class="flex min-w-0 flex-1 shrink-0 items-center gap-2">{children()}</span>
    </button>
  }
}
