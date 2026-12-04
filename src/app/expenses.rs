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

/// Whether the `month` / `filter` params differ from their canonical form
/// (default values omitted, month as `YYYY-MM`).
fn is_non_canonical(
  raw_month: Option<&str>,
  raw_filter: Option<&str>,
  month: Month,
  filter: Filter,
) -> bool {
  let want_month = (month != Month::current()).then(|| month.key());
  let want_filter = (filter != Filter::default()).then(|| filter.slug());
  raw_month != want_month.as_deref() || raw_filter != want_filter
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
  // Compare only our own params: Vercel's `/:path*` rewrite appends
  // `?path=…` to the query, so the raw URI never equals the canonical one.
  if is_non_canonical(raw_month.as_deref(), raw_filter.as_deref(), month, filter) {
    return Err(redirect(expenses_url(month, filter)).into());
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

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn canonical_params_do_not_redirect() {
    let past = Month::current().shift(-1);
    let key = past.key();
    // Canonical forms (extra params such as Vercel's `path=` are ignored).
    assert!(!is_non_canonical(
      None,
      None,
      Month::current(),
      Filter::Billed
    ));
    assert!(!is_non_canonical(Some(&key), None, past, Filter::Billed));
    assert!(!is_non_canonical(
      Some(&key),
      Some("all"),
      past,
      Filter::All
    ));
    // Non-canonical forms.
    assert!(is_non_canonical(
      None,
      Some("billed"),
      Month::current(),
      Filter::Billed
    ));
    let current = Month::current().key();
    assert!(is_non_canonical(
      Some(&current),
      None,
      Month::current(),
      Filter::Billed
    ));
    let mm_yyyy = past.first_day().format("%m-%Y").to_string();
    assert!(is_non_canonical(Some(&mm_yyyy), None, past, Filter::Billed));
    assert!(is_non_canonical(
      Some("junk"),
      None,
      Month::current(),
      Filter::Billed
    ));
  }
}
