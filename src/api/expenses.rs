//! Expense tracking server functions (admin only): sources (vendors), monthly
//! bills, invoices.
//!
//! Money is integer minor units (paise / cents); dates are `YYYY-MM-DD`.
//! Invoices are either an external link or raw bytes stored in Postgres
//! (images re-encoded to webp on upload, PDFs stored as-is). Bills are saved
//! with one multipart call ([`save_expense`]) so the invoice file travels with
//! the form. Invoice bytes are downloaded from a plain axum route,
//! `GET /api/expenses/{id}/invoice` ([`crate::server::invoice`]).

use leptos::prelude::*;
use leptos::server_fn::codec::{MultipartData, MultipartFormData};
use serde::{Deserialize, Serialize};

#[cfg(feature = "hydrate")]
use crate::api::error::ApiError;
use crate::api::error::ApiResult;
use crate::utils::expenses::BilledCurrency;

/// Raw invoice uploads are capped. 4 MiB keeps us under Vercel's ~4.5 MB
/// function payload ceiling with multipart overhead to spare.
pub const INVOICE_MAX_BYTES: usize = 4 * 1024 * 1024;

/// An expense source (seeded vendors + custom ones).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpenseSourceDto {
  /// Lowercase source id, e.g. `vercel`.
  pub key: String,
  /// Display name, e.g. `Vercel`.
  pub name: String,
  pub description: Option<String>,
  /// Inactive sources are retired vendors: kept (they may have bills) but
  /// hidden away in the UI.
  pub active: bool,
  /// How many expenses reference this source. While it is non-zero the
  /// source can neither be deleted nor have its key changed.
  pub expense_count: i64,
}

/// One charged cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpenseDto {
  pub id: i64,
  pub source_key: String,
  /// Charge date (`YYYY-MM-DD`).
  pub date: String,
  /// Optional pill label.
  pub label: Option<String>,
  /// Optional short explanatory note.
  pub note: Option<String>,
  /// Optional vendor-billed amount, in cents of `billed_currency`.
  pub billed_cents: Option<i64>,
  pub billed_currency: BilledCurrency,
  /// Final charged INR amount, in paise.
  pub inr_paise: i64,
  pub invoice_link: Option<String>,
  /// Whether an invoice file is stored (download it from the invoice route).
  pub has_invoice: bool,
  pub invoice_name: Option<String>,
  /// MIME type of the stored invoice (`image/webp` or `application/pdf`).
  pub invoice_mime: Option<String>,
}

impl ExpenseDto {
  /// Same-origin URL of the stored invoice file.
  pub fn invoice_url(&self) -> String {
    format!("/api/expenses/{}/invoice", self.id)
  }
}

/// What to do with the stored invoice file when saving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InvoiceAction {
  /// Keep whatever is stored (create: none).
  #[default]
  Keep,
  /// Drop the stored file.
  Remove,
  /// Store the multipart `file` field.
  Replace,
}

/// Form fields of the create / edit bill dialogs (raw text, validated on the
/// server). The JSON goes in the multipart `form` field.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpenseForm {
  /// `None` creates a bill.
  pub id: Option<i64>,
  pub source_key: String,
  pub date: String,
  pub label: String,
  pub note: String,
  pub inr: String,
  pub billed: String,
  pub billed_currency: BilledCurrency,
  pub invoice_link: String,
  pub invoice: InvoiceAction,
}

/// Every source, alphabetical by name.
#[server(endpoint = "expenses/sources")]
pub async fn list_sources() -> ApiResult<Vec<ExpenseSourceDto>> {
  imp::list_sources().await
}

/// Register a custom source.
#[server(endpoint = "expenses/sources/create")]
pub async fn create_source(
  key: String,
  name: String,
  description: String,
) -> ApiResult<ExpenseSourceDto> {
  imp::create_source(key, name, description).await
}

/// Edit a source. The key can only change while no bill references it.
#[server(endpoint = "expenses/sources/update")]
pub async fn update_source(
  old_key: String,
  key: String,
  name: String,
  description: String,
  active: bool,
) -> ApiResult<ExpenseSourceDto> {
  imp::update_source(old_key, key, name, description, active).await
}

/// Flip a source's active flag.
#[server(endpoint = "expenses/sources/set-active")]
pub async fn set_source_active(key: String, active: bool) -> ApiResult<ExpenseSourceDto> {
  imp::set_source_active(key, active).await
}

