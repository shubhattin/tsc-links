//! Copy-to-clipboard icon button with a "Copied!" tooltip.

use std::time::Duration;

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::components::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::components::ui::icon::{Icon, LuCheck, LuCopy};
use crate::components::ui::tooltip::Tooltip;
use crate::utils::browser::copy_to_clipboard;

#[component]
pub fn CopyButton(
  #[prop(into)] text: Signal<String>,
  #[prop(into, default = "Copy link".into())] label: String,
  #[prop(default = ButtonVariant::Ghost)] variant: ButtonVariant,
  #[prop(default = ButtonSize::IconSm)] size: ButtonSize,
) -> impl IntoView {
  let copied = RwSignal::new(false);
  let label = StoredValue::new(label);
  let copy = move |_| {
    let text = text.get_untracked();
    spawn_local(async move {
      if copy_to_clipboard(&text).await {
        copied.set(true);
        set_timeout(move || copied.set(false), Duration::from_millis(1500));
      }
    });
  };
  view! {
    <Tooltip content=Signal::derive(move || if copied.get() { "Copied!".to_owned() } else { label.get_value() })>
      <Button variant size attr:aria-label=label.get_value() on:click=copy>
        <Show when=move || copied.get() fallback=|| view! { <Icon icon=LuCopy /> }>
          <Icon icon=LuCheck class="text-emerald-600 dark:text-emerald-400" />
        </Show>
      </Button>
    </Tooltip>
  }
}
