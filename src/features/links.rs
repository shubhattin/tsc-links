//! Short links: queries, validated writes, and the redirect lookup.
//!
//! Every write also updates the Redis redirect cache, so edits take effect on
//! the very next redirect. Write functions return `Err(message)` for problems
//! the user can fix (shown in a toast); database failures are logged and
//! reported generically.

use sea_orm::{ActiveModelTrait, ColumnTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, Set};

use crate::entities::links;
use crate::state::AppState;
use crate::utils::cache::CachedLink;
use crate::utils::id::new_id;
use crate::utils::slug::{generate_slug, is_well_formed, validate_slug};

const URL_MAX_LEN: usize = 4096;
const TITLE_MAX_LEN: usize = 255;
/// Attempts at a fresh random slug before giving up (collisions are ~never).
const GENERATED_SLUG_ATTEMPTS: usize = 5;

pub type Link = links::Model;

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

/// Trim + validate an absolute http(s) URL; returns its normalized form
/// (ASCII-only, so it is always a valid `Location` header value).
pub fn normalize_url(raw: &str) -> Result<String, String> {
  let raw = raw.trim();
  if raw.is_empty() {
    return Err("URL is required".to_owned());
  }
  if raw.len() > URL_MAX_LEN {
    return Err(format!("URL must be at most {URL_MAX_LEN} characters"));
  }
  let parsed = url::Url::parse(raw).map_err(|_| "URL must be a valid absolute URL".to_owned())?;
  if !matches!(parsed.scheme(), "http" | "https") {
    return Err("URL must start with http:// or https://".to_owned());
  }
  if parsed.host_str().is_none_or(str::is_empty) {
    return Err("URL must include a host".to_owned());
  }
  Ok(parsed.to_string())
}

/// Trim; empty → `None`.
pub fn normalize_title(raw: &str) -> Result<Option<String>, String> {
  let title = raw.trim();
  if title.is_empty() {
    return Ok(None);
  }
  if title.chars().count() > TITLE_MAX_LEN {
    return Err(format!("Title must be at most {TITLE_MAX_LEN} characters"));
  }
  Ok(Some(title.to_owned()))
}

/// Redirect-cache state for a row.
fn cache_state(row: &links::Model) -> CachedLink {
  if row.enabled {
    CachedLink::Url(row.url.clone())
  } else {
    CachedLink::Missing
  }
}

/// One link by id (`None` when missing or on a database error).
pub async fn find(state: &AppState, id: &str) -> Option<Link> {
  links::Entity::find_by_id(id)
    .one(&state.db)
    .await
    .inspect_err(|e| eprintln!("database error: {e}"))
    .ok()
    .flatten()
}

/// Every link, newest first.
pub async fn list(state: &AppState) -> Result<Vec<Link>, DbErr> {
  links::Entity::find()
    .order_by_desc(links::Column::CreatedAt)
    .all(&state.db)
    .await
}

/// Create a link (random slug unless one is given). Returns the new row.
pub async fn create(
  state: &AppState,
  user_id: &str,
  url: &str,
  slug: &str,
  title: &str,
) -> Result<Link, String> {
  let url = normalize_url(url)?;
  let title = normalize_title(title)?;
  let custom_slug = Some(slug.trim()).filter(|s| !s.is_empty());
  if let Some(slug) = custom_slug {
    validate_slug(slug)?;
  }

  let attempts = if custom_slug.is_some() {
    1
  } else {
    GENERATED_SLUG_ATTEMPTS
  };
  for _ in 0..attempts {
    let slug = custom_slug.map_or_else(generate_slug, str::to_owned);
    let now = chrono::Utc::now().fixed_offset();
    let model = links::ActiveModel {
      id: Set(new_id()),
      slug: Set(slug.clone()),
      url: Set(url.clone()),
      title: Set(title.clone()),
      enabled: Set(true),
      created_by: Set(Some(user_id.to_owned())),
      created_at: Set(now),
      updated_at: Set(now),
    };
    match model.insert(&state.db).await {
      Ok(row) => {
        // Also overwrites a negative entry left by earlier visits to this slug.
        state.cache.put(&row.slug, &cache_state(&row)).await;
        return Ok(row);
      }
      Err(e) if is_unique_violation(&e) => {
        if custom_slug.is_some() {
          return Err(format!("Slug '{slug}' is already in use"));
        }
      }
      Err(e) => return Err(db_error(&e)),
    }
  }
  Err("Could not generate a unique slug, try again".to_owned())
}

/// Fields of an edit; `None` leaves a field unchanged.
#[derive(Debug, Default)]
pub struct LinkChanges {
  pub slug: Option<String>,
  pub url: Option<String>,
  /// Empty string clears the title.
  pub title: Option<String>,
  pub enabled: Option<bool>,
}

