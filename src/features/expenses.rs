//! Expense tracking: sources (vendors), monthly bills, invoices.
//!
//! Money is integer minor units (paise / cents); dates are `YYYY-MM-DD`
//! (`date` in Postgres, shown `dd/MM/yyyy`). Invoices are either an external
//! link or raw bytes (images re-encoded to webp on upload, PDFs stored as-is).
//!
//! Write functions return `Err(message)` for problems the user can fix;
//! database failures are logged and reported generically.

use std::collections::HashMap;

use chrono::{Datelike, FixedOffset, NaiveDate, Utc};
use sea_orm::sea_query::Expr;
use sea_orm::{
  ActiveModelTrait, ColumnTrait, DbErr, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
  QuerySelect, Set,
};

use crate::entities::{expense, expense_source};
use crate::state::AppState;

const LABEL_MAX_LEN: usize = 120;
const NOTE_MAX_LEN: usize = 2000;
const NAME_MAX_LEN: usize = 64;
const DESC_MAX_LEN: usize = 2000;
/// Raw invoice uploads are capped. 4 MiB keeps us under Vercel's ~4.5 MB
/// function payload ceiling with multipart overhead to spare.
pub const INVOICE_MAX_BYTES: usize = 4 * 1024 * 1024;
/// Uploaded images are downscaled to this bounding box before webp encoding.
const INVOICE_IMAGE_MAX_DIM: u32 = 2048;
/// Header-only decode guard: inputs claiming more pixels than this are
/// rejected before full decode (decompression-bomb protection).
const INVOICE_IMAGE_MAX_PIXELS: u64 = 100_000_000;
const IMAGE_MIMES: &[&str] = &["image/png", "image/jpeg", "image/webp"];

pub type Source = expense_source::Model;
pub type Expense = expense::Model;

/// Bills are recorded in Indian time: "today" and the current month follow
/// IST, not the server's UTC clock.
fn ist() -> FixedOffset {
  FixedOffset::east_opt(5 * 3600 + 30 * 60).expect("valid offset")
}

pub fn today() -> NaiveDate {
  Utc::now().with_timezone(&ist()).date_naive()
}

fn db_error(e: &DbErr) -> String {
  eprintln!("database error: {e}");
  "Database error, try again".to_owned()
}

fn is_unique_violation(e: &DbErr) -> bool {
  matches!(
    e.sql_err(),
    Some(sea_orm::SqlErr::UniqueConstraintViolation(_))
  )
}

fn is_fk_violation(e: &DbErr) -> bool {
  matches!(
    e.sql_err(),
    Some(sea_orm::SqlErr::ForeignKeyConstraintViolation(_))
  ) || e.to_string().contains("violates RESTRICT")
}

// ---------------------------------------------------------------------------
// Months
// ---------------------------------------------------------------------------

/// A calendar month (`YYYY-MM`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Month {
  pub year: i32,
  /// 1-12.
  pub month: u32,
}

impl Month {
  pub fn current() -> Self {
    let t = today();
    Self {
      year: t.year(),
      month: t.month(),
    }
  }

  /// `YYYY-MM`, or the `MM-YYYY` form some shared links use.
  pub fn parse(raw: &str) -> Option<Self> {
    let raw = raw.trim();
    let (a, b) = raw.split_once('-')?;
    let (year, month) = if a.len() == 4 {
      (a, b)
    } else if b.len() == 4 && (1..=2).contains(&a.len()) {
      (b, a)
    } else {
      return None;
    };
    if month.len() > 2 || !year.bytes().all(|c| c.is_ascii_digit()) {
      return None;
    }
    let year: i32 = year.parse().ok()?;
    let month: u32 = month.parse().ok()?;
    if !(1..=12).contains(&month) || year < 1000 {
      return None;
    }
    Some(Self { year, month })
  }

  pub fn key(self) -> String {
    format!("{:04}-{:02}", self.year, self.month)
  }

  pub fn shift(self, delta: i32) -> Self {
    let index = self.year * 12 + self.month as i32 - 1 + delta;
    Self {
      year: index.div_euclid(12),
      month: (index.rem_euclid(12) + 1) as u32,
    }
  }

