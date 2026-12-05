//! Form fields shared by the bill dialogs.

use leptos::html;
use leptos::prelude::*;

use super::brand::{SourceBrandIcon, TileSize};
use crate::api::expenses::ExpenseSourceDto;
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::components::ui::calendar::Calendar;
use crate::components::ui::icon::{Icon, LuCalendar, LuSearch};
use crate::components::ui::input::{INPUT_CLASS, Input};
use crate::components::ui::input_group::{
  AddonAlign, InputGroup, InputGroupAddon, InputGroupInput,
};
use crate::components::ui::label::Label;
use crate::components::ui::popover::{Align, Popover};
use crate::components::ui::select::{Select, SelectItem};
use crate::utils::expenses::{BilledCurrency, parse_date, today};

/// Charge date (`YYYY-MM-DD` in `value`). Future days are disabled: bills
/// record costs already charged.
#[component]
pub fn DateField(value: RwSignal<String>, #[prop(into)] id: String) -> impl IntoView {
  let open = RwSignal::new(false);
  let parsed = Signal::derive(move || parse_date(&value.get()).ok());
  let id = StoredValue::new(id);
  view! {
    <div class="space-y-1.5">
      <Label html_for=id.get_value()>"Charge date"</Label>
      <Popover
        open
        align=Align::Start
        class="w-auto gap-0 p-0"
        wrapper_class="w-full"
        trigger=move || {
          view! {
            <Button
              variant=ButtonVariant::Outline
              class=Signal::derive(move || {
                format!(
                  "w-full justify-start rounded-xl px-3 text-left font-normal{}",
                  if parsed.get().is_none() { " text-muted-foreground" } else { "" },
                )
              })
              attr:id=id.get_value()
            >
              <Icon icon=LuCalendar class="mr-2 size-4 shrink-0" />
              // en-IN medium date, e.g. "5 Dec 2026".
              {move || parsed.get().map_or_else(|| "Pick a date".to_owned(), |d| d.format("%-d %b %Y").to_string())}
            </Button>
          }
        }
      >
        <Calendar
          value=parsed
          max=today()
          on_pick=move |d: chrono::NaiveDate| {
            value.set(d.format("%Y-%m-%d").to_string());
            open.set(false);
          }
        />
      </Popover>
    </div>
  }
}

/// Optional vendor-billed amount with a $ / € switch.
#[component]
pub fn BilledAmountField(
  value: RwSignal<String>,
  currency: RwSignal<BilledCurrency>,
  #[prop(into)] id: String,
  #[prop(into)] invalid: Signal<bool>,
  #[prop(into, default = "20.00".into())] placeholder: String,
) -> impl IntoView {
  view! {
    <div class="space-y-1.5">
      <Label html_for=id.clone()>
        {move || format!("Billed ({}) ", currency.get().symbol())}
        <span class="font-normal text-muted-foreground">"(optional)"</span>
      </Label>
      <InputGroup>
        <InputGroupInput
          value
          invalid
          attr:id=id
          attr:inputmode="decimal"
          attr:autocomplete="off"
          attr:placeholder=placeholder
        />
        <InputGroupAddon align=AddonAlign::InlineEnd attr:role="radiogroup" attr:aria-label="Billed currency">
          {BilledCurrency::ALL
            .into_iter()
            .map(|code| {
              let active = move || currency.get() == code;
              view! {
                <button
                  type="button"
                  role="radio"
                  aria-checked=move || active().to_string()
                  aria-label=code.code()
                  title=code.code()
                  class=move || {
                    crate::components::ui::button::button_class(
                      if active() { ButtonVariant::Secondary } else { ButtonVariant::Ghost },
                      ButtonSize::IconXs,
                      if active() { "rounded-xl shadow-none" } else { "rounded-xl shadow-none text-muted-foreground" },
                    )
                  }
                  on:click=move |_| currency.set(code)
                >
                  {code.symbol()}
                </button>
              }
            })
            .collect_view()}
        </InputGroupAddon>
      </InputGroup>
    </div>
  }
}