/// Delete a source without bills.
#[server(endpoint = "expenses/sources/delete")]
pub async fn delete_source(key: String) -> ApiResult<()> {
  imp::delete_source(key).await
}

/// A month's bills (`YYYY-MM`), newest first.
#[server(endpoint = "expenses/list")]
pub async fn list_expenses(month: String) -> ApiResult<Vec<ExpenseDto>> {
  imp::list_expenses(month).await
}

/// Create or edit a bill. Multipart: `form` ([`ExpenseForm`] as JSON) plus an
/// optional `file` (PNG/JPEG/WebP image or PDF, max 4 MiB).
#[server(input = MultipartFormData, endpoint = "expenses/save")]
pub async fn save_expense(data: MultipartData) -> ApiResult<ExpenseDto> {
  imp::save_expense(data).await
}

/// Delete a bill (its invoice file goes with it).
#[server(endpoint = "expenses/delete")]
pub async fn delete_expense(id: i64) -> ApiResult<()> {
  imp::delete_expense(id).await
}

/// Build the multipart body for [`save_expense`] in the browser.
#[cfg(feature = "hydrate")]
pub fn expense_form_data(
  form: &ExpenseForm,
  file: Option<&web_sys::File>,
) -> Result<web_sys::FormData, ApiError> {
  let data =
    web_sys::FormData::new().map_err(|_| ApiError::invalid("Could not build the upload"))?;
  let json = serde_json::to_string(form).map_err(|e| ApiError::invalid(e.to_string()))?;
  data
    .append_with_str("form", &json)
    .map_err(|_| ApiError::invalid("Could not build the upload"))?;
  if let Some(file) = file {
    data
      .append_with_blob_and_filename("file", file, &file.name())
      .map_err(|_| ApiError::invalid("Could not attach the file"))?;
  }
  Ok(data)
}

#[cfg(feature = "ssr")]
mod imp {
  use std::collections::HashMap;

