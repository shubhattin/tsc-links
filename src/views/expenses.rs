//! The expenses UI (`/expenses`): month view of bills grouped by source,
//! add/edit bills (with invoice files), invoice viewer, source management.
//!
//! State lives in the URL (`?month=YYYY-MM&filter=all|billed|unbilled`), so
//! month and filter switches are plain links (prefetched, no full reload).
//! Bills with files are saved by native multipart form posts to
//! [`create_expense_form`] / [`update_expense_form`], which redirect back with
//! a flash toast. Everything else calls procedures and then bumps `version`
//! (read on the server) to re-render the page.

use std::collections::HashSet;

use topcoat::{
  Result,
  context::{Cx, context},
  icon::{icon, iconify::iconify_icon},
  router::{
    Body, BodyLimit,
    content::multipart::Multipart,
    error::{RouterErrorExt, internal_server_error},
    href, path_param,
    response::Response,
    route,
  },
  runtime::{Event, Expr, PrefetchMode, Signal, expr, prefetch_mode, procedure, record, signal},
  view::{Attributes, Child, View, ViewExt, attributes, class, component, element_id, view},
};

use crate::components::badge::{BadgeVariant, badge};
use crate::components::button::{ButtonSize, ButtonVariant, button, button_variants};
use crate::components::card::{card, card_content};
use crate::components::dialog::{
  dialog, dialog_content, dialog_description, dialog_footer, dialog_header, dialog_title,
};
use crate::components::dropdown_menu::{
  dropdown_menu, dropdown_menu_content, dropdown_menu_item, dropdown_menu_separator,
  dropdown_menu_trigger,
};
use crate::components::empty::empty;
use crate::components::floating::FloatingAlign;
use crate::components::input::input;
use crate::components::label::label;
use crate::components::popover::{popover, popover_content, popover_trigger};
use crate::components::select::select;
use crate::components::skeleton::skeleton;
use crate::components::switch::switch;
use crate::components::textarea::textarea;
use crate::components::toast::Toast;
use crate::features::auth::require_admin;
use crate::features::expenses::{
  self, BilledCurrency, ExpenseForm, InvoiceChange, InvoiceUpload, Month, SourceInfo,
  SourceMonthTotal, format_billed, format_inr,
};
use crate::features::flash;
use crate::state::AppState;

/// Native `pattern` for money inputs (`1,750.50`).
const AMOUNT_PATTERN: &str = "[0-9,]+(\\.[0-9]{1,2})?";
const INVOICE_ACCEPT: &str = "image/png,image/jpeg,image/webp,application/pdf";
/// Multipart overhead allowance on top of the invoice cap.
const FORM_BODY_LIMIT: usize = expenses::INVOICE_MAX_BYTES + 64 * 1024;

// ---------------------------------------------------------------------------
// URL state
// ---------------------------------------------------------------------------

/// Which sources the month view shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
  /// Every source.
  All,
  /// Sources with a charge this month.
  #[default]
  Billed,
  /// Every source that is not in `Billed`.
  Unbilled,
}

impl Filter {
  pub const ALL: [Self; 3] = [Self::All, Self::Billed, Self::Unbilled];

  pub fn slug(self) -> &'static str {
    match self {
      Self::All => "all",
      Self::Billed => "billed",
      Self::Unbilled => "unbilled",
    }
  }

  pub fn label(self) -> &'static str {
    match self {
      Self::All => "All",
      Self::Billed => "Billed",
      Self::Unbilled => "Unbilled",
    }
  }

  pub fn parse(raw: &str) -> Option<Self> {
    Self::ALL.into_iter().find(|f| f.slug() == raw.trim())
  }
}

/// Canonical `/expenses` URL: defaults (current month, `billed`) are omitted.
pub fn expenses_url(month: Month, filter: Filter) -> String {
  let mut params = Vec::new();
  if month != Month::current() {
    params.push(format!("month={}", month.key()));
  }
  if filter != Filter::default() {
    params.push(format!("filter={}", filter.slug()));
  }
  if params.is_empty() {
    "/expenses".to_owned()
  } else {
    format!("/expenses?{}", params.join("&"))
  }
}

// ---------------------------------------------------------------------------
// Browser state shared by the page's components
// ---------------------------------------------------------------------------

/// Defaults for the "Add expense" form; `seq` changes on every open so the
/// bound inputs reset.
#[record]
#[derive(Clone, Debug, Default)]
pub struct CreateDraft {
  seq: usize,
  source_key: String,
  date: String,
}

/// The bill being edited.
#[record]
#[derive(Clone, Debug, Default)]
pub struct ExpenseDraft {
  seq: usize,
  id: i64,
  source_name: String,
  date: String,
  label: String,
  note: String,
  inr: String,
  billed: String,
  invoice_link: String,
  has_file: bool,
  file_name: String,
}

/// The invoice shown in the viewer.
#[record]
#[derive(Clone, Debug, Default)]
pub struct Viewer {
  id: i64,
  title: String,
  date: String,
  is_pdf: bool,
}

/// The source being edited in "Manage sources".
#[record]
#[derive(Clone, Debug, Default)]
pub struct SourceDraft {
  old_key: String,
  name: String,
  count: i64,
}

#[derive(Clone)]
pub struct ExpenseUi {
  toast: Signal<Toast>,
  version: Signal<usize>,
  create_open: Signal<bool>,
  create: Signal<CreateDraft>,
  edit_open: Signal<bool>,
  edit: Signal<ExpenseDraft>,
  e_currency: Signal<String>,
  e_remove_file: Signal<bool>,
  viewer_open: Signal<bool>,
  viewer: Signal<Viewer>,
  /// Id of the bill whose delete button is armed ("Confirm?"), 0 = none.
  confirm: Signal<i64>,
}

// ---------------------------------------------------------------------------
// Procedures (each has its own HTTP endpoint: always re-check admin access)
// ---------------------------------------------------------------------------

type Outcome = std::result::Result<String, String>;

#[procedure]
async fn delete_expense(cx: &Cx, id: i64) -> Result<Outcome> {
  require_admin(cx).await?;
  let state = context::<AppState>(cx);
  Ok(
    expenses::delete_expense(state, id)
      .await
      .map(|()| String::new()),
  )
}

#[procedure]
async fn create_source(cx: &Cx, key: String, name: String, description: String) -> Result<Outcome> {
  require_admin(cx).await?;
  let state = context::<AppState>(cx);
  Ok(
    expenses::create_source(state, &key, &name, &description)
      .await
      .map(|s| s.name),
  )
}

#[procedure]
async fn update_source(
  cx: &Cx,
  old_key: String,
  key: String,
  name: String,
  description: String,
  active: bool,
) -> Result<Outcome> {
  require_admin(cx).await?;
  let state = context::<AppState>(cx);
  Ok(
    expenses::update_source(state, &old_key, &key, &name, &description, active)
      .await
      .map(|s| s.name),
  )
}

#[procedure]
async fn set_source_active(cx: &Cx, key: String, active: bool) -> Result<Outcome> {
  require_admin(cx).await?;
  let state = context::<AppState>(cx);
  Ok(
    expenses::set_source_active(state, &key, active)
      .await
      .map(|s| s.name),
  )
}

#[procedure]
async fn delete_source(cx: &Cx, key: String) -> Result<Outcome> {
  require_admin(cx).await?;
  let state = context::<AppState>(cx);
  Ok(expenses::delete_source(state, &key).await)
}

// ---------------------------------------------------------------------------
// Form posts (multipart: fields + optional invoice file)
// ---------------------------------------------------------------------------

/// Text fields and the optional file of an expense form.
#[derive(Default)]
struct PostedExpense {
  form: ExpenseForm,
  id: String,
  return_to: String,
  remove_file: bool,
  file: Option<InvoiceUpload>,
}

async fn read_expense_form(mut multipart: Multipart) -> Result<PostedExpense> {
  let mut posted = PostedExpense::default();
  while let Some(field) = multipart.next_field().await? {
    let name = field.name().unwrap_or_default().to_owned();
    if name == "file" {
      let file_name = field.file_name().unwrap_or_default().to_owned();
      let mime = field.content_type().unwrap_or_default().to_owned();
      let bytes = field.bytes().await?;
      if !file_name.is_empty() && !bytes.is_empty() {
        posted.file = Some(InvoiceUpload {
          mime,
          name: file_name,
          bytes: bytes.to_vec(),
        });
      }
      continue;
    }
    let value = field.text().await?;
    let form = &mut posted.form;
    match name.as_str() {
      "source_key" => form.source_key = value,
      "date" => form.date = value,
      "label" => form.label = value,
      "note" => form.note = value,
      "inr" => form.inr = value,
      "billed" => form.billed = value,
      "billed_currency" => form.billed_currency = value,
      "invoice_link" => form.invoice_link = value,
      "id" => posted.id = value,
      "return_to" => posted.return_to = value,
      "remove_file" => posted.remove_file = value == "1",
      _ => {}
    }
  }
  Ok(posted)
}

/// Back to the page the form was on (same-site `/expenses…` paths only).
fn back_to(return_to: &str) -> Result<Response> {
  let target = if return_to.starts_with("/expenses") && !return_to.starts_with("//") {
    return_to
  } else {
    "/expenses"
  };
  let mut response = Response::new(Body::empty());
  *response.status_mut() = http::StatusCode::SEE_OTHER;
  response.headers_mut().insert(
    http::header::LOCATION,
    http::HeaderValue::from_str(target).map_err(internal_server_error)?,
  );
  Ok(response)
}

/// `POST /expenses/create`: record a bill (and its invoice file) in one request.
#[route(POST "/expenses/create", with(BodyLimit::max(FORM_BODY_LIMIT)))]
pub async fn create_expense_form(cx: &Cx, multipart: Multipart) -> Result<Response> {
  let user = require_admin(cx).await?;
  let posted = read_expense_form(multipart).await?;
  let state = context::<AppState>(cx);
  match expenses::create_expense(state, &user.id, &posted.form, posted.file).await {
    Ok(row) => {
      let month = Month {
        year: chrono::Datelike::year(&row.date),
        month: chrono::Datelike::month(&row.date),
      };
      let note = if posted.return_to.contains(&month.key())
        || (month == Month::current() && !posted.return_to.contains("month="))
      {
        String::new()
      } else {
        format!("Filed under {}", month.label())
      };
      flash::set(cx, "success", "Expense added", &note);
    }
    Err(message) => flash::set(cx, "error", "Could not add expense", &message),
  }
  back_to(&posted.return_to)
}

/// `POST /expenses/update`: save the edit dialog (fields, link, file).
#[route(POST "/expenses/update", with(BodyLimit::max(FORM_BODY_LIMIT)))]
pub async fn update_expense_form(cx: &Cx, multipart: Multipart) -> Result<Response> {
  require_admin(cx).await?;
  let posted = read_expense_form(multipart).await?;
  let state = context::<AppState>(cx);
  let Ok(id) = posted.id.trim().parse::<i64>() else {
    flash::set(
      cx,
      "error",
      "Could not update expense",
      "Missing expense id",
    );
    return back_to(&posted.return_to);
  };
  let invoice = match (posted.file, posted.remove_file) {
    (Some(file), _) => InvoiceChange::Replace(file),
    (None, true) => InvoiceChange::Remove,
    (None, false) => InvoiceChange::Keep,
  };
  match expenses::update_expense(state, id, &posted.form, invoice).await {
    Ok(_) => flash::set(cx, "success", "Expense updated", ""),
    Err(message) => flash::set(cx, "error", "Could not update expense", &message),
  }
  back_to(&posted.return_to)
}

path_param!(expense_id: i64 else not_found);