  pub fn first_day(self) -> NaiveDate {
    NaiveDate::from_ymd_opt(self.year, self.month, 1).expect("valid month")
  }

  /// `October 2026`.
  pub fn label(self) -> String {
    self.first_day().format("%B %Y").to_string()
  }

  /// Default date for a new bill while viewing this month: today in the
  /// current month, else the month's first day.
  pub fn default_bill_date(self) -> NaiveDate {
    if self == Self::current() {
      today()
    } else {
      self.first_day()
    }
  }
}

pub fn parse_date(raw: &str) -> Result<NaiveDate, String> {
  let raw = raw.trim();
  if raw.len() != 10 {
    return Err("Date must be YYYY-MM-DD".to_owned());
  }
  NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| "Date must be YYYY-MM-DD".to_owned())
}

// ---------------------------------------------------------------------------
// Money
// ---------------------------------------------------------------------------

/// Currencies the optional "billed" amount can be in (first = default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BilledCurrency {
  #[default]
  Usd,
  Eur,
}

impl BilledCurrency {
  pub const ALL: [Self; 2] = [Self::Usd, Self::Eur];

  pub fn code(self) -> &'static str {
    match self {
      Self::Usd => "USD",
      Self::Eur => "EUR",
    }
  }

  pub fn from_code(code: &str) -> Self {
    match code.trim().to_ascii_uppercase().as_str() {
      "EUR" => Self::Eur,
      _ => Self::Usd,
    }
  }

  pub fn symbol(self) -> &'static str {
    match self {
      Self::Usd => "$",
      Self::Eur => "€",
    }
  }
}

/// `1234567` → `"12,345.67"` with western 3-digit grouping.
fn group_western(minor: i64) -> String {
  let units = (minor.abs() / 100).to_string();
  let mut grouped = String::new();
  for (i, ch) in units.chars().enumerate() {
    if i > 0 && (units.len() - i).is_multiple_of(3) {
      grouped.push(',');
    }
    grouped.push(ch);
  }
  format!("{grouped}.{:02}", minor.abs() % 100)
}

/// `12345678` → `"1,23,456.78"` with Indian grouping (lakh / crore).
fn group_indian(minor: i64) -> String {
  let units = (minor.abs() / 100).to_string();
  let grouped = if units.len() <= 3 {
    units
  } else {
    let (head, last3) = units.split_at(units.len() - 3);
    let mut out = String::new();
    for (i, ch) in head.chars().enumerate() {
      if i > 0 && (head.len() - i).is_multiple_of(2) {
        out.push(',');
      }
      out.push(ch);
    }
    format!("{out},{last3}")
  };
  format!("{grouped}.{:02}", minor.abs() % 100)
}

/// `175000` paise → `₹1,750.00`.
pub fn format_inr(paise: i64) -> String {
  let sign = if paise < 0 { "-" } else { "" };
  format!("{sign}₹{}", group_indian(paise))
}

/// `2000` cents → `$20.00` / `€20.00`.
pub fn format_billed(cents: i64, currency: BilledCurrency) -> String {
  let sign = if cents < 0 { "-" } else { "" };
  format!("{sign}{}{}", currency.symbol(), group_western(cents))
}

/// Per-currency billed totals → `$20.00 · €5.00`.
pub fn format_billed_totals(totals: &[(BilledCurrency, i64)]) -> String {
  totals
    .iter()
    .map(|(currency, cents)| format_billed(*cents, *currency))
    .collect::<Vec<_>>()
    .join(" · ")
}