  use leptos::server_fn::codec::MultipartData;
  use sea_orm::sea_query::Expr;
  use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, DbErr, DerivePartialModel, EntityTrait,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Set, Unchanged,
  };

  use super::{ExpenseDto, ExpenseForm, ExpenseSourceDto, INVOICE_MAX_BYTES, InvoiceAction};
  use crate::api::auth::require_admin;
  use crate::api::error::{ApiError, ApiResult};
  use crate::server::entities::{expense, expense_source};
  use crate::server::state::{AppState, app_state};
  use crate::utils::expenses::{
    BilledCurrency, Month, normalize_source_key, parse_amount, parse_date, today,
  };

  const LABEL_MAX_LEN: usize = 120;
  const NOTE_MAX_LEN: usize = 2000;
  const NAME_MAX_LEN: usize = 64;
  const DESC_MAX_LEN: usize = 2000;
  /// Uploaded images are downscaled to this bounding box before webp encoding.
  const INVOICE_IMAGE_MAX_DIM: u32 = 2048;
  /// Header-only decode guard: inputs claiming more pixels than this are
  /// rejected before full decode (decompression-bomb protection).
  const INVOICE_IMAGE_MAX_PIXELS: u64 = 100_000_000;
  const IMAGE_MIMES: &[&str] = &["image/png", "image/jpeg", "image/webp"];
  const KEY_LOCKED: &str = "This source has bills; its key can no longer be changed";
  const HAS_BILLS: &str = "This source still has bills and cannot be deleted";
  const EXPENSE_GONE: &str = "Expense not found (it may have been deleted)";

  fn is_unique_violation(e: &DbErr) -> bool {
    matches!(
      e.sql_err(),
      Some(sea_orm::SqlErr::UniqueConstraintViolation(_))
    )
  }

  /// FK-violation detection. SeaORM maps Postgres `23503`, but our
  /// `ON DELETE RESTRICT` fires as `23001` (restrict_violation), which SeaORM
  /// doesn't classify; hence the message fallback.
  fn is_fk_violation(e: &DbErr) -> bool {
    matches!(
      e.sql_err(),
      Some(sea_orm::SqlErr::ForeignKeyConstraintViolation(_))
    ) || e.to_string().contains("violates RESTRICT")
  }

  fn normalize_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty() {
      return Err(ApiError::invalid("Give the source a name"));
    }
    if name.chars().count() > NAME_MAX_LEN {
      return Err(ApiError::invalid(format!(
        "Name must be at most {NAME_MAX_LEN} characters"
      )));
    }
    Ok(name.to_owned())
  }

  fn normalize_optional(raw: &str, max: usize, what: &str) -> Result<Option<String>, ApiError> {
    let value = raw.trim();
    if value.is_empty() {
      return Ok(None);
    }
    if value.chars().count() > max {
      return Err(ApiError::invalid(format!(
        "{what} must be at most {max} characters"
      )));
    }
    Ok(Some(value.to_owned()))
  }

  fn normalize_invoice_link(raw: &str) -> Result<Option<String>, ApiError> {
    let link = raw.trim();
    if link.is_empty() {
      return Ok(None);
    }
    let parsed =
      url::Url::parse(link).map_err(|_| ApiError::invalid("Invoice link must be a valid URL"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
      return Err(ApiError::invalid(
        "Invoice link must start with http:// or https://",
      ));
    }
    Ok(Some(parsed.to_string()))
  }

  /* ---------------- sources ---------------- */

  fn source_dto(m: expense_source::Model, expense_count: i64) -> ExpenseSourceDto {
    ExpenseSourceDto {
      key: m.key,
      name: m.name,
      description: m.description,
      active: m.active,
      expense_count,
    }
  }

  async fn expense_counts(state: &AppState) -> Result<HashMap<String, i64>, DbErr> {
    Ok(
      expense::Entity::find()
        .select_only()
        .column(expense::Column::SourceKey)
        .column_as(expense::Column::Id.count(), "count")
        .group_by(expense::Column::SourceKey)
        .into_tuple::<(String, i64)>()
        .all(&state.db)
        .await?
        .into_iter()
        .collect(),
    )
  }

  async fn source_expense_count(state: &AppState, key: &str) -> Result<i64, DbErr> {
    let count = expense::Entity::find()
      .filter(expense::Column::SourceKey.eq(key))
      .count(&state.db)
      .await?;
    Ok(count as i64)
  }

  async fn find_source(state: &AppState, key: &str) -> ApiResult<expense_source::Model> {
    expense_source::Entity::find_by_id(key.trim())
      .one(&state.db)
      .await?
      .ok_or_else(|| ApiError::invalid("Source not found"))
  }

  pub async fn list_sources() -> ApiResult<Vec<ExpenseSourceDto>> {
    require_admin().await?;
    let state = app_state();
    let (rows, counts) = tokio::try_join!(
      expense_source::Entity::find()
        .order_by_asc(expense_source::Column::Name)
        .all(&state.db),
      expense_counts(&state),
    )?;
    Ok(
      rows
        .into_iter()
        .map(|row| {
          let count = counts.get(&row.key).copied().unwrap_or(0);
          source_dto(row, count)
        })
        .collect(),
    )
  }

  pub async fn create_source(
    key: String,
    name: String,
    description: String,
  ) -> ApiResult<ExpenseSourceDto> {
    require_admin().await?;
    let state = app_state();
    let key = normalize_source_key(&key).map_err(ApiError::Invalid)?;
    let name = normalize_name(&name)?;
    let description = normalize_optional(&description, DESC_MAX_LEN, "Description")?;
    let now = chrono::Utc::now().fixed_offset();
    let model = expense_source::ActiveModel {
      key: Set(key.clone()),
      name: Set(name),
      description: Set(description),
      active: Set(true),
      created_at: Set(now),
      updated_at: Set(now),
    };
    match model.insert(&state.db).await {
      Ok(row) => Ok(source_dto(row, 0)),
      Err(e) if is_unique_violation(&e) => {
        Err(ApiError::invalid(format!("Source '{key}' already exists")))
      }
      Err(e) => Err(e.into()),
    }
  }

  pub async fn update_source(
    old_key: String,
    key: String,
    name: String,
    description: String,
    active: bool,
  ) -> ApiResult<ExpenseSourceDto> {
    require_admin().await?;
    let state = app_state();
    let row = find_source(&state, &old_key).await?;
    // Validate everything up front so a bad field never leaves a
    // half-applied update behind.
    let name = normalize_name(&name)?;
    let description = normalize_optional(&description, DESC_MAX_LEN, "Description")?;
    let new_key = normalize_source_key(&key).map_err(ApiError::Invalid)?;

    let mut current_key = row.key.clone();
    if new_key != row.key {
      // Renaming the key is only safe while nothing references it.
      if source_expense_count(&state, &row.key).await? > 0 {
        return Err(ApiError::invalid(KEY_LOCKED));
      }
      // `key` is the primary key, so rename it with a plain UPDATE. The FK
      // from `expenses` has no ON UPDATE action, so a bill inserted in the
      // meantime fails the statement with a FK violation.
      match expense_source::Entity::update_many()
        .col_expr(expense_source::Column::Key, Expr::value(new_key.clone()))
        .filter(expense_source::Column::Key.eq(row.key.as_str()))
        .exec(&state.db)
        .await
      {
        Ok(_) => current_key = new_key,
        Err(e) if is_unique_violation(&e) => {
          return Err(ApiError::invalid(format!(
            "Source '{new_key}' already exists"
          )));
        }
        Err(e) if is_fk_violation(&e) => return Err(ApiError::invalid(KEY_LOCKED)),
        Err(e) => return Err(e.into()),
      }
    }

    let row = find_source(&state, &current_key).await?;
    let mut model: expense_source::ActiveModel = row.into();
    model.name = Set(name);
    model.description = Set(description);
    model.active = Set(active);
    model.updated_at = Set(chrono::Utc::now().fixed_offset());
    let saved = model.update(&state.db).await?;
    let count = source_expense_count(&state, &saved.key).await?;
    Ok(source_dto(saved, count))
  }

  pub async fn set_source_active(key: String, active: bool) -> ApiResult<ExpenseSourceDto> {
    require_admin().await?;
    let state = app_state();
    let row = find_source(&state, &key).await?;
    let mut model: expense_source::ActiveModel = row.into();
    model.active = Set(active);
    model.updated_at = Set(chrono::Utc::now().fixed_offset());
    let saved = model.update(&state.db).await?;
    let count = source_expense_count(&state, &saved.key).await?;
    Ok(source_dto(saved, count))
  }

  pub async fn delete_source(key: String) -> ApiResult<()> {
    require_admin().await?;
    let state = app_state();
    let row = find_source(&state, &key).await?;
    // Checked up front so the common case never depends on driver error
    // codes; the delete keeps the FK fallback for the (tiny) race window.
    if source_expense_count(&state, &row.key).await? > 0 {
      return Err(ApiError::invalid(HAS_BILLS));
    }
    match expense_source::Entity::delete_by_id(&row.key)
      .exec(&state.db)
      .await
    {
      Ok(_) => Ok(()),
      Err(e) if is_fk_violation(&e) => Err(ApiError::invalid(HAS_BILLS)),
      Err(e) => Err(e.into()),
    }
  }

  /* ---------------- expenses ---------------- */

  /// An expense row without its invoice bytes: the list and the save
  /// response only need to know whether a file is stored, so they never pull
  /// `invoiceBlob` (de-TOASTed and sent over the wire) out of Postgres.
  #[derive(Debug, DerivePartialModel)]
  #[sea_orm(entity = "expense::Entity")]
  struct ExpenseRow {
    id: i64,
    source_key: String,
    date: chrono::NaiveDate,
    label: Option<String>,
    note: Option<String>,
    billed_cents: Option<i64>,
    billed_currency: String,
    inr_paise: i64,
    invoice_link: Option<String>,
    invoice_mime: Option<String>,
    invoice_name: Option<String>,
    #[sea_orm(from_expr = "expense::Column::InvoiceBlob.is_not_null()")]
    has_invoice: bool,
  }

  async fn find_expense(db: &DatabaseConnection, id: i64) -> Result<Option<ExpenseRow>, DbErr> {
    expense::Entity::find_by_id(id)
      .into_partial_model::<ExpenseRow>()
      .one(db)
      .await
  }

  fn expense_dto(row: ExpenseRow) -> ExpenseDto {
    ExpenseDto {
      id: row.id,
      source_key: row.source_key,
      date: row.date.format("%Y-%m-%d").to_string(),
      label: row.label,
      note: row.note,
      billed_cents: row.billed_cents,
      billed_currency: BilledCurrency::from_code(&row.billed_currency),
      inr_paise: row.inr_paise,
      invoice_link: row.invoice_link,
      has_invoice: row.has_invoice,
      invoice_name: row.invoice_name,
      invoice_mime: row.invoice_mime,
    }
  }

  pub async fn list_expenses(month: String) -> ApiResult<Vec<ExpenseDto>> {
    require_admin().await?;
    let state = app_state();
    let month = Month::parse(&month).ok_or_else(|| ApiError::invalid("Month must be YYYY-MM"))?;
    let rows = expense::Entity::find()
      .filter(expense::Column::Date.gte(month.first_day()))
      .filter(expense::Column::Date.lt(month.shift(1).first_day()))
      .order_by_desc(expense::Column::Date)
      .order_by_desc(expense::Column::Id)
      .into_partial_model::<ExpenseRow>()
      .all(&state.db)
      .await?;
    Ok(rows.into_iter().map(expense_dto).collect())
  }

  /// Validated values of an [`ExpenseForm`].
  struct ExpenseValues {
    date: chrono::NaiveDate,
    label: Option<String>,
    note: Option<String>,
    inr_paise: i64,
    billed_cents: Option<i64>,
    billed_currency: BilledCurrency,
    invoice_link: Option<String>,
  }

  fn validate(form: &ExpenseForm) -> ApiResult<ExpenseValues> {
    let date = parse_date(&form.date).map_err(ApiError::Invalid)?;
    if date > today() {
      return Err(ApiError::invalid("The charge date can't be in the future"));
    }
    let inr_paise =
      parse_amount(&form.inr).ok_or_else(|| ApiError::invalid("Enter the final ₹ amount"))?;
    let billed_cents = if form.billed.trim().is_empty() {
      None
    } else {
      Some(parse_amount(&form.billed).ok_or_else(|| ApiError::invalid("Billed amount looks off"))?)
    };
    Ok(ExpenseValues {
      date,
      label: normalize_optional(&form.label, LABEL_MAX_LEN, "Label")?,
      note: normalize_optional(&form.note, NOTE_MAX_LEN, "Note")?,
      inr_paise,
      billed_cents,
      billed_currency: form.billed_currency,
      invoice_link: normalize_invoice_link(&form.invoice_link)?,
    })
  }

  async fn require_source(state: &AppState, key: &str) -> ApiResult<String> {
    let key = normalize_source_key(key).map_err(|_| ApiError::invalid("Pick a source"))?;
    match expense_source::Entity::find_by_id(&key)
      .one(&state.db)
      .await?
    {
      Some(source) => Ok(source.key),
      None => Err(ApiError::invalid(format!("Unknown expense source '{key}'"))),
    }
  }

  /// An uploaded invoice file, before processing.
  pub(super) struct InvoiceUpload {
    pub mime: String,
    pub name: String,
    pub bytes: Vec<u8>,
  }

  /// Reads the `form` and `file` fields. The file is capped while streaming,
  /// so an oversized upload is refused without buffering all of it.
  async fn read_multipart(data: MultipartData) -> ApiResult<(ExpenseForm, Option<InvoiceUpload>)> {
    let mut multipart = data
      .into_inner()
      .ok_or_else(|| ApiError::invalid("Expected a multipart body"))?;
    let mut form: Option<ExpenseForm> = None;
    let mut file: Option<InvoiceUpload> = None;
    while let Some(mut field) = multipart
      .next_field()
      .await
      .map_err(|e| ApiError::invalid(format!("Could not read the upload: {e}")))?
    {
      match field.name() {
        Some("form") => {
          let text = field
            .text()
            .await
            .map_err(|_| ApiError::invalid("Could not read the form"))?;
          form = Some(
            serde_json::from_str(&text)
              .map_err(|e| ApiError::invalid(format!("Bad form data: {e}")))?,
          );
        }
        Some("file") => {
          let mime = field
            .content_type()
            .map(|m| m.essence_str().to_lowercase())
            .unwrap_or_default();
          let name = field.file_name().unwrap_or("invoice").to_owned();
          let mut bytes = Vec::new();
          while let Some(chunk) = field
            .chunk()
            .await
            .map_err(|_| ApiError::invalid("Could not read the invoice file"))?
          {
            if bytes.len() + chunk.len() > INVOICE_MAX_BYTES {
              return Err(ApiError::invalid("The invoice must be at most 4 MiB"));
            }
            bytes.extend_from_slice(&chunk);
          }
          file = Some(InvoiceUpload { mime, name, bytes });
        }
        _ => {}
      }
    }
    let form = form.ok_or_else(|| ApiError::invalid("Missing form data"))?;
    Ok((form, file))
  }

  /// Processed invoice: `(mime, bytes, file name)` as stored.
  pub(super) fn prepare_invoice(
    upload: InvoiceUpload,
  ) -> Result<(String, Vec<u8>, String), String> {
    let InvoiceUpload { mime, name, bytes } = upload;
    if bytes.is_empty() {
      return Err("The invoice file is empty".to_owned());
    }
    if bytes.len() > INVOICE_MAX_BYTES {
      return Err("The invoice must be at most 4 MiB".to_owned());
    }
    if IMAGE_MIMES.contains(&mime.as_str()) {
      let webp = image_to_webp(&bytes)?;
      if webp.len() > INVOICE_MAX_BYTES {
        return Err("The re-encoded invoice exceeds 4 MiB".to_owned());
      }
      Ok(("image/webp".to_owned(), webp, webp_file_name(&name)))
    } else if mime == "application/pdf" {
      // The multipart content type is client-supplied; check the magic so a
      // renamed binary isn't stored (and later served) as a PDF.
      if !bytes.starts_with(b"%PDF-") {
        return Err("The file does not look like a PDF".to_owned());
      }
      Ok((mime, bytes, sanitize_file_name(&name)))
    } else {
      Err("The invoice must be a PNG/JPEG/WebP image or a PDF".to_owned())
    }
  }

  pub async fn save_expense(data: MultipartData) -> ApiResult<ExpenseDto> {
    let user = require_admin().await?;
    let state = app_state();
    let (form, file) = read_multipart(data).await?;
    let values = validate(&form)?;
    let invoice = match form.invoice {
      InvoiceAction::Keep => None,
      InvoiceAction::Remove => Some(None),
      InvoiceAction::Replace => {
        let upload = file.ok_or_else(|| ApiError::invalid("Choose an invoice file"))?;
        Some(Some(prepare_invoice(upload).map_err(ApiError::Invalid)?))
      }
    };

    let mut model = match form.id {
      // Only the columns set below are written, so the stored invoice is
      // never read back just to be kept.
      Some(id) => {
        let mut model = expense::ActiveModel {
          id: Unchanged(id),
          ..Default::default()
        };
        if !form.source_key.trim().is_empty() {
          model.source_key = Set(require_source(&state, &form.source_key).await?);
        }
        model
      }
      None => {
        let now = chrono::Utc::now().fixed_offset();
        expense::ActiveModel {
          source_key: Set(require_source(&state, &form.source_key).await?),
          created_by: Set(Some(user.id.clone())),
          created_at: Set(now),
          ..Default::default()
        }
      }
    };
    model.date = Set(values.date);
    model.label = Set(values.label);
    model.note = Set(values.note);
    model.inr_paise = Set(values.inr_paise);
    model.billed_cents = Set(values.billed_cents);
    model.billed_currency = Set(values.billed_currency.code().to_owned());
    model.invoice_link = Set(values.invoice_link);
    if let Some(invoice) = invoice {
      let (mime, bytes, name) = match invoice {
        Some((mime, bytes, name)) => (Some(mime), Some(bytes), Some(name)),
        None => (None, None, None),
      };
      model.invoice_mime = Set(mime);
      model.invoice_blob = Set(bytes);
      model.invoice_name = Set(name);
    } else if form.id.is_none() {
      model.invoice_mime = Set(None);
      model.invoice_blob = Set(None);
      model.invoice_name = Set(None);
    }
    model.updated_at = Set(chrono::Utc::now().fixed_offset());

    // No `RETURNING *`: that would send the invoice bytes straight back.
    let saved = match form.id {
      Some(id) => expense::Entity::update(model)
        .exec_without_returning(&state.db)
        .await
        .map(|_| id),
      None => expense::Entity::insert(model)
        .exec(&state.db)
        .await
        .map(|r| r.last_insert_id),
    };
    let id = match saved {
      Ok(id) => id,
      Err(DbErr::RecordNotUpdated) => return Err(ApiError::invalid(EXPENSE_GONE)),
      // Microscopic race: source deleted between the lookup and the write.
      Err(e) if is_fk_violation(&e) => return Err(ApiError::invalid("Unknown expense source")),
      Err(e) => return Err(e.into()),
    };
    find_expense(&state.db, id)
      .await?
      .map(expense_dto)
      .ok_or_else(|| ApiError::invalid(EXPENSE_GONE))
  }

  pub async fn delete_expense(id: i64) -> ApiResult<()> {
    require_admin().await?;
    let state = app_state();
    let result = expense::Entity::delete_by_id(id).exec(&state.db).await?;
    if result.rows_affected == 0 {
      return Err(ApiError::invalid(EXPENSE_GONE));
    }
    Ok(())
  }

  /* ---------------- invoice files ---------------- */

  /// Decode an uploaded image and re-encode it as (lossless) webp, downscaled
  /// to a bounded size. Dimensions are read from the headers *before* full
  /// decode, so a crafted file claiming gigapixels is rejected cheaply.
  pub(super) fn image_to_webp(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
      .with_guessed_format()
      .map_err(|_| "Could not decode the image".to_owned())?
      .into_dimensions()
      .map_err(|_| "Could not decode the image".to_owned())?;
    if width == 0
      || height == 0
      || width > INVOICE_IMAGE_MAX_DIM * 8
      || height > INVOICE_IMAGE_MAX_DIM * 8
      || u64::from(width) * u64::from(height) > INVOICE_IMAGE_MAX_PIXELS
    {
      return Err("The image dimensions are too large".to_owned());
    }
    let img =
      image::load_from_memory(bytes).map_err(|_| "Could not decode the image".to_owned())?;
    let img = if img.width() > INVOICE_IMAGE_MAX_DIM || img.height() > INVOICE_IMAGE_MAX_DIM {
      img.thumbnail(INVOICE_IMAGE_MAX_DIM, INVOICE_IMAGE_MAX_DIM)
    } else {
      img
    };
    let rgba = img.to_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out)
      .encode(&rgba, width, height, image::ExtendedColorType::Rgba8)
      .map_err(|e| format!("Could not encode webp: {e}"))?;
    Ok(out)
  }

  pub(super) fn webp_file_name(name: &str) -> String {
    let base = sanitize_file_name(name);
    let stem = base.rsplit_once('.').map_or(base.as_str(), |(s, _)| s);
    format!("{stem}.webp")
  }

  /// `"` would break out of the quoted `filename="…"` download header; slashes
  /// and control characters have no business in a bare file name.
  pub fn sanitize_file_name(name: &str) -> String {
    let clean: String = name
      .trim()
      .chars()
      .take(240)
      .map(|c| {
        if c.is_control() || c == '/' || c == '\\' || c == '"' {
          '_'
        } else {
          c
        }
      })
      .collect();
    if clean.is_empty() {
      "invoice".to_owned()
    } else {
      clean
    }
  }
}

