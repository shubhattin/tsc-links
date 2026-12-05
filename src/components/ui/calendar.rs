//! Single-date calendar with month/year dropdowns (shadcn-svelte calendar
//! classes, `captionLayout="dropdown"`). rust-ui's `date_picker` uses the
//! `time` crate; this one uses chrono like the rest of the app.

use chrono::{Datelike, Duration, NaiveDate};
use leptos::prelude::*;

use super::button::{ButtonSize, ButtonVariant, button_class};
use super::icon::{Icon, LuChevronDown, LuChevronLeft, LuChevronRight};

const MONTHS: [&str; 12] = [
  "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn first_of(year: i32, month: u32) -> NaiveDate {
  NaiveDate::from_ymd_opt(year, month, 1).expect("valid month")
}

fn shift_month(d: NaiveDate, delta: i32) -> NaiveDate {
  let index = d.year() * 12 + d.month0() as i32 + delta;
  first_of(index.div_euclid(12), index.rem_euclid(12) as u32 + 1)
}

/// A styled native `<select>` (the caption dropdowns).
#[component]
fn CaptionSelect(
  label: Signal<String>,
  options: Vec<(i32, String)>,
  value: Signal<i32>,
  on_change: Callback<i32>,
) -> impl IntoView {
  view! {
    <span class="relative flex rounded-md border border-input shadow-xs has-focus:border-ring has-focus:ring-[3px] has-focus:ring-ring/50">
      <select
        class="absolute inset-0 cursor-pointer bg-background opacity-0 dark:bg-popover dark:text-popover-foreground"
        on:change=move |ev| {
          if let Ok(v) = event_target_value(&ev).parse() {
            on_change.run(v);
          }
        }
      >
        {options
          .into_iter()
          .map(|(v, text)| view! { <option value=v selected=move || value.get() == v>{text}</option> })
          .collect_view()}
      </select>
      <span
        class="flex h-8 items-center gap-1 rounded-md ps-2 pe-1 text-sm font-medium select-none [&>svg]:size-3.5 [&>svg]:text-muted-foreground"
        aria-hidden="true"
      >
        {move || label.get()}
        <Icon icon=LuChevronDown />
      </span>
    </span>
  }
}

#[component]
pub fn Calendar(
  /// The selected day.
  #[prop(into)]
  value: Signal<Option<NaiveDate>>,
  #[prop(into)] on_pick: Callback<NaiveDate>,
  /// Last selectable day.
  max: NaiveDate,
  /// First year in the year dropdown.
  #[prop(default = 2020)]
  min_year: i32,
) -> impl IntoView {
  let shown = RwSignal::new(first_of(
    value.get_untracked().unwrap_or(max).year(),
    value.get_untracked().unwrap_or(max).month(),
  ));
  let max_month = first_of(max.year(), max.month());

  let days = move || {
    let first = shown.get();
    // Weeks start on Sunday, like the old calendar.
    let start = first - Duration::days(i64::from(first.weekday().num_days_from_sunday()));
    (0..42)
      .map(|i| start + Duration::days(i))
      .collect::<Vec<_>>()
  };

  let month_options: Vec<(i32, String)> = MONTHS
    .iter()
    .enumerate()
    .map(|(i, m)| (i as i32 + 1, (*m).to_owned()))
    .collect();
  let year_options: Vec<(i32, String)> = (min_year..=max.year())
    .map(|y| (y, y.to_string()))
    .collect();
  let nav_class = button_class(
    ButtonVariant::Ghost,
    ButtonSize::Icon,
    "size-8 bg-transparent p-0 select-none disabled:opacity-50",
  );
  let today = crate::utils::expenses::today();

  view! {
    <div data-slot="calendar" class="relative bg-transparent p-3">
      <nav class="absolute inset-x-3 top-3 flex items-center justify-between gap-1">
        <button
          type="button"
          class=nav_class.clone()
          aria-label="Previous month"
          on:click=move |_| shown.update(|d| *d = shift_month(*d, -1))
        >
          <Icon icon=LuChevronLeft class="size-4" />
        </button>
        <button
          type="button"
          class=nav_class
          aria-label="Next month"
          disabled={move || shown.get() >= max_month}
          on:click=move |_| shown.update(|d| *d = shift_month(*d, 1))
        >
          <Icon icon=LuChevronRight class="size-4" />
        </button>
      </nav>
      <div class="flex h-8 items-center justify-center gap-1.5">
        <CaptionSelect
          label=Signal::derive(move || MONTHS[shown.get().month0() as usize].to_owned())
          options=month_options
          value=Signal::derive(move || shown.get().month() as i32)
          on_change=Callback::new(move |m: i32| shown.update(|d| *d = first_of(d.year(), m as u32).min(max_month)))
        />
        <CaptionSelect
          label=Signal::derive(move || shown.get().year().to_string())
          options=year_options
          value=Signal::derive(move || shown.get().year())
          on_change=Callback::new(move |y: i32| shown.update(|d| *d = first_of(y, d.month()).min(max_month)))
        />
      </div>
      <div class="mt-4 grid grid-cols-7 gap-y-2" role="grid">
        {["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]
          .into_iter()
          .map(|d| {
            view! { <div class="w-8 rounded-md text-center text-[0.8rem] font-normal text-muted-foreground select-none">{d}</div> }
          })
          .collect_view()}
        <For each=days key=|d| *d let:day>
          {
            let outside = move || day.month() != shown.get().month();
            let selected = move || value.get() == Some(day);
            let disabled = day > max;
            view! {
              <button
                type="button"
                role="gridcell"
                class="flex size-8 items-center justify-center rounded-2xl p-0 text-sm leading-none font-normal whitespace-nowrap select-none not-data-selected:hover:bg-accent/50 not-data-selected:hover:text-accent-foreground [&[data-today]:not([data-selected])]:bg-accent [&[data-today]:not([data-selected])]:text-accent-foreground data-[selected]:bg-primary data-[selected]:text-primary-foreground [&[data-outside-month]:not([data-selected])]:text-muted-foreground data-[disabled]:pointer-events-none data-[disabled]:text-muted-foreground data-[disabled]:opacity-50 cursor-pointer"
                data-selected=move || selected().then_some("")
                data-today=(day == today).then_some("")
                data-outside-month=move || outside().then_some("")
                data-disabled=disabled.then_some("")
                disabled=disabled
                aria-label=day.format("%-d %B %Y").to_string()
                on:click=move |_| on_pick.run(day)
              >
                {day.day()}
              </button>
            }
          }
        </For>
      </div>
    </div>
  }
}
