//! Short-link list, row and dialogs.
//!
//! Cache use (leptos-fetch), mirroring the old TanStack setup:
//! - The list is `links_query()`. Writes patch it in place with
//!   `update_query` (the server returns the saved row), so there's no
//!   refetch round trip.
//! - Toggling `enabled` is optimistic: the cache flips first and rolls back
//!   if the server refuses.

use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;

use crate::api::error::ApiResult;
use crate::api::links::{LinkChanges, LinkDto, create_link, delete_link, update_link};
use crate::components::copy_button::CopyButton;
use crate::components::ui::alert_dialog::{
  AlertDialog, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
};
use crate::components::ui::badge::{Badge, BadgeVariant};
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::components::ui::dialog::{
  Dialog, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
};
use crate::components::ui::empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle};
use crate::components::ui::icon::*;
use crate::components::ui::input::Input;
use crate::components::ui::input_group::{
  AddonAlign, InputGroup, InputGroupAddon, InputGroupInput, InputGroupText,
};
use crate::components::ui::kbd::Kbd;
use crate::components::ui::label::Label;
use crate::components::ui::skeleton::Skeleton;
use crate::components::ui::spinner::Spinner;
use crate::components::ui::switch::Switch;
use crate::components::ui::toast::use_toasts;
use crate::components::ui::tooltip::Tooltip;
use crate::queries::links_query;
use crate::utils::browser::{
  copy_to_clipboard, current_host, short_url, short_url_display, time_ago,
};
use crate::utils::slug::validate_slug;

/// Apply `f` to the cached link list (no-op when it isn't loaded).
fn patch_links(client: QueryClient, f: impl FnOnce(&mut Vec<LinkDto>)) {
  client.update_query(
    links_query(),
    (),
    |cached: Option<&mut ApiResult<Vec<LinkDto>>>| {
      if let Some(Ok(links)) = cached {
        f(links);
      }
    },
  );
}

fn replace_in_cache(client: QueryClient, link: LinkDto) {
  patch_links(client, |links| {
    if let Some(slot) = links.iter_mut().find(|l| l.id == link.id) {
      *slot = link;
    }
  });
}

/// `None` while typing nothing; the message for an invalid slug.
fn slug_error(slug: &str) -> Option<String> {
  if slug.is_empty() {
    None
  } else {
    validate_slug(slug).err()
  }
}

