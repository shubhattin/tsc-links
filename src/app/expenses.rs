//! `/expenses?month=YYYY-MM&filter=all|billed|unbilled`: expense tracking.

use topcoat::{
  Result,
  context::Cx,
  router::{error::redirect, page, query_params},
  runtime::signal,
  view::{View, view},
};

use crate::app::{Gate, gate, initial_toast, page_shell};
use crate::components::app_header::Section;
use crate::components::auth_screens::{no_access, sign_in_card};
use crate::components::toast::toaster;
use crate::features::expenses::Month;
use crate::features::flash;
use crate::views::expenses::{Filter, expenses_section, expenses_url};

#[query_params]
pub struct ExpensesQuery {
  month: Option<String>,
  filter: Option<String>,
}

#[page]
pub async fn page(cx: &Cx) -> Result<impl View> {
  let (raw_month, raw_filter) = match query_params::<ExpensesQuery>(cx) {
    Ok(q) => (q.month.clone(), q.filter.clone()),
    Err(_) => (None, None),
  };
  let month = raw_month.as_deref().and_then(Month::parse);
  let filter = raw_filter.as_deref().and_then(Filter::parse);
  let (month, filter) = (
    month.unwrap_or_else(Month::current),
    filter.unwrap_or_default(),
  );
  // Canonical URL: drop invalid or default params, normalize `MM-YYYY`.
  let canonical = expenses_url(month, filter);
  let requested = topcoat::router::request::uri(cx)
    .path_and_query()
    .map_or("/expenses", |pq| pq.as_str());
  if requested != canonical && (raw_month.is_some() || raw_filter.is_some()) {
    return Err(redirect(&canonical).into());
  }

  let gate = gate(cx).await?;
  let initial = flash::take(cx).unwrap_or_else(|| initial_toast(cx));
  let toast = signal(cx, move || initial);
  let user = match gate {
    Gate::SignedOut => None,
    Gate::NoAccess(u) | Gate::Admin(u) => Some(u),
  };

  Ok(view! {
    page_shell(
        user: user,
        section: Section::Expenses,
        width: "max-w-6xl sm:px-6 lg:px-8",
        match gate {
            Gate::SignedOut => {
                <div class="mx-auto max-w-md">sign_in_card()</div>
            }
            Gate::NoAccess(user) => {
                <div class="mx-auto max-w-md">no_access(user: user)</div>
            }
            Gate::Admin(_) => {
                expenses_section(month: month, filter: filter, toast: &toast)
            }
        }
    )
    toaster(toast: &toast)
})
}
