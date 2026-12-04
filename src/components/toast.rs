//! A single top-center toast, driven by a [`Toast`] signal.
//!
//! Event handlers show a toast by setting the signal with a bumped `seq`:
//!
//! ```ignore
//! toast.set(Toast {
//!     seq: toast.get().seq + 1,
//!     kind: "success".to_owned(),
//!     title: "Link updated".to_owned(),
//!     description: "".to_owned(),
//! });
//! ```
//!
//! The toast fades out on its own: a CSS animation (`toast-a`/`toast-b` in
//! styles.css) that restarts whenever `seq` changes parity. No timers or JS.

use topcoat::{
  Result,
  context::Cx,
  icon::{icon, iconify::iconify_icon},
  runtime::{Event, Signal, record},
  view::{View, attributes, component, view},
};

#[record]
#[derive(Clone, Debug, Default)]
pub struct Toast {
  /// 0 = nothing shown yet; bump on every new toast.
  pub seq: usize,
  /// `"success"` or `"error"`.
  pub kind: String,
  pub title: String,
  /// Optional second line (empty = none).
  pub description: String,
}

impl Toast {
  /// A toast that is already showing on the first render (e.g. after a redirect).
  pub fn initial_error(title: &str, description: &str) -> Self {
    Self {
      seq: 1,
      kind: "error".to_owned(),
      title: title.to_owned(),
      description: description.to_owned(),
    }
  }
}

#[component]
pub async fn toaster(cx: &Cx, toast: &Signal<Toast>) -> Result<impl View> {
  Ok(view! {
    <div
        class="pointer-events-none fixed inset-x-0 top-4 z-[100] flex justify-center px-4"
    >
        <div
            role="status"
            aria-live="polite"
            :hidden=$(toast.read().seq == 0)
            :class=$(if toast.get().seq % 2 == 0 { "toast-b" } else { "toast-a" })
        >
            <div
                class="pointer-events-auto flex w-[min(24rem,calc(100vw-2rem))] items-start gap-3 \
                            rounded-xl border bg-popover px-4 py-3 text-popover-foreground shadow-lg"
            >
                <span
                    class="mt-0.5 text-emerald-600 dark:text-emerald-400"
                    :hidden=$(toast.read().kind != "success")
                >
                    icon(
                        data: iconify_icon!("lucide:circle-check"),
                        attrs: attributes! { class="size-4" }
                    )
                </span>
                <span
                    class="mt-0.5 text-red-600 dark:text-red-400"
                    :hidden=$(toast.read().kind != "error")
                >
                    icon(
                        data: iconify_icon!("lucide:circle-alert"),
                        attrs: attributes! { class="size-4" }
                    )
                </span>
                <div class="min-w-0 flex-1">
                    <p class="text-sm font-medium">$(toast.read().title.to_owned())</p>
                    <p
                        class="mt-0.5 text-xs break-words text-muted-foreground"
                        :hidden=$(toast.read().description.is_empty())
                    >
                        $(toast.read().description.to_owned())
                    </p>
                </div>
                <button
                    type="button"
                    aria-label="Dismiss"
                    class="-mr-1 rounded-md p-0.5 text-muted-foreground hover:text-foreground"
                    @click=$(|_e: Event| {
                        let t = toast.get();
                        toast.set(
                            Toast {
                                seq: 0,
                                kind: t.kind,
                                title: t.title,
                                description: t.description,
                            },
                        );
                    })
                >
                    icon(
                        data: iconify_icon!("lucide:x"),
                        attrs: attributes! { class="size-3.5" }
                    )
                </button>
            </div>
        </div>
    </div>
})
}
