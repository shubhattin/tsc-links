//! Dropdown menu (rust-ui `dropdown_menu`, made controlled; shadcn-svelte
//! classes). Built on the popover's floating panel; selecting an item closes
//! the menu.

use leptos::context::Provider;
use leptos::prelude::*;

use super::cn;
pub use super::popover::Align;
use super::popover::Floating;

#[derive(Clone, Copy)]
struct MenuCtx {
  open: RwSignal<bool>,
}

#[component]
pub fn DropdownMenu(
  #[prop(into)] trigger: ViewFn,
  #[prop(optional)] align: Align,
  #[prop(into, optional)] class: String,
  #[prop(into, optional)] wrapper_class: String,
  children: ChildrenFn,
) -> impl IntoView {
  let open = RwSignal::new(false);
  let panel_class = cn(
    "z-50 min-w-32 overflow-x-hidden overflow-y-auto rounded-2xl bg-popover p-1 text-popover-foreground shadow-lg ring-1 ring-foreground/5 duration-100 data-[side=bottom]:slide-in-from-top-2 data-[side=top]:slide-in-from-bottom-2 dark:ring-foreground/10 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:overflow-hidden data-closed:fade-out-0 data-closed:zoom-out-95 data-closed:fill-mode-forwards",
    &class,
  );
  let children = StoredValue::new(children);
  view! {
    <Floating open align trigger panel_class role="menu" wrapper_class>
      <Provider value=MenuCtx { open }>{children.read_value()()}</Provider>
    </Floating>
  }
}

#[component]
pub fn DropdownMenuItem(
  #[prop(into)] on_select: Callback<()>,
  #[prop(into, optional)] disabled: Signal<bool>,
  #[prop(optional)] destructive: bool,
  #[prop(into, optional)] class: String,
  children: Children,
) -> impl IntoView {
  let ctx = use_context::<MenuCtx>();
  let class = cn(
    "group/dropdown-menu-item relative flex w-full min-h-7 cursor-default items-center gap-2 rounded-xl px-2 py-1.5 text-left text-sm outline-hidden select-none hover:bg-accent hover:text-accent-foreground focus-visible:bg-accent focus-visible:text-accent-foreground data-[variant=destructive]:text-destructive data-[variant=destructive]:hover:bg-destructive/10 data-disabled:pointer-events-none data-disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4",
    &class,
  );
  view! {
    <button
      type="button"
      role="menuitem"
      class=class
      data-variant=destructive.then_some("destructive")
      data-disabled=move || disabled.get().then_some("")
      disabled=move || disabled.get()
      on:click=move |_| {
        if let Some(ctx) = ctx {
          ctx.open.set(false);
        }
        on_select.run(());
      }
    >
      {children()}
    </button>
  }
}

clx! {DropdownMenuLabel, div, "px-2 py-1 text-xs text-muted-foreground"}

#[component]
pub fn DropdownMenuSeparator(#[prop(into, optional)] class: String) -> impl IntoView {
  view! { <div role="separator" class=cn("-mx-1 my-1 h-px bg-border/50", &class)></div> }
}
