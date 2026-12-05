//! Toasts, styled like the old svelte-sonner `<Toaster richColors
//! position="top-center">`. rust-ui's `sonner` is driven by data attributes
//! and a JS file; this one is plain signals.
//!
//! ```ignore
//! let toasts = use_toasts();
//! toasts.success("Link updated");
//! toasts.error_with("Could not update link", &err.to_string());
//! ```

use std::time::Duration;

use leptos::prelude::*;

use super::icon::{Icon, LuCircleCheck, LuInfo, LuOctagonX};

const TOAST_MS: u64 = 4000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
  Success,
  Error,
  Info,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Toast {
  id: u64,
  kind: Kind,
  title: String,
  description: Option<String>,
}

/// Handle to show toasts (cheap to copy).
#[derive(Clone, Copy)]
pub struct Toasts {
  items: RwSignal<Vec<Toast>>,
  next_id: StoredValue<u64>,
}

impl Toasts {
  fn push(&self, kind: Kind, title: &str, description: Option<&str>) {
    let id = self.next_id.get_value();
    self.next_id.set_value(id + 1);
    self.items.update(|items| {
      items.push(Toast {
        id,
        kind,
        title: title.to_owned(),
        description: description.map(str::to_owned),
      });
      // Keep the stack short.
      if items.len() > 3 {
        items.remove(0);
      }
    });
    let items = self.items;
    set_timeout(
      move || items.update(|items| items.retain(|t| t.id != id)),
      Duration::from_millis(TOAST_MS),
    );
  }

  pub fn success(&self, title: &str) {
    self.push(Kind::Success, title, None);
  }

  pub fn info(&self, title: &str) {
    self.push(Kind::Info, title, None);
  }

  pub fn error(&self, title: &str) {
    self.push(Kind::Error, title, None);
  }

  pub fn error_with(&self, title: &str, description: &str) {
    self.push(Kind::Error, title, Some(description));
  }
}

/// Create the toast store and put it in context (call once, in `App`).
pub fn provide_toasts() -> Toasts {
  let toasts = Toasts {
    items: RwSignal::new(Vec::new()),
    next_id: StoredValue::new(0),
  };
  provide_context(toasts);
  toasts
}

pub fn use_toasts() -> Toasts {
  expect_context::<Toasts>()
}

/// Renders the toast stack (top center). Place once, at the app root.
#[component]
pub fn Toaster() -> impl IntoView {
  let toasts = use_toasts();
  view! {
    <section
      aria-label="Notifications"
      aria-live="polite"
      class="pointer-events-none fixed inset-x-0 top-4 z-[100] flex flex-col items-center gap-2 px-4"
    >
      <For each=move || toasts.items.get() key=|t| t.id let:toast>
        <ToastItem toast />
      </For>
    </section>
  }
}

#[component]
fn ToastItem(toast: Toast) -> impl IntoView {
  let (tone, icon) = match toast.kind {
    Kind::Success => (
      "border-[hsl(145,92%,87%)] bg-[hsl(143,85%,96%)] text-[hsl(140,100%,27%)] dark:border-[hsl(147,100%,12%)] dark:bg-[hsl(150,100%,6%)] dark:text-[hsl(150,86%,65%)]",
      LuCircleCheck,
    ),
    Kind::Error => (
      "border-[hsl(359,100%,94%)] bg-[hsl(359,100%,97%)] text-[hsl(360,100%,45%)] dark:border-[hsl(357,89%,16%)] dark:bg-[hsl(358,76%,10%)] dark:text-[hsl(358,100%,81%)]",
      LuOctagonX,
    ),
    Kind::Info => ("border-border bg-popover text-popover-foreground", LuInfo),
  };
  view! {
    <div
      role="status"
      class=format!(
        "pointer-events-auto flex w-full max-w-[356px] items-center gap-1.5 rounded-lg border p-4 text-[13px] shadow-[0_4px_12px_rgba(0,0,0,0.1)] animate-in fade-in-0 slide-in-from-top-4 duration-300 {tone}",
      )
    >
      <Icon icon=icon class="size-4 shrink-0 self-start mt-px" />
      <div class="flex min-w-0 flex-col gap-0.5">
        <div class="font-medium leading-[1.5]">{toast.title}</div>
        {toast.description.map(|d| view! { <div class="leading-[1.4] opacity-90">{d}</div> })}
      </div>
    </div>
  }
}
