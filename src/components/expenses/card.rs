//! A source's card for the month: total, labels, and an expandable list of
//! its bills (view invoice, edit, delete with a confirm step).

use std::time::Duration;

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;

use super::brand::SourceBrandIcon;
use crate::api::expenses::{ExpenseDto, delete_expense};
use crate::components::ui::badge::{Badge, BadgeVariant};
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant, button_class};
use crate::components::ui::card::{Card, CardContent};
use crate::components::ui::icon::*;
use crate::components::ui::toast::use_toasts;
use crate::queries::{expenses_query, sources_query};
use crate::utils::expenses::{Month, SourceMonthTotal, format_billed, format_day, format_inr};

#[component]
pub fn ExpenseSourceCard(
  total: SourceMonthTotal,
  month: Month,
  #[prop(into)] on_edit: Callback<ExpenseDto>,
  #[prop(into)] on_view: Callback<ExpenseDto>,
  #[prop(into)] on_add_bill: Callback<String>,
) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let expanded = RwSignal::new(false);
  let confirming = RwSignal::new(None::<i64>);
  let deleting = RwSignal::new(false);
  let SourceMonthTotal {
    source,
    entries,
    total_inr,
    labels,
  } = total;
  let has_entries = !entries.is_empty();
  let source_key = StoredValue::new(source.key.clone());

  let delete = move |id: i64| {
    deleting.set(true);
    spawn_local(async move {
      match delete_expense(id).await {
        Ok(()) => {
          client.invalidate_query(expenses_query(), month.key());
          client.invalidate_query(sources_query(), ());
          confirming.set(None);
          toasts.success("Expense deleted");
        }
        Err(e) => toasts.error_with("Action failed", &e.to_string()),
      }
      deleting.set(false);
    });
  };

  let header_right = if !has_entries {
    if source.active {
      view! {
        <Button
          variant=ButtonVariant::Outline
          size=ButtonSize::Sm
          class="shrink-0"
          on:click=move |_| on_add_bill.run(source_key.get_value())
        >
          <Icon icon=LuPlus />
          "Add bill"
        </Button>
      }
      .into_any()
    } else {
      view! { <span class="shrink-0 text-xs text-muted-foreground">"No bill"</span> }.into_any()
    }
  } else {
    view! {
      <div class="shrink-0 text-right">
        <p class="text-sm font-bold tabular-nums sm:text-lg">{format_inr(total_inr)}</p>
      </div>
      <Button
        variant=ButtonVariant::Ghost
        size=ButtonSize::IconSm
        attr:aria-label=move || if expanded.get() { "Hide details" } else { "Show details" }
        attr:aria-expanded=move || expanded.get().to_string()
        on:click=move |_| expanded.update(|e| *e = !*e)
      >
        <Icon icon=LuEllipsisVertical />
      </Button>
    }
    .into_any()
  };

  let entries = StoredValue::new(entries);
  view! {
    <Card class=if source.active { "" } else { "opacity-75" }>
      <CardContent class="px-4 py-4 sm:px-5">
        <div class="flex items-center gap-3">
          <SourceBrandIcon source_key=source.key.clone() />
          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
              <h3 class="min-w-0 truncate text-sm font-semibold sm:text-base">{source.name.clone()}</h3>
              {(!source.active).then(|| view! { <Badge variant=BadgeVariant::Outline class="shrink-0">"Inactive"</Badge> })}
              {labels
                .into_iter()
                .map(|l| view! { <Badge variant=BadgeVariant::Secondary class="max-w-40 shrink-0 truncate">{l}</Badge> })
                .collect_view()}
            </div>
            {source
              .description
              .clone()
              .map(|d| view! { <p class="line-clamp-2 text-xs break-words text-muted-foreground">{d}</p> })}
          </div>
          {header_right}
        </div>

        <Show when=move || expanded.get() && has_entries>
          <ul class="mt-3 divide-y rounded-xl border">
            {entries
              .get_value()
              .into_iter()
              .map(|entry| {
                let id = entry.id;
                let e = StoredValue::new(entry.clone());
                view! {
                  <li class="flex items-center gap-2 px-3 py-2.5 text-sm">
                    <div class="min-w-0 flex-1">
                      <div class="flex flex-wrap items-center gap-x-2">
                        <span class="font-mono text-xs text-muted-foreground">{format_day(&entry.date)}</span>
                        {entry.label.clone().map(|l| view! { <Badge variant=BadgeVariant::Outline class="text-[11px]">{l}</Badge> })}
                      </div>
                      <p class="mt-0.5 tabular-nums">
                        <span class="font-semibold">{format_inr(entry.inr_paise)}</span>
                        {entry
                          .billed_cents
                          .map(|c| {
                            view! {
                              <span class="ml-1.5 text-xs text-muted-foreground">{format_billed(c, entry.billed_currency)}</span>
                            }
                          })}
                      </p>
                      {entry.note.clone().map(|n| view! { <p class="mt-0.5 line-clamp-2 text-xs text-muted-foreground">{n}</p> })}
                    </div>
                    <div class="flex shrink-0 items-center gap-0.5">
                      {entry
                        .invoice_link
                        .clone()
                        .map(|href| {
                          view! {
                            <a
                              href=href
                              target="_blank"
                              rel="noopener noreferrer"
                              aria-label="Open invoice link"
                              class=button_class(ButtonVariant::Ghost, ButtonSize::IconSm, "")
                            >
                              <Icon icon=LuExternalLink />
                            </a>
                          }
                        })}
                      {entry
                        .has_invoice
                        .then(|| {
                          let label = entry.invoice_name.clone().map_or_else(|| "View invoice".to_owned(), |n| format!("View {n}"));
                          view! {
                            <Button
                              variant=ButtonVariant::Ghost
                              size=ButtonSize::IconSm
                              attr:aria-label=label
                              attr:title="View invoice"
                              on:click=move |_| on_view.run(e.get_value())
                            >
                              <Icon icon=LuEye />
                            </Button>
                          }
                        })}
                      <Button
                        variant=ButtonVariant::Ghost
                        size=ButtonSize::IconSm
                        attr:aria-label="Edit expense"
                        on:click=move |_| on_edit.run(e.get_value())
                      >
                        <Icon icon=LuPencil />
                      </Button>
                      <Show
                        when=move || confirming.get() == Some(id)
                        fallback=move || {
                          view! {
                            <Button
                              variant=ButtonVariant::Ghost
                              size=ButtonSize::IconSm
                              class="hover:bg-destructive/10 hover:text-destructive"
                              attr:aria-label="Delete expense"
                              on:click=move |_| {
                                confirming.set(Some(id));
                                set_timeout(
                                  move || {
                                    if confirming.get_untracked() == Some(id) {
                                      confirming.set(None);
                                    }
                                  },
                                  Duration::from_secs(4),
                                );
                              }
                            >
                              <Icon icon=LuTrash2 />
                            </Button>
                          }
                        }
                      >
                        <Button
                          variant=ButtonVariant::Destructive
                          size=ButtonSize::Sm
                          class="h-7 px-2 text-xs"
                          disabled=deleting
                          on:click=move |_| delete(id)
                        >
                          "Confirm?"
                        </Button>
                      </Show>
                    </div>
                  </li>
                }
              })
              .collect_view()}
          </ul>
        </Show>
      </CardContent>
    </Card>
  }
}