/// `GET /expenses/{id}/invoice`: the stored invoice file (admin only).
#[route(GET "/expenses/{expense_id}/invoice")]
pub async fn invoice_file(cx: &Cx) -> Result<Response> {
  require_admin(cx).await?;
  let state = context::<AppState>(cx);
  let row = expenses::find_expense(state, *expense_id(cx)?)
    .await
    .map_err(internal_server_error)?
    .ok_or_not_found()?;
  let (Some(bytes), Some(mime)) = (row.invoice_blob, row.invoice_mime) else {
    return Err(topcoat::router::error::not_found().into());
  };
  let disposition = format!(
    "inline; filename=\"{}\"",
    row.invoice_name.as_deref().unwrap_or("invoice")
  );
  let mut response = Response::new(Body::from(bytes));
  let headers = response.headers_mut();
  if let Ok(content_type) = http::HeaderValue::from_str(&mime) {
    headers.insert(http::header::CONTENT_TYPE, content_type);
  }
  // Stored names are sanitized on upload, but a non-ASCII name still fails
  // header parsing: fall back to a bare file name.
  headers.insert(
    http::header::CONTENT_DISPOSITION,
    http::HeaderValue::from_str(&disposition)
      .unwrap_or_else(|_| http::HeaderValue::from_static("inline; filename=\"invoice\"")),
  );
  // Uploaded bytes are served from our own origin: never let browsers sniff.
  headers.insert(
    http::header::X_CONTENT_TYPE_OPTIONS,
    http::HeaderValue::from_static("nosniff"),
  );
  headers.insert(
    http::header::CACHE_CONTROL,
    http::HeaderValue::from_static("private, no-store"),
  );
  Ok(response)
}

// ---------------------------------------------------------------------------
// Source brand icons
// ---------------------------------------------------------------------------