#[component]
pub fn LinkList(#[prop(into)] on_add: Callback<()>) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let links = client.resource(links_query(), || ());
  // Refresh state is tracked locally: set on click, cleared when the refetch
  // settles (value updates, ok or err). Previously this used
  // `subscribe_is_fetching`, which stayed stuck at `true` after hydration even
  // though the list had loaded. SSR and the first client paint both render
  // idle, so hydration matches.
  let manual = RwSignal::new(false);
  let fetching = Signal::derive(move || manual.get());
  Effect::new(move |_| {
    // Only clear on a settled value: a transition to `None` means a fetch is
    // in flight, so keep spinning.
    let v = links.get();
    if v.is_some() && manual.get_untracked() {
      manual.set(false);
    }
  });

  let search = RwSignal::new(String::new());
  let search_ref = NodeRef::<html::Input>::new();
  let editing = RwSignal::new(None::<LinkDto>);
  let deleting = RwSignal::new(None::<LinkDto>);
  let toggling = RwSignal::new(None::<String>);

  // `/` focuses search (unless typing somewhere already).
  #[cfg(feature = "hydrate")]
  {
    use leptos::wasm_bindgen::JsCast;
    let handle = window_event_listener(leptos::ev::keydown, move |ev| {
      if ev.key() != "/" || ev.meta_key() || ev.ctrl_key() || ev.alt_key() {
        return;
      }
      let typing = ev
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .and_then(|el| {
          el.closest("input, textarea, [contenteditable=\"true\"], [role=\"dialog\"]")
            .ok()
            .flatten()
        })
        .is_some();
      if !typing && let Some(input) = search_ref.get_untracked() {
        ev.prevent_default();
        let _ = input.focus();
      }
    });
    on_cleanup(move || handle.remove());
  }

  let toggle = move |link: LinkDto, enabled: bool| {
    toggling.set(Some(link.id.clone()));
    // Optimistic flip; rolled back on error.
    replace_in_cache(
      client,
      LinkDto {
        enabled,
        ..link.clone()
      },
    );
    spawn_local(async move {
      let changes = LinkChanges {
        enabled: Some(enabled),
        ..Default::default()
      };
      match update_link(link.id.clone(), changes).await {
        Ok(updated) => {
          let msg = format!(
            "/{} {}",
            updated.slug,
            if updated.enabled {
              "enabled"
            } else {
              "disabled"
            }
          );
          replace_in_cache(client, updated);
          toasts.success(&msg);
        }
        Err(e) => {
          replace_in_cache(client, link);
          toasts.error_with("Could not update link", &e.to_string());
        }
      }
      toggling.set(None);
    });
  };

  let count = move || links.get().and_then(|r| r.ok()).map(|l| l.len());

  view! {
    <section class="rise space-y-3" style="animation-delay: 60ms">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h2 class="flex items-center gap-2 text-lg font-semibold tracking-tight">
          "Links"
          <Transition>{move || count().map(|n| view! { <Badge variant=BadgeVariant::Secondary>{n}</Badge> })}</Transition>
        </h2>
        <div class="flex w-full min-w-0 items-center gap-1.5 sm:w-auto">
          <InputGroup class="min-w-0 flex-1 sm:w-64 sm:flex-none">
            <InputGroupAddon>
              <Icon icon=LuSearch />
            </InputGroupAddon>
            <InputGroupInput
              value=search
              node_ref=search_ref
              attr:r#type="search"
              attr:placeholder="Search links"
              attr:aria-label="Search links"
            />
            <Show when=move || search.read().is_empty()>
              <InputGroupAddon align=AddonAlign::InlineEnd class="max-sm:hidden">
                <Kbd>"/"</Kbd>
              </InputGroupAddon>
            </Show>
          </InputGroup>
          <Button
            variant=ButtonVariant::Ghost
            size=ButtonSize::Icon
            attr:aria-label="Refresh"
            disabled=fetching
            on:click=move |_| {
              manual.set(true);
              client.invalidate_query(links_query(), ());
            }
          >
            <Icon
              icon=LuRefreshCw
              class=Signal::derive(move || if fetching.get() { "animate-spin motion-reduce:animate-none".to_owned() } else { String::new() })
            />
          </Button>
          <Button class="shrink-0" on:click=move |_| on_add.run(())>
            <Icon icon=LuPlus />
            "Shorten"
          </Button>
        </div>
      </div>

      <div class="overflow-hidden rounded-2xl border bg-card">
        <Transition fallback=LinkListSkeleton>
          {move || Suspend::new(async move {
            match links.await {
              Err(e) => {
                view! {
                  <Empty class="py-12">
                    <EmptyHeader>
                      <EmptyMedia>
                        <Icon icon=LuTriangleAlert />
                      </EmptyMedia>
                      <EmptyTitle>"Couldn't load links"</EmptyTitle>
                      <EmptyDescription>{e.to_string()}</EmptyDescription>
                    </EmptyHeader>
                    <Button variant=ButtonVariant::Outline on:click=move |_| {
                      client.invalidate_query(links_query(), ());
                    }>
                      "Try again"
                    </Button>
                  </Empty>
                }
                  .into_any()
              }
              Ok(all) if all.is_empty() => {
                view! {
                  <Empty class="py-12">
                    <EmptyHeader>
                      <EmptyMedia>
                        <Icon icon=LuLink2Off />
                      </EmptyMedia>
                      <EmptyTitle>"No links yet"</EmptyTitle>
                      <EmptyDescription>"Shorten your first URL to get started."</EmptyDescription>
                    </EmptyHeader>
                    <Button on:click=move |_| on_add.run(())>
                      <Icon icon=LuPlus />
                      "Shorten a link"
                    </Button>
                  </Empty>
                }
                  .into_any()
              }
              Ok(all) => {
                let all = StoredValue::new(all);
                let filtered = Memo::new(move |_| {
                  let q = search.get().trim().to_lowercase();
                  all
                    .read_value()
                    .iter()
                    .filter(|l| {
                      q.is_empty()
                        || [l.slug.as_str(), l.url.as_str(), l.title.as_deref().unwrap_or("")]
                          .iter()
                          .any(|f| f.to_lowercase().contains(&q))
                    })
                    .cloned()
                    .collect::<Vec<_>>()
                });
                view! {
                  <Show
                    when=move || !filtered.read().is_empty()
                    fallback=move || {
                      view! {
                        <Empty class="py-12">
                          <EmptyHeader>
                            <EmptyMedia>
                              <Icon icon=LuSearch />
                            </EmptyMedia>
                            <EmptyTitle>"No matches"</EmptyTitle>
                            <EmptyDescription>
                              "Nothing matches “" {move || search.get().trim().to_owned()} "”."
                            </EmptyDescription>
                          </EmptyHeader>
                          <Button variant=ButtonVariant::Outline on:click=move |_| search.set(String::new())>
                            "Clear search"
                          </Button>
                        </Empty>
                      }
                    }
                  >
                    <ul class="divide-y">
                      <For each=move || filtered.get() key=|l| (l.id.clone(), l.updated_at.clone(), l.enabled) let:link>
                        {
                          let id = link.id.clone();
                          view! {
                            <LinkRow
                              link=link.clone()
                              toggling=Signal::derive(move || toggling.read().as_deref() == Some(id.as_str()))
                              on_toggle={
                                let link = link.clone();
                                move |enabled| toggle(link.clone(), enabled)
                              }
                              on_edit={
                                let link = link.clone();
                                move |()| editing.set(Some(link.clone()))
                              }
                              on_delete={
                                let link = link.clone();
                                move |()| deleting.set(Some(link.clone()))
                              }
                            />
                          }
                        }
                      </For>
                    </ul>
                  </Show>
                }
                  .into_any()
              }
            }
          })}
        </Transition>
      </div>
    </section>

    <EditLinkDialog link=editing />
    <DeleteLinkDialog link=deleting />
  }
}

