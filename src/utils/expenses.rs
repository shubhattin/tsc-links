//! Expense helpers shared by the server and the browser: months, money
//! formatting/parsing, and the per-source monthly aggregation.
//!
//! Money is integer minor units (paise / cents), never floats. "Today" and the
//! current month follow IST (`+05:30`), not the server's UTC clock or the
//! browser's zone, so SSR and hydration agree.

use std::collections::HashMap;

use chrono::{Datelike, FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::api::expenses::{ExpenseDto, ExpenseSourceDto};

/// Bills are recorded in Indian time.
fn ist() -> FixedOffset {
  FixedOffset::east_opt(5 * 3600 + 30 * 60).expect("valid offset")
}

pub fn today() -> NaiveDate {
  Utc::now().with_timezone(&ist()).date_naive()
}

/// Query-param key of the month filter (`/expenses?month=YYYY-MM`).
pub const MONTH_PARAM: &str = "month";

/// A calendar month (`YYYY-MM`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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

  pub fn of(date: NaiveDate) -> Self {
    Self {
      year: date.year(),
      month: date.month(),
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

  /// `Oct`.
  pub fn short_name(self) -> String {
    self.first_day().format("%b").to_string()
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

/// `2026-10-05` → `05/10/2026`.
pub fn format_day(iso: &str) -> String {
  match parse_date(iso) {
    Ok(d) => d.format("%d/%m/%Y").to_string(),
    Err(_) => iso.to_owned(),
  }
}

/// Currencies the optional "billed" amount can be in (first = default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BilledCurrency {
  #[default]
  #[serde(rename = "USD")]
  Usd,
  #[serde(rename = "EUR")]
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

  /// Unknown codes fall back to USD (the column default).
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

/// Minor units → editable text (`175050` → `"1750.5"`).
pub fn amount_input_value(minor: i64) -> String {
  let units = minor / 100;
  match minor % 100 {
    0 => units.to_string(),
    cents if cents % 10 == 0 => format!("{units}.{}", cents / 10),
    cents => format!("{units}.{cents:02}"),
  }
}

/// Lowercase `[a-z0-9_-]{1,32}`.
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

/// One source's card for a month.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceMonthTotal {
  pub source: ExpenseSourceDto,
  pub entries: Vec<ExpenseDto>,
  /// Sum of final INR charges, in paise.
  pub total_inr: i64,
  /// Distinct non-empty labels across entries.
  pub labels: Vec<String>,
}

/// Group a month's entries by source (every given source gets a card, even
/// empty ones). The `misc` catch-all always renders last.
pub fn totals_by_source(
  sources: &[ExpenseSourceDto],
  entries: &[ExpenseDto],
) -> Vec<SourceMonthTotal> {
  let mut by_key: HashMap<&str, Vec<ExpenseDto>> = HashMap::new();
  for entry in entries {
    by_key
      .entry(entry.source_key.as_str())
      .or_default()
      .push(entry.clone());
  }
  let mut ordered: Vec<&ExpenseSourceDto> = sources.iter().collect();
  ordered.sort_by_key(|s| s.key == "misc");
  ordered
    .into_iter()
    .map(|source| {
      let list = by_key.remove(source.key.as_str()).unwrap_or_default();
      let total_inr = list.iter().map(|e| e.inr_paise).sum();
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
    assert_eq!(format_day("2026-10-05"), "05/10/2026");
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
  }
}