/// Brand color (`None` = monochrome mark) and Simple-Icons glyph per source key.
fn brand(key: &str) -> Option<(Option<&'static str>, &'static str)> {
  Some(match key {
    "vercel" => (None, "m12 1.608 12 20.784H0Z"),
    "gcp" => (
      Some("#4285F4"),
      "M12.19 2.38a9.344 9.344 0 0 0-9.234 6.893c.053-.02-.055.013 0 0-3.875 2.551-3.922 8.11-.247 10.941l.006-.007-.007.03a6.717 6.717 0 0 0 4.077 1.356h5.173l.03.03h5.192c6.687.053 9.376-8.605 3.835-12.35a9.365 9.365 0 0 0-2.821-4.552l-.043.043.006-.05A9.344 9.344 0 0 0 12.19 2.38zm-.358 4.146c1.244-.04 2.518.368 3.486 1.15a5.186 5.186 0 0 1 1.862 4.078v.518c3.53-.07 3.53 5.262 0 5.193h-5.193l-.008.009v-.04H6.785a2.59 2.59 0 0 1-1.067-.23h.001a2.597 2.597 0 0 1 3.437-3.437l3.013-3.012A6.747 6.747 0 0 0 8.11 8.24c.018-.01.04-.026.054-.023a5.186 5.186 0 0 1 3.67-1.69z",
    ),
    "aws" => (
      Some("#FF9900"),
      "M6.763 10.036c0 .296.032.535.088.71.064.176.144.368.256.576.04.063.056.127.056.183 0 .08-.048.16-.152.24l-.503.335a.383.383 0 0 1-.208.072c-.08 0-.16-.04-.239-.112a2.47 2.47 0 0 1-.287-.375 6.18 6.18 0 0 1-.248-.471c-.622.734-1.405 1.101-2.347 1.101-.67 0-1.205-.191-1.596-.574-.391-.384-.59-.894-.59-1.533 0-.678.239-1.23.726-1.644.487-.415 1.133-.623 1.955-.623.272 0 .551.024.846.064.296.04.6.104.918.176v-.583c0-.607-.127-1.03-.375-1.277-.255-.248-.686-.367-1.3-.367-.28 0-.568.031-.863.103-.295.072-.583.16-.862.272a2.287 2.287 0 0 1-.28.104.488.488 0 0 1-.127.023c-.112 0-.168-.08-.168-.247v-.391c0-.128.016-.224.056-.28a.597.597 0 0 1 .224-.167c.279-.144.614-.264 1.005-.36a4.84 4.84 0 0 1 1.246-.151c.95 0 1.644.216 2.091.647.439.43.662 1.085.662 1.963v2.586zm-3.24 1.214c.263 0 .534-.048.822-.144.287-.096.543-.271.758-.51.128-.152.224-.32.272-.512.047-.191.08-.423.08-.694v-.335a6.66 6.66 0 0 0-.735-.136 6.02 6.02 0 0 0-.75-.048c-.535 0-.926.104-1.19.32-.263.215-.39.518-.39.917 0 .375.095.655.295.846.191.2.47.296.838.296zm6.41.862c-.144 0-.24-.024-.304-.08-.064-.048-.12-.16-.168-.311L7.586 5.55a1.398 1.398 0 0 1-.072-.32c0-.128.064-.2.191-.2h.783c.151 0 .255.025.31.08.065.048.113.16.16.312l1.342 5.284 1.245-5.284c.04-.16.088-.264.151-.312a.549.549 0 0 1 .32-.08h.638c.152 0 .256.025.32.08.063.048.12.16.151.312l1.261 5.348 1.381-5.348c.048-.16.104-.264.16-.312a.52.52 0 0 1 .311-.08h.743c.127 0 .2.065.2.2 0 .04-.009.08-.017.128a1.137 1.137 0 0 1-.056.2l-1.923 6.17c-.048.16-.104.263-.168.311a.51.51 0 0 1-.303.08h-.687c-.151 0-.255-.024-.32-.08-.063-.056-.119-.16-.15-.32l-1.238-5.148-1.23 5.14c-.04.16-.087.264-.15.32-.065.056-.177.08-.32.08zm10.256.215c-.415 0-.83-.048-1.229-.143-.399-.096-.71-.2-.918-.32-.128-.071-.215-.151-.247-.223a.563.563 0 0 1-.048-.224v-.407c0-.167.064-.247.183-.247.048 0 .096.008.144.024.048.016.12.048.2.08.271.12.566.215.878.279.319.064.63.096.95.096.502 0 .894-.088 1.165-.264a.86.86 0 0 0 .415-.758.777.777 0 0 0-.215-.559c-.144-.151-.416-.287-.807-.415l-1.157-.36c-.583-.183-1.014-.454-1.277-.813a1.902 1.902 0 0 1-.4-1.158c0-.335.073-.63.216-.886.144-.255.335-.479.575-.654.24-.184.51-.32.83-.415.32-.096.655-.136 1.006-.136.175 0 .359.008.535.032.183.024.35.056.518.088.16.04.312.08.455.127.144.048.256.096.336.144a.69.69 0 0 1 .24.2.43.43 0 0 1 .071.263v.375c0 .168-.064.256-.184.256a.83.83 0 0 1-.303-.096 3.652 3.652 0 0 0-1.532-.311c-.455 0-.815.071-1.062.223-.248.152-.375.383-.375.71 0 .224.08.416.24.567.159.152.454.304.877.44l1.134.358c.574.184.99.44 1.237.767.247.327.367.702.367 1.117 0 .343-.072.655-.207.926-.144.272-.336.511-.583.703-.248.2-.543.343-.886.447-.36.111-.734.167-1.142.167zM21.698 16.207c-2.626 1.94-6.442 2.969-9.722 2.969-4.598 0-8.74-1.7-11.87-4.526-.247-.223-.024-.527.272-.351 3.384 1.963 7.559 3.153 11.877 3.153 2.914 0 6.114-.607 9.06-1.852.439-.2.814.287.383.607zM22.792 14.961c-.336-.43-2.22-.207-3.074-.103-.255.032-.295-.192-.063-.36 1.5-1.053 3.967-.75 4.254-.399.287.36-.08 2.826-1.485 4.007-.215.184-.423.088-.327-.151.32-.79 1.03-2.57.695-2.994z",
    ),
    "cloudflare" => (
      Some("#F38020"),
      "M16.5088 16.8447c.1475-.5068.0908-.9707-.1553-1.3154-.2246-.3164-.6045-.499-1.0615-.5205l-8.6592-.1123a.1559.1559 0 0 1-.1333-.0713c-.0283-.042-.0351-.0986-.021-.1553.0278-.084.1123-.1484.2036-.1562l8.7359-.1123c1.0351-.0489 2.1601-.8868 2.5537-1.9136l.499-1.3013c.0215-.0561.0293-.1128.0147-.168-.5625-2.5463-2.835-4.4453-5.5499-4.4453-2.5039 0-4.6284 1.6177-5.3876 3.8614-.4927-.3658-1.1187-.5625-1.794-.499-1.2026.119-2.1665 1.083-2.2861 2.2856-.0283.31-.0069.6128.0635.894C1.5683 13.171 0 14.7754 0 16.752c0 .1748.0142.3515.0352.5273.0141.083.0844.1475.1689.1475h15.9814c.0909 0 .1758-.0645.2032-.1553l.12-.4268zm2.7568-5.5634c-.0771 0-.1611 0-.2383.0112-.0566 0-.1054.0415-.127.0976l-.3378 1.1744c-.1475.5068-.0918.9707.1543 1.3164.2256.3164.6055.498 1.0625.5195l1.8437.1133c.0557 0 .1055.0263.1329.0703.0283.043.0351.1074.0214.1562-.0283.084-.1132.1485-.204.1553l-1.921.1123c-1.041.0488-2.1582.8867-2.5527 1.914l-.1406.3585c-.0283.0713.0215.1416.0986.1416h6.5977c.0771 0 .1474-.0489.169-.126.1122-.4082.1757-.837.1757-1.2803 0-2.6025-2.125-4.727-4.7344-4.727",
    ),
    "upstash" => (
      Some("#00D9A3"),
      "M13.8027 0C11.193 0 8.583.9952 6.5918 2.9863c-3.9823 3.9823-3.9823 10.4396 0 14.4219 1.9911 1.9911 5.2198 1.9911 7.211 0 1.991-1.9911 1.991-5.2198 0-7.211L12 12c.9956.9956.9956 2.6098 0 3.6055-.9956.9955-2.6099.9955-3.6055 0-2.9866-2.9868-2.9866-7.8297 0-10.8164 2.9868-2.9868 7.8297-2.9868 10.8164 0l1.8028-1.8028C19.0225.9952 16.4125 0 13.8027 0zM12 12c-.9956-.9956-.9956-2.6098 0-3.6055.9956-.9955 2.6098-.9955 3.6055 0 2.9867 2.9868 2.9867 7.8297 0 10.8164-2.9867 2.9868-7.8297 2.9868-10.8164 0l-1.8028 1.8028c3.9823 3.9822 10.4396 3.9822 14.4219 0 3.9823-3.9824 3.9823-10.4396 0-14.4219-.9956-.9956-2.3006-1.4922-3.6055-1.4922-1.3048 0-2.6099.4966-3.6054 1.4922-1.9912 1.9912-1.9912 5.2198 0 7.211z",
    ),
    "neon" => (
      Some("#00E599"),
      "M24 0V24l-9.365-8.045V24H0V0ZM2.942 21.087h8.751V9.563l9.365 8.204V2.919L2.942 2.914Z",
    ),
    "openrouter" => (
      Some("#94A3B8"),
      "M16.778 1.844v1.919q-.569-.026-1.138-.032-.708-.008-1.415.037c-1.93.126-4.023.728-6.149 2.237-2.911 2.066-2.731 1.95-4.14 2.75-.396.223-1.342.574-2.185.798-.841.225-1.753.333-1.751.333v4.229s.768.108 1.61.333c.842.224 1.789.575 2.185.799 1.41.798 1.228.683 4.14 2.75 2.126 1.509 4.22 2.11 6.148 2.236.88.058 1.716.041 2.555.005v1.918l7.222-4.168-7.222-4.17v2.176c-.86.038-1.611.065-2.278.021-1.364-.09-2.417-.357-3.979-1.465-2.244-1.593-2.866-2.027-3.68-2.508.889-.518 1.449-.906 3.822-2.59 1.56-1.109 2.614-1.377 3.978-1.466.667-.044 1.418-.017 2.278.02v2.176L24 6.014Z",
    ),
    "openai-platform" => (
      None,
      "M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z",
    ),
    "anthropic" => (
      Some("#D97757"),
      "M17.3041 3.541h-3.6718l6.696 16.918H24Zm-10.6082 0L0 20.459h3.7442l1.3693-3.5527h7.0052l1.3693 3.5528h3.7442L10.5363 3.5409Zm-.3712 10.2232 2.2914-5.9456 2.2914 5.9456Z",
    ),
    "planetscale" => (
      None,
      "M0 12C0 5.373 5.373 0 12 0c4.873 0 9.067 2.904 10.947 7.077l-15.87 15.87a11.981 11.981 0 0 1-1.935-1.099L14.99 12H12l-8.485 8.485A11.962 11.962 0 0 1 0 12Zm12.004 12L24 12.004C23.998 18.628 18.628 23.998 12.004 24Z",
    ),
    _ => return None,
  })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TileSize {
  Sm,
  #[default]
  Md,
}

/// Brand glyph on a softly tinted tile; rupee tile for `misc`; receipt otherwise.
#[component]
pub async fn source_icon(
  cx: &Cx,
  source_key: &str,
  #[default] size: TileSize,
) -> Result<impl View> {
  let (tile, glyph) = match size {
    TileSize::Sm => (class!("size-7 rounded-lg"), class!("size-4")),
    TileSize::Md => (class!("size-10 rounded-xl"), class!("size-5")),
  };
  let base = class!("grid shrink-0 place-items-center overflow-hidden border");
  Ok(view! {
    match brand(source_key) {
        Some((Some(color), path)) => {
            <span
                aria-hidden="true"
                class=(class!(base, tile))
                style=(format!(
                    "color: {color}; border-color: {color}33; background-color: {color}1a;",
                ))
            >
                <svg
                    viewBox="0 0 24 24"
                    xmlns="http://www.w3.org/2000/svg"
                    class=(glyph)
                    fill="currentColor"
                >
                    <path d=(path)></path>
                </svg>
            </span>
        }
        Some((None, path)) => {
            <span
                aria-hidden="true"
                class=(class!(base, tile, "border-border bg-muted"))
            >
                <svg
                    viewBox="0 0 24 24"
                    xmlns="http://www.w3.org/2000/svg"
                    class=(glyph)
                    fill="currentColor"
                >
                    <path d=(path)></path>
                </svg>
            </span>
        }
        None => {
            if source_key == "misc" {
                <span
                    aria-hidden="true"
                    class=(class!(
                        base,
                        tile,
                        "border-emerald-500/20 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400",
                    ))
                >
                    icon(
                        data: iconify_icon!("lucide:indian-rupee"),
                        attrs: attributes! { class=(glyph) }
                    )
                </span>
            } else {
                <span
                    aria-hidden="true"
                    class=(class!(base, tile, "border-border bg-muted text-muted-foreground"))
                >
                    icon(
                        data: iconify_icon!("lucide:receipt"),
                        attrs: attributes! { class=(glyph) }
                    )
                </span>
            }
        }
    }
})
}

// ---------------------------------------------------------------------------
// Month view
// ---------------------------------------------------------------------------

/// `2026-10-05` → `05/10/2026`.
fn format_day(date: chrono::NaiveDate) -> String {
  date.format("%d/%m/%Y").to_string()
}

#[component]
pub async fn expenses_section(
  cx: &Cx,
  month: Month,
  filter: Filter,
  toast: &Signal<Toast>,
) -> Result<impl View> {
  let version = signal(cx, || 0usize);
  let _ = version.get();
  let state = context::<AppState>(cx);
  let loaded = tokio::try_join!(
    expenses::list_sources(state),
    expenses::list_month(state, month)
  );

  let ui = ExpenseUi {
    toast: toast.clone(),
    version: version.clone(),
    create_open: signal(cx, || false),
    create: signal(cx, CreateDraft::default),
    edit_open: signal(cx, || false),
    edit: signal(cx, ExpenseDraft::default),
    e_currency: signal(cx, || "USD".to_owned()),
    e_remove_file: signal(cx, || false),
    viewer_open: signal(cx, || false),
    viewer: signal(cx, Viewer::default),
    confirm: signal(cx, || 0i64),
  };
  let manage_open = signal(cx, || false);
  let show_inactive = signal(cx, || false);
  let create_open = ui.create_open.clone();
  let create = ui.create.clone();
  let default_date = month.default_bill_date().to_string();

  let (sources, entries) = match loaded {
    Ok(data) => data,
    Err(e) => {
      eprintln!("expenses load failed: {e}");
      let message = e.to_string();
      return Ok(view! {
        <div class="rounded-2xl border">
            empty(
                icon_data: iconify_icon!("lucide:triangle-alert"),
                title: "Couldn't load expenses",
                description: Some(message.as_str()),
                button(
                    variant: ButtonVariant::Outline,
                    attrs: attributes! { type="button" @click=$(|_e: Event| version.increment()) },
                    "Try again"
                )
            )
        </div>
    }
      .boxed());
    }
  };

  let billed_entries: Vec<_> = entries
    .iter()
    .filter(|e| e.inr_paise != 0)
    .cloned()
    .collect();
  let billed_keys: HashSet<String> = billed_entries
    .iter()
    .map(|e| e.source_key.clone())
    .collect();
  let month_has_bills = !billed_entries.is_empty();

  let (main, inactive): (Vec<SourceMonthTotal>, Vec<SourceMonthTotal>) = match filter {
    Filter::Billed => (
      expenses::totals_by_source(&sources, &billed_entries)
        .into_iter()
        .filter(|t| !t.entries.is_empty())
        .collect(),
      Vec::new(),
    ),
    Filter::All | Filter::Unbilled => {
      let totals = if filter == Filter::All {
        expenses::totals_by_source(&sources, &entries)
      } else {
        let unbilled_sources: Vec<SourceInfo> = sources
          .iter()
          .filter(|s| !billed_keys.contains(&s.source.key))
          .cloned()
          .collect();
        let unbilled_entries: Vec<_> = entries
          .iter()
          .filter(|e| !billed_keys.contains(&e.source_key))
          .cloned()
          .collect();
        expenses::totals_by_source(&unbilled_sources, &unbilled_entries)
      };
      let (mut main, inactive): (Vec<_>, Vec<_>) =
        totals.into_iter().partition(|t| t.source.source.active);
      // Sources with entries first; the rest keep their order (stable sort).
      main.sort_by_key(|t| t.entries.is_empty());
      (main, inactive)
    }
  };
  let shown_sources = main.len() + inactive.len();
  let month_total_inr: i64 = main.iter().chain(&inactive).map(|t| t.total_inr).sum();
  let has_total = month_total_inr > 0;
  let return_to = expenses_url(month, filter);
  let source_count = sources.len();
  let inactive_count = inactive.len();
  let all_billed = format!(
    "All {source_count} {} a bill for {}.",
    if source_count == 1 {
      "source has"
    } else {
      "sources have"
    },
    month.label(),
  );

  Ok(view! {
    <div class="space-y-6">
        <section id="expenses-month" class="group/month rise space-y-4">
            <div class="flex flex-wrap items-center justify-between gap-3">
                <h2
                    class="flex items-center gap-2 text-lg font-semibold tracking-tight"
                >
                    "Expenses"
                    badge(variant: BadgeVariant::Secondary, (shown_sources))
                </h2>
                <div class="flex flex-wrap items-center gap-2">
                    button(
                        variant: ButtonVariant::Outline,
                        attrs: attributes! {
                            type="button"
                            @click=$(|_e: Event| manage_open.set(true))
                        },
                        icon(
                            data: iconify_icon!("lucide:layers"),
                            attrs: attributes! { class="size-4" }
                        )
                        "Manage sources"
                    )
                    button(
                        variant: ButtonVariant::Outline,
                        attrs: attributes! {
                            type="button"
                            @click=$(|_e: Event| {
                                create.set(
                                    CreateDraft {
                                        seq: create.get().seq + 1,
                                        source_key: "".to_owned(),
                                        date: default_date.clone(),
                                    },
                                );
                                create_open.set(true);
                            })
                        },
                        icon(
                            data: iconify_icon!("lucide:plus"),
                            attrs: attributes! { class="size-4" }
                        )
                        "Add expense"
                    )
                </div>
            </div>

            <div class="flex flex-wrap items-center justify-between gap-3">
                <div
                    role="group"
                    aria-label="Filter by billed status"
                    class="flex items-center rounded-full border bg-muted/50 p-0.5 text-xs font-medium"
                >
                    for option in Filter::ALL {
                        month_link(
                            attrs: attributes! {
                                href=(expenses_url(month, option))
                                aria-pressed=(if option == filter {
                                    "true"
                                } else {
                                    "false"
                                })
                                class=(if option == filter {
                                    "rounded-full bg-background px-3 py-1 text-foreground shadow-sm transition-colors"
                                } else {
                                    "rounded-full px-3 py-1 text-muted-foreground transition-colors hover:text-foreground"
                                })
                            },
                            (option.label())
                        )
                    }
                </div>
                <div class="flex items-center gap-1.5">
                    month_switcher(month: month, filter: filter)
                    button(
                        variant: ButtonVariant::Ghost,
                        size: ButtonSize::Icon,
                        attrs: attributes! {
                            type="button"
                            aria-label="Refresh"
                            @click=$(|_e: Event| version.increment())
                        },
                        icon(
                            data: iconify_icon!("lucide:refresh-cw"),
                            attrs: attributes! { class="size-4" }
                        )
                    )
                </div>
            </div>

            // Shown instead of the content below while a month or filter
            // switch is loading (client navigation only, see `month_link`).
            month_skeleton()
            <div class="space-y-4 group-data-[loading]/month:hidden">
                if has_total {
                    <div
                        class="flex items-center gap-3 rounded-2xl border bg-card px-4 py-3 sm:px-5"
                    >
                        <span
                            class="grid size-9 shrink-0 place-items-center rounded-xl bg-primary/10"
                        >
                            icon(
                                data: iconify_icon!("lucide:wallet"),
                                attrs: attributes! { class="size-4.5 text-primary" }
                            )
                        </span>
                        <div class="min-w-0 flex-1">
                            <p class="text-xs text-muted-foreground">"Month total"</p>
                            <p
                                class="truncate text-xl font-bold tabular-nums sm:text-2xl"
                            >
                                (format_inr(month_total_inr))
                            </p>
                        </div>
                    </div>
                }

                if source_count == 0 {
                    <div class="rounded-2xl border">
                        empty(
                            icon_data: iconify_icon!("lucide:receipt-text"),
                            title: "No sources yet",
                            description: Some("Add a source, then record its bills."),
                            button(
                                attrs: attributes! {
                                    type="button"
                                    @click=$(|_e: Event| manage_open.set(true))
                                },
                                icon(
                                    data: iconify_icon!("lucide:plus"),
                                    attrs: attributes! { class="size-4" }
                                )
                                "Add source"
                            )
                        )
                    </div>
                } else if filter == Filter::Billed && !month_has_bills {
                    no_bills(month: month, compact: false, ui: &ui)
                } else {
                    if filter != Filter::Billed && !month_has_bills {
                        no_bills(month: month, compact: true, ui: &ui)
                    }
                    if !main.is_empty() {
                        <div class="grid items-start gap-3 md:grid-cols-2">
                            #[key(total.source.source.key.clone())]
                            for total in &main {
                                source_card(total: total, ui: &ui)
                            }
                        </div>
                    } else if inactive.is_empty() {
                        <div class="rounded-2xl border">
                            empty(
                                icon_data: iconify_icon!("lucide:receipt-text"),
                                title: "Every source is billed",
                                description: Some(all_billed.as_str())
                            )
                        </div>
                    }
                    if !inactive.is_empty() {
                        <div class="rounded-2xl border bg-card/40">
                            <button
                                type="button"
                                class="flex w-full items-center gap-2 rounded-2xl px-4 py-3 text-left text-sm font-medium outline-none focus-visible:ring-3 focus-visible:ring-ring/30"
                                aria-controls="inactive-sources"
                                :aria-expanded=$(if show_inactive.get() {
                                    "true"
                                } else {
                                    "false"
                                })
                                @click=$(|_e: Event| show_inactive.toggle())
                            >
                                icon(
                                    data: iconify_icon!("lucide:archive"),
                                    attrs: attributes! { class="size-4 text-muted-foreground" }
                                )
                                "Inactive sources"
                                badge(variant: BadgeVariant::Secondary, (inactive_count))
                                <span
                                    class="ml-auto text-muted-foreground transition-transform"
                                    :style=$(if show_inactive.get() {
                                        "transform: rotate(180deg)"
                                    } else {
                                        ""
                                    })
                                >
                                    icon(
                                        data: iconify_icon!("lucide:chevron-down"),
                                        attrs: attributes! { class="size-4" }
                                    )
                                </span>
                            </button>
                            <div
                                id="inactive-sources"
                                class="px-3 pb-3"
                                :hidden=$(!show_inactive.get())
                            >
                                <div class="grid items-start gap-3 md:grid-cols-2">
                                    #[key(total.source.source.key.clone())]
                                    for total in &inactive {
                                        source_card(total: total, ui: &ui)
                                    }
                                </div>
                            </div>
                        </div>
                    }
                }
            </div>
        </section>
    </div>

    create_expense_dialog(
        month: month,
        sources: &sources,
        return_to: &return_to,
        ui: &ui
    )
    edit_expense_dialog(return_to: &return_to, ui: &ui)
    invoice_viewer(ui: &ui)
    manage_sources_dialog(
        open: &manage_open,
        sources: &sources,
        toast: toast,
        version: &version
    )
}
  .boxed())
}

/// How many years back the month picker goes.
const PICKER_YEARS: i32 = 10;
const MONTH_NAMES: [(&str, &str); 12] = [
  ("Jan", "January"),
  ("Feb", "February"),
  ("Mar", "March"),
  ("Apr", "April"),
  ("May", "May"),
  ("Jun", "June"),
  ("Jul", "July"),
  ("Aug", "August"),
  ("Sep", "September"),
  ("Oct", "October"),
  ("Nov", "November"),
  ("Dec", "December"),
];

/// A runtime-navigation link to another month or filter of the expenses
/// page. Clicking it marks `#expenses-month` as loading, which swaps the
/// month's content for [`month_skeleton`] and shows the destination's
/// `data-month-label` (if any) in place of the month label. The server's
/// HTML has neither, so committing the new page clears both. Server
/// renders never show the skeleton.
#[component]
async fn month_link(
  cx: &Cx,
  #[default] attrs: Attributes,
  #[default] child: Child<'_>,
) -> Result<impl View> {
  Ok(view! {
    <a
        data-topcoat-link=(prefetch_mode_attr(cx))
        @click=$(|_e: Event| {
            let _js = raw!(
                "(() => { const ev = ${_e}.inner; if (ev.defaultPrevented || ev.button !== 0 || ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return; const a = ev.target.closest('a'); const s = document.getElementById('expenses-month'); if (!a || !s || a.getAttribute('aria-disabled') === 'true') return; s.setAttribute('data-loading', ''); const l = a.getAttribute('data-month-label'); const p = document.getElementById('month-label-pending'); if (l && p) { p.textContent = l; s.setAttribute('data-pending-label', ''); } document.querySelectorAll('[popover]:popover-open').forEach((x) => x.hidePopover()); const clear = () => { s.removeAttribute('data-loading'); s.removeAttribute('data-pending-label'); if (p) p.textContent = ''; }; addEventListener('popstate', clear, { once: true }); })()",
                (),
            );
        })
        (attrs)
    >
        (child)
    </a>
})
}

/// The `data-topcoat-link` value (prefetch mode) a [`link`] would use here.
fn prefetch_mode_attr(cx: &Cx) -> &'static str {
  match prefetch_mode(cx) {
    PrefetchMode::Never => "never",
    PrefetchMode::Intent => "intent",
    PrefetchMode::Viewport => "viewport",
  }
}

