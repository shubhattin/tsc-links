//! Add / edit bill dialogs. Both send one multipart `save_expense` call (form
//! JSON + optional invoice file), then invalidate the cached months and the
//! source list (bill counts) through leptos-fetch.

use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;

use super::fields::{BilledAmountField, DateField, InvoiceFileInput, SourceSelect};
#[cfg(not(feature = "hydrate"))]
use crate::api::error::ApiError;
use crate::api::error::ApiResult;
use crate::api::expenses::{ExpenseDto, ExpenseForm, ExpenseSourceDto, InvoiceAction};
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::components::ui::dialog::{
  Dialog, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
};
use crate::components::ui::icon::{Icon, LuPlus};
use crate::components::ui::input::Input;
use crate::components::ui::label::Label;
use crate::components::ui::spinner::Spinner;
use crate::components::ui::textarea::Textarea;
use crate::components::ui::toast::use_toasts;
use crate::queries::{expenses_query, sources_query};
use crate::utils::expenses::{BilledCurrency, Month, amount_input_value, parse_amount, parse_date};

/// Upload the form (and file) through the multipart server function.
async fn save(form: ExpenseForm, file_input: NodeRef<html::Input>) -> ApiResult<ExpenseDto> {
  #[cfg(feature = "hydrate")]
  {
    let file = if form.invoice == InvoiceAction::Replace {
      super::fields::picked_file(file_input)
    } else {
      None
    };
    let data = crate::api::expenses::expense_form_data(&form, file.as_ref())?;
    crate::api::expenses::save_expense(data.into()).await
  }
  #[cfg(not(feature = "hydrate"))]
  {
    let _ = (form, file_input);
    Err(ApiError::invalid("Saving needs the browser"))
  }
}

/// The bill may land in another month than the one on screen: refresh every
/// cached month, and the sources (their bill counts).
fn invalidate_bills(client: QueryClient) {
  client.invalidate_query_scope(expenses_query());
  client.invalidate_query(sources_query(), ());
}

/// Client-side check mirroring the server's validation (the server re-checks).
fn form_error(
  source_key: &str,
  date: &str,
  inr: &str,
  billed: &str,
  note: &str,
) -> Option<&'static str> {
  if source_key.is_empty() {
    return Some("Pick a source");
  }
  if parse_date(date).is_err() {
    return Some("Pick a valid date");
  }
  if parse_amount(inr).is_none() {
    return Some("Enter the final ₹ amount");
  }
  if !billed.trim().is_empty() && parse_amount(billed).is_none() {
    return Some("Billed amount looks off");
  }
  if note.trim().chars().count() > 2000 {
    return Some("Note must be at most 2000 characters");
  }
  None
}

fn optional_label() -> impl IntoView {
  view! { <span class="font-normal text-muted-foreground">"(optional)"</span> }
}