/// Source picker with a search box. Inactive sources can't take new bills.
#[component]
pub fn SourceSelect(
  value: RwSignal<String>,
  #[prop(into)] sources: Signal<Vec<ExpenseSourceDto>>,
  #[prop(into)] id: String,
) -> impl IntoView {
  let open = RwSignal::new(false);
  let filter = RwSignal::new(String::new());
  Effect::new(move |_| {
    if open.get() {
      filter.set(String::new());
    }
  });
  let filtered = Memo::new(move |_| {
    let q = filter.get().trim().to_lowercase();
    sources
      .get()
      .into_iter()
      .filter(|s| s.active)
      .filter(|s| {
        q.is_empty()
          || format!(
            "{} {} {}",
            s.name,
            s.key,
            s.description.as_deref().unwrap_or("")
          )
          .to_lowercase()
          .contains(&q)
      })
      .collect::<Vec<_>>()
  });
  let selected_name = move || {
    sources
      .get()
      .into_iter()
      .find(|s| s.key == value.get())
      .map(|s| s.name)
  };
  view! {
    <Select
      open
      id=id
      class="w-full"
      placeholder=Signal::derive(move || value.read().is_empty())
      value=move || {
        let key = value.get();
        if key.is_empty() {
          view! { "Pick a source" }.into_any()
        } else {
          view! {
            <SourceBrandIcon source_key=key.clone() size=TileSize::Sm />
            <span class="truncate">{selected_name().unwrap_or(key)}</span>
          }
            .into_any()
        }
      }
    >
      <div class="sticky top-0 z-10 bg-popover pt-1 pb-1.5">
        <div class="relative">
          <Icon icon=LuSearch class="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            value=filter
            class="h-8 rounded-xl pr-2 pl-8 text-sm"
            attr:placeholder="Search sources…"
            attr:autocomplete="off"
          />
        </div>
      </div>
      <For each=move || filtered.get() key=|s| s.key.clone() let:source>
        {
          let key = source.key.clone();
          let key2 = key.clone();
          view! {
            <SelectItem selected=Signal::derive(move || value.get() == key) on_select=move |()| value.set(key2.clone())>
              <SourceBrandIcon source_key=source.key.clone() size=TileSize::Sm />
              <span class="min-w-0 flex-1">
                <span class="block truncate">{source.name.clone()}</span>
                {source
                  .description
                  .clone()
                  .map(|d| view! { <span class="line-clamp-1 text-xs break-words text-muted-foreground">{d}</span> })}
              </span>
            </SelectItem>
          }
        }
      </For>
      <Show when=move || filtered.read().is_empty()>
        <p class="px-3 py-4 text-center text-xs text-muted-foreground">
          "No sources match “" {move || filter.get().trim().to_owned()} "”."
        </p>
      </Show>
    </Select>
  }
}

/// Native file input for the invoice (image or PDF). `file` holds the pick.
#[component]
pub fn InvoiceFileInput(
  #[prop(into)] id: String,
  #[cfg_attr(not(feature = "hydrate"), allow(unused_variables))] on_pick: Callback<bool>,
  node_ref: NodeRef<html::Input>,
) -> impl IntoView {
  view! {
    <input
      id=id
      type="file"
      accept="image/png,image/jpeg,image/webp,application/pdf"
      class=INPUT_CLASS
      node_ref=node_ref
      on:change=move |_| {
        #[cfg(feature = "hydrate")]
        on_pick.run(picked_file(node_ref).is_some());
      }
    />
  }
}

/// The file chosen in an [`InvoiceFileInput`].
#[cfg(feature = "hydrate")]
pub fn picked_file(node_ref: NodeRef<html::Input>) -> Option<web_sys::File> {
  node_ref
    .get_untracked()
    .and_then(|input| input.files())
    .and_then(|files| files.get(0))
}