/// Placeholder for the month total and source cards while another month
/// (or filter) loads. Hidden unless `#expenses-month` has `data-loading`.
#[component]
async fn month_skeleton(cx: &Cx) -> Result<impl View> {
  Ok(view! {
    <div class="hidden space-y-4 group-data-[loading]/month:block" aria-hidden="true">
        <div
            class="flex items-center gap-3 rounded-2xl border bg-card px-4 py-3 sm:px-5"
        >
            skeleton(attrs: attributes! { class="size-9 shrink-0 rounded-xl" })
            <div class="flex-1 space-y-2">
                skeleton(attrs: attributes! { class="h-3 w-20" })
                skeleton(attrs: attributes! { class="h-6 w-36 sm:h-7" })
            </div>
        </div>
        <div class="grid items-start gap-3 md:grid-cols-2">
            for _ in 0..4 {
                <div
                    class="flex items-center gap-3 rounded-xl border bg-card px-6 py-10 shadow-sm"
                >
                    skeleton(attrs: attributes! { class="size-10 shrink-0 rounded-xl" })
                    <div class="min-w-0 flex-1 space-y-2">
                        skeleton(attrs: attributes! { class="h-4 w-32" })
                        skeleton(attrs: attributes! { class="h-3 w-48 max-w-full" })
                    </div>
                    skeleton(attrs: attributes! { class="h-5 w-20 shrink-0" })
                </div>
            }
        </div>
    </div>
})
}

/// One month in the picker grid.
#[derive(Clone)]
struct PickerCell {
  short: &'static str,
  long: &'static str,
  /// `-MM` plus the filter param, appended to `?month=YYYY`.
  suffix: String,
  /// The month is in the future (disabled) once the picked year exceeds this.
  last_open_year: i32,
  /// The picked year in which this cell is the month being viewed (else 0).
  viewed_year: i32,
  /// This month is the current month in the current year: its canonical
  /// URL has no `month` param, so it gets a second link for that year.
  is_now: bool,
}

/// Previous / next month arrows around the month label, which opens a
/// month-and-year picker.
#[component]
async fn month_switcher(cx: &Cx, month: Month, filter: Filter) -> Result<impl View> {
  let current = Month::current();
  let picker = element_id(cx);
  // The year shown in the picker; reset to the viewed year on every open.
  let pick_year = signal(cx, move || month.year);
  let view_year = month.year;
  let (cur_year, min_year) = (current.year, current.year - PICKER_YEARS);
  let (prev, next) = (month.shift(-1), month.shift(1));
  let filter_param = if filter == Filter::default() {
    String::new()
  } else {
    format!("&filter={}", filter.slug())
  };
  let now_href = expenses_url(current, filter);
  let cells: Vec<PickerCell> = (1..=12u32)
    .map(|m| {
      let (short, long) = MONTH_NAMES[m as usize - 1];
      PickerCell {
        short,
        long,
        suffix: format!("-{m:02}{filter_param}"),
        last_open_year: if m > current.month {
          cur_year - 1
        } else {
          cur_year
        },
        viewed_year: if m == month.month { month.year } else { 0 },
        is_now: m == current.month,
      }
    })
    .collect();
  let cell_class = "grid h-9 place-items-center rounded-md text-sm transition-colors";

  Ok(view! {
    <div class="flex items-center gap-1">
        month_link(
            attrs: attributes! {
                href=(expenses_url(prev, filter))
                data-month-label=(prev.label())
                aria-label="Previous month"
                class=(button_variants(ButtonVariant::Ghost, ButtonSize::Icon))
            },
            icon(
                data: iconify_icon!("lucide:chevron-left"),
                attrs: attributes! { class="size-4" }
            )
        )
        popover(
            popover_trigger(
                target: &picker,
                attrs: attributes! {
                    aria-label="Choose month"
                    class=(class!(
                        button_variants(ButtonVariant::Ghost, ButtonSize::Md),
                        "px-2 font-medium tabular-nums",
                    ))
                    @click=$(|_e: Event| pick_year.set(view_year))
                },
                icon(
                    data: iconify_icon!("lucide:calendar"),
                    attrs: attributes! { class="size-4 text-muted-foreground" }
                )
                <span
                    aria-live="polite"
                    class="min-w-32 text-center text-sm sm:text-base"
                >
                    <span class="group-data-[pending-label]/month:hidden">
                        (month.label())
                    </span>
                    <span
                        id="month-label-pending"
                        class="hidden group-data-[pending-label]/month:inline"
                    ></span>
                </span>
            )
            popover_content(
                id: &picker,
                attrs: attributes! { aria-label="Choose month" },
                <div class="mb-3 flex items-center justify-between">
                    <button
                        type="button"
                        aria-label="Previous year"
                        class=(button_variants(ButtonVariant::Ghost, ButtonSize::Icon))
                        :disabled=$(pick_year.get() <= min_year)
                        @click=$(|_e: Event| pick_year.set(pick_year.get() - 1i32))
                    >
                        icon(
                            data: iconify_icon!("lucide:chevron-left"),
                            attrs: attributes! { class="size-4" }
                        )
                    </button>
                    <span class="text-sm font-semibold tabular-nums">
                        $(pick_year.get())
                    </span>
                    <button
                        type="button"
                        aria-label="Next year"
                        class=(button_variants(ButtonVariant::Ghost, ButtonSize::Icon))
                        :disabled=$(pick_year.get() >= cur_year)
                        @click=$(|_e: Event| pick_year.set(pick_year.get() + 1i32))
                    >
                        icon(
                            data: iconify_icon!("lucide:chevron-right"),
                            attrs: attributes! { class="size-4" }
                        )
                    </button>
                </div>
                <div class="grid grid-cols-3 gap-1.5">
                    for cell in &cells {
                        let PickerCell {
                            short,
                            long,
                            suffix,
                            last_open_year,
                            viewed_year,
                            is_now,
                        } = cell.clone();
                        let now_href = now_href.clone();
                        month_link(
                            attrs: attributes! {
                                :hidden=$(if is_now {
                                    pick_year.get() == cur_year
                                } else {
                                    false
                                })
                                :href=$((
                                    "/expenses?month=",
                                    pick_year.get(),
                                    suffix.clone(),
                                ))
                                :data-month-label=$((long, " ", pick_year.get()))
                                :aria-disabled=$(if pick_year.get() > last_open_year {
                                    "true"
                                } else {
                                    "false"
                                })
                                :tabindex=$(if pick_year.get() > last_open_year {
                                    "-1"
                                } else {
                                    "0"
                                })
                                :class=$(if pick_year.get() > last_open_year {
                                    (
                                        cell_class,
                                        " pointer-events-none text-muted-foreground opacity-50",
                                    )
                                } else if pick_year.get() == viewed_year {
                                    (
                                        cell_class,
                                        " bg-primary font-semibold text-primary-foreground",
                                    )
                                } else {
                                    (
                                        cell_class,
                                        " hover:bg-accent hover:text-accent-foreground",
                                    )
                                })
                            },
                            (short)
                        )
                        if is_now {
                            month_link(
                                attrs: attributes! {
                                    :hidden=$(pick_year.get() != cur_year)
                                    href=(now_href)
                                    :data-month-label=$((long, " ", pick_year.get()))
                                    :class=$(if pick_year.get() == viewed_year {
                                        (
                                            cell_class,
                                            " bg-primary font-semibold text-primary-foreground",
                                        )
                                    } else {
                                        (
                                            cell_class,
                                            " hover:bg-accent hover:text-accent-foreground",
                                        )
                                    })
                                },
                                (short)
                            )
                        }
                    }
                </div>
            )
        )
        if month < current {
            month_link(
                attrs: attributes! {
                    href=(expenses_url(next, filter))
                    data-month-label=(next.label())
                    aria-label="Next month"
                    class=(button_variants(ButtonVariant::Ghost, ButtonSize::Icon))
                },
                icon(
                    data: iconify_icon!("lucide:chevron-right"),
                    attrs: attributes! { class="size-4" }
                )
            )
        } else {
            button(
                variant: ButtonVariant::Ghost,
                size: ButtonSize::Icon,
                attrs: attributes! { type="button" aria-label="Next month" disabled="" },
                icon(
                    data: iconify_icon!("lucide:chevron-right"),
                    attrs: attributes! { class="size-4" }
                )
            )
        }
    </div>
})
}

/// "No bills for <month> yet" prompt (full empty state, or a compact strip).
#[component]
async fn no_bills(cx: &Cx, month: Month, compact: bool, ui: &ExpenseUi) -> Result<impl View> {
  let ExpenseUi {
    create_open,
    create,
    ..
  } = ui.clone();
  let default_date = month.default_bill_date().to_string();
  let title = format!("No bills for {} yet", month.label());
  let add = view! {
    button(
        size: if compact { ButtonSize::Lg } else { ButtonSize::Md },
        attrs: attributes! {
            type="button"
            @click=$(|_e: Event| {
                create.set(
                    CreateDraft {
                        seq: create.get().seq + 1,
                        source_key: "".to_owned(),
                        date: default_date.clone(),
                    },
                );
                create_open.set(true);
            })
        },
        icon(data: iconify_icon!("lucide:plus"), attrs: attributes! { class="size-4" })
        "Add bill"
    )
};
  Ok(view! {
    if compact {
        <div
            class="flex flex-wrap items-center gap-3 rounded-2xl border border-dashed px-4 py-3 sm:px-5"
        >
            <span class="grid size-9 shrink-0 place-items-center rounded-xl bg-muted">
                icon(
                    data: iconify_icon!("lucide:receipt-text"),
                    attrs: attributes! { class="size-4.5 text-muted-foreground" }
                )
            </span>
            <div class="min-w-0 flex-1">
                <p class="text-sm font-medium">(&title)</p>
                <p class="text-xs text-muted-foreground">
                    "Add a bill to start tracking this month."
                </p>
            </div>
            (add)
        </div>
    } else {
        <div class="rounded-2xl border border-dashed">
            empty(
                icon_data: iconify_icon!("lucide:receipt-text"),
                title: &title,
                description: Some(
                    "Please add a bill for this month to start tracking it.",
                ),
                (add)
            )
        </div>
    }
})
}

