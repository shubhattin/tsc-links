//! `/expenses[?month=YYYY-MM][&filter=all|unbilled]`: monthly expense
//! tracking, per source.
//!
//! A lazy route: with `cargo leptos build --split` its code (this page and
//! `components::expenses`) is a separate WASM chunk.
//!
//! Data: `sources_query()` and `expenses_query()` keyed by month. Switching
//! months changes the key, so an uncached month shows the skeleton while a
//! cached one renders at once, and a refresh keeps the cards on screen.
//! Hovering the month arrows prefetches.

use leptos::prelude::*;
use leptos_fetch::QueryClient;
use leptos_router::components::A;
use leptos_router::hooks::{use_navigate, use_query_map};
use leptos_router::{LazyRoute, NavigateOptions, lazy_route};

use crate::api::expenses::{ExpenseDto, ExpenseSourceDto};
use crate::components::app_header::AppHeader;
use crate::components::auth::AdminGate;
use crate::components::expenses::Filter;
use crate::components::expenses::bill_dialogs::{CreateExpenseDialog, EditExpenseDialog};
use crate::components::expenses::card::ExpenseSourceCard;
use crate::components::expenses::invoice::InvoiceViewerDialog;
use crate::components::expenses::month_picker::MonthPicker;
use crate::components::expenses::sources::{CreateSourceDialog, ManageSourcesDialog};
use crate::components::ui::badge::{Badge, BadgeVariant};
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::components::ui::empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle};
use crate::components::ui::icon::*;
use crate::components::ui::skeleton::Skeleton;
use crate::queries::{expenses_query, sources_query};
use crate::utils::browser::after_hydration;
use crate::utils::expenses::{MONTH_PARAM, Month, SourceMonthTotal, format_inr, totals_by_source};

pub struct ExpensesPage;

#[lazy_route]
impl LazyRoute for ExpensesPage {
  fn data() -> Self {
    Self
  }

  fn view(_this: Self) -> AnyView {
    view! {
      <div class="flex min-h-svh flex-col">
        <AppHeader />
        <main class="mx-auto w-full max-w-6xl flex-1 px-4 py-8 sm:px-6 sm:py-12 lg:px-8">
          <AdminGate>
            <ExpensesView />
          </AdminGate>
        </main>
      </div>
    }
    .into_any()
  }
}

/// The cards shown for a month and filter.
struct MonthView {
  main: Vec<SourceMonthTotal>,
  /// Retired sources, in a collapsed section (never on Billed).
  inactive: Vec<SourceMonthTotal>,
  /// Anything billed at all this month (drives the "add a bill" prompts).
  has_bills: bool,
  total_inr: i64,
  source_count: usize,
}

fn month_view(sources: &[ExpenseSourceDto], entries: &[ExpenseDto], filter: Filter) -> MonthView {
  let billed: Vec<ExpenseDto> = entries
    .iter()
    .filter(|e| e.inr_paise != 0)
    .cloned()
    .collect();
  let billed_keys: Vec<&str> = billed.iter().map(|e| e.source_key.as_str()).collect();
  let (main, inactive) = if filter == Filter::Billed {
    (
      totals_by_source(sources, &billed)
        .into_iter()
        .filter(|t| !t.entries.is_empty())
        .collect(),
      Vec::new(),
    )
  } else {
    let totals = if filter == Filter::All {
      totals_by_source(sources, entries)
    } else {
      let s: Vec<ExpenseSourceDto> = sources
        .iter()
        .filter(|s| !billed_keys.contains(&s.key.as_str()))
        .cloned()
        .collect();
      let e: Vec<ExpenseDto> = entries
        .iter()
        .filter(|e| !billed_keys.contains(&e.source_key.as_str()))
        .cloned()
        .collect();
      totals_by_source(&s, &e)
    };
    let (mut main, inactive): (Vec<_>, Vec<_>) = totals.into_iter().partition(|t| t.source.active);
    // Sources with entries first; the rest keep their order (stable sort).
    main.sort_by_key(|t| t.entries.is_empty());
    (main, inactive)
  };
  // Only ₹ is summed: billed USD/EUR amounts are per-bill reference values.
  let total_inr = main.iter().chain(&inactive).map(|t| t.total_inr).sum();
  MonthView {
    has_bills: !billed.is_empty(),
    total_inr,
    source_count: sources.len(),
    main,
    inactive,
  }
}

