//! `/expenses` (placeholder while the expenses UI is ported).

use topcoat::{
  Result,
  context::Cx,
  router::page,
  view::{View, view},
};

#[page]
pub async fn page(cx: &Cx) -> Result<impl View> {
  Ok(view! { <p>"Expenses"</p> })
}
