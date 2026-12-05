//! Short-link server functions (admin only).
//!
//! Every write also updates the Redis redirect cache, so edits take effect on
//! the very next redirect.

use leptos::prelude::*;
use serde::{Deserialize, Serialize};

use crate::api::error::ApiResult;

/// A short link as the UI sees it (timestamps are RFC 3339).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkDto {
  pub id: String,
  /// Public path segment: the short link is `<origin>/<slug>`.
  pub slug: String,
  /// Redirect target.
  pub url: String,
  pub title: Option<String>,
  pub enabled: bool,
  pub created_by: Option<String>,
  pub created_at: String,
  pub updated_at: String,
}

/// Edit payload: `None` fields are left unchanged; an empty title clears it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkChanges {
  pub url: Option<String>,
  pub slug: Option<String>,
  pub title: Option<String>,
  pub enabled: Option<bool>,
}

impl LinkChanges {
  pub fn is_empty(&self) -> bool {
    *self == Self::default()
  }
}

/// Every link, newest first.
#[server(endpoint = "links/list")]
pub async fn list_links() -> ApiResult<Vec<LinkDto>> {
  imp::list().await
}

/// Create a link (random slug unless one is given).
#[server(endpoint = "links/create")]
pub async fn create_link(
  url: String,
  slug: Option<String>,
  title: Option<String>,
) -> ApiResult<LinkDto> {
  imp::create(url, slug, title).await
}

/// Edit url / slug / title / enabled.
#[server(endpoint = "links/update")]
pub async fn update_link(id: String, changes: LinkChanges) -> ApiResult<LinkDto> {
  imp::update(id, changes).await
}

/// Delete a link (its slug becomes free again).
#[server(endpoint = "links/delete")]
pub async fn delete_link(id: String) -> ApiResult<()> {
  imp::delete(id).await
}

#[cfg(feature = "ssr")]
mod imp {
  use sea_orm::{ActiveModelTrait, DbErr, EntityTrait, QueryOrder, Set};

  use super::{LinkChanges, LinkDto};
  use crate::api::auth::require_admin;
  use crate::api::error::{ApiError, ApiResult};
  use crate::server::cache::CachedLink;
  use crate::server::entities::links;
  use crate::server::id::new_id;
  use crate::server::state::app_state;
  use crate::utils::slug::{generate_slug, validate_slug};

  const URL_MAX_LEN: usize = 4096;
  const TITLE_MAX_LEN: usize = 255;
  /// Attempts at a fresh random slug before giving up (collisions are ~never).
  const GENERATED_SLUG_ATTEMPTS: usize = 5;

  impl From<links::Model> for LinkDto {
    fn from(m: links::Model) -> Self {
      Self {
        id: m.id,
        slug: m.slug,
        url: m.url,
        title: m.title,
        enabled: m.enabled,
        created_by: m.created_by,
        created_at: m.created_at.to_rfc3339(),
        updated_at: m.updated_at.to_rfc3339(),
      }
    }
  }

  fn is_unique_violation(e: &DbErr) -> bool {
    matches!(
      e.sql_err(),
      Some(sea_orm::SqlErr::UniqueConstraintViolation(_))
    )
  }

  fn slug_taken(slug: &str) -> ApiError {
    ApiError::invalid(format!("Slug '{slug}' is already in use"))
  }