#[component]
fn LinkListSkeleton() -> impl IntoView {
  view! {
    <ul class="divide-y" aria-busy="true">
      {(0..3)
        .map(|_| {
          view! {
            <li class="flex items-center gap-3 px-5 py-4">
              <div class="flex-1 space-y-2">
                <Skeleton class="h-4 w-40" />
                <Skeleton class="h-3 w-72 max-w-full" />
              </div>
              <Skeleton class="h-5 w-9 rounded-full" />
            </li>
          }
        })
        .collect_view()}
    </ul>
  }
}

#[component]
fn LinkRow(
  link: LinkDto,
  #[prop(into)] toggling: Signal<bool>,
  #[prop(into)] on_toggle: Callback<bool>,
  #[prop(into)] on_edit: Callback<()>,
  #[prop(into)] on_delete: Callback<()>,
) -> impl IntoView {
  let url = short_url(&link.slug);
  let enabled = link.enabled;
  let created = time_ago(&link.created_at);
  view! {
    <li class="group flex items-start gap-3 px-4 py-3.5 transition-colors hover:bg-muted/40 sm:px-5">
      <div class="min-w-0 flex-1 space-y-1" class:opacity-55=!enabled>
        <div class="flex min-w-0 items-center gap-1.5">
          <a
            href=url.clone()
            target="_blank"
            rel="noopener noreferrer"
            class="truncate font-mono text-sm font-medium text-primary hover:underline"
            title=url.clone()
          >
            {short_url_display(&link.slug)}
          </a>
          <CopyButton text=url size=ButtonSize::IconXs />
          {(!enabled).then(|| view! { <Badge variant=BadgeVariant::Outline class="shrink-0">"Disabled"</Badge> })}
        </div>
        {link.title.clone().map(|t| view! { <p class="truncate text-sm">{t}</p> })}
        <div class="flex min-w-0 items-center gap-1 text-xs text-muted-foreground">
          <Icon icon=LuCornerDownRight class="size-3 shrink-0" />
          <a
            href=link.url.clone()
            target="_blank"
            rel="noopener noreferrer"
            class="truncate hover:text-foreground hover:underline"
            title=link.url.clone()
          >
            {link.url.clone()}
          </a>
          <span class="shrink-0 before:mx-1 before:content-['·']" title=link.created_at.clone()>
            {created}
          </span>
        </div>
      </div>

      <div class="flex shrink-0 items-center gap-0.5 pt-0.5">
        <Tooltip content=if enabled { "Enabled — redirecting" } else { "Disabled — shows 404" }.to_owned()>
          <span class="mr-1.5 inline-flex">
            <Switch
              checked=enabled
              disabled=toggling
              on_change=on_toggle
              aria_label=Signal::stored(if enabled { "Disable link" } else { "Enable link" }.to_owned())
            />
          </span>
        </Tooltip>
        <Button
          variant=ButtonVariant::Ghost
          size=ButtonSize::IconSm
          attr:aria-label="Edit link"
          on:click=move |_| on_edit.run(())
        >
          <Icon icon=LuPencil />
        </Button>
        <Button
          variant=ButtonVariant::Ghost
          size=ButtonSize::IconSm
          class="hover:bg-destructive/10 hover:text-destructive"
          attr:aria-label="Delete link"
          on:click=move |_| on_delete.run(())
        >
          <Icon icon=LuTrash2 />
        </Button>
      </div>
    </li>
  }
}

