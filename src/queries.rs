//! leptos-fetch query scopes: the TanStack-Query-style cache in front of the
//! server functions.
//!
//! - Each scope is a server function plus options. The key is the function's
//!   argument (`()` for lists, the `YYYY-MM` month for expenses).
//! - Resources created with `client.resource(scope, || key)` load during SSR,
//!   stream to the browser and hydrate from the cache, so the first paint
//!   needs no extra request.
//! - Writes update the cache directly (`update_query`, `set_query`) when the
//!   server returns the new row, and fall back to invalidation otherwise.
//! - Invalidation links give scopes hierarchy keys (`["expenses", "months",
//!   "2026-10"]`): invalidating a key also invalidates every query whose key
//!   it prefixes. Saving a bill invalidates its month(s) and the source list,
//!   whose bill counts change with bills.

use std::time::Duration;

use leptos_fetch::{QueryOptions, QueryScope};

use crate::api::auth::{User, get_session};
use crate::api::error::ApiResult;
use crate::api::expenses::{ExpenseDto, ExpenseSourceDto, list_expenses, list_sources};
use crate::api::links::{LinkDto, list_links};

/// The signed-in user. Changes only on sign-in / sign-out, which navigate or
/// update the cache explicitly.
pub fn session_query() -> QueryScope<(), ApiResult<Option<User>>> {
  QueryScope::new(get_session)
    .with_options(QueryOptions::new().with_stale_time(Duration::from_secs(15 * 60)))
}

/// Every short link, newest first.
pub fn links_query() -> QueryScope<(), ApiResult<Vec<LinkDto>>> {
  QueryScope::new(list_links)
    .with_options(QueryOptions::new().with_stale_time(Duration::from_secs(30)))
    .with_invalidation_link(|_| ["links"])
}

/// Expense sources with their bill counts.
pub fn sources_query() -> QueryScope<(), ApiResult<Vec<ExpenseSourceDto>>> {
  QueryScope::new(list_sources)
    .with_options(QueryOptions::new().with_stale_time(Duration::from_secs(5 * 60)))
    .with_invalidation_link(|_| ["expenses", "sources"])
}

/// One month's bills, keyed by `YYYY-MM`.
pub fn expenses_query() -> QueryScope<String, ApiResult<Vec<ExpenseDto>>> {
  QueryScope::new(list_expenses)
    .with_options(QueryOptions::new().with_stale_time(Duration::from_secs(60)))
    .with_invalidation_link(|month: &String| {
      ["expenses".to_owned(), "months".to_owned(), month.clone()]
    })
}