/// `"1750"` / `"1,750.50"` / `"₹ 1,750"` → minor units; `None` when unparseable.
pub fn parse_amount(input: &str) -> Option<i64> {
  let cleaned: String = input
    .chars()
    .filter(|c| !matches!(c, ',' | '₹' | '$' | '€') && !c.is_whitespace())
    .collect();
  let (whole, frac) = cleaned.split_once('.').unwrap_or((&cleaned, ""));
  if whole.is_empty()
    || !whole.bytes().all(|b| b.is_ascii_digit())
    || frac.len() > 2
    || !frac.bytes().all(|b| b.is_ascii_digit())
    || (cleaned.contains('.') && frac.is_empty())
  {
    return None;
  }
  let whole: i64 = whole.parse().ok()?;
  let frac: i64 = format!("{frac:0<2}").parse().ok()?;
  whole.checked_mul(100)?.checked_add(frac)
}

/// Minor units → editable text (`175050` → `"1750.5"`), as the old form did.
pub fn amount_input_value(minor: i64) -> String {
  let units = minor / 100;
  match minor % 100 {
    0 => units.to_string(),
    cents if cents % 10 == 0 => format!("{units}.{}", cents / 10),
    cents => format!("{units}.{cents:02}"),
  }
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

pub fn normalize_source_key(raw: &str) -> Result<String, String> {
  let key = raw.trim().to_lowercase();
  if key.is_empty() || key.len() > 32 {
    return Err("Key must be 1-32 characters".to_owned());
  }
  if !key
    .bytes()
    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
  {
    return Err("Key must be lowercase letters, digits, '-' or '_'".to_owned());
  }
  Ok(key)
}

fn normalize_name(raw: &str) -> Result<String, String> {
  let name = raw.trim();
  if name.is_empty() {
    return Err("Give the source a name".to_owned());
  }
  if name.chars().count() > NAME_MAX_LEN {
    return Err(format!("Name must be at most {NAME_MAX_LEN} characters"));
  }
  Ok(name.to_owned())
}

fn normalize_optional(raw: &str, max: usize, what: &str) -> Result<Option<String>, String> {
  let value = raw.trim();
  if value.is_empty() {
    return Ok(None);
  }
  if value.chars().count() > max {
    return Err(format!("{what} must be at most {max} characters"));
  }
  Ok(Some(value.to_owned()))
}

fn normalize_invoice_link(raw: &str) -> Result<Option<String>, String> {
  let link = raw.trim();
  if link.is_empty() {
    return Ok(None);
  }
  let parsed = url::Url::parse(link).map_err(|_| "Invoice link must be a valid URL".to_owned())?;
  if !matches!(parsed.scheme(), "http" | "https") {
    return Err("Invoice link must start with http:// or https://".to_owned());
  }
  Ok(Some(parsed.to_string()))
}

// ---------------------------------------------------------------------------
// Sources
// ---------------------------------------------------------------------------

/// A source with how many bills reference it (non-zero = key locked,
/// cannot be deleted).
#[derive(Clone, Debug)]
pub struct SourceInfo {
  pub source: Source,
  pub expense_count: i64,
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

/// Every source, alphabetical by name.
pub async fn list_sources(state: &AppState) -> Result<Vec<SourceInfo>, DbErr> {
  let (rows, counts) = tokio::try_join!(
    expense_source::Entity::find()
      .order_by_asc(expense_source::Column::Name)
      .all(&state.db),
    expense_counts(state),
  )?;
  Ok(
    rows
      .into_iter()
      .map(|source| SourceInfo {
        expense_count: counts.get(&source.key).copied().unwrap_or(0),
        source,
      })
      .collect(),
  )
}

pub async fn create_source(
  state: &AppState,
  key: &str,
  name: &str,
  description: &str,
) -> Result<Source, String> {
  let key = normalize_source_key(key)?;
  let name = normalize_name(name)?;
  let description = normalize_optional(description, DESC_MAX_LEN, "Description")?;
  let now = Utc::now().fixed_offset();
  let model = expense_source::ActiveModel {
    key: Set(key.clone()),
    name: Set(name),
    description: Set(description),
    active: Set(true),
    created_at: Set(now),
    updated_at: Set(now),
  };
  match model.insert(&state.db).await {
    Ok(row) => Ok(row),
    Err(e) if is_unique_violation(&e) => Err(format!("Source '{key}' already exists")),
    Err(e) => Err(db_error(&e)),
  }
}

async fn source_expense_count(state: &AppState, key: &str) -> Result<u64, DbErr> {
  expense::Entity::find()
    .filter(expense::Column::SourceKey.eq(key))
    .count(&state.db)
    .await
}

const KEY_LOCKED: &str = "This source has bills; its key can no longer be changed";

/// Edit a source. The key can only change while no bill references it.
pub async fn update_source(
  state: &AppState,
  old_key: &str,
  key: &str,
  name: &str,
  description: &str,
  active: bool,
) -> Result<Source, String> {
  let old_key = old_key.trim();
  let row = expense_source::Entity::find_by_id(old_key)
    .one(&state.db)
    .await
    .map_err(|e| db_error(&e))?
    .ok_or_else(|| "Source not found".to_owned())?;
  let name = normalize_name(name)?;
  let description = normalize_optional(description, DESC_MAX_LEN, "Description")?;
  let new_key = normalize_source_key(key)?;

  let mut current_key = row.key.clone();
  if new_key != row.key {
    if source_expense_count(state, &row.key)
      .await
      .map_err(|e| db_error(&e))?
      > 0
    {
      return Err(KEY_LOCKED.to_owned());
    }
    match expense_source::Entity::update_many()
      .col_expr(expense_source::Column::Key, Expr::value(new_key.clone()))
      .filter(expense_source::Column::Key.eq(row.key.as_str()))
      .exec(&state.db)
      .await
    {
      Ok(_) => current_key = new_key,
      Err(e) if is_unique_violation(&e) => {
        return Err(format!("Source '{new_key}' already exists"));
      }
      Err(e) if is_fk_violation(&e) => return Err(KEY_LOCKED.to_owned()),
      Err(e) => return Err(db_error(&e)),
    }
  }

  let row = expense_source::Entity::find_by_id(&current_key)
    .one(&state.db)
    .await
    .map_err(|e| db_error(&e))?
    .ok_or_else(|| "Source not found".to_owned())?;
  let mut model: expense_source::ActiveModel = row.into();
  model.name = Set(name);
  model.description = Set(description);
  model.active = Set(active);
  model.updated_at = Set(Utc::now().fixed_offset());
  model.update(&state.db).await.map_err(|e| db_error(&e))
}

/// Flip a source's active flag. Returns the updated row.
pub async fn set_source_active(
  state: &AppState,
  key: &str,
  active: bool,
) -> Result<Source, String> {
  let row = expense_source::Entity::find_by_id(key.trim())
    .one(&state.db)
    .await
    .map_err(|e| db_error(&e))?
    .ok_or_else(|| "Source not found".to_owned())?;
  let mut model: expense_source::ActiveModel = row.into();
  model.active = Set(active);
  model.updated_at = Set(Utc::now().fixed_offset());
  model.update(&state.db).await.map_err(|e| db_error(&e))
}

/// Delete a source without bills. Returns its name.
pub async fn delete_source(state: &AppState, key: &str) -> Result<String, String> {
  const HAS_BILLS: &str = "This source still has bills and cannot be deleted";
  let row = expense_source::Entity::find_by_id(key.trim())
    .one(&state.db)
    .await
    .map_err(|e| db_error(&e))?
    .ok_or_else(|| "Source not found".to_owned())?;
  if source_expense_count(state, &row.key)
    .await
    .map_err(|e| db_error(&e))?
    > 0
  {
    return Err(HAS_BILLS.to_owned());
  }
  match expense_source::Entity::delete_by_id(&row.key)
    .exec(&state.db)
    .await
  {
    Ok(_) => Ok(row.name),
    Err(e) if is_fk_violation(&e) => Err(HAS_BILLS.to_owned()),
    Err(e) => Err(db_error(&e)),
  }
}

// ---------------------------------------------------------------------------
// Expenses
// ---------------------------------------------------------------------------

/// A month's bills, newest first.
pub async fn list_month(state: &AppState, month: Month) -> Result<Vec<Expense>, DbErr> {
  let start = month.first_day();
  let end = month.shift(1).first_day();
  expense::Entity::find()
    .filter(expense::Column::Date.gte(start))
    .filter(expense::Column::Date.lt(end))
    .order_by_desc(expense::Column::Date)
    .order_by_desc(expense::Column::Id)
    .all(&state.db)
    .await
}

pub async fn find_expense(state: &AppState, id: i64) -> Result<Option<Expense>, DbErr> {
  expense::Entity::find_by_id(id).one(&state.db).await
}

/// Form fields shared by the create and edit dialogs (raw form text).
#[derive(Debug, Default)]
pub struct ExpenseForm {
  pub source_key: String,
  pub date: String,
  pub label: String,
  pub note: String,
  pub inr: String,
  pub billed: String,
  pub billed_currency: String,
  pub invoice_link: String,
}

/// Validated values of an [`ExpenseForm`].
struct ExpenseValues {
  date: NaiveDate,
  label: Option<String>,
  note: Option<String>,
  inr_paise: i64,
  billed_cents: Option<i64>,
  billed_currency: BilledCurrency,
  invoice_link: Option<String>,
}

impl ExpenseForm {
  fn validate(&self) -> Result<ExpenseValues, String> {
    let date = parse_date(&self.date)?;
    if date > today() {
      return Err("The charge date can't be in the future".to_owned());
    }
    let inr_paise = parse_amount(&self.inr).ok_or("Enter the final ₹ amount")?;
    let billed_cents = if self.billed.trim().is_empty() {
      None
    } else {
      Some(parse_amount(&self.billed).ok_or("Billed amount looks off")?)
    };
    Ok(ExpenseValues {
      date,
      label: normalize_optional(&self.label, LABEL_MAX_LEN, "Label")?,
      note: normalize_optional(&self.note, NOTE_MAX_LEN, "Note")?,
      inr_paise,
      billed_cents,
      billed_currency: BilledCurrency::from_code(&self.billed_currency),
      invoice_link: normalize_invoice_link(&self.invoice_link)?,
    })
  }
}

/// An uploaded invoice file, before processing.
pub struct InvoiceUpload {
  pub mime: String,
  pub name: String,
  pub bytes: Vec<u8>,
}

/// Processed invoice: `(mime, bytes, file name)` as stored.
fn prepare_invoice(upload: InvoiceUpload) -> Result<(String, Vec<u8>, String), String> {
  let InvoiceUpload { mime, name, bytes } = upload;
  let mime = mime.to_lowercase();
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

async fn require_source(state: &AppState, key: &str) -> Result<String, String> {
  let key = normalize_source_key(key).map_err(|_| "Pick a source".to_owned())?;
  match expense_source::Entity::find_by_id(&key)
    .one(&state.db)
    .await
  {
    Ok(Some(source)) => Ok(source.key),
    Ok(None) => Err(format!("Unknown expense source '{key}'")),
    Err(e) => Err(db_error(&e)),
  }
}

/// Record a bill (plus an optional invoice file) in one go.
pub async fn create_expense(
  state: &AppState,
  user_id: &str,
  form: &ExpenseForm,
  invoice: Option<InvoiceUpload>,
) -> Result<Expense, String> {
  let values = form.validate()?;
  let source_key = require_source(state, &form.source_key).await?;
  let invoice = invoice.map(prepare_invoice).transpose()?;
  let now = Utc::now().fixed_offset();
  let (invoice_mime, invoice_blob, invoice_name) = match invoice {
    Some((mime, bytes, name)) => (Some(mime), Some(bytes), Some(name)),
    None => (None, None, None),
  };
  let model = expense::ActiveModel {
    source_key: Set(source_key),
    date: Set(values.date),
    label: Set(values.label),
    note: Set(values.note),
    billed_cents: Set(values.billed_cents),
    billed_currency: Set(values.billed_currency.code().to_owned()),
    inr_paise: Set(values.inr_paise),
    invoice_link: Set(values.invoice_link),
    invoice_blob: Set(invoice_blob),
    invoice_mime: Set(invoice_mime),
    invoice_name: Set(invoice_name),
    created_by: Set(Some(user_id.to_owned())),
    created_at: Set(now),
    updated_at: Set(now),
    ..Default::default()
  };
  model.insert(&state.db).await.map_err(|e| {
    if is_fk_violation(&e) {
      "Unknown expense source".to_owned()
    } else {
      db_error(&e)
    }
  })
}

/// What to do with the stored invoice file on edit.
pub enum InvoiceChange {
  Keep,
  Remove,
  Replace(InvoiceUpload),
}

/// Save the edit dialog: every field is rewritten from the form.
pub async fn update_expense(
  state: &AppState,
  id: i64,
  form: &ExpenseForm,
  invoice: InvoiceChange,
) -> Result<Expense, String> {
  let values = form.validate()?;
  let row = find_expense(state, id)
    .await
    .map_err(|e| db_error(&e))?
    .ok_or_else(|| "Expense not found (it may have been deleted)".to_owned())?;
  let source_key = if form.source_key.trim().is_empty() {
    row.source_key.clone()
  } else {
    require_source(state, &form.source_key).await?
  };
  let invoice = match invoice {
    InvoiceChange::Keep => None,
    InvoiceChange::Remove => Some(None),
    InvoiceChange::Replace(upload) => Some(Some(prepare_invoice(upload)?)),
  };

  let mut model: expense::ActiveModel = row.into();
  model.source_key = Set(source_key);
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
  }
  model.updated_at = Set(Utc::now().fixed_offset());
  model.update(&state.db).await.map_err(|e| db_error(&e))
}

pub async fn delete_expense(state: &AppState, id: i64) -> Result<(), String> {
  let result = expense::Entity::delete_by_id(id)
    .exec(&state.db)
    .await
    .map_err(|e| db_error(&e))?;
  if result.rows_affected == 0 {
    return Err("Expense not found (it may have been deleted)".to_owned());
  }
  Ok(())
}

// ---------------------------------------------------------------------------
// Invoice files
// ---------------------------------------------------------------------------

fn image_to_webp(bytes: &[u8]) -> Result<Vec<u8>, String> {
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
  let img = image::load_from_memory(bytes).map_err(|_| "Could not decode the image".to_owned())?;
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

fn webp_file_name(name: &str) -> String {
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

/// Drop the stored invoice file. Returns the updated row.
pub async fn remove_invoice(state: &AppState, id: i64) -> Result<Expense, String> {
  let row = find_expense(state, id)
    .await
    .map_err(|e| db_error(&e))?
    .ok_or_else(|| "Expense not found (it may have been deleted)".to_owned())?;
  let mut model: expense::ActiveModel = row.into();
  model.invoice_blob = Set(None);
  model.invoice_mime = Set(None);
  model.invoice_name = Set(None);
  model.updated_at = Set(Utc::now().fixed_offset());
  model.update(&state.db).await.map_err(|e| db_error(&e))
}

// ---------------------------------------------------------------------------
// Aggregation for the month view
// ---------------------------------------------------------------------------

/// Sum billed amounts per currency (in `BilledCurrency::ALL` order, non-empty only).
pub fn sum_billed(
  items: impl IntoIterator<Item = (BilledCurrency, i64)>,
) -> Vec<(BilledCurrency, i64)> {
  let mut sums: HashMap<BilledCurrency, i64> = HashMap::new();
  for (currency, cents) in items {
    *sums.entry(currency).or_default() += cents;
  }
  BilledCurrency::ALL
    .into_iter()
    .filter_map(|c| sums.get(&c).map(|cents| (c, *cents)))
    .collect()
}

/// One source's card for a month.
#[derive(Clone, Debug)]
pub struct SourceMonthTotal {
  pub source: SourceInfo,
  pub entries: Vec<Expense>,
  /// Sum of final INR charges, in paise.
  pub total_inr: i64,
  /// Sums of billed amounts per currency (entries that have one).
  pub total_billed: Vec<(BilledCurrency, i64)>,
  /// Distinct non-empty labels across entries.
  pub labels: Vec<String>,
}

/// Group a month's entries by source (every given source gets a card, even
/// empty ones). The `misc` catch-all always renders last.
pub fn totals_by_source(sources: &[SourceInfo], entries: &[Expense]) -> Vec<SourceMonthTotal> {
  let mut by_key: HashMap<&str, Vec<Expense>> = HashMap::new();
  for entry in entries {
    by_key
      .entry(entry.source_key.as_str())
      .or_default()
      .push(entry.clone());
  }
  let mut ordered: Vec<&SourceInfo> = sources.iter().collect();
  ordered.sort_by_key(|s| s.source.key == "misc");
  ordered
    .into_iter()
    .map(|source| {
      let list = by_key
        .remove(source.source.key.as_str())
        .unwrap_or_default();
      let total_inr = list.iter().map(|e| e.inr_paise).sum();
      let total_billed = sum_billed(list.iter().filter_map(|e| {
        e.billed_cents
          .map(|c| (BilledCurrency::from_code(&e.billed_currency), c))
      }));
      let mut labels: Vec<String> = Vec::new();
      for label in list.iter().filter_map(|e| e.label.clone()) {
        if !labels.contains(&label) {
          labels.push(label);
        }
      }
      SourceMonthTotal {
        source: source.clone(),
        entries: list,
        total_inr,
        total_billed,
        labels,
      }
    })
    .collect()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn source_key_normalization() {
    assert_eq!(normalize_source_key(" Vercel ").unwrap(), "vercel");
    assert!(normalize_source_key("").is_err());
    assert!(normalize_source_key("has space").is_err());
    assert!(normalize_source_key("UPPER").is_ok());
  }

  #[test]
  fn months() {
    assert_eq!(Month::parse("2026-02").unwrap().key(), "2026-02");
    assert_eq!(Month::parse("2-2026").unwrap().key(), "2026-02");
    assert_eq!(Month::parse("11-2026").unwrap().key(), "2026-11");
    for bad in ["2026-13", "october", "2026", "26-10", "2026-1x", ""] {
      assert!(Month::parse(bad).is_none(), "{bad} should be rejected");
    }
    let dec = Month::parse("2026-12").unwrap();
    assert_eq!(dec.shift(1).key(), "2027-01");
    assert_eq!(dec.shift(-12).key(), "2025-12");
    assert_eq!(Month::parse("2026-01").unwrap().shift(-1).key(), "2025-12");
    assert_eq!(dec.label(), "December 2026");
  }

  #[test]
  fn dates() {
    assert!(parse_date("2026-10-05").is_ok());
    for bad in ["05/10/2026", "2026-13-01", "not-a-date", "2026-1-5"] {
      assert!(parse_date(bad).is_err(), "{bad} should be rejected");
    }
  }

  #[test]
  fn money() {
    assert_eq!(format_inr(175_000), "₹1,750.00");
    assert_eq!(format_inr(12_345_678), "₹1,23,456.78");
    assert_eq!(format_inr(55_200), "₹552.00");
    assert_eq!(format_inr(0), "₹0.00");
    assert_eq!(format_billed(546, BilledCurrency::Eur), "€5.46");
    assert_eq!(
      format_billed(123_456_789, BilledCurrency::Usd),
      "$1,234,567.89"
    );
    assert_eq!(parse_amount("1750"), Some(175_000));
    assert_eq!(parse_amount("1,750.5"), Some(175_050));
    assert_eq!(parse_amount("₹ 1,750.05"), Some(175_005));
    assert_eq!(parse_amount("0"), Some(0));
    for bad in ["", "abc", "1.234", "1.", ".5", "-3", "1e3"] {
      assert_eq!(parse_amount(bad), None, "{bad} should be rejected");
    }
    assert_eq!(amount_input_value(175_000), "1750");
    assert_eq!(amount_input_value(175_050), "1750.5");
    assert_eq!(amount_input_value(175_005), "1750.05");
    assert_eq!(
      format_billed_totals(&sum_billed([
        (BilledCurrency::Eur, 100),
        (BilledCurrency::Usd, 2000),
        (BilledCurrency::Eur, 46),
      ])),
      "$20.00 · €1.46"
    );
  }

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