#[cfg(feature = "ssr")]
pub use imp::sanitize_file_name;

#[cfg(all(test, feature = "ssr"))]
mod tests {
  use super::imp::{
    InvoiceUpload, image_to_webp, prepare_invoice, sanitize_file_name, webp_file_name,
  };

  #[test]
  fn invoice_guards() {
    assert_eq!(sanitize_file_name("a\"b;.pdf"), "a_b;.pdf");
    assert_eq!(sanitize_file_name("  /\\ "), "__");
    assert_eq!(sanitize_file_name(""), "invoice");
    assert_eq!(sanitize_file_name(&"x".repeat(300)).chars().count(), 240);
    assert_eq!(webp_file_name("photo.PNG"), "photo.webp");
    // A real 1×1 PNG round-trips through the webp encoder (RIFF magic).
    let png: Vec<u8> = vec![
      0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
      b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
      0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, b'I', b'D', b'A', b'T', 0x08, 0xD7, 0x63, 0xF8,
      0xFF, 0xFF, 0x3F, 0x00, 0x05, 0xFE, 0x02, 0xFE, 0xDC, 0xCC, 0x59, 0xE7, 0x00, 0x00, 0x00,
      0x00, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
    ];
    let webp = image_to_webp(&png).expect("1x1 png must encode");
    assert!(webp.starts_with(b"RIFF"), "webp magic");
    assert!(image_to_webp(b"definitely not an image").is_err());
    let pdf = prepare_invoice(InvoiceUpload {
      mime: "application/pdf".to_owned(),
      name: "bill.pdf".to_owned(),
      bytes: b"%PDF-1.4 invoice".to_vec(),
    });
    assert!(pdf.is_ok());
    let fake_pdf = prepare_invoice(InvoiceUpload {
      mime: "application/pdf".to_owned(),
      name: "x.pdf".to_owned(),
      bytes: b"MZ\x90\x00".to_vec(),
    });
    assert!(fake_pdf.is_err());
  }
}
