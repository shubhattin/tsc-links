//! Empty / error states ("No links yet", "No matches", ...).

use topcoat::{
  Result,
  context::Cx,
  icon::{IconData, icon},
  view::{Attributes, Child, View, attributes, class, component, view},
};

/// Centered empty state: icon tile, title, description, then any actions.
#[component]
pub async fn empty(
  cx: &Cx,
  icon_data: IconData,
  title: &str,
  #[default] description: Option<&str>,
  #[default] mut attrs: Attributes,
  #[default] child: Child<'_>,
) -> Result<impl View> {
  Ok(view! {
      <div
          class=(class!(
              "flex flex-col items-center justify-center gap-4 px-6 py-12 text-center",
              attrs.remove("class"),
          ))
          (attrs)
      >
          <div class="flex max-w-sm flex-col items-center gap-2">
              <span class="mb-2 grid size-10 place-items-center rounded-lg bg-muted text-foreground">
                  icon(data: icon_data, attrs: attributes! { class="size-5" })
              </span>
              <p class="text-lg font-medium tracking-tight">(title)</p>
              if let Some(description) = description {
                  <p class="text-sm/relaxed text-muted-foreground">(description)</p>
              }
          </div>
          (child)
      </div>
  })
}