#[component]
pub fn CreateExpenseDialog(
  open: RwSignal<bool>,
  #[prop(into)] month: Signal<Month>,
  /// Pre-selected source (from a source card's "Add bill").
  #[prop(into)]
  initial_source: Signal<String>,
  #[prop(into)] sources: Signal<Vec<ExpenseSourceDto>>,
) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let source_key = RwSignal::new(String::new());
  let date = RwSignal::new(String::new());
  let label = RwSignal::new(String::new());
  let note = RwSignal::new(String::new());
  let billed = RwSignal::new(String::new());
  let currency = RwSignal::new(BilledCurrency::default());
  let inr = RwSignal::new(String::new());
  let link = RwSignal::new(String::new());
  let has_file = RwSignal::new(false);
  let file_input = NodeRef::<html::Input>::new();
  let pending = RwSignal::new(false);

  // Fresh form every time the dialog opens.
  Effect::new(move |_| {
    if open.get() {
      source_key.set(initial_source.get_untracked());
      date.set(
        month
          .get_untracked()
          .default_bill_date()
          .format("%Y-%m-%d")
          .to_string(),
      );
      for s in [label, note, billed, inr, link] {
        s.set(String::new());
      }
      currency.set(BilledCurrency::default());
      has_file.set(false);
    }
  });

  let error = Memo::new(move |_| {
    form_error(
      &source_key.read(),
      &date.read(),
      &inr.read(),
      &billed.read(),
      &note.read(),
    )
  });
  let inr_invalid =
    Signal::derive(move || !inr.read().trim().is_empty() && parse_amount(&inr.read()).is_none());
  let billed_invalid = Signal::derive(move || {
    !billed.read().trim().is_empty() && parse_amount(&billed.read()).is_none()
  });

  let submit = move |ev: leptos::ev::SubmitEvent| {
    ev.prevent_default();
    if error.get_untracked().is_some() || pending.get_untracked() {
      return;
    }
    let form = ExpenseForm {
      id: None,
      source_key: source_key.get_untracked(),
      date: date.get_untracked(),
      label: label.get_untracked(),
      note: note.get_untracked(),
      inr: inr.get_untracked(),
      billed: billed.get_untracked(),
      billed_currency: currency.get_untracked(),
      invoice_link: link.get_untracked(),
      invoice: if has_file.get_untracked() {
        InvoiceAction::Replace
      } else {
        InvoiceAction::Keep
      },
    };
    pending.set(true);
    spawn_local(async move {
      match save(form, file_input).await {
        Ok(_) => {
          invalidate_bills(client);
          toasts.success("Expense added");
          open.set(false);
        }
        Err(e) => toasts.error_with("Could not add expense", &e.to_string()),
      }
      pending.set(false);
    });
  };

  view! {
    <Dialog open on_close=move |()| open.set(false) class="max-h-[90svh] overflow-y-auto sm:max-w-lg">
      <DialogHeader>
        <DialogTitle>"Add expense"</DialogTitle>
        <DialogDescription>
          "Record a charge. It appears under the month of its charge date — you're viewing "
          {move || month.get().label()} "."
        </DialogDescription>
      </DialogHeader>
      <form id="create-expense-form" on:submit=submit class="space-y-4">
        <div class="grid gap-4 sm:grid-cols-2">
          <div class="space-y-1.5">
            <Label html_for="expense-source">"Source"</Label>
            <SourceSelect value=source_key sources id="expense-source" />
          </div>
          <DateField value=date id="expense-date" />
        </div>
        <div class="grid gap-4 sm:grid-cols-3">
          <div class="space-y-1.5">
            <Label html_for="expense-inr">"Final charge (₹)"</Label>
            <Input
              value=inr
              invalid=inr_invalid
              attr:id="expense-inr"
              attr:inputmode="decimal"
              attr:required=true
              attr:autocomplete="off"
              attr:placeholder="1,750.00"
            />
          </div>
          <BilledAmountField value=billed currency id="expense-billed" invalid=billed_invalid />
          <div class="space-y-1.5">
            <Label html_for="expense-label">"Label " {optional_label()}</Label>
            <Input
              value=label
              attr:id="expense-label"
              attr:maxlength="120"
              attr:autocomplete="off"
              attr:placeholder="Pro plan"
            />
          </div>
        </div>
        <div class="space-y-1.5">
          <Label html_for="expense-note">"Note " {optional_label()}</Label>
          <Textarea
            value=note
            attr:id="expense-note"
            attr:rows="2"
            attr:maxlength="2000"
            attr:placeholder="Why this charge, who it's for…"
          />
        </div>
        <div class="grid gap-4 sm:grid-cols-2">
          <div class="space-y-1.5">
            <Label html_for="expense-invoice-link">"Invoice URL " {optional_label()}</Label>
            <Input
              value=link
              attr:id="expense-invoice-link"
              attr:r#type="url"
              attr:inputmode="url"
              attr:autocomplete="off"
              attr:spellcheck="false"
              attr:placeholder="https://…/invoice.pdf"
            />
          </div>
          <div class="space-y-1.5">
            <Label html_for="expense-invoice-file">
              "Invoice file " <span class="font-normal text-muted-foreground">"(image/PDF, ≤4 MiB)"</span>
            </Label>
            <InvoiceFileInput id="expense-invoice-file" node_ref=file_input on_pick=Callback::new(move |picked| has_file.set(picked)) />
          </div>
        </div>
        {move || {
          let show = !source_key.read().is_empty() || !inr.read().is_empty();
          error.get().filter(|_| show).map(|e| view! { <p class="text-xs text-destructive">{e}</p> })
        }}
      </form>
      <DialogFooter>
        <Button variant=ButtonVariant::Outline on:click=move |_| open.set(false)>
          "Cancel"
        </Button>
        <Button
          submit=true
          attr:form="create-expense-form"
          disabled=Signal::derive(move || error.read().is_some() || pending.get())
        >
          <Show when=move || pending.get()>
            <Spinner />
          </Show>
          <Icon icon=LuPlus />
          "Add expense"
        </Button>
      </DialogFooter>
    </Dialog>
  }
}

