//! Previous / next month arrows around the month label, which opens a
//! month-and-year picker (year stepper + Jan–Dec grid). Every target is a
//! router link with the canonical URL, so months stay shareable. Hovering an
//! arrow prefetches that month into the leptos-fetch cache.

use leptos::prelude::*;
use leptos_fetch::QueryClient;
use leptos_router::components::A;

use super::Filter;
use crate::components::ui::button::{ButtonSize, ButtonVariant, button_class};
use crate::components::ui::icon::{Icon, LuCalendar, LuChevronLeft, LuChevronRight};
use crate::components::ui::popover::{Align, Popover};
use crate::queries::expenses_query;
use crate::utils::expenses::Month;

/// How many years back the picker goes.
const PICKER_YEARS: i32 = 10;

#[component]
pub fn MonthPicker(
  #[prop(into)] month: Signal<Month>,
  #[prop(into)] filter: Signal<Filter>,
) -> impl IntoView {
  let client: QueryClient = expect_context();
  let open = RwSignal::new(false);
  let pick_year = RwSignal::new(month.get_untracked().year);
  // Reset the year to the viewed month's on every open.
  Effect::new(move |_| {
    if open.get() {
      pick_year.set(month.get_untracked().year);
    }
  });
  let current = Month::current();
  let prefetch = move |m: Month| {
    leptos::task::spawn_local(
      async move { client.prefetch_query(expenses_query(), m.key()).await },
    );
  };
  let icon_button = StoredValue::new(button_class(ButtonVariant::Ghost, ButtonSize::Icon, ""));
  let cell = "grid h-9 place-items-center rounded-md text-sm transition-colors";

  view! {
    <div class="flex items-center gap-1">
      <A
        href=move || filter.get().href(month.get().shift(-1))
        attr:aria-label="Previous month"
        attr:class=icon_button.get_value()
        on:mouseenter=move |_| prefetch(month.get_untracked().shift(-1))
      >
        <Icon icon=LuChevronLeft class="size-4" />
      </A>
      <Popover
        open
        align=Align::Center
        class="w-64 gap-0 p-3"
        trigger=move || {
          view! {
            <button
              type="button"
              aria-label="Choose month"
              class=button_class(ButtonVariant::Ghost, ButtonSize::Default, "px-2 font-medium tabular-nums")
            >
              <Icon icon=LuCalendar class="size-4 text-muted-foreground" />
              <span aria-live="polite" class="min-w-32 text-center text-sm sm:text-base">
                {move || month.get().label()}
              </span>
            </button>
          }
        }
      >
        <div class="mb-3 flex items-center justify-between">
          <button
            type="button"
            aria-label="Previous year"
            class=icon_button.get_value()
            disabled={move || pick_year.get() <= current.year - PICKER_YEARS}
            on:click=move |_| pick_year.update(|y| *y -= 1)
          >
            <Icon icon=LuChevronLeft class="size-4" />
          </button>
          <span class="text-sm font-semibold tabular-nums">{move || pick_year.get()}</span>
          <button
            type="button"
            aria-label="Next year"
            class=icon_button.get_value()
            disabled={move || pick_year.get() >= current.year}
            on:click=move |_| pick_year.update(|y| *y += 1)
          >
            <Icon icon=LuChevronRight class="size-4" />
          </button>
        </div>
        <div class="grid grid-cols-3 gap-1.5">
          {(1..=12u32)
            .map(|m| {
              let target = move || Month { year: pick_year.get(), month: m };
              let future = move || target() > current;
              view! {
                <A
                  href=move || filter.get().href(target())
                  attr:aria-disabled=move || future().to_string()
                  attr:tabindex=move || if future() { "-1" } else { "0" }
                  attr:class=move || {
                    if future() {
                      format!("{cell} pointer-events-none text-muted-foreground opacity-50")
                    } else if target() == month.get() {
                      format!("{cell} bg-primary font-semibold text-primary-foreground")
                    } else {
                      format!("{cell} hover:bg-accent hover:text-accent-foreground")
                    }
                  }
                  on:click=move |_| open.set(false)
                >
                  {Month { year: 2000, month: m }.short_name()}
                </A>
              }
            })
            .collect_view()}
        </div>
      </Popover>
      <Show
        when=move || { month.get() < current }
        fallback=move || {
          view! {
            <span aria-disabled="true" class=button_class(ButtonVariant::Ghost, ButtonSize::Icon, "pointer-events-none opacity-50")>
              <Icon icon=LuChevronRight class="size-4" />
            </span>
          }
        }
      >
        <A
          href=move || filter.get().href(month.get().shift(1))
          attr:aria-label="Next month"
          attr:class=icon_button.get_value()
          on:mouseenter=move |_| prefetch(month.get_untracked().shift(1))
        >
          <Icon icon=LuChevronRight class="size-4" />
        </A>
      </Show>
    </div>
  }
}