#[component]
pub fn CreateLinkDialog(open: RwSignal<bool>) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let url = RwSignal::new(String::new());
  let slug = RwSignal::new(String::new());
  let title = RwSignal::new(String::new());
  let created = RwSignal::new(None::<LinkDto>);
  let pending = RwSignal::new(false);
  let url_ref = NodeRef::<html::Input>::new();
  let host = StoredValue::new(current_host());

  // Fresh form every time the dialog opens.
  Effect::new(move |_| {
    if open.get() {
      url.set(String::new());
      slug.set(String::new());
      title.set(String::new());
      created.set(None);
    }
  });

  let slug_err = Memo::new(move |_| slug_error(slug.get().trim()));
  let can_submit =
    move || !pending.get() && !url.read().trim().is_empty() && slug_err.read().is_none();

  let submit = move |ev: leptos::ev::SubmitEvent| {
    ev.prevent_default();
    if !can_submit() {
      return;
    }
    pending.set(true);
    let (u, s, t) = (
      url.get_untracked(),
      slug.get_untracked(),
      title.get_untracked(),
    );
    spawn_local(async move {
      let opt = |v: String| Some(v.trim().to_owned()).filter(|v| !v.is_empty());
      match create_link(u.trim().to_owned(), opt(s), opt(t)).await {
        Ok(link) => {
          patch_links(client, |links| {
            links.retain(|l| l.id != link.id);
            links.insert(0, link.clone());
          });
          let copied = copy_to_clipboard(&short_url(&link.slug)).await;
          toasts.success(if copied {
            "Short link created and copied"
          } else {
            "Short link created"
          });
          created.set(Some(link));
          url.set(String::new());
          slug.set(String::new());
          title.set(String::new());
        }
        Err(e) => toasts.error_with("Could not create link", &e.to_string()),
      }
      pending.set(false);
    });
  };

  view! {
    <Dialog open=open on_close=move |()| open.set(false) class="max-h-[90svh] overflow-y-auto sm:max-w-lg">
      <DialogHeader>
        <DialogTitle>"Shorten a link"</DialogTitle>
        <DialogDescription>
          "Paste a long URL. Leave the slug empty for a random one — you can edit it any time."
        </DialogDescription>
      </DialogHeader>
      <form id="create-link-form" on:submit=submit class="space-y-4">
        <InputGroup class="h-10">
          <InputGroupAddon>
            <Icon icon=LuLink />
          </InputGroupAddon>
          <InputGroupInput
            value=url
            node_ref=url_ref
            attr:r#type="url"
            attr:inputmode="url"
            attr:required=true
            attr:autocomplete="off"
            attr:spellcheck="false"
            attr:placeholder="https://example.com/a/very/long/url"
            attr:aria-label="Destination URL"
          />
        </InputGroup>
        <div class="grid gap-4 sm:grid-cols-2">
          <div class="space-y-1.5">
            <Label html_for="create-slug">
              "Custom slug " <span class="font-normal text-muted-foreground">"(optional)"</span>
            </Label>
            <InputGroup>
              <InputGroupAddon class="pr-0">
                <InputGroupText class="max-w-40 truncate font-mono text-xs">{host.get_value()} "/"</InputGroupText>
              </InputGroupAddon>
              <InputGroupInput
                value=slug
                class="pl-0.5 font-mono"
                invalid=Signal::derive(move || slug_err.read().is_some())
                attr:id="create-slug"
                attr:autocomplete="off"
                attr:spellcheck="false"
                attr:maxlength="64"
                attr:placeholder="random"
              />
            </InputGroup>
            {move || slug_err.get().map(|e| view! { <p class="text-xs text-destructive">{e}</p> })}
          </div>
          <div class="space-y-1.5">
            <Label html_for="create-title">
              "Title " <span class="font-normal text-muted-foreground">"(optional)"</span>
            </Label>
            <Input
              value=title
              attr:id="create-title"
              attr:maxlength="255"
              attr:autocomplete="off"
              attr:placeholder="What is this link for?"
            />
          </div>
        </div>
      </form>

      {move || {
        created
          .get()
          .map(|link| {
            let url = short_url(&link.slug);
            view! {
              <div class="rise flex items-center gap-2 rounded-xl border border-primary/25 bg-primary/5 py-2 pr-2 pl-4">
                <div class="min-w-0 flex-1">
                  <p class="text-xs text-muted-foreground">"Your short link"</p>
                  <a
                    href=url.clone()
                    target="_blank"
                    rel="noopener noreferrer"
                    class="block truncate font-mono text-sm font-medium text-primary hover:underline"
                  >
                    {short_url_display(&link.slug)}
                  </a>
                </div>
                <CopyButton text=url.clone() variant=ButtonVariant::Outline size=ButtonSize::Icon />
                <a
                  href=url
                  target="_blank"
                  rel="noopener noreferrer"
                  aria-label="Open short link"
                  class=crate::components::ui::button::button_class(ButtonVariant::Outline, ButtonSize::Icon, "")
                >
                  <Icon icon=LuExternalLink />
                </a>
                <Button
                  variant=ButtonVariant::Ghost
                  size=ButtonSize::Icon
                  attr:aria-label="Dismiss"
                  on:click=move |_| {
                    created.set(None);
                    if let Some(input) = url_ref.get_untracked() {
                      let _ = input.focus();
                    }
                  }
                >
                  <Icon icon=LuX />
                </Button>
              </div>
            }
          })
      }}

      <DialogFooter>
        <Button variant=ButtonVariant::Outline on:click=move |_| open.set(false)>
          "Cancel"
        </Button>
        <Button submit=true attr:form="create-link-form" disabled=Signal::derive(move || !can_submit())>
          <Show when=move || pending.get()>
            <Spinner />
          </Show>
          "Shorten"
        </Button>
      </DialogFooter>
    </Dialog>
  }
}

