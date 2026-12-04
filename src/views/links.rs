//! The links admin UI (`/`): list with instant search, create / edit /
//! delete dialogs, enable switches.
//!
//! Data flow: the list renders on the server. Mutations call procedures
//! (server functions), then bump `version`, a signal the page reads on the
//! server, so Topcoat re-renders the page with fresh rows. Search filters the
//! rendered rows in the browser (no round trip).

use serde::Serialize;
use topcoat::{
  Result,
  context::{Cx, context},
  icon::{icon, iconify::iconify_icon},
  runtime::{Event, Expr, Signal, expr, procedure, signal},
  view::{View, attributes, component, view},
};

use crate::components::badge::{BadgeVariant, badge};
use crate::components::button::{ButtonSize, ButtonVariant, button, button_variants};
use crate::components::copy_button::{CopySize, copy_button};
use crate::components::dialog::{
  dialog, dialog_content, dialog_description, dialog_footer, dialog_header, dialog_title,
};
use crate::components::empty::empty;
use crate::components::input::input;
use crate::components::kbd::kbd;
use crate::components::label::label;
use crate::components::switch::switch;
use crate::components::toast::Toast;
use crate::components::tooltip::{tooltip, tooltip_content};
use crate::features::auth::{public_origin, require_admin};
use crate::features::links::{self, LinkChanges};
use crate::state::AppState;

/// Input-group shell: a bordered row holding an addon and a borderless input.
const GROUP: &str = "flex h-9 w-full min-w-0 items-center rounded-lg border border-border \
  transition-colors focus-within:ring-2 focus-within:ring-ring focus-within:ring-offset-2 \
  focus-within:ring-offset-background has-[input[aria-invalid=true]]:border-destructive";
const GROUP_INPUT: &str = "h-full min-w-0 flex-1 bg-transparent px-2.5 text-sm outline-none \
  placeholder:text-muted-foreground";
/// Native `pattern` for slugs (mirrors `utils::slug::is_well_formed`).
const SLUG_PATTERN: &str = "[A-Za-z0-9_\\-]{1,64}";

// ---------------------------------------------------------------------------
// Procedures (each has its own HTTP endpoint: always re-check admin access)
// ---------------------------------------------------------------------------

/// Create a link. `Ok(Ok(slug))` on success, `Ok(Err(message))` for input errors.
#[procedure]
async fn create_link(
  cx: &Cx,
  url: String,
  slug: String,
  title: String,
) -> Result<std::result::Result<String, String>> {
  let user = require_admin(cx).await?;
  let state = context::<AppState>(cx);
  Ok(
    links::create(state, &user.id, &url, &slug, &title)
      .await
      .map(|row| row.slug),
  )
}

/// Save the edit dialog. Only fields that differ from the stored row change.
#[procedure]
async fn save_link(
  cx: &Cx,
  id: String,
  slug: String,
  url: String,
  title: String,
  enabled: bool,
) -> Result<std::result::Result<String, String>> {
  require_admin(cx).await?;
  let state = context::<AppState>(cx);
  let Some(row) = links::find(state, &id).await else {
    return Ok(Err("Link not found (it may have been deleted)".to_owned()));
  };
  let changes = LinkChanges {
    slug: (slug.trim() != row.slug).then(|| slug.trim().to_owned()),
    url: (url.trim() != row.url).then(|| url.trim().to_owned()),
    title: (title.trim() != row.title.as_deref().unwrap_or_default())
      .then(|| title.trim().to_owned()),
    enabled: (enabled != row.enabled).then_some(enabled),
  };
  Ok(links::update(state, &id, changes).await.map(|row| row.slug))
}

/// Flip a link's enabled state. Returns its slug.
#[procedure]
async fn set_link_enabled(
  cx: &Cx,
  id: String,
  enabled: bool,
) -> Result<std::result::Result<String, String>> {
  require_admin(cx).await?;
  let state = context::<AppState>(cx);
  let changes = LinkChanges {
    enabled: Some(enabled),
    ..LinkChanges::default()
  };
  Ok(links::update(state, &id, changes).await.map(|row| row.slug))
}