/// One source's card: totals, labels, and (expanded) its bills with actions.
#[component]
async fn source_card(cx: &Cx, total: &SourceMonthTotal, ui: &ExpenseUi) -> Result<impl View> {
  let ExpenseUi {
    toast,
    version,
    create_open,
    create,
    edit_open,
    edit,
    e_currency,
    e_remove_file,
    viewer_open,
    viewer,
    confirm,
  } = ui.clone();
  let expanded = signal(cx, || false);
  let source = &total.source.source;
  let key = source.key.clone();
  let source_name = source.name.clone();
  let has_entries = !total.entries.is_empty();
  let default_date = Month::current().default_bill_date().to_string();

  Ok(view! {
    card(
        attrs: attributes! { class=(if source.active { "" } else { "opacity-75" }) },
        card_content(
            attrs: attributes! { class="px-4 py-4 sm:px-5" },
            <div class="flex items-center gap-3">
                source_icon(source_key: &source.key)
                <div class="min-w-0 flex-1">
                    <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
                        <h3 class="min-w-0 truncate text-sm font-semibold sm:text-base">
                            (&source.name)
                        </h3>
                        if !source.active {
                            badge(
                                variant: BadgeVariant::Outline,
                                attrs: attributes! { class="shrink-0" },
                                "Inactive"
                            )
                        }
                        for label in &total.labels {
                            badge(
                                variant: BadgeVariant::Secondary,
                                attrs: attributes! { class="max-w-40 shrink-0 truncate" },
                                (label)
                            )
                        }
                    </div>
                    if let Some(description) = &source.description {
                        <p
                            class="line-clamp-2 text-xs break-words text-muted-foreground"
                        >
                            (description)
                        </p>
                    }
                </div>
                if !has_entries {
                    if source.active {
                        button(
                            variant: ButtonVariant::Outline,
                            size: ButtonSize::Sm,
                            attrs: attributes! {
                                type="button"
                                class="shrink-0"
                                @click=$(|_e: Event| {
                                    create.set(
                                        CreateDraft {
                                            seq: create.get().seq + 1,
                                            source_key: key.clone(),
                                            date: default_date.clone(),
                                        },
                                    );
                                    create_open.set(true);
                                })
                            },
                            icon(
                                data: iconify_icon!("lucide:plus"),
                                attrs: attributes! { class="size-4" }
                            )
                            "Add bill"
                        )
                    } else {
                        <span class="shrink-0 text-xs text-muted-foreground">
                            "No bill"
                        </span>
                    }
                } else {
                    <div class="shrink-0 text-right">
                        <p class="text-sm font-bold tabular-nums sm:text-lg">
                            (format_inr(total.total_inr))
                        </p>
                    </div>
                    button(
                        variant: ButtonVariant::Ghost,
                        size: ButtonSize::Icon,
                        attrs: attributes! {
                            type="button"
                            class="[&]:size-8"
                            :aria-label=$(if expanded.get() {
                                "Hide details"
                            } else {
                                "Show details"
                            })
                            :aria-expanded=$(if expanded.get() {
                                "true"
                            } else {
                                "false"
                            })
                            @click=$(|_e: Event| expanded.toggle())
                        },
                        icon(
                            data: iconify_icon!("lucide:ellipsis-vertical"),
                            attrs: attributes! { class="size-4" }
                        )
                    )
                }
            </div>

            if has_entries {
                <ul class="mt-3 divide-y rounded-xl border" :hidden=$(!expanded.get())>
                    #[key(entry.id)]
                    for entry in &total.entries {
                        let id = entry.id;
                        let date_iso = entry.date.to_string();
                        let label = entry.label.clone().unwrap_or_default();
                        let note = entry.note.clone().unwrap_or_default();
                        let inr = expenses::amount_input_value(entry.inr_paise);
                        let billed = entry
                            .billed_cents
                            .map(expenses::amount_input_value)
                            .unwrap_or_default();
                        let currency = BilledCurrency::from_code(&entry.billed_currency)
                            .code()
                            .to_owned();
                        let link_value = entry.invoice_link.clone().unwrap_or_default();
                        let has_file = entry.invoice_blob.is_some();
                        let file_name = entry.invoice_name.clone().unwrap_or_default();
                        let is_pdf = entry.invoice_mime.as_deref()
                            == Some("application/pdf");
                        let day = format_day(entry.date);
                        let name = source_name.clone();
                        <li
                            class="flex items-center gap-2 px-3 py-2.5 text-sm"
                            @mouseleave=$(|_e: Event| if confirm.get() == id {
                                confirm.set(0i64);
                            })
                        >
                            <div class="min-w-0 flex-1">
                                <div class="flex flex-wrap items-center gap-x-2">
                                    <span class="font-mono text-xs text-muted-foreground">
                                        (&day)
                                    </span>
                                    if let Some(label) = &entry.label {
                                        badge(
                                            variant: BadgeVariant::Outline,
                                            attrs: attributes! { class="text-[11px]" },
                                            (label)
                                        )
                                    }
                                </div>
                                <p class="mt-0.5 tabular-nums">
                                    <span class="font-semibold">
                                        (format_inr(entry.inr_paise))
                                    </span>
                                    if let Some(cents) = entry.billed_cents {
                                        <span class="ml-1.5 text-xs text-muted-foreground">
                                            (format_billed(
                                                cents,
                                                BilledCurrency::from_code(&entry.billed_currency),
                                            ))
                                        </span>
                                    }
                                </p>
                                if let Some(note) = &entry.note {
                                    <p
                                        class="mt-0.5 line-clamp-2 text-xs text-muted-foreground"
                                    >
                                        (note)
                                    </p>
                                }
                            </div>
                            <div class="flex shrink-0 items-center gap-0.5">
                                if let Some(link) = &entry.invoice_link {
                                    <a
                                        href=(link)
                                        target="_blank"
                                        rel="noopener noreferrer"
                                        aria-label="Open invoice link"
                                        title="Open invoice link"
                                        class=(class!(
                                            button_variants(ButtonVariant::Ghost, ButtonSize::Icon),
                                            "[&]:size-8",
                                        ))
                                    >
                                        icon(
                                            data: iconify_icon!("lucide:external-link"),
                                            attrs: attributes! { class="size-4" }
                                        )
                                    </a>
                                }
                                if has_file {
                                    button(
                                        variant: ButtonVariant::Ghost,
                                        size: ButtonSize::Icon,
                                        attrs: attributes! {
                                            type="button"
                                            class="[&]:size-8"
                                            title="View invoice"
                                            aria-label=(if file_name.is_empty() {
                                                "View invoice".to_owned()
                                            } else {
                                                format!("View {file_name}")
                                            })
                                            @click=$(|_e: Event| {
                                                viewer.set(
                                                    Viewer {
                                                        id: id,
                                                        title: name.clone(),
                                                        date: date_iso.clone(),
                                                        is_pdf: is_pdf,
                                                    },
                                                );
                                                viewer_open.set(true);
                                            })
                                        },
                                        icon(
                                            data: iconify_icon!("lucide:eye"),
                                            attrs: attributes! { class="size-4" }
                                        )
                                    )
                                }
                                button(
                                    variant: ButtonVariant::Ghost,
                                    size: ButtonSize::Icon,
                                    attrs: attributes! {
                                        type="button"
                                        class="[&]:size-8"
                                        aria-label="Edit expense"
                                        @click=$(|_e: Event| {
                                            edit.set(
                                                ExpenseDraft {
                                                    seq: edit.get().seq + 1,
                                                    id: id,
                                                    source_name: name.clone(),
                                                    date: date_iso.clone(),
                                                    label: label.clone(),
                                                    note: note.clone(),
                                                    inr: inr.clone(),
                                                    billed: billed.clone(),
                                                    invoice_link: link_value.clone(),
                                                    has_file: has_file,
                                                    file_name: file_name.clone(),
                                                },
                                            );
                                            e_currency.set(currency.clone());
                                            e_remove_file.set(false);
                                            edit_open.set(true);
                                        })
                                    },
                                    icon(
                                        data: iconify_icon!("lucide:pencil"),
                                        attrs: attributes! { class="size-4" }
                                    )
                                )
                                button(
                                    variant: ButtonVariant::Ghost,
                                    size: ButtonSize::Icon,
                                    attrs: attributes! {
                                        type="button"
                                        class="[&]:size-8 hover:bg-destructive/10 hover:text-destructive"
                                        aria-label="Delete expense"
                                        :hidden=$(confirm.get() == id)
                                        @click=$(|_e: Event| confirm.set(id))
                                    },
                                    icon(
                                        data: iconify_icon!("lucide:trash-2"),
                                        attrs: attributes! { class="size-4" }
                                    )
                                )
                                button(
                                    variant: ButtonVariant::Destructive,
                                    size: ButtonSize::Sm,
                                    attrs: attributes! {
                                        type="button"
                                        class="[&]:h-7 [&]:px-2 [&]:text-xs"
                                        :hidden=$(confirm.get() != id)
                                        @click=$(async |_e: Event| {
                                            confirm.set(0i64);
                                            let result = delete_expense(id).await;
                                            if result.is_ok() {
                                                toast.set(
                                                    Toast {
                                                        seq: toast.get().seq + 1,
                                                        kind: "success".to_owned(),
                                                        title: "Expense deleted".to_owned(),
                                                        description: "".to_owned(),
                                                    },
                                                );
                                                version.increment();
                                            } else {
                                                toast.set(
                                                    Toast {
                                                        seq: toast.get().seq + 1,
                                                        kind: "error".to_owned(),
                                                        title: "Could not delete expense".to_owned(),
                                                        description: result.unwrap_err(),
                                                    },
                                                );
                                            }
                                        })
                                    },
                                    "Confirm?"
                                )
                            </div>
                        </li>
                    }
                </ul>
            }
        )
    )
})
}

// ---------------------------------------------------------------------------
// Add / edit bill (native multipart forms)
// ---------------------------------------------------------------------------

/// Billed amount with a $ / € toggle (the currency travels in a hidden input).
#[component]
async fn billed_amount_field(
  cx: &Cx,
  id: &str,
  placeholder: &str,
  value: Expr<String>,
  currency: &Signal<String>,
) -> Result<impl View> {
  let currency = currency.clone();
  Ok(view! {
    <div class="space-y-1.5">
        label(
            attrs: attributes! { for=(id) },
            "Billed ("
            $(if currency.get() == "EUR" { "€" } else { "$" })
            ") "
            <span class="font-normal text-muted-foreground">"(optional)"</span>
        )
        <div
            class="flex h-9 w-full min-w-0 items-center rounded-lg border border-border transition-colors focus-within:ring-2 focus-within:ring-ring focus-within:ring-offset-2 focus-within:ring-offset-background has-[input:invalid]:border-destructive"
        >
            <input
                id=(id)
                name="billed"
                inputmode="decimal"
                autocomplete="off"
                pattern=(AMOUNT_PATTERN)
                title="An amount like 20 or 20.50"
                placeholder=(placeholder)
                class="h-full min-w-0 flex-1 bg-transparent px-3 text-sm outline-none placeholder:text-muted-foreground"
                :value=(value)
            >
            <input type="hidden" name="billed_currency" :value=$(currency.get())>
            <div
                class="flex items-center gap-0.5 pr-1"
                role="radiogroup"
                aria-label="Billed currency"
            >
                for code in BilledCurrency::ALL {
                    let code_str = code.code();
                    <button
                        type="button"
                        role="radio"
                        aria-label=(code_str)
                        title=(code_str)
                        :aria-checked=$(if currency.get() == code_str {
                            "true"
                        } else {
                            "false"
                        })
                        :class=$(if currency.get() == code_str {
                            "grid size-6 place-items-center rounded-md bg-foreground/10 text-xs font-medium text-foreground"
                        } else {
                            "grid size-6 place-items-center rounded-md text-xs font-medium text-muted-foreground hover:bg-foreground/5"
                        })
                        @click=$(|_e: Event| currency.set(code_str.to_owned()))
                    >
                        (code.symbol())
                    </button>
                }
            </div>
        </div>
    </div>
})
}

