//! Popover (rust-ui `popover`, made controlled; shadcn-svelte classes), and
//! the floating-panel logic shared with [`super::dropdown_menu`].
//!
//! The panel is portalled to `<body>` with `position: fixed`, placed under the
//! trigger (or above it when there's no room), so `overflow-hidden` parents
//! can't clip it. Outside clicks and Escape close it.

use leptos::html;
use leptos::portal::Portal;
use leptos::prelude::*;

use super::cn;
use super::dialog::{use_escape, use_presence};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
  Start,
  #[default]
  Center,
  End,
}

/// A trigger plus a floating panel. Clicking the trigger toggles `open`.
#[component]
pub(super) fn Floating(
  open: RwSignal<bool>,
  align: Align,
  trigger: ViewFn,
  /// Panel classes (merged by the caller).
  panel_class: String,
  role: &'static str,
  /// Class of the trigger wrapper.
  #[prop(into, optional)]
  wrapper_class: String,
  children: ChildrenFn,
) -> impl IntoView {
  let anchor = NodeRef::<html::Span>::new();
  let panel = NodeRef::<html::Div>::new();
  let (mounted, state) = use_presence(open.into());
  let close = Callback::new(move |()| open.set(false));
  use_escape(open.into(), close);
  let position = RwSignal::new(String::from("visibility:hidden"));
  #[cfg(not(feature = "hydrate"))]
  let _ = align;

  #[cfg(feature = "hydrate")]
  {
    use leptos::wasm_bindgen::JsCast;

    // `true` once placed (the portal may mount a frame or two after `open`).
    let place = move || -> bool {
      let (Some(anchor), Some(panel)) = (anchor.get_untracked(), panel.get_untracked()) else {
        return false;
      };
      let rect = anchor.get_bounding_client_rect();
      let win = window();
      let vw = win
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(1024.0);
      let vh = win
        .inner_height()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(768.0);
      let height = f64::from(panel.offset_height());
      let width = f64::from(panel.offset_width());
      const GAP: f64 = 6.0;
      const EDGE: f64 = 8.0;
      let below = rect.bottom() + GAP;
      let (top, side) = if below + height + EDGE > vh && rect.top() - GAP - height > EDGE {
        (rect.top() - GAP - height, "top")
      } else {
        (below, "bottom")
      };
      let left = match align {
        Align::Start => rect.left(),
        Align::Center => rect.left() + rect.width() / 2.0 - width / 2.0,
        Align::End => rect.right() - width,
      };
      let left = left.clamp(EDGE, (vw - width - EDGE).max(EDGE));
      let _ = panel.set_attribute("data-side", side);
      position.set(format!("top:{top}px;left:{left}px"));
      true
    };

    // Timeouts, not requestAnimationFrame: rAF is paused in background tabs.
    fn place_soon(place: impl Fn() -> bool + Copy + 'static, tries: u32) {
      set_timeout(
        move || {
          if !place() && tries > 0 {
            place_soon(place, tries - 1);
          }
        },
        std::time::Duration::from_millis(10),
      );
    }
    Effect::new(move |_| {
      if open.get() {
        place_soon(place, 30);
      } else {
        position.set(String::from("visibility:hidden"));
      }
    });
    let reposition = move || {
      if open.get_untracked() {
        place();
      }
    };
    let resize = window_event_listener(leptos::ev::resize, move |_| reposition());
    let scroll = window_event_listener(leptos::ev::scroll, move |_| reposition());
    // Outside clicks close (the trigger toggles on its own).
    let outside = window_event_listener(leptos::ev::pointerdown, move |ev| {
      if !open.get_untracked() {
        return;
      }
      let target = ev.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
      let inside = |el: Option<web_sys::Element>| {
        el.zip(target.as_ref())
          .is_some_and(|(el, t)| el.contains(Some(t)))
      };
      if !inside(anchor.get_untracked().map(Into::into))
        && !inside(panel.get_untracked().map(Into::into))
      {
        open.set(false);
      }
    });
    on_cleanup(move || {
      resize.remove();
      scroll.remove();
      outside.remove();
    });
  }

  let children = StoredValue::new(children);
  let panel_class = StoredValue::new(panel_class);
  view! {
    <span
      node_ref=anchor
      class=cn("inline-flex", &wrapper_class)
      aria-expanded=move || open.get().to_string()
      on:click=move |_| open.update(|o| *o = !*o)
    >
      {trigger.run()}
    </span>
    <Show when=move || mounted.get()>
      <Portal>
        <div
          node_ref=panel
          role=role
          data-state=state
          data-side="bottom"
          class=panel_class.get_value()
          style=move || format!("position:fixed;{}", position.get())
        >
          {children.read_value()()}
        </div>
      </Portal>
    </Show>
  }
}

#[component]
pub fn Popover(
  open: RwSignal<bool>,
  #[prop(into)] trigger: ViewFn,
  #[prop(optional)] align: Align,
  /// Extra panel classes (e.g. `w-auto p-0`).
  #[prop(into, optional)]
  class: String,
  #[prop(into, optional)] wrapper_class: String,
  children: ChildrenFn,
) -> impl IntoView {
  let panel_class = cn(
    "z-50 flex w-72 flex-col gap-4 rounded-3xl bg-popover p-4 text-sm text-popover-foreground shadow-lg ring-1 ring-foreground/5 outline-hidden duration-100 data-[side=bottom]:slide-in-from-top-2 data-[side=top]:slide-in-from-bottom-2 dark:ring-foreground/10 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95 data-closed:fill-mode-forwards",
    &class,
  );
  view! {
    <Floating open align trigger panel_class role="dialog" wrapper_class>
      {children()}
    </Floating>
  }
}
