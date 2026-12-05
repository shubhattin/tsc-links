//! Alert dialog (rust-ui `alert_dialog`, made controlled; shadcn-svelte
//! classes): a confirmation without a ✕ button that the backdrop can't close.

use leptos::html;
use leptos::portal::Portal;
use leptos::prelude::*;

use super::cn;
use super::dialog::{modal_hooks, overlay_class, use_presence};

#[component]
pub fn AlertDialog(
  #[prop(into)] open: Signal<bool>,
  /// Escape (the Cancel button is the caller's).
  #[prop(into)]
  on_close: Callback<()>,
  #[prop(into, optional)] class: String,
  children: ChildrenFn,
) -> impl IntoView {
  let (mounted, state) = use_presence(open);
  let content_ref = NodeRef::<html::Div>::new();
  modal_hooks(open, on_close, content_ref);
  let content_class = StoredValue::new(cn(
    "group/alert-dialog-content fixed top-1/2 left-1/2 z-50 grid w-full max-w-xs -translate-x-1/2 -translate-y-1/2 gap-6 rounded-[min(var(--radius-4xl),24px)] bg-popover p-6 text-popover-foreground shadow-xl ring-1 ring-foreground/5 duration-100 outline-none sm:max-w-md dark:ring-foreground/10 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95 data-closed:fill-mode-forwards",
    &class,
  ));
  let children = StoredValue::new(children);
  view! {
    <Show when=move || mounted.get()>
      <Portal>
        <div data-slot="alert-dialog-overlay" data-state=state class=overlay_class()></div>
        <div
          role="alertdialog"
          aria-modal="true"
          tabindex="-1"
          data-slot="alert-dialog-content"
          data-size="default"
          data-state=state
          class=content_class.get_value()
          node_ref=content_ref
        >
          {children.read_value()()}
        </div>
      </Portal>
    </Show>
  }
}

clx! {AlertDialogHeader, div, "grid grid-rows-[auto_1fr] place-items-center gap-1.5 text-center sm:place-items-start sm:text-left"}
clx! {AlertDialogFooter, div, "flex flex-col-reverse gap-2 sm:flex-row sm:justify-end"}
clx! {AlertDialogTitle, h2, "text-lg font-medium"}
clx! {AlertDialogDescription, div, "text-sm text-balance text-muted-foreground md:text-pretty"}