/// Dialog chrome: Escape and backdrop clicks close it.
fn close_on_dismiss(cx: &Cx, id: &'static str, open: &Signal<bool>) -> topcoat::view::Attributes {
  let open = open.clone();
  attributes! {
    id=(id)
    @keydown=$(|e: Event| if e.key == "Escape" {
        open.set(false);
    })
    @click=$(|e: Event| if e.target.id == id {
        open.set(false);
    })
}
}

#[component]
async fn create_expense_dialog(
  cx: &Cx,
  month: Month,
  sources: &[SourceInfo],
  return_to: &str,
  ui: &ExpenseUi,
) -> Result<impl View> {
  let ExpenseUi {
    create_open,
    create,
    ..
  } = ui.clone();
  let currency = signal(cx, || "USD".to_owned());
  let pending = signal(cx, || false);
  let today = expenses::today().to_string();
  // Retired (inactive) sources can't take new bills.
  let active: Vec<&SourceInfo> = sources.iter().filter(|s| s.source.active).collect();
  let mut attrs = close_on_dismiss(cx, "create-expense-dialog", &create_open);
  attrs.insert(cx, "aria-labelledby", "create-expense-title");

  Ok(view! {
    dialog(
        open: $(create_open.get()),
        attrs: attrs,
        dialog_content(
            attrs: attributes! { class="max-h-[90svh] overflow-y-auto" },
            dialog_header(
                dialog_title(
                    attrs: attributes! { id="create-expense-title" },
                    "Add expense"
                )
                dialog_description(
                    "Record a charge. It appears under the month of its charge date — you're viewing "
                    (month.label())
                    "."
                )
            )
            <form
                id="create-expense-form"
                method="post"
                enctype="multipart/form-data"
                action=(href!(create_expense_form))
                class="space-y-4"
                @submit=$(|_e: Event| pending.set(true))
            >
                <input type="hidden" name="return_to" value=(return_to)>
                <div class="grid gap-4 sm:grid-cols-2">
                    <div class="space-y-1.5">
                        label(attrs: attributes! { for="expense-source" }, "Source")
                        select(
                            attrs: attributes! {
                                id="expense-source"
                                name="source_key"
                                required=""
                                :value=$(create.read().source_key.to_owned())
                            },
                            <option value="">"Pick a source"</option>
                            for info in &active {
                                <option value=(&info.source.key)>
                                    source_icon(
                                        source_key: &info.source.key,
                                        size: TileSize::Sm
                                    )
                                    <span>(&info.source.name)</span>
                                </option>
                            }
                        )
                    </div>
                    <div class="space-y-1.5">
                        label(attrs: attributes! { for="expense-date" }, "Charge date")
                        input(
                            attrs: attributes! {
                                id="expense-date"
                                name="date"
                                type="date"
                                required=""
                                max=(&today)
                                :value=$(create.read().date.to_owned())
                            }
                        )
                    </div>
                </div>
                <div class="grid gap-4 sm:grid-cols-3">
                    <div class="space-y-1.5">
                        label(
                            attrs: attributes! { for="expense-inr" },
                            "Final charge (₹)"
                        )
                        input(
                            attrs: attributes! {
                                id="expense-inr"
                                name="inr"
                                inputmode="decimal"
                                required=""
                                autocomplete="off"
                                pattern=(AMOUNT_PATTERN)
                                title="An amount like 1750 or 1,750.50"
                                placeholder="1,750.00"
                                :value=$({
                                    let _s = create.read().seq;
                                    "".to_owned()
                                })
                            }
                        )
                    </div>
                    billed_amount_field(
                        id: "expense-billed",
                        placeholder: "20.00",
                        value: expr!(
                            {
                                let _s = create.read().seq;
                                "".to_owned()
                            }
                        ),
                        currency: &currency
                    )
                    <div class="space-y-1.5">
                        label(
                            attrs: attributes! { for="expense-label" },
                            "Label "
                            <span class="font-normal text-muted-foreground">
                                "(optional)"
                            </span>
                        )
                        input(
                            attrs: attributes! {
                                id="expense-label"
                                name="label"
                                maxlength="120"
                                autocomplete="off"
                                placeholder="Pro plan"
                                :value=$({
                                    let _s = create.read().seq;
                                    "".to_owned()
                                })
                            }
                        )
                    </div>
                </div>
                <div class="space-y-1.5">
                    label(
                        attrs: attributes! { for="expense-note" },
                        "Note "
                        <span class="font-normal text-muted-foreground">
                            "(optional)"
                        </span>
                    )
                    textarea(
                        attrs: attributes! {
                            id="expense-note"
                            name="note"
                            rows="2"
                            maxlength="2000"
                            autocomplete="off"
                            placeholder="Why this charge, who it's for…"
                            :value=$({
                                let _s = create.read().seq;
                                "".to_owned()
                            })
                        }
                    )
                </div>
                <div class="grid gap-4 sm:grid-cols-2">
                    <div class="space-y-1.5">
                        label(
                            attrs: attributes! { for="expense-invoice-link" },
                            "Invoice URL "
                            <span class="font-normal text-muted-foreground">
                                "(optional)"
                            </span>
                        )
                        input(
                            attrs: attributes! {
                                id="expense-invoice-link"
                                name="invoice_link"
                                type="url"
                                inputmode="url"
                                autocomplete="off"
                                spellcheck="false"
                                placeholder="https://…/invoice.pdf"
                                :value=$({
                                    let _s = create.read().seq;
                                    "".to_owned()
                                })
                            }
                        )
                    </div>
                    <div class="space-y-1.5">
                        label(
                            attrs: attributes! { for="expense-invoice-file" },
                            "Invoice file "
                            <span class="font-normal text-muted-foreground">
                                "(image/PDF, ≤4 MiB)"
                            </span>
                        )
                        input(
                            attrs: attributes! {
                                id="expense-invoice-file"
                                name="file"
                                type="file"
                                accept=(INVOICE_ACCEPT)
                                class="pl-1.5"
                            }
                        )
                    </div>
                </div>
            </form>
            dialog_footer(
                button(
                    variant: ButtonVariant::Outline,
                    attrs: attributes! {
                        type="button"
                        @click=$(|_e: Event| create_open.set(false))
                    },
                    "Cancel"
                )
                button(
                    attrs: attributes! {
                        type="submit"
                        form="create-expense-form"
                        :disabled=$(pending.get())
                    },
                    <span class="contents" :hidden=$(!pending.get())>
                        icon(
                            data: iconify_icon!("lucide:loader-circle"),
                            attrs: attributes! { class="size-4 animate-spin" }
                        )
                    </span>
                    <span class="contents" :hidden=$(pending.get())>
                        icon(
                            data: iconify_icon!("lucide:plus"),
                            attrs: attributes! { class="size-4" }
                        )
                    </span>
                    "Add expense"
                )
            )
        )
    )
})
}

#[component]
async fn edit_expense_dialog(cx: &Cx, return_to: &str, ui: &ExpenseUi) -> Result<impl View> {
  let ExpenseUi {
    edit_open,
    edit,
    e_currency,
    e_remove_file,
    ..
  } = ui.clone();
  let pending = signal(cx, || false);
  let today = expenses::today().to_string();
  let mut attrs = close_on_dismiss(cx, "edit-expense-dialog", &edit_open);
  attrs.insert(cx, "aria-labelledby", "edit-expense-title");

  Ok(view! {
    dialog(
        open: $(edit_open.get()),
        attrs: attrs,
        dialog_content(
            attrs: attributes! { class="max-h-[90svh] overflow-y-auto" },
            dialog_header(
                dialog_title(
                    attrs: attributes! { id="edit-expense-title" },
                    "Edit expense"
                )
                dialog_description(
                    $(edit.read().source_name.to_owned())
                    " · "
                    $(edit.read().date.to_owned())
                )
            )
            <form
                id="edit-expense-form"
                method="post"
                enctype="multipart/form-data"
                action=(href!(update_expense_form))
                class="space-y-4"
                @submit=$(|_e: Event| pending.set(true))
            >
                <input type="hidden" name="return_to" value=(return_to)>
                <input type="hidden" name="id" :value=$(edit.get().id)>
                <input
                    type="hidden"
                    name="remove_file"
                    :value=$(if e_remove_file.get() { "1" } else { "" })
                >
                <div class="grid gap-4 sm:grid-cols-2">
                    <div class="space-y-1.5">
                        label(
                            attrs: attributes! { for="edit-expense-date" },
                            "Charge date"
                        )
                        input(
                            attrs: attributes! {
                                id="edit-expense-date"
                                name="date"
                                type="date"
                                required=""
                                max=(&today)
                                :value=$(edit.read().date.to_owned())
                            }
                        )
                    </div>
                    <div class="space-y-1.5">
                        label(
                            attrs: attributes! { for="edit-expense-label" },
                            "Label "
                            <span class="font-normal text-muted-foreground">
                                "(optional)"
                            </span>
                        )
                        input(
                            attrs: attributes! {
                                id="edit-expense-label"
                                name="label"
                                maxlength="120"
                                autocomplete="off"
                                :value=$(edit.read().label.to_owned())
                            }
                        )
                    </div>
                </div>
                <div class="space-y-1.5">
                    label(
                        attrs: attributes! { for="edit-expense-note" },
                        "Note "
                        <span class="font-normal text-muted-foreground">
                            "(optional)"
                        </span>
                    )
                    textarea(
                        attrs: attributes! {
                            id="edit-expense-note"
                            name="note"
                            rows="2"
                            maxlength="2000"
                            autocomplete="off"
                            placeholder="Blank clears it"
                            :value=$(edit.read().note.to_owned())
                        }
                    )
                </div>
                <div class="grid gap-4 sm:grid-cols-2">
                    <div class="space-y-1.5">
                        label(
                            attrs: attributes! { for="edit-expense-inr" },
                            "Final charge (₹)"
                        )
                        input(
                            attrs: attributes! {
                                id="edit-expense-inr"
                                name="inr"
                                inputmode="decimal"
                                required=""
                                autocomplete="off"
                                pattern=(AMOUNT_PATTERN)
                                title="An amount like 1750 or 1,750.50"
                                :value=$(edit.read().inr.to_owned())
                            }
                        )
                    </div>
                    billed_amount_field(
                        id: "edit-expense-billed",
                        placeholder: "Blank clears it",
                        value: expr!(edit.read().billed.to_owned()),
                        currency: &e_currency
                    )
                </div>
                <div class="space-y-1.5">
                    label(
                        attrs: attributes! { for="edit-expense-link" },
                        "Invoice URL "
                        <span class="font-normal text-muted-foreground">
                            "(optional, blank clears it)"
                        </span>
                    )
                    input(
                        attrs: attributes! {
                            id="edit-expense-link"
                            name="invoice_link"
                            type="url"
                            inputmode="url"
                            autocomplete="off"
                            spellcheck="false"
                            :value=$(edit.read().invoice_link.to_owned())
                        }
                    )
                </div>
                <div class="space-y-1.5">
                    label(
                        attrs: attributes! { for="edit-expense-file" },
                        "Invoice file"
                    )
                    <div
                        class="flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-sm"
                        :hidden=$(if edit.get().has_file {
                            e_remove_file.get()
                        } else {
                            true
                        })
                    >
                        <span class="truncate text-muted-foreground">
                            $(if edit.read().file_name.is_empty() {
                                "Attached".to_owned()
                            } else {
                                edit.read().file_name.to_owned()
                            })
                        </span>
                        button(
                            variant: ButtonVariant::Outline,
                            size: ButtonSize::Sm,
                            attrs: attributes! {
                                type="button"
                                @click=$(|_e: Event| e_remove_file.set(true))
                            },
                            "Remove"
                        )
                    </div>
                    <p
                        class="text-xs text-muted-foreground"
                        :hidden=$(!e_remove_file.get())
                    >
                        "The attached file will be removed on save — or pick a replacement below. "
                        <button
                            type="button"
                            class="underline"
                            @click=$(|_e: Event| e_remove_file.set(false))
                        >
                            "Undo"
                        </button>
                    </p>
                    input(
                        attrs: attributes! {
                            id="edit-expense-file"
                            name="file"
                            type="file"
                            accept=(INVOICE_ACCEPT)
                            class="pl-1.5"
                        }
                    )
                </div>
            </form>
            dialog_footer(
                button(
                    variant: ButtonVariant::Outline,
                    attrs: attributes! { type="button" @click=$(|_e: Event| edit_open.set(false)) },
                    "Cancel"
                )
                button(
                    attrs: attributes! {
                        type="submit"
                        form="edit-expense-form"
                        :disabled=$(pending.get())
                    },
                    <span class="contents" :hidden=$(!pending.get())>
                        icon(
                            data: iconify_icon!("lucide:loader-circle"),
                            attrs: attributes! { class="size-4 animate-spin" }
                        )
                    </span>
                    "Save changes"
                )
            )
        )
    )
})
}