/// Delete a link. Returns its slug.
#[procedure]
async fn delete_link(cx: &Cx, id: String) -> Result<std::result::Result<String, String>> {
  require_admin(cx).await?;
  let state = context::<AppState>(cx);
  Ok(links::delete(state, &id).await)
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

/// One row's data for the template.
#[derive(Serialize)]
struct Row {
  id: String,
  slug: String,
  url: String,
  title: String,
  enabled: bool,
  short_url: String,
  short_display: String,
  /// Lower-cased `slug url title`, matched against the search box.
  haystack: String,
  created_iso: String,
  created_ago: String,
}

/// The whole links section for an admin. Reads `version` on the server so
/// bumping it after a write re-renders the page with fresh data.
#[component]
pub async fn links_section(cx: &Cx, toast: &Signal<Toast>) -> Result<impl View> {
  let version = signal(cx, || 0usize);
  let _ = version.get();
  let state = context::<AppState>(cx);
  let origin = public_origin(cx);
  let host = origin
    .split_once("://")
    .map_or(origin.as_str(), |(_, host)| host)
    .to_owned();

  let loaded = links::list(state).await;

  // Search box (filters rows in the browser).
  let search = signal(cx, String::new);
  // Runtime strings are wrapper objects in the browser: unwrap with
  // `toString()`, and rebuild one of the same class for the result.
  let query: Expr<String> = expr!({
    let s = search.get();
    raw!(
      "new (${s}.constructor)(${s}.toString().trim().toLowerCase())",
      s.trim().to_lowercase()
    )
  });

  // Create dialog.
  let create_open = signal(cx, || false);
  let c_url = signal(cx, String::new);
  let c_slug = signal(cx, String::new);
  let c_title = signal(cx, String::new);
  let c_error = signal(cx, String::new);
  let c_pending = signal(cx, || false);
  let created = signal(cx, String::new);

  // Edit dialog (filled from the clicked row).
  let edit_open = signal(cx, || false);
  let e_id = signal(cx, String::new);
  let e_slug = signal(cx, String::new);
  let e_url = signal(cx, String::new);
  let e_title = signal(cx, String::new);
  let e_enabled = signal(cx, || true);
  let e_orig_slug = signal(cx, String::new);
  let e_orig_url = signal(cx, String::new);
  let e_orig_title = signal(cx, String::new);
  let e_orig_enabled = signal(cx, || true);
  let e_error = signal(cx, String::new);
  let e_pending = signal(cx, || false);

  // Delete confirmation.
  let delete_open = signal(cx, || false);
  let d_id = signal(cx, String::new);
  let d_slug = signal(cx, String::new);
  let d_pending = signal(cx, || false);

  let rows = match &loaded {
    Ok(list) => list
      .iter()
      .map(|l| {
        let title = l.title.clone().unwrap_or_default();
        Row {
          id: l.id.clone(),
          haystack: format!("{} {} {}", l.slug, l.url, title).to_lowercase(),
          short_url: format!("{origin}/{}", l.slug),
          short_display: format!("{host}/{}", l.slug),
          slug: l.slug.clone(),
          url: l.url.clone(),
          title,
          enabled: l.enabled,
          created_iso: l.created_at.to_rfc3339(),
          created_ago: links::time_ago(l.created_at),
        }
      })
      .collect::<Vec<_>>(),
    Err(_) => Vec::new(),
  };
  let count = rows.len();
  let load_error = loaded
    .as_ref()
    .err()
    .map(ToString::to_string)
    .unwrap_or_default();
  let origin_for_create = origin.clone();

  Ok(view! {
    <section class="rise space-y-3" style="animation-delay: 60ms">
        <div class="flex flex-wrap items-center justify-between gap-3">
            <h2 class="flex items-center gap-2 text-lg font-semibold tracking-tight">
                "Links"
                if loaded.is_ok() {
                    badge(variant: BadgeVariant::Secondary, (count))
                }
            </h2>
            <div class="flex items-center gap-1.5">
                <div class=(topcoat::view::class!(GROUP, "w-56 sm:w-64"))>
                    <span class="pl-3 text-muted-foreground">
                        icon(
                            data: iconify_icon!("lucide:search"),
                            attrs: attributes! { class="size-4" }
                        )
                    </span>
                    <input
                        id="link-search"
                        data-search=""
                        type="search"
                        placeholder="Search links"
                        aria-label="Search links"
                        autocomplete="off"
                        class=(GROUP_INPUT)
                        :value=$(search.get())
                        @input=$(|e: Event| search.set(e.target.value))
                    >
                    <span
                        class="pr-2 max-sm:hidden"
                        :hidden=$(!search.get().is_empty())
                    >
                        kbd("/")
                    </span>
                </div>
                tooltip(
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
                    tooltip_content("Refresh")
                )
                button(
                    attrs: attributes! {
                        type="button"
                        @click=$(|_e: Event| {
                            c_url.set("".to_owned());
                            c_slug.set("".to_owned());
                            c_title.set("".to_owned());
                            c_error.set("".to_owned());
                            created.set("".to_owned());
                            create_open.set(true);
                        })
                    },
                    icon(
                        data: iconify_icon!("lucide:plus"),
                        attrs: attributes! { class="size-4" }
                    )
                    "Shorten"
                )
            </div>
        </div>

        <div class="overflow-hidden rounded-2xl border bg-card">
            if loaded.is_err() {
                empty(
                    icon_data: iconify_icon!("lucide:triangle-alert"),
                    title: "Couldn't load links",
                    description: Some(load_error.as_str()),
                    button(
                        variant: ButtonVariant::Outline,
                        attrs: attributes! { type="button" @click=$(|_e: Event| version.increment()) },
                        "Try again"
                    )
                )
            } else if rows.is_empty() {
                empty(
                    icon_data: iconify_icon!("lucide:link-2-off"),
                    title: "No links yet",
                    description: Some("Shorten your first URL to get started."),
                    button(
                        attrs: attributes! {
                            type="button"
                            @click=$(|_e: Event| {
                                created.set("".to_owned());
                                create_open.set(true);
                            })
                        },
                        icon(
                            data: iconify_icon!("lucide:plus"),
                            attrs: attributes! { class="size-4" }
                        )
                        "Shorten a link"
                    )
                )
            } else {
                <ul class="filter-list divide-y">
                    #[key(row.id.clone())]
                    for row in rows {
                        let id = row.id.clone();
                        let slug = row.slug.clone();
                        let url = row.url.clone();
                        let title = row.title.clone();
                        let enabled = row.enabled;
                        let haystack = row.haystack.clone();
                        <li
                            id=(format!("link-{}", row.id))
                            class="group flex items-start gap-3 px-4 py-3.5 transition-colors hover:bg-muted/40 sm:px-5"
                            :hidden=$(!haystack.contains(query.trim()))
                        >
                            <div
                                class=(if row.enabled {
                                    "min-w-0 flex-1 space-y-1"
                                } else {
                                    "min-w-0 flex-1 space-y-1 opacity-55"
                                })
                            >
                                <div class="flex min-w-0 items-center gap-1.5">
                                    <a
                                        href=(&row.short_url)
                                        target="_blank"
                                        rel="noopener noreferrer"
                                        class="truncate font-mono text-sm font-medium text-primary hover:underline"
                                        title=(&row.short_url)
                                    >
                                        (&row.short_display)
                                    </a>
                                    copy_button(text: &row.short_url, size: CopySize::Xs)
                                    if !row.enabled {
                                        badge(
                                            variant: BadgeVariant::Outline,
                                            attrs: attributes! { class="shrink-0" },
                                            "Disabled"
                                        )
                                    }
                                </div>
                                if !row.title.is_empty() {
                                    <p class="truncate text-sm">(&row.title)</p>
                                }
                                <div
                                    class="flex min-w-0 items-center gap-1 text-xs text-muted-foreground"
                                >
                                    icon(
                                        data: iconify_icon!("lucide:corner-down-right"),
                                        attrs: attributes! { class="size-3 shrink-0" }
                                    )
                                    <a
                                        href=(&row.url)
                                        target="_blank"
                                        rel="noopener noreferrer"
                                        class="truncate hover:text-foreground hover:underline"
                                        title=(&row.url)
                                    >
                                        (&row.url)
                                    </a>
                                    <span
                                        class="shrink-0 before:mx-1 before:content-['·']"
                                        title=(&row.created_iso)
                                    >
                                        (&row.created_ago)
                                    </span>
                                </div>
                            </div>

                            <div class="flex shrink-0 items-center gap-0.5 pt-0.5">
                                tooltip(
                                    attrs: attributes! { class="mr-1.5" },
                                    switch(
                                        attrs: attributes! {
                                            aria-label=(if row.enabled {
                                                "Disable link"
                                            } else {
                                                "Enable link"
                                            })
                                            :checked=(Expr::from(row.enabled).dynamic())
                                            @change=$(async |e: Event| {
                                                let on = e.target.checked;
                                                let result = set_link_enabled(id.clone(), on).await;
                                                if result.is_ok() {
                                                    let slug = result.unwrap();
                                                    toast.set(
                                                        Toast {
                                                            seq: toast.get().seq + 1,
                                                            kind: "success".to_owned(),
                                                            title: if on {
                                                                "Link enabled".to_owned()
                                                            } else {
                                                                "Link disabled".to_owned()
                                                            },
                                                            description: slug,
                                                        },
                                                    );
                                                } else {
                                                    toast.set(
                                                        Toast {
                                                            seq: toast.get().seq + 1,
                                                            kind: "error".to_owned(),
                                                            title: "Could not update link".to_owned(),
                                                            description: result.unwrap_err(),
                                                        },
                                                    );
                                                }
                                                version.increment();
                                            })
                                        }
                                    )
                                    tooltip_content(
                                        if row.enabled {
                                            "Enabled — redirecting"
                                        } else {
                                            "Disabled — shows 404"
                                        }
                                    )
                                )
                                button(
                                    variant: ButtonVariant::Ghost,
                                    size: ButtonSize::Icon,
                                    attrs: attributes! {
                                        type="button"
                                        class="[&]:size-8"
                                        aria-label="Edit link"
                                        @click=$(|_e: Event| {
                                            e_id.set(id.clone());
                                            e_slug.set(slug.clone());
                                            e_url.set(url.clone());
                                            e_title.set(title.clone());
                                            e_enabled.set(enabled);
                                            e_orig_slug.set(slug.clone());
                                            e_orig_url.set(url.clone());
                                            e_orig_title.set(title.clone());
                                            e_orig_enabled.set(enabled);
                                            e_error.set("".to_owned());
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
                                        aria-label="Delete link"
                                        @click=$(|_e: Event| {
                                            d_id.set(id.clone());
                                            d_slug.set(slug.clone());
                                            delete_open.set(true);
                                        })
                                    },
                                    icon(
                                        data: iconify_icon!("lucide:trash-2"),
                                        attrs: attributes! { class="size-4" }
                                    )
                                )
                            </div>
                        </li>
                    }
                </ul>
                <div class="filter-empty">
                    empty(
                        icon_data: iconify_icon!("lucide:search"),
                        title: "No matches",
                        <p class="-mt-2 text-sm text-muted-foreground">
                            "Nothing matches “"
                            $(search.get().trim().to_owned())
                            "”."
                        </p>
                        button(
                            variant: ButtonVariant::Outline,
                            attrs: attributes! {
                                type="button"
                                @click=$(|_e: Event| search.set("".to_owned()))
                            },
                            "Clear search"
                        )
                    )
                </div>
            }
        </div>
    </section>

    // ---------------- Create ----------------
    dialog(
        open: $(create_open.get()),
        attrs: attributes! {
            id="create-link-dialog"
            aria-labelledby="create-link-title"
            @keydown=$(|e: Event| if e.key == "Escape" {
                create_open.set(false);
            })
            @click=$(|e: Event| if e.target.id == "create-link-dialog" {
                create_open.set(false);
            })
        },
        dialog_content(
            attrs: attributes! { class="max-h-[90svh] overflow-y-auto" },
            dialog_header(
                dialog_title(
                    attrs: attributes! { id="create-link-title" },
                    "Shorten a link"
                )
                dialog_description(
                    "Paste a long URL. Leave the slug empty for a random one — you can edit it any time."
                )
            )
            <form
                id="create-link-form"
                class="space-y-4"
                @submit=$(async |e: Event| {
                    e.prevent_default();
                    if !c_pending.get() {
                        c_pending.set(true);
                        c_error.set("".to_owned());
                        let result = create_link(
                            c_url.get(),
                            c_slug.get(),
                            c_title.get(),
                        ).await;
                        c_pending.set(false);
                        if result.is_ok() {
                            let slug = result.unwrap();
                            let _js = raw!(
                                "navigator.clipboard?.writeText(${origin_for_create} + '/' + ${slug})",
                                (),
                            );
                            created.set(slug);
                            c_url.set("".to_owned());
                            c_slug.set("".to_owned());
                            c_title.set("".to_owned());
                            toast.set(
                                Toast {
                                    seq: toast.get().seq + 1,
                                    kind: "success".to_owned(),
                                    title: "Short link created and copied".to_owned(),
                                    description: "".to_owned(),
                                },
                            );
                            version.increment();
                        } else {
                            let message = result.unwrap_err();
                            c_error.set(message.clone());
                            toast.set(
                                Toast {
                                    seq: toast.get().seq + 1,
                                    kind: "error".to_owned(),
                                    title: "Could not create link".to_owned(),
                                    description: message,
                                },
                            );
                        }
                    }
                })
            >
                <div class=(topcoat::view::class!(GROUP, "h-10"))>
                    <span class="pl-3 text-muted-foreground">
                        icon(
                            data: iconify_icon!("lucide:link"),
                            attrs: attributes! { class="size-4" }
                        )
                    </span>
                    <input
                        type="url"
                        inputmode="url"
                        required=""
                        autocomplete="off"
                        spellcheck="false"
                        placeholder="https://example.com/a/very/long/url"
                        aria-label="Destination URL"
                        class=(GROUP_INPUT)
                        :value=$(c_url.get())
                        @input=$(|e: Event| c_url.set(e.target.value))
                    >
                </div>
                <div class="grid gap-4 sm:grid-cols-2">
                    <div class="space-y-1.5">
                        label(
                            attrs: attributes! { for="create-slug" },
                            "Custom slug "
                            <span class="font-normal text-muted-foreground">
                                "(optional)"
                            </span>
                        )
                        <div class=(GROUP)>
                            <span
                                class="max-w-40 truncate pl-3 font-mono text-xs text-muted-foreground"
                            >
                                (&host)
                                "/"
                            </span>
                            <input
                                id="create-slug"
                                class=(topcoat::view::class!(GROUP_INPUT, "pl-0.5 font-mono"))
                                autocomplete="off"
                                spellcheck="false"
                                maxlength="64"
                                pattern=(SLUG_PATTERN)
                                title="1–64 letters, digits, '-' or '_'"
                                placeholder="random"
                                :value=$(c_slug.get())
                                @input=$(|e: Event| c_slug.set(e.target.value))
                            >
                        </div>
                    </div>
                    <div class="space-y-1.5">
                        label(
                            attrs: attributes! { for="create-title" },
                            "Title "
                            <span class="font-normal text-muted-foreground">
                                "(optional)"
                            </span>
                        )
                        input(
                            attrs: attributes! {
                                id="create-title"
                                maxlength="255"
                                autocomplete="off"
                                placeholder="What is this link for?"
                                :value=$(c_title.get())
                                @input=$(|e: Event| c_title.set(e.target.value))
                            }
                        )
                    </div>
                </div>
                <p class="text-xs text-destructive" :hidden=$(c_error.get().is_empty())>
                    $(c_error.get())
                </p>
            </form>

            <div
                class="rise flex items-center gap-2 rounded-xl border border-primary/25 bg-primary/5 py-2 pr-2 pl-4"
                :hidden=$(created.get().is_empty())
            >
                <div class="min-w-0 flex-1">
                    <p class="text-xs text-muted-foreground">"Your short link"</p>
                    <a
                        :href=$((origin.clone(), "/", created.get()))
                        target="_blank"
                        rel="noopener noreferrer"
                        class="block truncate font-mono text-sm font-medium text-primary hover:underline"
                    >
                        (&host)
                        "/"
                        $(created.get())
                    </a>
                </div>
                <a
                    :href=$((origin.clone(), "/", created.get()))
                    target="_blank"
                    rel="noopener noreferrer"
                    aria-label="Open short link"
                    class=(button_variants(ButtonVariant::Outline, ButtonSize::Icon))
                >
                    icon(
                        data: iconify_icon!("lucide:external-link"),
                        attrs: attributes! { class="size-4" }
                    )
                </a>
                button(
                    variant: ButtonVariant::Ghost,
                    size: ButtonSize::Icon,
                    attrs: attributes! {
                        type="button"
                        aria-label="Dismiss"
                        @click=$(|_e: Event| created.set("".to_owned()))
                    },
                    icon(
                        data: iconify_icon!("lucide:x"),
                        attrs: attributes! { class="size-4" }
                    )
                )
            </div>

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
                        form="create-link-form"
                        :disabled=$(if c_pending.get() {
                            true
                        } else {
                            c_url.get().trim().is_empty()
                        })
                    },
                    <span class="contents" :hidden=$(!c_pending.get())>
                        icon(
                            data: iconify_icon!("lucide:loader-circle"),
                            attrs: attributes! { class="size-4 animate-spin" }
                        )
                    </span>
                    "Shorten"
                )
            )
        )
    )

    // ---------------- Edit ----------------
    dialog(
        open: $(edit_open.get()),
        attrs: attributes! {
            id="edit-link-dialog"
            aria-labelledby="edit-link-title"
            @keydown=$(|e: Event| if e.key == "Escape" {
                edit_open.set(false);
            })
            @click=$(|e: Event| if e.target.id == "edit-link-dialog" {
                edit_open.set(false);
            })
        },
        dialog_content(
            dialog_header(
                dialog_title(attrs: attributes! { id="edit-link-title" }, "Edit link")
                dialog_description(
                    "Changes apply to the very next visit of the short link."
                )
            )
            <form
                id="edit-link-form"
                class="space-y-4"
                @submit=$(async |e: Event| {
                    e.prevent_default();
                    if !e_pending.get() {
                        e_pending.set(true);
                        e_error.set("".to_owned());
                        let result = save_link(
                            e_id.get(),
                            e_slug.get(),
                            e_url.get(),
                            e_title.get(),
                            e_enabled.get(),
                        ).await;
                        e_pending.set(false);
                        if result.is_ok() {
                            edit_open.set(false);
                            toast.set(
                                Toast {
                                    seq: toast.get().seq + 1,
                                    kind: "success".to_owned(),
                                    title: "Link updated".to_owned(),
                                    description: "".to_owned(),
                                },
                            );
                            version.increment();
                        } else {
                            let message = result.unwrap_err();
                            e_error.set(message.clone());
                            toast.set(
                                Toast {
                                    seq: toast.get().seq + 1,
                                    kind: "error".to_owned(),
                                    title: "Could not update link".to_owned(),
                                    description: message,
                                },
                            );
                        }
                    }
                })
            >
                <div class="space-y-1.5">
                    label(attrs: attributes! { for="edit-slug" }, "Slug")
                    <div class=(GROUP)>
                        <span
                            class="max-w-48 truncate pl-3 font-mono text-xs text-muted-foreground"
                        >
                            (&host)
                            "/"
                        </span>
                        <input
                            id="edit-slug"
                            class=(topcoat::view::class!(GROUP_INPUT, "pl-0.5 font-mono"))
                            autocomplete="off"
                            spellcheck="false"
                            maxlength="64"
                            required=""
                            pattern=(SLUG_PATTERN)
                            title="1–64 letters, digits, '-' or '_'"
                            :value=$(e_slug.get())
                            @input=$(|e: Event| e_slug.set(e.target.value))
                        >
                    </div>
                    <p
                        class="text-xs text-muted-foreground"
                        :hidden=$(if e_slug.get().trim().is_empty() {
                            true
                        } else {
                            e_slug.get().trim() == e_orig_slug.get().trim()
                        })
                    >
                        "The old slug "
                        <span class="font-mono">
                            "/"
                            $(e_orig_slug.get())
                        </span>
                        " will stop working."
                    </p>
                </div>
                <div class="space-y-1.5">
                    label(attrs: attributes! { for="edit-url" }, "Destination URL")
                    input(
                        attrs: attributes! {
                            id="edit-url"
                            type="url"
                            inputmode="url"
                            required=""
                            autocomplete="off"
                            spellcheck="false"
                            :value=$(e_url.get())
                            @input=$(|e: Event| e_url.set(e.target.value))
                        }
                    )
                </div>
                <div class="space-y-1.5">
                    label(
                        attrs: attributes! { for="edit-title" },
                        "Title "
                        <span class="font-normal text-muted-foreground">
                            "(optional)"
                        </span>
                    )
                    input(
                        attrs: attributes! {
                            id="edit-title"
                            maxlength="255"
                            autocomplete="off"
                            :value=$(e_title.get())
                            @input=$(|e: Event| e_title.set(e.target.value))
                        }
                    )
                </div>
                <label
                    class="flex cursor-pointer items-center justify-between gap-4 rounded-xl border px-4 py-3"
                >
                    <span class="space-y-0.5">
                        <span class="block text-sm font-medium">"Enabled"</span>
                        <span class="block text-xs text-muted-foreground">
                            "Disabled links show a 404 page instead of redirecting."
                        </span>
                    </span>
                    switch(
                        attrs: attributes! {
                            :checked=$(e_enabled.get())
                            @change=$(|e: Event| e_enabled.set(e.target.checked))
                        }
                    )
                </label>
                <p class="text-xs text-destructive" :hidden=$(e_error.get().is_empty())>
                    $(e_error.get())
                </p>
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
                        form="edit-link-form"
                        :disabled=$(if e_pending.get() {
                            true
                        } else if e_url.get().trim().is_empty() {
                            true
                        } else if e_slug.get().trim().is_empty() {
                            true
                        } else if e_slug.get().trim() != e_orig_slug.get().trim() {
                            false
                        } else if e_url.get().trim() != e_orig_url.get().trim() {
                            false
                        } else if e_title.get().trim() != e_orig_title.get().trim() {
                            false
                        } else {
                            e_enabled.get() == e_orig_enabled.get()
                        })
                    },
                    <span class="contents" :hidden=$(!e_pending.get())>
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

    // ---------------- Delete ----------------
    dialog(
        open: $(delete_open.get()),
        attrs: attributes! {
            id="delete-link-dialog"
            role="alertdialog"
            aria-labelledby="delete-link-title"
            @keydown=$(|e: Event| if e.key == "Escape" {
                if !d_pending.get() {
                    delete_open.set(false);
                }
            })
        },
        dialog_content(
            dialog_header(
                dialog_title(
                    attrs: attributes! { id="delete-link-title" },
                    "Delete this link?"
                )
                dialog_description(
                    <span class="font-mono text-foreground">
                        (&host)
                        "/"
                        $(d_slug.get())
                    </span>
                    " will stop working immediately and the slug becomes free to reuse. This can't be \
                             undone — disable the link instead if you might need it again."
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
                            let result = delete_link(d_id.get()).await;
                            d_pending.set(false);
                            if result.is_ok() {
                                delete_open.set(false);
                                toast.set(
                                    Toast {
                                        seq: toast.get().seq + 1,
                                        kind: "success".to_owned(),
                                        title: "Link deleted".to_owned(),
                                        description: result.unwrap(),
                                    },
                                );
                                version.increment();
                            } else {
                                toast.set(
                                    Toast {
                                        seq: toast.get().seq + 1,
                                        kind: "error".to_owned(),
                                        title: "Could not delete link".to_owned(),
                                        description: result.unwrap_err(),
                                    },
                                );
                            }
                        })
                    },
                    <span class="contents" :hidden=$(!d_pending.get())>
                        icon(
                            data: iconify_icon!("lucide:loader-circle"),
                            attrs: attributes! { class="size-4 animate-spin" }
                        )
                    </span>
                    "Delete"
                )
            )
        )
    )
})
}