#[component]
pub fn EditExpenseDialog(
  entry: RwSignal<Option<ExpenseDto>>,
  #[prop(into)] sources: Signal<Vec<ExpenseSourceDto>>,
) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let date = RwSignal::new(String::new());
  let label = RwSignal::new(String::new());
  let note = RwSignal::new(String::new());
  let billed = RwSignal::new(String::new());
  let currency = RwSignal::new(BilledCurrency::default());
  let inr = RwSignal::new(String::new());
  let link = RwSignal::new(String::new());
  let remove_link = RwSignal::new(false);
  let remove_file = RwSignal::new(false);
  let has_file = RwSignal::new(false);
  let file_input = NodeRef::<html::Input>::new();
  let pending = RwSignal::new(false);

  // Reset the form whenever a (different) bill is opened.
  Effect::new(move |_| {
    if let Some(e) = entry.get() {
      date.set(e.date.clone());
      label.set(e.label.clone().unwrap_or_default());
      note.set(e.note.clone().unwrap_or_default());
      billed.set(e.billed_cents.map(amount_input_value).unwrap_or_default());
      currency.set(e.billed_currency);
      inr.set(amount_input_value(e.inr_paise));
      link.set(e.invoice_link.clone().unwrap_or_default());
      remove_link.set(false);
      remove_file.set(false);
      has_file.set(false);
    }
  });

  let source_name = move || {
    let e = entry.get()?;
    let name = sources
      .get()
      .into_iter()
      .find(|s| s.key == e.source_key)
      .map_or(e.source_key.clone(), |s| s.name);
    Some(format!("{name} · {}", e.date))
  };

  let dirty = Memo::new(move |_| {
    let Some(e) = entry.get() else { return false };
    date.get() != e.date
      || label.get().trim() != e.label.clone().unwrap_or_default()
      || note.get().trim() != e.note.clone().unwrap_or_default()
      || parse_amount(&billed.get()) != e.billed_cents
      || (billed.get().trim().is_empty() != e.billed_cents.is_none())
      || currency.get() != e.billed_currency
      || parse_amount(&inr.get()) != Some(e.inr_paise)
      || remove_link.get()
      || link.get().trim() != e.invoice_link.clone().unwrap_or_default()
      || remove_file.get()
      || has_file.get()
  });
  let error =
    Memo::new(move |_| form_error("-", &date.read(), &inr.read(), &billed.read(), &note.read()));
  let inr_invalid = Signal::derive(move || parse_amount(&inr.read()).is_none());
  let billed_invalid = Signal::derive(move || {
    !billed.read().trim().is_empty() && parse_amount(&billed.read()).is_none()
  });
  let close = move || entry.set(None);

  let submit = move |ev: leptos::ev::SubmitEvent| {
    ev.prevent_default();
    let Some(e) = entry.get_untracked() else {
      return;
    };
    if !dirty.get_untracked() || error.get_untracked().is_some() || pending.get_untracked() {
      return;
    }
    let form = ExpenseForm {
      id: Some(e.id),
      source_key: e.source_key.clone(),
      date: date.get_untracked(),
      label: label.get_untracked(),
      note: note.get_untracked(),
      inr: inr.get_untracked(),
      billed: billed.get_untracked(),
      billed_currency: currency.get_untracked(),
      invoice_link: if remove_link.get_untracked() {
        String::new()
      } else {
        link.get_untracked()
      },
      invoice: if has_file.get_untracked() {
        InvoiceAction::Replace
      } else if remove_file.get_untracked() {
        InvoiceAction::Remove
      } else {
        InvoiceAction::Keep
      },
    };
    pending.set(true);
    spawn_local(async move {
      match save(form, file_input).await {
        Ok(_) => {
          invalidate_bills(client);
          toasts.success("Expense updated");
          close();
        }
        Err(err) => toasts.error_with("Could not update expense", &err.to_string()),
      }
      pending.set(false);
    });
  };

  view! {
    <Dialog open=Signal::derive(move || entry.read().is_some()) on_close=move |()| close() class="sm:max-w-lg">
      <DialogHeader>
        <DialogTitle>"Edit expense"</DialogTitle>
        <DialogDescription>{source_name}</DialogDescription>
      </DialogHeader>
      <form id="edit-expense-form" on:submit=submit class="space-y-4">
        <div class="grid gap-4 sm:grid-cols-2">
          <DateField value=date id="edit-expense-date" />
          <div class="space-y-1.5">
            <Label html_for="edit-expense-label">"Label " {optional_label()}</Label>
            <Input value=label attr:id="edit-expense-label" attr:maxlength="120" attr:autocomplete="off" />
          </div>
        </div>
        <div class="space-y-1.5">
          <Label html_for="edit-expense-note">"Note " {optional_label()}</Label>
          <Textarea
            value=note
            attr:id="edit-expense-note"
            attr:rows="2"
            attr:maxlength="2000"
            attr:placeholder="Blank clears it"
          />
        </div>
        <div class="grid gap-4 sm:grid-cols-2">
          <div class="space-y-1.5">
            <Label html_for="edit-expense-inr">"Final charge (₹)"</Label>
            <Input
              value=inr
              invalid=inr_invalid
              attr:id="edit-expense-inr"
              attr:inputmode="decimal"
              attr:required=true
              attr:autocomplete="off"
            />
          </div>
          <BilledAmountField
            value=billed
            currency
            id="edit-expense-billed"
            invalid=billed_invalid
            placeholder="Blank clears it"
          />
        </div>
        <div class="space-y-1.5">
          <Label html_for="edit-expense-link">"Invoice URL " {optional_label()}</Label>
          <Show
            when=move || remove_link.get()
            fallback=move || {
              view! {
                <div class="flex gap-2">
                  <Input
                    value=link
                    class="flex-1"
                    attr:id="edit-expense-link"
                    attr:r#type="url"
                    attr:inputmode="url"
                    attr:autocomplete="off"
                    attr:spellcheck="false"
                  />
                  <Show when=move || entry.read().as_ref().is_some_and(|e| e.invoice_link.is_some())>
                    <Button variant=ButtonVariant::Outline size=ButtonSize::Sm class="h-8" on:click=move |_| remove_link.set(true)>
                      "Remove"
                    </Button>
                  </Show>
                </div>
              }
            }
          >
            <p class="text-xs text-muted-foreground">
              "The link will be removed on save. "
              <button type="button" class="cursor-pointer underline" on:click=move |_| remove_link.set(false)>
                "Undo"
              </button>
            </p>
          </Show>
        </div>
        <div class="space-y-1.5">
          <Label html_for="edit-expense-file">"Invoice file"</Label>
          {move || {
            let e = entry.get()?;
            if e.has_invoice && !has_file.get() && !remove_file.get() {
              Some(
                view! {
                  <div class="flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-sm">
                    <span class="truncate text-muted-foreground">{e.invoice_name.clone().unwrap_or_else(|| "Attached".to_owned())}</span>
                    <Button variant=ButtonVariant::Outline size=ButtonSize::Sm on:click=move |_| remove_file.set(true)>
                      "Remove"
                    </Button>
                  </div>
                }
                  .into_any(),
              )
            } else if remove_file.get() && !has_file.get() {
              Some(
                view! {
                  <p class="text-xs text-muted-foreground">
                    "The attached file will be removed on save — or pick a replacement below."
                  </p>
                }
                  .into_any(),
              )
            } else {
              None
            }
          }}
          <InvoiceFileInput
            id="edit-expense-file"
            node_ref=file_input
            on_pick=Callback::new(move |picked| {
              has_file.set(picked);
              if picked {
                remove_file.set(false);
              }
            })
          />
        </div>
        {move || error.get().filter(|_| dirty.get()).map(|e| view! { <p class="text-xs text-destructive">{e}</p> })}
      </form>
      <DialogFooter>
        <Button variant=ButtonVariant::Outline on:click=move |_| close()>
          "Cancel"
        </Button>
        <Button
          submit=true
          attr:form="edit-expense-form"
          disabled=Signal::derive(move || !dirty.get() || error.read().is_some() || pending.get())
        >
          <Show when=move || pending.get()>
            <Spinner />
          </Show>
          "Save changes"
        </Button>
      </DialogFooter>
    </Dialog>
  }
}