/// In-dialog invoice preview: images render directly, PDFs in the browser's
/// built-in viewer. The file is served by [`invoice_file`].
#[component]
async fn invoice_viewer(cx: &Cx, ui: &ExpenseUi) -> Result<impl View> {
  let ExpenseUi {
    viewer_open,
    viewer,
    ..
  } = ui.clone();
  let mut attrs = close_on_dismiss(cx, "invoice-viewer-dialog", &viewer_open);
  attrs.insert(cx, "aria-labelledby", "invoice-viewer-title");
  Ok(view! {
    dialog(
        open: $(viewer_open.get()),
        attrs: attrs,
        dialog_content(
            attrs: attributes! { class="[&]:max-w-3xl" },
            <div class="flex items-start justify-between gap-4">
                dialog_header(
                    attrs: attributes! { class="min-w-0" },
                    dialog_title(
                        attrs: attributes! { id="invoice-viewer-title" class="truncate" },
                        $(viewer.read().title.to_owned())
                    )
                    dialog_description($(viewer.read().date.to_owned()))
                )
                button(
                    variant: ButtonVariant::Ghost,
                    size: ButtonSize::Icon,
                    attrs: attributes! {
                        type="button"
                        aria-label="Close"
                        class="-mt-2 -mr-2 [&]:size-8"
                        @click=$(|_e: Event| viewer_open.set(false))
                    },
                    icon(
                        data: iconify_icon!("lucide:x"),
                        attrs: attributes! { class="size-4" }
                    )
                )
            </div>
            // Only load the file while the viewer is open.
            <iframe
                title="Invoice PDF"
                class="h-[70svh] w-full rounded-xl border"
                :hidden=$(if viewer_open.get() { !viewer.get().is_pdf } else { true })
                :src=$(if viewer_open.get() {
                    if viewer.get().is_pdf {
                        ("/expenses/", viewer.get().id, "/invoice")
                    } else {
                        ("about:blank#", 0i64, "")
                    }
                } else {
                    ("about:blank#", 0i64, "")
                })
            ></iframe>
            <div
                class="grid max-h-[70svh] place-items-center overflow-auto rounded-xl border bg-muted/30 p-2"
                :hidden=$(if viewer_open.get() { viewer.get().is_pdf } else { true })
            >
                <img
                    alt="Invoice"
                    class="max-h-[68svh] w-auto rounded-lg object-contain"
                    :src=$(if viewer_open.get() {
                        if viewer.get().is_pdf {
                            ("about:blank#", 0i64, "")
                        } else {
                            ("/expenses/", viewer.get().id, "/invoice")
                        }
                    } else {
                        ("about:blank#", 0i64, "")
                    })
                >
            </div>
        )
    )
})
}

// ---------------------------------------------------------------------------
// Manage sources
// ---------------------------------------------------------------------------

#[component]
async fn manage_sources_dialog(
  cx: &Cx,
  open: &Signal<bool>,
  sources: &[SourceInfo],
  toast: &Signal<Toast>,
  version: &Signal<usize>,
) -> Result<impl View> {
  let open = open.clone();
  let toast = toast.clone();
  let version = version.clone();
  let search = signal(cx, String::new);
  let query: Expr<String> = expr!({
    let s = search.get();
    raw!(
      "new (${s}.constructor)(${s}.toString().trim().toLowerCase())",
      s.trim().to_lowercase()
    )
  });

  // Add source.
  let add_open = signal(cx, || false);
  let a_key = signal(cx, String::new);
  let a_name = signal(cx, String::new);
  let a_desc = signal(cx, String::new);
  let a_pending = signal(cx, || false);

  // Edit source.
  let edit_open = signal(cx, || false);
  let editing = signal(cx, SourceDraft::default);
  let s_key = signal(cx, String::new);
  let s_name = signal(cx, String::new);
  let s_desc = signal(cx, String::new);
  let s_active = signal(cx, || true);
  let s_pending = signal(cx, || false);

  // Delete source.
  let delete_open = signal(cx, || false);
  let d_key = signal(cx, String::new);
  let d_name = signal(cx, String::new);
  let d_pending = signal(cx, || false);

  let total = sources.len();
  let inactive = sources.iter().filter(|s| !s.source.active).count();
  let summary = format!(
    "{total} {}{}. A source with bills can't be deleted or re-keyed — mark it inactive instead.",
    if total == 1 { "source" } else { "sources" },
    if inactive > 0 {
      format!(" · {inactive} inactive")
    } else {
      String::new()
    },
  );

  let mut attrs = close_on_dismiss(cx, "manage-sources-dialog", &open);
  attrs.insert(cx, "aria-labelledby", "manage-sources-title");
  let mut add_attrs = close_on_dismiss(cx, "add-source-dialog", &add_open);
  add_attrs.insert(cx, "aria-labelledby", "add-source-title");
  let mut edit_attrs = close_on_dismiss(cx, "edit-source-dialog", &edit_open);
  edit_attrs.insert(cx, "aria-labelledby", "edit-source-title");

  Ok(view! {
    dialog(
        open: $(open.get()),
        attrs: attrs,
        dialog_content(
            attrs: attributes! {
                class="h-[min(46rem,90svh)] [&]:max-w-3xl lg:[&]:max-w-5xl xl:[&]:max-w-6xl"
            },
            <div class="flex items-start justify-between gap-4">
                dialog_header(
                    dialog_title(
                        attrs: attributes! { id="manage-sources-title" },
                        "Manage sources"
                    )
                    dialog_description((&summary))
                )
                button(
                    variant: ButtonVariant::Ghost,
                    size: ButtonSize::Icon,
                    attrs: attributes! {
                        type="button"
                        aria-label="Close"
                        class="-mt-2 -mr-2 [&]:size-8"
                        @click=$(|_e: Event| open.set(false))
                    },
                    icon(
                        data: iconify_icon!("lucide:x"),
                        attrs: attributes! { class="size-4" }
                    )
                )
            </div>
            <div class="flex items-center gap-2">
                <div class="relative min-w-0 flex-1">
                    icon(
                        data: iconify_icon!("lucide:search"),
                        attrs: attributes! {
                            class="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground"
                        }
                    )
                    input(
                        attrs: attributes! {
                            class="pl-9"
                            placeholder="Search by name, key or description…"
                            autocomplete="off"
                            aria-label="Search sources"
                            :value=$(search.get())
                            @input=$(|e: Event| search.set(e.target.value))
                        }
                    )
                </div>
                button(
                    variant: ButtonVariant::Outline,
                    attrs: attributes! {
                        type="button"
                        class="shrink-0"
                        @click=$(|_e: Event| {
                            a_key.set("".to_owned());
                            a_name.set("".to_owned());
                            a_desc.set("".to_owned());
                            add_open.set(true);
                        })
                    },
                    icon(
                        data: iconify_icon!("lucide:plus"),
                        attrs: attributes! { class="size-4" }
                    )
                    "Add source"
                )
            </div>
            <div class="-mx-1 min-h-0 flex-1 overflow-y-auto px-1 pb-1">
                if sources.is_empty() {
                    <div
                        class="flex h-full flex-col items-center justify-center gap-1 text-center text-sm text-muted-foreground"
                    >
                        icon(
                            data: iconify_icon!("lucide:search"),
                            attrs: attributes! { class="mb-1 size-6" }
                        )
                        <p class="font-medium text-foreground">"No sources yet"</p>
                        <p>"Add a source to start tracking bills."</p>
                    </div>
                } else {
                    <ul
                        class="filter-list grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4"
                    >
                        #[key(info.source.key.clone())]
                        for info in sources {
                            let haystack = format!(
                                "{} {} {}",
                                info.source.name,
                                info.source.key,
                                info.source.description.as_deref().unwrap_or_default(),
                            ).to_lowercase();
                            <li
                                class=(if info.source.active {
                                    "flex items-start gap-3 rounded-2xl border bg-card p-3.5"
                                } else {
                                    "flex items-start gap-3 rounded-2xl border bg-card p-3.5 opacity-70"
                                })
                                :hidden=$(!haystack.contains(query.trim()))
                            >
                                source_admin_card(
                                    info: info,
                                    toast: &toast,
                                    version: &version,
                                    edit_open: &edit_open,
                                    editing: &editing,
                                    fields: (&s_key, &s_name, &s_desc, &s_active),
                                    delete: (&delete_open, &d_key, &d_name)
                                )
                            </li>
                        }
                    </ul>
                    <div class="filter-empty h-full">
                        <div
                            class="flex h-full flex-col items-center justify-center gap-1 text-center text-sm text-muted-foreground"
                        >
                            icon(
                                data: iconify_icon!("lucide:search"),
                                attrs: attributes! { class="mb-1 size-6" }
                            )
                            <p class="font-medium text-foreground">
                                "No matching sources"
                            </p>
                            <p class="max-w-xs break-words">
                                "Nothing matches “"
                                $(search.get().trim().to_owned())
                                "”."
                            </p>
                        </div>
                    </div>
                }
            </div>
        )
    )

    // ---- Add source ----
    dialog(
        open: $(add_open.get()),
        attrs: add_attrs,
        dialog_content(
            attrs: attributes! { class="max-h-[90svh] overflow-y-auto [&]:max-w-md" },
            dialog_header(
                dialog_title(attrs: attributes! { id="add-source-title" }, "Add source")
                dialog_description("Track a new vendor or cost bucket for expenses.")
            )
            <form
                id="add-source-form"
                class="space-y-4"
                @submit=$(async |e: Event| {
                    e.prevent_default();
                    if !a_pending.get() {
                        a_pending.set(true);
                        let result = create_source(
                            a_key.get(),
                            a_name.get(),
                            a_desc.get(),
                        ).await;
                        a_pending.set(false);
                        if result.is_ok() {
                            add_open.set(false);
                            toast.set(
                                Toast {
                                    seq: toast.get().seq + 1,
                                    kind: "success".to_owned(),
                                    title: "Source added".to_owned(),
                                    description: result.unwrap(),
                                },
                            );
                            version.increment();
                        } else {
                            toast.set(
                                Toast {
                                    seq: toast.get().seq + 1,
                                    kind: "error".to_owned(),
                                    title: "Could not add source".to_owned(),
                                    description: result.unwrap_err(),
                                },
                            );
                        }
                    }
                })
            >
                <div class="space-y-1.5">
                    label(attrs: attributes! { for="new-source-key" }, "Source key")
                    input(
                        attrs: attributes! {
                            id="new-source-key"
                            class="font-mono"
                            maxlength="32"
                            required=""
                            pattern="[a-z0-9_\\-]{1,32}"
                            title="1–32 lowercase letters, digits, - or _"
                            autocomplete="off"
                            spellcheck="false"
                            placeholder="my-vendor"
                            :value=$(a_key.get())
                            @input=$(|e: Event| a_key.set(e.target.value))
                        }
                    )
                    <p class="text-xs text-muted-foreground">
                        "Lowercase letters, digits, - or _. Used to identify the source; the display name is shown in the UI."
                    </p>
                </div>
                <div class="space-y-1.5">
                    label(attrs: attributes! { for="new-source-name" }, "Display name")
                    input(
                        attrs: attributes! {
                            id="new-source-name"
                            maxlength="64"
                            required=""
                            autocomplete="off"
                            placeholder="My Vendor"
                            :value=$(a_name.get())
                            @input=$(|e: Event| a_name.set(e.target.value))
                        }
                    )
                </div>
                <div class="space-y-1.5">
                    label(
                        attrs: attributes! { for="new-source-desc" },
                        "Description "
                        <span class="font-normal text-muted-foreground">
                            "(optional)"
                        </span>
                    )
                    input(
                        attrs: attributes! {
                            id="new-source-desc"
                            maxlength="2000"
                            autocomplete="off"
                            placeholder="What is this for?"
                            :value=$(a_desc.get())
                            @input=$(|e: Event| a_desc.set(e.target.value))
                        }
                    )
                </div>
            </form>
            dialog_footer(
                button(
                    variant: ButtonVariant::Outline,
                    attrs: attributes! { type="button" @click=$(|_e: Event| add_open.set(false)) },
                    "Cancel"
                )
                button(
                    attrs: attributes! {
                        type="submit"
                        form="add-source-form"
                        :disabled=$(a_pending.get())
                    },
                    icon(
                        data: iconify_icon!("lucide:plus"),
                        attrs: attributes! { class="size-4" }
                    )
                    "Add source"
                )
            )
        )
    )

    // ---- Edit source ----
    dialog(
        open: $(edit_open.get()),
        attrs: edit_attrs,
        dialog_content(
            attrs: attributes! { class="max-h-[90svh] overflow-y-auto [&]:max-w-md" },
            dialog_header(
                dialog_title(
                    attrs: attributes! { id="edit-source-title" },
                    "Edit source"
                )
                dialog_description(
                    attrs: attributes! { class="line-clamp-2 break-words" },
                    $(editing.read().name.to_owned())
                )
            )
            <form
                id="edit-source-form"
                class="space-y-4"
                @submit=$(async |e: Event| {
                    e.prevent_default();
                    if !s_pending.get() {
                        s_pending.set(true);
                        let result = update_source(
                            editing.read().old_key.to_owned(),
                            s_key.get(),
                            s_name.get(),
                            s_desc.get(),
                            s_active.get(),
                        ).await;
                        s_pending.set(false);
                        if result.is_ok() {
                            edit_open.set(false);
                            toast.set(
                                Toast {
                                    seq: toast.get().seq + 1,
                                    kind: "success".to_owned(),
                                    title: "Source updated".to_owned(),
                                    description: result.unwrap(),
                                },
                            );
                            version.increment();
                        } else {
                            toast.set(
                                Toast {
                                    seq: toast.get().seq + 1,
                                    kind: "error".to_owned(),
                                    title: "Could not update source".to_owned(),
                                    description: result.unwrap_err(),
                                },
                            );
                        }
                    }
                })
            >
                <div class="space-y-1.5">
                    label(
                        attrs: attributes! { for="edit-source-key" class="gap-1.5" },
                        "Source key"
                        <span class="contents" :hidden=$(editing.get().count == 0i64)>
                            icon(
                                data: iconify_icon!("lucide:lock"),
                                attrs: attributes! { class="size-3 text-muted-foreground" }
                            )
                        </span>
                    )
                    input(
                        attrs: attributes! {
                            id="edit-source-key"
                            class="font-mono"
                            maxlength="32"
                            required=""
                            pattern="[a-z0-9_\\-]{1,32}"
                            title="1–32 lowercase letters, digits, - or _"
                            autocomplete="off"
                            spellcheck="false"
                            :disabled=$(editing.get().count > 0i64)
                            :value=$(s_key.get())
                            @input=$(|e: Event| s_key.set(e.target.value))
                        }
                    )
                    <p
                        class="text-xs text-muted-foreground"
                        :hidden=$(editing.get().count > 0i64)
                    >
                        "No bills yet, so the key can still be changed."
                    </p>
                    <p
                        class="text-xs text-muted-foreground"
                        :hidden=$(editing.get().count == 0i64)
                    >
                        "Locked — "
                        $(editing.get().count)
                        $(if editing.get().count == 1i64 {
                            " bill uses"
                        } else {
                            " bills use"
                        })
                        " this source."
                    </p>
                </div>
                <div class="space-y-1.5">
                    label(attrs: attributes! { for="edit-source-name" }, "Display name")
                    input(
                        attrs: attributes! {
                            id="edit-source-name"
                            maxlength="64"
                            required=""
                            autocomplete="off"
                            :value=$(s_name.get())
                            @input=$(|e: Event| s_name.set(e.target.value))
                        }
                    )
                </div>
                <div class="space-y-1.5">
                    label(
                        attrs: attributes! { for="edit-source-desc" },
                        "Description "
                        <span class="font-normal text-muted-foreground">
                            "(optional)"
                        </span>
                    )
                    textarea(
                        attrs: attributes! {
                            id="edit-source-desc"
                            rows="3"
                            maxlength="2000"
                            autocomplete="off"
                            placeholder="What is this for?"
                            :value=$(s_desc.get())
                            @input=$(|e: Event| s_desc.set(e.target.value))
                        }
                    )
                </div>
                <label
                    class="flex cursor-pointer items-center justify-between gap-4 rounded-2xl border px-3.5 py-3"
                >
                    <span class="min-w-0">
                        <span class="block text-sm font-medium">"Active"</span>
                        <span class="block text-xs text-muted-foreground">
                            "Inactive sources are tucked away in All and Unbilled, and can't take new bills."
                        </span>
                    </span>
                    switch(
                        attrs: attributes! {
                            :checked=$(s_active.get())
                            @change=$(|e: Event| s_active.set(e.target.checked))
                        }
                    )
                </label>
            </form>
            dialog_footer(
                button(
                    variant: ButtonVariant::Outline,
                    attrs: attributes! { type="button" @click=$(|_e: Event| edit_open.set(false)) },
                    "Cancel"
                )
                button(
                    attrs: attributes! {
                        type="submit"
                        form="edit-source-form"
                        :disabled=$(s_pending.get())
                    },
                    icon(
                        data: iconify_icon!("lucide:check"),
                        attrs: attributes! { class="size-4" }
                    )
                    "Save changes"
                )
            )
        )
    )

    // ---- Delete source ----
    dialog(
        open: $(delete_open.get()),
        attrs: attributes! {
            id="delete-source-dialog"
            role="alertdialog"
            aria-labelledby="delete-source-title"
            @keydown=$(|e: Event| if e.key == "Escape" {
                if !d_pending.get() {
                    delete_open.set(false);
                }
            })
        },
        dialog_content(
            dialog_header(
                dialog_title(
                    attrs: attributes! { id="delete-source-title" },
                    "Delete this source?"
                )
                dialog_description(
                    <span class="font-medium break-words text-foreground">
                        $(d_name.get())
                    </span>
                    " will be removed for good and its key "
                    <span class="font-mono text-foreground">$(d_key.get())</span>
                    " becomes free to reuse. This can't be undone."
                )
            )
            dialog_footer(
                button(
                    variant: ButtonVariant::Outline,
                    attrs: attributes! {
                        type="button"
                        :disabled=$(d_pending.get())
                        @click=$(|_e: Event| delete_open.set(false))
                    },
                    "Cancel"
                )
                button(
                    variant: ButtonVariant::Destructive,
                    attrs: attributes! {
                        type="button"
                        :disabled=$(d_pending.get())
                        @click=$(async |_e: Event| {
                            d_pending.set(true);
                            let result = delete_source(d_key.get()).await;
                            d_pending.set(false);
                            if result.is_ok() {
                                delete_open.set(false);
                                toast.set(
                                    Toast {
                                        seq: toast.get().seq + 1,
                                        kind: "success".to_owned(),
                                        title: "Source deleted".to_owned(),
                                        description: result.unwrap(),
                                    },
                                );
                                version.increment();
                            } else {
                                toast.set(
                                    Toast {
                                        seq: toast.get().seq + 1,
                                        kind: "error".to_owned(),
                                        title: "Could not delete source".to_owned(),
                                        description: result.unwrap_err(),
                                    },
                                );
                            }
                        })
                    },
                    "Delete"
                )
            )
        )
    )
})
}

