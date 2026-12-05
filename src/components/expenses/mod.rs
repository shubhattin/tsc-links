//! Expense tracking UI (the lazily loaded `/expenses` route).

pub mod bill_dialogs;
pub mod brand;
pub mod card;
pub mod fields;
pub mod invoice;
pub mod month_picker;
pub mod sources;

use crate::utils::expenses::Month;

/// Which sources the month view lists (`?filter=`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
  All,
  /// Sources with a charge this month (the default).
  #[default]
  Billed,
  /// Every source *not* in `Billed`.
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
    Self::ALL.into_iter().find(|f| f.slug() == raw)
  }

  /// Canonical `/expenses` URL: the current month and the default filter
  /// have no param.
  pub fn href(self, month: Month) -> String {
    let mut params = Vec::new();
    if month != Month::current() {
      params.push(format!("month={}", month.key()));
    }
    if self != Self::default() {
      params.push(format!("filter={}", self.slug()));
    }
    if params.is_empty() {
      "/expenses".to_owned()
    } else {
      format!("/expenses?{}", params.join("&"))
    }
  }
}
