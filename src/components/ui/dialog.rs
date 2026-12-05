//! Dialog (rust-ui `dialog`, made controlled; shadcn-svelte classes).
//!
//! `open` decides visibility and `on_close` asks the owner to close (Escape,
//! backdrop click, the ✕ button). Content mounts in a portal on `<body>`
//! only while open, plus ~150 ms for the exit animation.

use std::time::Duration;

use leptos::html;
use leptos::portal::Portal;
use leptos::prelude::*;

use super::button::{Button, ButtonSize, ButtonVariant};
use super::cn;
use super::icon::{Icon, LuX};

/// Mount state for an animated overlay: `(mounted, data-state)`. Stays
/// mounted for the exit animation after `open` turns false.
pub fn use_presence(open: Signal<bool>) -> (Signal<bool>, Signal<&'static str>) {
  let mounted = RwSignal::new(open.get_untracked());
  Effect::new(move |_| {
    if open.get() {
      mounted.set(true);
    } else if mounted.get_untracked() {
      set_timeout(
        move || {
          if !open.get_untracked() {
            mounted.set(false);
          }
        },
        Duration::from_millis(150),
      );
    }
  });
  let state = Signal::derive(move || if open.get() { "open" } else { "closed" });
  (mounted.into(), state)
}

/// Open overlays (dialogs, popovers), innermost last. Escape closes only the
/// innermost one, and page scroll stays locked while any modal is open.
#[cfg(feature = "hydrate")]
mod layers {
  use std::cell::RefCell;

  thread_local! {
    static STACK: RefCell<Vec<(u64, bool)>> = const { RefCell::new(Vec::new()) };
    static NEXT: RefCell<u64> = const { RefCell::new(0) };
  }

  pub fn next_id() -> u64 {
    NEXT.with_borrow_mut(|n| {
      *n += 1;
      *n
    })
  }

  pub fn set(id: u64, open: bool, modal: bool) {
    STACK.with_borrow_mut(|stack| {
      stack.retain(|(i, _)| *i != id);
      if open {
        stack.push((id, modal));
      }
    });
    let any_modal = STACK.with_borrow(|stack| stack.iter().any(|(_, m)| *m));
    if let Some(body) = leptos::prelude::document().body() {
      let _ = body
        .style()
        .set_property("overflow", if any_modal { "hidden" } else { "" });
    }
  }

  pub fn is_top(id: u64) -> bool {
    STACK.with_borrow(|stack| stack.last().is_some_and(|(i, _)| *i == id))
  }
}

/// Register an overlay layer: while `active`, Escape calls `on_escape` if
/// this is the innermost open layer. `modal` layers lock page scroll.
pub fn use_layer(active: Signal<bool>, on_escape: Callback<()>, modal: bool) {
  #[cfg(feature = "hydrate")]
  {
    let id = layers::next_id();
    Effect::new(move |_| layers::set(id, active.get(), modal));
    let handle = window_event_listener(leptos::ev::keydown, move |ev| {
      if ev.key() == "Escape" && active.get_untracked() && layers::is_top(id) {
        ev.prevent_default();
        on_escape.run(());
      }
    });
    on_cleanup(move || {
      handle.remove();
      layers::set(id, false, modal);
    });
  }
  #[cfg(not(feature = "hydrate"))]
  let _ = (active, on_escape, modal);
}

/// Escape handling for non-modal layers (popovers, menus).
pub fn use_escape(active: Signal<bool>, on_escape: Callback<()>) {
  use_layer(active, on_escape, false);
}

/// Lock page scroll, handle Escape and move focus into `content` while `open`.
fn use_modal(open: Signal<bool>, on_close: Callback<()>, content: NodeRef<html::Div>) {
  use_layer(open, on_close, true);
  #[cfg(not(feature = "hydrate"))]
  let _ = content;
  #[cfg(feature = "hydrate")]
  Effect::new(move |_| {
    if open.get() {
      // The portal mounts after this effect.
      set_timeout(
        move || {
          if let Some(el) = content.get_untracked() {
            focus_first(&el);
          }
        },
        std::time::Duration::from_millis(20),
      );
    }
  });
}

/// Focus the first form field (or the dialog itself), like bits-ui does.
#[cfg(feature = "hydrate")]
fn focus_first(container: &web_sys::HtmlDivElement) {
  use leptos::wasm_bindgen::JsCast;
  let target = container
    .query_selector("[autofocus], input:not([type=hidden]):not([disabled]), textarea, select")
    .ok()
    .flatten()
    .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok());
  match target {
    Some(el) => {
      let _ = el.focus();
    }
    None => {
      let _ = container.focus();
    }
  }
}

const OVERLAY: &str = "fixed inset-0 isolate z-50 bg-black/30 duration-100 supports-backdrop-filter:backdrop-blur-sm data-open:animate-in data-open:fade-in-0 data-closed:animate-out data-closed:fade-out-0 data-closed:fill-mode-forwards";

pub(super) fn overlay_class() -> &'static str {
  OVERLAY
}

#[component]
pub fn Dialog(
  #[prop(into)] open: Signal<bool>,
  #[prop(into)] on_close: Callback<()>,
  /// Extra classes for the content panel (e.g. `sm:max-w-lg`).
  #[prop(into, optional)]
  class: String,
  children: ChildrenFn,
) -> impl IntoView {
  let (mounted, state) = use_presence(open);
  let content_ref = NodeRef::<html::Div>::new();
  use_modal(open, on_close, content_ref);
  let content_class = cn(
    "fixed top-1/2 left-1/2 z-50 grid w-full max-w-[calc(100%_-_2rem)] -translate-x-1/2 -translate-y-1/2 gap-6 rounded-[min(var(--radius-4xl),24px)] bg-popover p-6 text-sm text-popover-foreground shadow-xl ring-1 ring-foreground/5 duration-100 outline-none sm:max-w-md dark:ring-foreground/10 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95 data-closed:fill-mode-forwards",
    &class,
  );
  let children = StoredValue::new(children);
  let content_class = StoredValue::new(content_class);
  view! {
    <Show when=move || mounted.get()>
      <Portal>
        <div data-slot="dialog-overlay" data-state=state class=OVERLAY on:click=move |_| on_close.run(())></div>
        <div
          role="dialog"
          aria-modal="true"
          tabindex="-1"
          data-slot="dialog-content"
          data-state=state
          class=content_class.get_value()
          node_ref=content_ref
        >
          {children.read_value()()}
          <Button
            variant=ButtonVariant::Ghost
            size=ButtonSize::IconSm
            class="absolute top-4 right-4 border border-border bg-muted text-muted-foreground hover:text-foreground"
            on:click=move |_| on_close.run(())
          >
            <Icon icon=LuX />
            <span class="sr-only">"Close"</span>
          </Button>
        </div>
      </Portal>
    </Show>
  }
}

clx! {DialogHeader, div, "flex flex-col gap-1.5"}
clx! {DialogFooter, div, "flex flex-col-reverse gap-2 sm:flex-row sm:justify-end"}
clx! {DialogTitle, h2, "text-base leading-none font-medium"}
clx! {DialogDescription, p, "text-sm text-muted-foreground *:[a]:underline *:[a]:underline-offset-3 *:[a]:hover:text-foreground"}

/// Shared by [`super::alert_dialog`].
pub(super) fn modal_hooks(open: Signal<bool>, on_close: Callback<()>, content: NodeRef<html::Div>) {
  use_modal(open, on_close, content);
}