#[component]
fn EditLinkDialog(link: RwSignal<Option<LinkDto>>) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let slug = RwSignal::new(String::new());
  let url = RwSignal::new(String::new());
  let title = RwSignal::new(String::new());
  let enabled = RwSignal::new(true);
  let pending = RwSignal::new(false);
  let host = StoredValue::new(current_host());

  // Reset the form whenever a (different) link is opened.
  Effect::new(move |_| {
    if let Some(l) = link.get() {
      slug.set(l.slug.clone());
      url.set(l.url.clone());
      title.set(l.title.clone().unwrap_or_default());
      enabled.set(l.enabled);
    }
  });

  let slug_err = Memo::new(move |_| {
    let s = slug.get();
    let s = s.trim();
    if s.is_empty() {
      Some("Slug is required".to_owned())
    } else {
      slug_error(s)
    }
  });

  // Only fields that changed.
  let changes = Memo::new(move |_| {
    let Some(l) = link.get() else {
      return LinkChanges::default();
    };
    let mut c = LinkChanges::default();
    let s = slug.get().trim().to_owned();
    if s != l.slug {
      c.slug = Some(s);
    }
    let u = url.get().trim().to_owned();
    if u != l.url {
      c.url = Some(u);
    }
    let t = title.get().trim().to_owned();
    if t != l.title.clone().unwrap_or_default() {
      c.title = Some(t);
    }
    if enabled.get() != l.enabled {
      c.enabled = Some(enabled.get());
    }
    c
  });
  let can_submit = move || {
    !pending.get()
      && !changes.read().is_empty()
      && slug_err.read().is_none()
      && !url.read().trim().is_empty()
  };
  let close = move || link.set(None);

  let submit = move |ev: leptos::ev::SubmitEvent| {
    ev.prevent_default();
    let Some(current) = link.get_untracked() else {
      return;
    };
    if !can_submit() {
      return;
    }
    pending.set(true);
    let body = changes.get_untracked();
    spawn_local(async move {
      match update_link(current.id.clone(), body).await {
        Ok(updated) => {
          replace_in_cache(client, updated);
          toasts.success("Link updated");
          close();
        }
        Err(e) => toasts.error_with("Could not update link", &e.to_string()),
      }
      pending.set(false);
    });
  };

  view! {
    <Dialog open=Signal::derive(move || link.read().is_some()) on_close=move |()| close() class="sm:max-w-lg">
      <DialogHeader>
        <DialogTitle>"Edit link"</DialogTitle>
        <DialogDescription>"Changes apply to the very next visit of the short link."</DialogDescription>
      </DialogHeader>
      <form id="edit-link-form" on:submit=submit class="space-y-4">
        <div class="space-y-1.5">
          <Label html_for="edit-slug">"Slug"</Label>
          <InputGroup>
            <InputGroupAddon class="pr-0">
              <InputGroupText class="max-w-48 truncate font-mono text-xs">{host.get_value()} "/"</InputGroupText>
            </InputGroupAddon>
            <InputGroupInput
              value=slug
              class="pl-0.5 font-mono"
              invalid=Signal::derive(move || slug_err.read().is_some())
              attr:id="edit-slug"
              attr:autocomplete="off"
              attr:spellcheck="false"
              attr:maxlength="64"
              attr:required=true
            />
          </InputGroup>
          {move || match (slug_err.get(), link.get()) {
            (Some(e), _) => Some(view! { <p class="text-xs text-destructive">{e}</p> }.into_any()),
            (None, Some(l)) if slug.get().trim() != l.slug => {
              Some(
                view! {
                  <p class="text-xs text-muted-foreground">
                    "The old slug " <span class="font-mono">"/" {l.slug}</span> " will stop working."
                  </p>
                }
                  .into_any(),
              )
            }
            _ => None,
          }}
        </div>
        <div class="space-y-1.5">
          <Label html_for="edit-url">"Destination URL"</Label>
          <Input
            value=url
            attr:id="edit-url"
            attr:r#type="url"
            attr:inputmode="url"
            attr:required=true
            attr:autocomplete="off"
            attr:spellcheck="false"
          />
        </div>
        <div class="space-y-1.5">
          <Label html_for="edit-title">
            "Title " <span class="font-normal text-muted-foreground">"(optional)"</span>
          </Label>
          <Input value=title attr:id="edit-title" attr:maxlength="255" attr:autocomplete="off" />
        </div>
        <label class="flex cursor-pointer items-center justify-between gap-4 rounded-xl border px-4 py-3">
          <span class="space-y-0.5">
            <span class="block text-sm font-medium">"Enabled"</span>
            <span class="block text-xs text-muted-foreground">"Disabled links show a 404 page instead of redirecting."</span>
          </span>
          <Switch checked=enabled on_change=move |v| enabled.set(v) />
        </label>
      </form>
      <DialogFooter>
        <Button variant=ButtonVariant::Outline on:click=move |_| close()>
          "Cancel"
        </Button>
        <Button submit=true attr:form="edit-link-form" disabled=Signal::derive(move || !can_submit())>
          <Show when=move || pending.get()>
            <Spinner />
          </Show>
          "Save changes"
        </Button>
      </DialogFooter>
    </Dialog>
  }
}

