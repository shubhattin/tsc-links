//! In-dialog invoice preview. Images render directly and PDFs use the
//! browser's viewer, both straight from the same-origin invoice route
//! (`GET /api/expenses/{id}/invoice`, admin cookie included).

use leptos::prelude::*;

use crate::api::expenses::{ExpenseDto, ExpenseSourceDto};
use crate::components::ui::dialog::{Dialog, DialogDescription, DialogHeader, DialogTitle};
use crate::components::ui::icon::{Icon, LuTriangleAlert};
use crate::components::ui::skeleton::Skeleton;
use crate::utils::expenses::format_day;

#[component]
pub fn InvoiceViewerDialog(
  entry: RwSignal<Option<ExpenseDto>>,
  #[prop(into)] sources: Signal<Vec<ExpenseSourceDto>>,
) -> impl IntoView {
  let loaded = RwSignal::new(false);
  let failed = RwSignal::new(false);
  Effect::new(move |_| {
    entry.track();
    loaded.set(false);
    failed.set(false);
  });
  let title = move || {
    let e = entry.get()?;
    Some(
      sources
        .get()
        .into_iter()
        .find(|s| s.key == e.source_key)
        .map_or(e.source_key, |s| s.name),
    )
  };
  view! {
    <Dialog open=Signal::derive(move || entry.read().is_some()) on_close=move |()| entry.set(None) class="sm:max-w-3xl">
      <DialogHeader>
        <DialogTitle class="truncate">{move || title().unwrap_or_else(|| "Invoice".to_owned())}</DialogTitle>
        <DialogDescription>{move || entry.get().map(|e| format_day(&e.date))}</DialogDescription>
      </DialogHeader>
      {move || {
        let e = entry.get()?;
        let url = e.invoice_url();
        let is_pdf = e.invoice_mime.as_deref() == Some("application/pdf");
        Some(if is_pdf {
          view! { <iframe title="Invoice PDF" src=url class="h-[70svh] w-full rounded-xl border"></iframe> }.into_any()
        } else {
          view! {
            <Show when=move || !loaded.get() && !failed.get()>
              <Skeleton class="h-[60svh] w-full rounded-xl" />
            </Show>
            <Show when=move || failed.get()>
              <div class="flex flex-col items-center gap-2 py-12 text-center">
                <Icon icon=LuTriangleAlert class="size-6 text-destructive" />
                <p class="text-sm text-muted-foreground">"Could not load the invoice"</p>
              </div>
            </Show>
            <div
              class="grid max-h-[70svh] place-items-center overflow-auto rounded-xl border bg-muted/30 p-2"
              class:hidden=move || !loaded.get()
            >
              <img
                src=url
                alt="Invoice"
                class="max-h-[68svh] w-auto rounded-lg object-contain"
                on:load=move |_| loaded.set(true)
                on:error=move |_| failed.set(true)
              />
            </div>
          }
            .into_any()
        })
      }}
    </Dialog>
  }
}