/// Edit url / slug / title / enabled. Returns the updated row.
pub async fn update(state: &AppState, id: &str, changes: LinkChanges) -> Result<Link, String> {
  let row = links::Entity::find_by_id(id)
    .one(&state.db)
    .await
    .map_err(|e| db_error(&e))?
    .ok_or_else(|| "Link not found (it may have been deleted)".to_owned())?;
  let old_slug = row.slug.clone();
  let mut model: links::ActiveModel = row.into();

  if let Some(raw) = changes.url.as_deref() {
    model.url = Set(normalize_url(raw)?);
  }
  let new_slug = changes.slug.as_deref().map(str::trim);
  if let Some(slug) = new_slug {
    validate_slug(slug)?;
    model.slug = Set(slug.to_owned());
  }
  if let Some(raw) = changes.title.as_deref() {
    model.title = Set(normalize_title(raw)?);
  }
  if let Some(enabled) = changes.enabled {
    model.enabled = Set(enabled);
  }
  model.updated_at = Set(chrono::Utc::now().fixed_offset());

  let row = match model.update(&state.db).await {
    Ok(row) => row,
    Err(e) if is_unique_violation(&e) => {
      return Err(format!(
        "Slug '{}' is already in use",
        new_slug.unwrap_or_default()
      ));
    }
    Err(e) => return Err(db_error(&e)),
  };

  if row.slug != old_slug {
    state.cache.invalidate(&old_slug).await;
  }
  state.cache.put(&row.slug, &cache_state(&row)).await;
  Ok(row)
}

/// Delete a link (its slug becomes free again). Returns the deleted slug.
pub async fn delete(state: &AppState, id: &str) -> Result<String, String> {
  let row = links::Entity::find_by_id(id)
    .one(&state.db)
    .await
    .map_err(|e| db_error(&e))?
    .ok_or_else(|| "Link not found (it may have been deleted)".to_owned())?;
  links::Entity::delete_by_id(&row.id)
    .exec(&state.db)
    .await
    .map_err(|e| db_error(&e))?;
  state.cache.invalidate(&row.slug).await;
  Ok(row.slug)
}

/// Redirect target for a public slug: Redis first, then Postgres (then cached).
/// `Ok(None)` for missing, disabled or malformed slugs.
pub async fn resolve(state: &AppState, slug: &str) -> Result<Option<String>, DbErr> {
  if !is_well_formed(slug) {
    return Ok(None);
  }
  let target = match state.cache.get(slug).await {
    Some(cached) => cached,
    None => {
      let row = links::Entity::find()
        .filter(links::Column::Slug.eq(slug))
        .one(&state.db)
        .await?;
      let resolved = match row {
        Some(row) if row.enabled => CachedLink::Url(row.url),
        _ => CachedLink::Missing,
      };
      state.cache.put(slug, &resolved).await;
      resolved
    }
  };
  Ok(match target {
    CachedLink::Url(url) => Some(url),
    CachedLink::Missing => None,
  })
}

/// `3 days ago`-style label for a timestamp (server-rendered, English).
pub fn time_ago(at: chrono::DateTime<chrono::FixedOffset>) -> String {
  const UNITS: [(&str, i64); 6] = [
    ("year", 365 * 24 * 3600),
    ("month", 30 * 24 * 3600),
    ("week", 7 * 24 * 3600),
    ("day", 24 * 3600),
    ("hour", 3600),
    ("minute", 60),
  ];
  let seconds = (chrono::Utc::now() - at.with_timezone(&chrono::Utc)).num_seconds();
  for (unit, size) in UNITS {
    if seconds.abs() >= size {
      let n = (seconds as f64 / size as f64).round() as i64;
      return match (unit, n) {
        ("day", 1) => "yesterday".to_owned(),
        (_, 1) => format!("1 {unit} ago"),
        (_, n) if n > 0 => format!("{n} {unit}s ago"),
        (_, n) => format!("in {} {unit}s", -n),
      };
    }
  }
  "just now".to_owned()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn url_normalization() {
    assert_eq!(
      normalize_url("  https://example.com  ").unwrap(),
      "https://example.com/"
    );
    assert_eq!(
      normalize_url("https://例え.jp/パス?q=1").unwrap(),
      "https://xn--r8jz45g.jp/%E3%83%91%E3%82%B9?q=1"
    );
    for bad in [
      "",
      "example.com",
      "javascript:alert(1)",
      "ftp://x.com",
      "https://",
    ] {
      assert!(normalize_url(bad).is_err(), "{bad} should be rejected");
    }
  }

  #[test]
  fn title_normalization() {
    assert_eq!(normalize_title("  ").unwrap(), None);
    assert_eq!(normalize_title(" Hi ").unwrap().as_deref(), Some("Hi"));
    assert!(normalize_title(&"x".repeat(256)).is_err());
  }
}