  /// Trim + validate an absolute http(s) URL; returns its normalized form
  /// (ASCII-only, so it is always a valid `Location` header value).
  pub(super) fn normalize_url(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
      return Err("URL is required".to_string());
    }
    if raw.len() > URL_MAX_LEN {
      return Err(format!("URL must be at most {URL_MAX_LEN} characters"));
    }
    let parsed =
      url::Url::parse(raw).map_err(|_| "URL must be a valid absolute URL".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
      return Err("URL must start with http:// or https://".to_string());
    }
    if parsed.host_str().is_none_or(str::is_empty) {
      return Err("URL must include a host".to_string());
    }
    Ok(parsed.to_string())
  }

  /// Trim; empty → `None`.
  pub(super) fn normalize_title(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(title) = raw.map(str::trim).filter(|t| !t.is_empty()) else {
      return Ok(None);
    };
    if title.chars().count() > TITLE_MAX_LEN {
      return Err(format!("Title must be at most {TITLE_MAX_LEN} characters"));
    }
    Ok(Some(title.to_string()))
  }

  /// Redirect-cache state for a row.
  fn cache_state(row: &links::Model) -> CachedLink {
    if row.enabled {
      CachedLink::Url(row.url.clone())
    } else {
      CachedLink::Missing
    }
  }

  pub async fn list() -> ApiResult<Vec<LinkDto>> {
    require_admin().await?;
    let state = app_state();
    let rows = links::Entity::find()
      .order_by_desc(links::Column::CreatedAt)
      .all(&state.db)
      .await?;
    Ok(rows.into_iter().map(LinkDto::from).collect())
  }

  pub async fn create(
    url: String,
    slug: Option<String>,
    title: Option<String>,
  ) -> ApiResult<LinkDto> {
    let user = require_admin().await?;
    let state = app_state();
    let url = normalize_url(&url).map_err(ApiError::Invalid)?;
    let title = normalize_title(title.as_deref()).map_err(ApiError::Invalid)?;
    let custom_slug = slug.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(slug) = custom_slug {
      validate_slug(slug).map_err(ApiError::Invalid)?;
    }

    let attempts = if custom_slug.is_some() {
      1
    } else {
      GENERATED_SLUG_ATTEMPTS
    };
    for _ in 0..attempts {
      let slug = custom_slug.map_or_else(generate_slug, str::to_string);
      let now = chrono::Utc::now().fixed_offset();
      let model = links::ActiveModel {
        id: Set(new_id()),
        slug: Set(slug.clone()),
        url: Set(url.clone()),
        title: Set(title.clone()),
        enabled: Set(true),
        created_by: Set(Some(user.id.clone())),
        created_at: Set(now),
        updated_at: Set(now),
      };
      match model.insert(&state.db).await {
        Ok(row) => {
          // Also overwrites a negative entry left by earlier visits to this slug.
          state.cache.put(&row.slug, &cache_state(&row)).await;
          return Ok(row.into());
        }
        Err(e) if is_unique_violation(&e) => {
          if custom_slug.is_some() {
            return Err(slug_taken(&slug));
          }
        }
        Err(e) => return Err(e.into()),
      }
    }
    Err(ApiError::Internal(
      "Could not generate a unique slug, try again".to_owned(),
    ))
  }

  pub async fn update(id: String, changes: LinkChanges) -> ApiResult<LinkDto> {
    require_admin().await?;
    let state = app_state();
    let row = links::Entity::find_by_id(&id)
      .one(&state.db)
      .await?
      .ok_or_else(|| ApiError::invalid("Link not found"))?;
    let old_slug = row.slug.clone();
    let mut model: links::ActiveModel = row.into();

    if let Some(raw) = changes.url.as_deref() {
      model.url = Set(normalize_url(raw).map_err(ApiError::Invalid)?);
    }
    if let Some(raw) = changes.slug.as_deref() {
      let slug = raw.trim();
      validate_slug(slug).map_err(ApiError::Invalid)?;
      model.slug = Set(slug.to_string());
    }
    if changes.title.is_some() {
      model.title = Set(normalize_title(changes.title.as_deref()).map_err(ApiError::Invalid)?);
    }
    if let Some(enabled) = changes.enabled {
      model.enabled = Set(enabled);
    }
    model.updated_at = Set(chrono::Utc::now().fixed_offset());

    let row = match model.update(&state.db).await {
      Ok(row) => row,
      Err(e) if is_unique_violation(&e) => {
        return Err(slug_taken(
          changes.slug.as_deref().unwrap_or_default().trim(),
        ));
      }
      Err(e) => return Err(e.into()),
    };
    if row.slug != old_slug {
      state.cache.invalidate(&old_slug).await;
    }
    state.cache.put(&row.slug, &cache_state(&row)).await;
    Ok(row.into())
  }

  pub async fn delete(id: String) -> ApiResult<()> {
    require_admin().await?;
    let state = app_state();
    let row = links::Entity::find_by_id(&id)
      .one(&state.db)
      .await?
      .ok_or_else(|| ApiError::invalid("Link not found"))?;
    links::Entity::delete_by_id(&row.id).exec(&state.db).await?;
    state.cache.invalidate(&row.slug).await;
    Ok(())
  }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
  use super::imp::{normalize_title, normalize_url};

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
    assert_eq!(normalize_title(Some("  ")).unwrap(), None);
    assert_eq!(
      normalize_title(Some(" Hi ")).unwrap().as_deref(),
      Some("Hi")
    );
    assert!(normalize_title(Some(&"x".repeat(256))).is_err());
  }
}