#[component]
fn ExpensesView() -> impl IntoView {
  let client: QueryClient = expect_context();
  let query = use_query_map();
  let navigate = use_navigate();

  let raw_month = Memo::new(move |_| query.read().get(MONTH_PARAM));
  let raw_filter = Memo::new(move |_| query.read().get("filter"));
  let month = Memo::new(move |_| {
    raw_month
      .get()
      .as_deref()
      .and_then(Month::parse)
      .unwrap_or_else(Month::current)
  });
  let filter = Memo::new(move |_| {
    raw_filter
      .get()
      .as_deref()
      .and_then(Filter::parse)
      .unwrap_or_default()
  });

  // Canonicalize the address bar: invalid params, the current month,
  // `MM-YYYY` shapes and `filter=billed` all collapse to one URL.
  Effect::new(move |_| {
    let canonical = filter.get().href(month.get());
    let has_extra = raw_month.get().is_some() || raw_filter.get().is_some();
    let matches = raw_month
      .get()
      .is_none_or(|m| m == month.get().key() && month.get() != Month::current())
      && raw_filter
        .get()
        .is_none_or(|f| f == filter.get().slug() && filter.get() != Filter::default());
    if has_extra && !matches {
      navigate(
        &canonical,
        NavigateOptions {
          replace: true,
          scroll: false,
          ..Default::default()
        },
      );
    }
  });

  let sources = client.resource(sources_query(), || ());
  let expenses = client.resource(expenses_query(), move || month.get().key());
  let fetching_sources = client.subscribe_is_fetching(sources_query(), || ());
  let fetching_month = client.subscribe_is_fetching(expenses_query(), move || month.get().key());
  let fetching = after_hydration(Signal::derive(move || {
    fetching_sources.get() || fetching_month.get()
  }));
  // A month with nothing cached yet is loading (a refresh is not): the month
  // content shows the skeleton meanwhile.
  let loading_month =
    after_hydration(client.subscribe_is_loading(expenses_query(), move || month.get().key()));
  let source_list = Signal::derive(move || sources.get().and_then(Result::ok).unwrap_or_default());

  let creating = RwSignal::new(false);
  let creating_source_key = RwSignal::new(String::new());
  let creating_source = RwSignal::new(false);
  let managing = RwSignal::new(false);
  let editing = RwSignal::new(None::<ExpenseDto>);
  let viewing = RwSignal::new(None::<ExpenseDto>);
  let show_inactive = RwSignal::new(false);

  let add_bill = move |key: String| {
    creating_source_key.set(key);
    creating.set(true);
  };
  let refresh = move || {
    client.invalidate_query(sources_query(), ());
    client.invalidate_query(expenses_query(), month.get_untracked().key());
  };

  let card_grid = move |list: Vec<SourceMonthTotal>| {
    let m = month.get_untracked();
    // Keyed by the card's whole content: unchanged cards are kept as they
    // are (with their local state), changed ones are created fresh.
    view! {
      <div class="grid items-start gap-3 md:grid-cols-2">
        <For each=move || list.clone() key=|t| format!("{t:?}") let:total>
          <ExpenseSourceCard
            total
            month=m
            on_edit=move |e| editing.set(Some(e))
            on_view=move |e| viewing.set(Some(e))
            on_add_bill=add_bill
          />
        </For>
      </div>
    }
  };

  let no_bills = move |compact: bool| {
    let label = month.get_untracked().label();
    if compact {
      view! {
        <div class="flex flex-wrap items-center gap-3 rounded-2xl border border-dashed px-4 py-3 sm:px-5">
          <span class="grid size-9 shrink-0 place-items-center rounded-xl bg-muted">
            <Icon icon=LuReceiptText class="size-4.5 text-muted-foreground" />
          </span>
          <div class="min-w-0 flex-1">
            <p class="text-sm font-medium">"No bills for " {label} " yet"</p>
            <p class="text-xs text-muted-foreground">"Add a bill to start tracking this month."</p>
          </div>
          <Button size=ButtonSize::Lg on:click=move |_| add_bill(String::new())>
            <Icon icon=LuPlus />
            "Add bill"
          </Button>
        </div>
      }
        .into_any()
    } else {
      view! {
        <Empty class="border border-dashed py-12">
          <EmptyHeader>
            <EmptyMedia>
              <Icon icon=LuReceiptText />
            </EmptyMedia>
            <EmptyTitle>"No bills for " {label} " yet"</EmptyTitle>
            <EmptyDescription>"Please add a bill for this month to start tracking it."</EmptyDescription>
          </EmptyHeader>
          <Button on:click=move |_| add_bill(String::new())>
            <Icon icon=LuPlus />
            "Add bill"
          </Button>
        </Empty>
      }
        .into_any()
    }
  };

  view! {
    <div class="space-y-6">
      <section class="rise space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <h2 class="flex items-center gap-2 text-lg font-semibold tracking-tight">
            "Expenses"
            <Transition>
              {move || Suspend::new(async move {
                let (s, e) = (sources.await, expenses.await);
                let (Ok(s), Ok(e)) = (s, e) else { return None };
                let v = month_view(&s, &e, filter.get());
                Some(view! { <Badge variant=BadgeVariant::Secondary>{v.main.len() + v.inactive.len()}</Badge> })
              })}
            </Transition>
          </h2>
          <div class="flex flex-wrap items-center gap-2">
            <Button variant=ButtonVariant::Outline on:click=move |_| managing.set(true)>
              <Icon icon=LuLayers />
              "Manage sources"
            </Button>
            <Button variant=ButtonVariant::Outline on:click=move |_| add_bill(String::new())>
              <Icon icon=LuPlus />
              "Add expense"
            </Button>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-3">
          <div
            role="group"
            aria-label="Filter by billed status"
            class="flex items-center rounded-full border bg-muted/50 p-0.5 text-xs font-medium"
          >
            {Filter::ALL
              .into_iter()
              .map(|f| {
                view! {
                  <A
                    href=move || f.href(month.get())
                    attr:aria-pressed=move || (filter.get() == f).to_string()
                    attr:class=move || {
                      if filter.get() == f {
                        "rounded-full px-3 py-1 transition-colors bg-background text-foreground shadow-sm"
                      } else {
                        "rounded-full px-3 py-1 transition-colors text-muted-foreground hover:text-foreground"
                      }
                    }
                  >
                    {f.label()}
                  </A>
                }
              })
              .collect_view()}
          </div>
          <div class="flex items-center gap-1.5">
            <MonthPicker month filter />
            <Button
              variant=ButtonVariant::Ghost
              size=ButtonSize::Icon
              attr:aria-label="Refresh"
              disabled=fetching
              on:click=move |_| refresh()
            >
              <Icon
                icon=LuRefreshCw
                class=Signal::derive(move || if fetching.get() { "animate-spin motion-reduce:animate-none".to_owned() } else { String::new() })
              />
            </Button>
          </div>
        </div>

        // A `Transition`: its fallback only covers the first load. Switching
        // to an uncached month shows the skeleton (`loading_month`), while a
        // refresh, or a write's refetch, keeps the cards on screen until the
        // new data arrives. A `Suspense` flashed the skeleton on every
        // refetch.
        <Transition fallback=MonthSkeleton>
          // A plain reactive closure (not `Suspend`): every refetch rebuilds
          // the cards under a fresh owner, so their local state (expanded,
          // delete confirm) stays alive.
          {move || {
            if loading_month.get() {
              return Some(MonthSkeleton().into_any());
            }
            let (s, e) = (sources.get()?, expenses.get()?);
            let (s, e) = match (s, e) {
              (Ok(s), Ok(e)) => (s, e),
              (Err(err), _) | (_, Err(err)) => {
                return Some(view! {
                  <Empty class="border py-12">
                    <EmptyHeader>
                      <EmptyMedia>
                        <Icon icon=LuTriangleAlert />
                      </EmptyMedia>
                      <EmptyTitle>"Couldn't load expenses"</EmptyTitle>
                      <EmptyDescription>{err.to_string()}</EmptyDescription>
                    </EmptyHeader>
                    <Button variant=ButtonVariant::Outline on:click=move |_| refresh()>
                      "Try again"
                    </Button>
                  </Empty>
                }
                  .into_any());
              }
            };
            let f = filter.get();
            let v = month_view(&s, &e, f);
            if v.source_count == 0 {
              return Some(view! {
                <Empty class="border py-12">
                  <EmptyHeader>
                    <EmptyMedia>
                      <Icon icon=LuReceiptText />
                    </EmptyMedia>
                    <EmptyTitle>"No sources yet"</EmptyTitle>
                    <EmptyDescription>"Add a source, then record its bills."</EmptyDescription>
                  </EmptyHeader>
                  <Button on:click=move |_| creating_source.set(true)>
                    <Icon icon=LuPlus />
                    "Add source"
                  </Button>
                </Empty>
              }
                .into_any());
            }
            let total = (v.total_inr > 0)
              .then(|| {
                view! {
                  <div class="flex items-center gap-3 rounded-2xl border bg-card px-4 py-3 sm:px-5">
                    <span class="grid size-9 shrink-0 place-items-center rounded-xl bg-primary/10">
                      <Icon icon=LuWallet class="size-4.5 text-primary" />
                    </span>
                    <div class="min-w-0 flex-1">
                      <p class="text-xs text-muted-foreground">"Month total"</p>
                      <p class="truncate text-xl font-bold tabular-nums sm:text-2xl">{format_inr(v.total_inr)}</p>
                    </div>
                  </div>
                }
              });
            if f == Filter::Billed && !v.has_bills {
              return Some(view! { {total} {no_bills(false)} }.into_any());
            }
            let label = month.get_untracked().label();
            let main = if !v.main.is_empty() {
              Some(card_grid(v.main).into_any())
            } else if v.inactive.is_empty() {
              let n = v.source_count;
              Some(
                view! {
                  <Empty class="border py-12">
                    <EmptyHeader>
                      <EmptyMedia>
                        <Icon icon=LuReceiptText />
                      </EmptyMedia>
                      <EmptyTitle>"Every source is billed"</EmptyTitle>
                      <EmptyDescription>
                        {format!("All {n} {} a bill for {label}.", if n == 1 { "source has" } else { "sources have" })}
                      </EmptyDescription>
                    </EmptyHeader>
                  </Empty>
                }
                  .into_any(),
              )
            } else {
              None
            };
            let inactive_count = v.inactive.len();
            let inactive = (inactive_count > 0)
              .then(|| {
                let inactive = StoredValue::new(v.inactive);
                view! {
                  <div class="rounded-2xl border bg-card/40">
                    <button
                      type="button"
                      class="flex w-full cursor-pointer items-center gap-2 rounded-2xl px-4 py-3 text-left text-sm font-medium outline-none focus-visible:ring-3 focus-visible:ring-ring/30"
                      aria-expanded=move || show_inactive.get().to_string()
                      aria-controls="inactive-sources"
                      on:click=move |_| show_inactive.update(|s| *s = !*s)
                    >
                      <Icon icon=LuArchive class="size-4 text-muted-foreground" />
                      "Inactive sources"
                      <Badge variant=BadgeVariant::Secondary>{inactive_count}</Badge>
                      <Icon
                        icon=LuChevronDown
                        class=Signal::derive(move || {
                          format!(
                            "ml-auto size-4 text-muted-foreground transition-transform{}",
                            if show_inactive.get() { " rotate-180" } else { "" },
                          )
                        })
                      />
                    </button>
                    <Show when=move || show_inactive.get()>
                      <div id="inactive-sources" class="px-3 pb-3">
                        {card_grid(inactive.get_value())}
                      </div>
                    </Show>
                  </div>
                }
              });
            Some(
              view! {
                {total}
                {(!v.has_bills).then(|| no_bills(true))}
                {main}
                {inactive}
              }
                .into_any(),
            )
          }}
        </Transition>
      </section>
    </div>

    <CreateExpenseDialog open=creating month initial_source=creating_source_key sources=source_list />
    <CreateSourceDialog open=creating_source />
    <ManageSourcesDialog open=managing />
    <EditExpenseDialog entry=editing sources=source_list />
    <InvoiceViewerDialog entry=viewing sources=source_list />
  }
}

/// Placeholder for the month total and source cards while a month loads.
#[component]
fn MonthSkeleton() -> impl IntoView {
  view! {
    <div class="space-y-4" aria-busy="true">
      <div class="flex items-center gap-3 rounded-2xl border bg-card px-4 py-3 sm:px-5">
        <Skeleton class="size-9 shrink-0 rounded-xl" />
        <div class="flex-1 space-y-2">
          <Skeleton class="h-3 w-20" />
          <Skeleton class="h-6 w-36 sm:h-7" />
        </div>
      </div>
      <div class="grid items-start gap-3 md:grid-cols-2">
        {(0..4)
          .map(|_| {
            view! {
              <div class="flex items-center gap-3 rounded-xl border bg-card px-6 py-10 shadow-sm">
                <Skeleton class="size-10 shrink-0 rounded-xl" />
                <div class="min-w-0 flex-1 space-y-2">
                  <Skeleton class="h-4 w-32" />
                  <Skeleton class="h-3 w-48 max-w-full" />
                </div>
                <Skeleton class="h-5 w-20 shrink-0" />
              </div>
            }
          })
          .collect_view()}
      </div>
    </div>
  }
}