/// One source tile in "Manage sources", with its actions menu.
#[component]
async fn source_admin_card(
  cx: &Cx,
  info: &SourceInfo,
  toast: &Signal<Toast>,
  version: &Signal<usize>,
  edit_open: &Signal<bool>,
  editing: &Signal<SourceDraft>,
  fields: (
    &Signal<String>,
    &Signal<String>,
    &Signal<String>,
    &Signal<bool>,
  ),
  delete: (&Signal<bool>, &Signal<String>, &Signal<String>),
) -> Result<impl View> {
  let (toast, version, edit_open, editing) = (
    toast.clone(),
    version.clone(),
    edit_open.clone(),
    editing.clone(),
  );
  let (s_key, s_name, s_desc, s_active) = (
    fields.0.clone(),
    fields.1.clone(),
    fields.2.clone(),
    fields.3.clone(),
  );
  let (delete_open, d_key, d_name) = (delete.0.clone(), delete.1.clone(), delete.2.clone());
  let source = &info.source;
  let key = source.key.clone();
  let name = source.name.clone();
  let description = source.description.clone().unwrap_or_default();
  let active = source.active;
  let count = info.expense_count;
  let in_use = count > 0;
  let menu = element_id(cx);

  Ok(view! {
    source_icon(source_key: &source.key)
    <div class="min-w-0 flex-1">
        <div class="flex items-center gap-1.5">
            <p class="min-w-0 truncate text-sm font-semibold">(&source.name)</p>
            if !source.active {
                badge(
                    variant: BadgeVariant::Outline,
                    attrs: attributes! { class="shrink-0" },
                    "Inactive"
                )
            }
        </div>
        <p class="truncate font-mono text-[11px] text-muted-foreground">
            (&source.key)
        </p>
        <p class="mt-1.5 line-clamp-2 text-xs break-words text-muted-foreground">
            (source
                .description
                .as_deref()
                .filter(|d| !d.is_empty())
                .unwrap_or("No description"))
        </p>
        <p class="mt-2 text-[11px] text-muted-foreground tabular-nums">
            (if in_use {
                format!("{count} {}", if count == 1 { "bill" } else { "bills" })
            } else {
                "No bills".to_owned()
            })
        </p>
    </div>
    dropdown_menu(
        dropdown_menu_trigger(
            target: &menu,
            attrs: attributes! {
                aria-label=(format!("Actions for {}", source.name))
                class=(class!(
                    button_variants(ButtonVariant::Ghost, ButtonSize::Icon),
                    "-mt-1 -mr-1.5 [&]:size-8",
                ))
            },
            icon(
                data: iconify_icon!("lucide:ellipsis-vertical"),
                attrs: attributes! { class="size-4" }
            )
        )
        dropdown_menu_content(
            id: &menu,
            align: FloatingAlign::End,
            attrs: attributes! { class="w-52" },
            dropdown_menu_item(
                close: Some(menu.as_str()),
                attrs: attributes! {
                    @click=$(|_e: Event| {
                        editing.set(
                            SourceDraft {
                                old_key: key.clone(),
                                name: name.clone(),
                                count: count,
                            },
                        );
                        s_key.set(key.clone());
                        s_name.set(name.clone());
                        s_desc.set(description.clone());
                        s_active.set(active);
                        edit_open.set(true);
                    })
                },
                icon(data: iconify_icon!("lucide:pencil"))
                "Edit"
            )
            dropdown_menu_item(
                close: Some(menu.as_str()),
                attrs: attributes! {
                    @click=$(async |_e: Event| {
                        let result = set_source_active(key.clone(), !active).await;
                        if result.is_ok() {
                            let name = result.unwrap();
                            toast.set(
                                Toast {
                                    seq: toast.get().seq + 1,
                                    kind: "success".to_owned(),
                                    title: if active {
                                        "Source marked inactive".to_owned()
                                    } else {
                                        "Source marked active".to_owned()
                                    },
                                    description: name,
                                },
                            );
                            version.increment();
                        } else {
                            toast.set(
                                Toast {
                                    seq: toast.get().seq + 1,
                                    kind: "error".to_owned(),
                                    title: "Could not update source".to_owned(),
                                    description: result.unwrap_err(),
                                },
                            );
                        }
                    })
                },
                if active {
                    icon(data: iconify_icon!("lucide:eye-off"))
                    "Mark inactive"
                } else {
                    icon(data: iconify_icon!("lucide:eye"))
                    "Mark active"
                }
            )
            dropdown_menu_separator()
            dropdown_menu_item(
                close: Some(menu.as_str()),
                attrs: attributes! {
                    class="text-destructive"
                    disabled=(in_use)
                    @click=$(|_e: Event| {
                        d_key.set(key.clone());
                        d_name.set(name.clone());
                        delete_open.set(true);
                    })
                },
                icon(data: iconify_icon!("lucide:trash-2"))
                "Delete"
                if in_use {
                    <span class="ml-auto text-xs text-muted-foreground">
                        "has bills"
                    </span>
                }
            )
        )
    )
})
}