#[component]
fn DeleteLinkDialog(link: RwSignal<Option<LinkDto>>) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let pending = RwSignal::new(false);
  let close = move || {
    if !pending.get_untracked() {
      link.set(None);
    }
  };
  let confirm = move |_| {
    let Some(target) = link.get_untracked() else {
      return;
    };
    pending.set(true);
    spawn_local(async move {
      match delete_link(target.id.clone()).await {
        Ok(()) => {
          patch_links(client, |links| links.retain(|l| l.id != target.id));
          toasts.success(&format!("Deleted /{}", target.slug));
          pending.set(false);
          link.set(None);
        }
        Err(e) => {
          pending.set(false);
          toasts.error_with("Could not delete link", &e.to_string());
        }
      }
    });
  };
  view! {
    <AlertDialog open=Signal::derive(move || link.read().is_some()) on_close=move |()| close()>
      <AlertDialogHeader>
        <AlertDialogTitle>"Delete this link?"</AlertDialogTitle>
        <AlertDialogDescription>
          {move || {
            link
              .get()
              .map(|l| {
                view! {
                  <span class="font-mono text-foreground">{short_url_display(&l.slug)}</span>
                  " will stop working immediately and the slug becomes free to reuse. This can't be undone — disable the link instead if you might need it again."
                }
              })
          }}
        </AlertDialogDescription>
      </AlertDialogHeader>
      <AlertDialogFooter>
        <Button variant=ButtonVariant::Outline disabled=pending on:click=move |_| close()>
          "Cancel"
        </Button>
        <Button variant=ButtonVariant::Destructive disabled=pending on:click=confirm>
          <Show when=move || pending.get()>
            <Spinner />
          </Show>
          "Delete"
        </Button>
      </AlertDialogFooter>
    </AlertDialog>
  }
}
