//! Icon button that copies text to the clipboard and flashes a check mark.

use topcoat::{
  Result,
  context::Cx,
  icon::{icon, iconify::iconify_icon},
  runtime::{Event, signal},
  view::{View, attributes, class, component, view},
};

use super::button::{ButtonSize, ButtonVariant, button};
use super::tooltip::{tooltip, tooltip_content};

/// Size of a [`copy_button`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CopySize {
  /// 24px, for inline use next to text.
  Xs,
  /// 32px.
  #[default]
  Sm,
  /// 36px, matching `ButtonSize::Icon`.
  Md,
}

#[component]
pub async fn copy_button(
  cx: &Cx,
  text: &str,
  #[default("Copy link")] label: &str,
  #[default(ButtonVariant::Ghost)] variant: ButtonVariant,
  #[default] size: CopySize,
) -> Result<impl View> {
  let copied = signal(cx, || false);
  let size_class = match size {
    CopySize::Xs => class!("[&]:size-6 [&]:rounded-md [&_svg]:size-3.5"),
    CopySize::Sm => class!("[&]:size-8 [&]:rounded-md [&_svg]:size-4"),
    CopySize::Md => class!("[&_svg]:size-4"),
  };
  let label = label.to_owned();
  let text = text.to_owned();

  Ok(view! {
    tooltip(
        button(
            variant: variant,
            size: ButtonSize::Icon,
            attrs: attributes! {
                type="button"
                class=(size_class)
                aria-label=(&label)
                @click=$(|_e: Event| {
                    let _js = raw!("navigator.clipboard?.writeText(${text})", ());
                    copied.set(true);
                })
                @mouseleave=$(|_e: Event| copied.set(false))
                @blur=$(|_e: Event| copied.set(false))
            },
            <span class="contents" :hidden=$(copied.get())>
                icon(data: iconify_icon!("lucide:copy"))
            </span>
            <span
                class="contents text-emerald-600 dark:text-emerald-400"
                :hidden=$(!copied.get())
            >
                icon(data: iconify_icon!("lucide:check"))
            </span>
        )
        tooltip_content(
            $(if copied.get() { "Copied!".to_owned() } else { label.clone() })
        )
    )
})
}
