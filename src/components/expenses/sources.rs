//! Source management: the "Manage sources" grid and the add / edit / delete
//! dialogs. Every write patches the cached `sources_query()` list with the
//! row the server returns (`update_query`), keeping it sorted by name.

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;

use super::brand::SourceBrandIcon;
use crate::api::error::ApiResult;
use crate::api::expenses::{
  ExpenseSourceDto, create_source, delete_source, set_source_active, update_source,
};
use crate::components::ui::alert_dialog::{
  AlertDialog, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
};
use crate::components::ui::badge::{Badge, BadgeVariant};
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::components::ui::dialog::{
  Dialog, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
};
use crate::components::ui::dropdown_menu::{
  Align, DropdownMenu, DropdownMenuItem, DropdownMenuSeparator,
};
use crate::components::ui::icon::*;
use crate::components::ui::input::Input;
use crate::components::ui::label::Label;
use crate::components::ui::skeleton::Skeleton;
use crate::components::ui::spinner::Spinner;
use crate::components::ui::switch::Switch;
use crate::components::ui::textarea::Textarea;
use crate::components::ui::toast::use_toasts;
use crate::queries::sources_query;
use crate::utils::expenses::normalize_source_key;

/// Replace (by `old_key`) or insert a source in the cached list.
fn upsert_source(client: QueryClient, old_key: &str, source: ExpenseSourceDto) {
  client.update_query(
    sources_query(),
    (),
    |cached: Option<&mut ApiResult<Vec<ExpenseSourceDto>>>| {
      if let Some(Ok(list)) = cached {
        list.retain(|s| s.key != old_key && s.key != source.key);
        list.push(source);
        list.sort_by_key(|s| s.name.to_lowercase());
      }
    },
  );
}

fn key_error(key: &str) -> Option<&'static str> {
  normalize_source_key(key)
    .err()
    .map(|_| "Key must be 1–32 lowercase letters, digits, - or _")
}

#[component]
pub fn ManageSourcesDialog(open: RwSignal<bool>) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let sources = client.resource(sources_query(), || ());
  let search = RwSignal::new(String::new());
  let adding = RwSignal::new(false);
  let editing = RwSignal::new(None::<ExpenseSourceDto>);
  let deleting = RwSignal::new(None::<ExpenseSourceDto>);
  let toggling = RwSignal::new(false);

  // Fresh search every time the dialog opens.
  Effect::new(move |_| {
    if open.get() {
      search.set(String::new());
    }
  });

  let toggle_active = move |source: ExpenseSourceDto| {
    toggling.set(true);
    spawn_local(async move {
      match set_source_active(source.key.clone(), !source.active).await {
        Ok(updated) => {
          let msg = format!(
            "{} is {}",
            updated.name,
            if updated.active { "active" } else { "inactive" }
          );
          upsert_source(client, &source.key, updated);
          toasts.success(&msg);
        }
        Err(e) => toasts.error_with("Could not update source", &e.to_string()),
      }
      toggling.set(false);
    });
  };

  let description = move || match sources.get() {
    Some(Ok(list)) => {
      let inactive = list.iter().filter(|s| !s.active).count();
      format!(
        "{} {}{}. A source with bills can't be deleted or re-keyed — mark it inactive instead.",
        list.len(),
        if list.len() == 1 { "source" } else { "sources" },
        if inactive > 0 {
          format!(" · {inactive} inactive")
        } else {
          String::new()
        },
      )
    }
    _ => "Edit, retire or delete the vendors you track bills against.".to_owned(),
  };

  view! {
    <Dialog
      open
      on_close=move |()| open.set(false)
      class="flex h-[min(46rem,90svh)] flex-col gap-4 sm:max-w-3xl lg:max-w-5xl xl:max-w-6xl"
    >
      <DialogHeader class="pr-10">
        <DialogTitle>"Manage sources"</DialogTitle>
        <DialogDescription>{description}</DialogDescription>
      </DialogHeader>
      <div class="flex items-center gap-2">
        <div class="relative min-w-0 flex-1">
          <Icon icon=LuSearch class="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            value=search
            class="pl-9"
            attr:placeholder="Search by name, key or description…"
            attr:autocomplete="off"
            attr:aria-label="Search sources"
          />
        </div>
        <Button variant=ButtonVariant::Outline class="shrink-0" on:click=move |_| adding.set(true)>
          <Icon icon=LuPlus />
          "Add source"
        </Button>
      </div>
      <div class="-mx-1 min-h-0 flex-1 overflow-y-auto px-1 pb-1">
        <Transition fallback=|| {
          view! {
            <div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4" aria-busy="true">
              {(0..8).map(|_| view! { <Skeleton class="h-28 w-full rounded-2xl" /> }).collect_view()}
            </div>
          }
        }>
          {move || Suspend::new(async move {
            match sources.await {
              Err(e) => {
                view! {
                  <div class="flex h-full flex-col items-center justify-center gap-3 text-center text-sm text-muted-foreground">
                    <Icon icon=LuTriangleAlert class="size-6" />
                    <p>{e.to_string()}</p>
                    <Button
                      variant=ButtonVariant::Outline
                      on:click=move |_| {
                        client.invalidate_query(sources_query(), ());
                      }
                    >
                      "Try again"
                    </Button>
                  </div>
                }
                  .into_any()
              }
              Ok(list) => {
                let total = list.len();
                let list = StoredValue::new(list);
                let filtered = Memo::new(move |_| {
                  let q = search.get().trim().to_lowercase();
                  list
                    .read_value()
                    .iter()
                    .filter(|s| {
                      q.is_empty()
                        || format!("{} {} {}", s.name, s.key, s.description.as_deref().unwrap_or(""))
                          .to_lowercase()
                          .contains(&q)
                    })
                    .cloned()
                    .collect::<Vec<_>>()
                });
                view! {
                  <Show
                    when=move || !filtered.read().is_empty()
                    fallback=move || {
                      view! {
                        <div class="flex h-full flex-col items-center justify-center gap-1 text-center text-sm text-muted-foreground">
                          <Icon icon=LuSearch class="mb-1 size-6" />
                          {if total == 0 {
                            view! {
                              <p class="font-medium text-foreground">"No sources yet"</p>
                              <p>"Add a source to start tracking bills."</p>
                            }
                              .into_any()
                          } else {
                            view! {
                              <p class="font-medium text-foreground">"No matching sources"</p>
                              <p class="max-w-xs break-words">"Nothing matches “" {move || search.get().trim().to_owned()} "”."</p>
                            }
                              .into_any()
                          }}
                        </div>
                      }
                    }
                  >
                    <ul class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
                      <For each=move || filtered.get() key=|s| (s.key.clone(), s.name.clone(), s.active, s.description.clone(), s.expense_count) let:source>
                        <SourceTile source editing deleting toggling on_toggle=Callback::new(toggle_active) />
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
    </Dialog>

    // Nested dialogs portal to <body> after this one, so they stack on top.
    <CreateSourceDialog open=adding />
    <EditSourceDialog source=editing />
    <DeleteSourceDialog source=deleting />
  }
}

#[component]
fn SourceTile(
  source: ExpenseSourceDto,
  editing: RwSignal<Option<ExpenseSourceDto>>,
  deleting: RwSignal<Option<ExpenseSourceDto>>,
  toggling: RwSignal<bool>,
  on_toggle: Callback<ExpenseSourceDto>,
) -> impl IntoView {
  let in_use = source.expense_count > 0;
  let s = StoredValue::new(source.clone());
  view! {
    <li class="flex items-start gap-3 rounded-2xl border bg-card p-3.5" class:opacity-70=!source.active>
      <SourceBrandIcon source_key=source.key.clone() />
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-1.5">
          <p class="min-w-0 truncate text-sm font-semibold">{source.name.clone()}</p>
          {(!source.active).then(|| view! { <Badge variant=BadgeVariant::Outline class="shrink-0">"Inactive"</Badge> })}
        </div>
        <p class="truncate font-mono text-[11px] text-muted-foreground">{source.key.clone()}</p>
        <p class="mt-1.5 line-clamp-2 text-xs break-words text-muted-foreground">
          {source.description.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| "No description".to_owned())}
        </p>
        <p class="mt-2 text-[11px] text-muted-foreground tabular-nums">
          {match source.expense_count {
            0 => "No bills".to_owned(),
            1 => "1 bill".to_owned(),
            n => format!("{n} bills"),
          }}
        </p>
      </div>
      <DropdownMenu
        align=Align::End
        class="w-52"
        trigger=move || {
          view! {
            <Button
              variant=ButtonVariant::Ghost
              size=ButtonSize::IconSm
              class="-mt-1 -mr-1.5 shrink-0"
              attr:aria-label=format!("Actions for {}", s.read_value().name)
            >
              <Icon icon=LuEllipsisVertical />
            </Button>
          }
        }
      >
        <DropdownMenuItem on_select=move |()| editing.set(Some(s.get_value()))>
          <Icon icon=LuPencil />
          "Edit"
        </DropdownMenuItem>
        <DropdownMenuItem disabled=toggling on_select=move |()| on_toggle.run(s.get_value())>
          {if s.read_value().active {
            view! {
              <Icon icon=LuEyeOff />
              "Mark inactive"
            }
              .into_any()
          } else {
            view! {
              <Icon icon=LuEye />
              "Mark active"
            }
              .into_any()
          }}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem destructive=true disabled=in_use on_select=move |()| deleting.set(Some(s.get_value()))>
          <Icon icon=LuTrash2 />
          "Delete"
          {in_use.then(|| view! { <span class="ml-auto text-xs text-muted-foreground">"has bills"</span> })}
        </DropdownMenuItem>
      </DropdownMenu>
    </li>
  }
}

#[component]
pub fn CreateSourceDialog(open: RwSignal<bool>) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let key = RwSignal::new(String::new());
  let name = RwSignal::new(String::new());
  let description = RwSignal::new(String::new());
  let pending = RwSignal::new(false);

  Effect::new(move |_| {
    if open.get() {
      key.set(String::new());
      name.set(String::new());
      description.set(String::new());
    }
  });

  let error = Memo::new(move |_| {
    key_error(&key.read()).or_else(|| {
      if name.read().trim().is_empty() {
        Some("Give the source a name")
      } else if description.read().trim().chars().count() > 2000 {
        Some("Description must be at most 2000 characters")
      } else {
        None
      }
    })
  });

  let submit = move |ev: leptos::ev::SubmitEvent| {
    ev.prevent_default();
    if error.get_untracked().is_some() || pending.get_untracked() {
      return;
    }
    pending.set(true);
    let (k, n, d) = (
      key.get_untracked(),
      name.get_untracked(),
      description.get_untracked(),
    );
    spawn_local(async move {
      match create_source(
        k.trim().to_lowercase(),
        n.trim().to_owned(),
        d.trim().to_owned(),
      )
      .await
      {
        Ok(source) => {
          upsert_source(client, "", source);
          toasts.success("Source added");
          open.set(false);
        }
        Err(e) => toasts.error_with("Could not add source", &e.to_string()),
      }
      pending.set(false);
    });
  };

  view! {
    <Dialog open on_close=move |()| open.set(false) class="max-h-[90svh] overflow-y-auto sm:max-w-md">
      <DialogHeader>
        <DialogTitle>"Add source"</DialogTitle>
        <DialogDescription>"Track a new vendor or cost bucket for expenses."</DialogDescription>
      </DialogHeader>
      <form id="create-source-form" on:submit=submit class="space-y-4">
        <div class="space-y-1.5">
          <Label html_for="new-source-key">"Source key"</Label>
          <Input
            value=key
            class="font-mono"
            attr:id="new-source-key"
            attr:maxlength="32"
            attr:autocomplete="off"
            attr:spellcheck="false"
            attr:placeholder="my-vendor"
          />
          <p class="text-xs text-muted-foreground">
            "Lowercase letters, digits, - or _. Used in URLs and API calls; the display name is shown in the UI."
          </p>
        </div>
        <div class="space-y-1.5">
          <Label html_for="new-source-name">"Display name"</Label>
          <Input value=name attr:id="new-source-name" attr:maxlength="64" attr:autocomplete="off" attr:placeholder="My Vendor" />
        </div>
        <div class="space-y-1.5">
          <Label html_for="new-source-desc">
            "Description " <span class="font-normal text-muted-foreground">"(optional)"</span>
          </Label>
          <Input
            value=description
            attr:id="new-source-desc"
            attr:maxlength="2000"
            attr:autocomplete="off"
            attr:placeholder="What is this for?"
          />
        </div>
        {move || {
          let show = !key.read().is_empty() || !name.read().is_empty();
          error.get().filter(|_| show).map(|e| view! { <p class="text-xs text-destructive">{e}</p> })
        }}
      </form>
      <DialogFooter>
        <Button variant=ButtonVariant::Outline on:click=move |_| open.set(false)>
          "Cancel"
        </Button>
        <Button submit=true attr:form="create-source-form" disabled=Signal::derive(move || error.read().is_some() || pending.get())>
          <Show when=move || pending.get()>
            <Spinner />
          </Show>
          <Icon icon=LuPlus />
          "Add source"
        </Button>
      </DialogFooter>
    </Dialog>
  }
}

#[component]
fn EditSourceDialog(source: RwSignal<Option<ExpenseSourceDto>>) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let key = RwSignal::new(String::new());
  let name = RwSignal::new(String::new());
  let description = RwSignal::new(String::new());
  let active = RwSignal::new(true);
  let pending = RwSignal::new(false);

  Effect::new(move |_| {
    if let Some(s) = source.get() {
      key.set(s.key.clone());
      name.set(s.name.clone());
      description.set(s.description.clone().unwrap_or_default());
      active.set(s.active);
    }
  });

  // The key is the primary key: it can only change while no bill points at it.
  let key_locked =
    Signal::derive(move || source.read().as_ref().is_some_and(|s| s.expense_count > 0));
  let dirty = Memo::new(move |_| {
    let Some(s) = source.get() else { return false };
    (!key_locked.get() && key.get().trim().to_lowercase() != s.key)
      || name.get().trim() != s.name
      || description.get().trim() != s.description.clone().unwrap_or_default()
      || active.get() != s.active
  });
  let error = Memo::new(move |_| {
    if !key_locked.get()
      && let Some(e) = key_error(&key.read())
    {
      return Some(e);
    }
    if name.read().trim().is_empty() {
      Some("Give the source a name")
    } else if description.read().trim().chars().count() > 2000 {
      Some("Description must be at most 2000 characters")
    } else {
      None
    }
  });
  let close = move || source.set(None);

  let submit = move |ev: leptos::ev::SubmitEvent| {
    ev.prevent_default();
    let Some(s) = source.get_untracked() else {
      return;
    };
    if !dirty.get_untracked() || error.get_untracked().is_some() || pending.get_untracked() {
      return;
    }
    pending.set(true);
    let new_key = if key_locked.get_untracked() {
      s.key.clone()
    } else {
      key.get_untracked().trim().to_lowercase()
    };
    let (n, d, a) = (
      name.get_untracked(),
      description.get_untracked(),
      active.get_untracked(),
    );
    spawn_local(async move {
      match update_source(
        s.key.clone(),
        new_key,
        n.trim().to_owned(),
        d.trim().to_owned(),
        a,
      )
      .await
      {
        Ok(updated) => {
          upsert_source(client, &s.key, updated);
          toasts.success("Source updated");
          close();
        }
        Err(e) => toasts.error_with("Could not update source", &e.to_string()),
      }
      pending.set(false);
    });
  };

  view! {
    <Dialog open=Signal::derive(move || source.read().is_some()) on_close=move |()| close() class="max-h-[90svh] overflow-y-auto sm:max-w-md">
      <DialogHeader>
        <DialogTitle>"Edit source"</DialogTitle>
        <DialogDescription class="line-clamp-2 break-words">{move || source.get().map(|s| s.name)}</DialogDescription>
      </DialogHeader>
      <form id="edit-source-form" on:submit=submit class="space-y-4">
        <div class="space-y-1.5">
          <Label html_for="edit-source-key" class="gap-1.5">
            "Source key"
            <Show when=move || key_locked.get()>
              <Icon icon=LuLock class="size-3 text-muted-foreground" />
            </Show>
          </Label>
          <input
            id="edit-source-key"
            class=crate::components::ui::cn(crate::components::ui::input::INPUT_CLASS, "font-mono")
            maxlength="32"
            autocomplete="off"
            spellcheck="false"
            disabled=move || key_locked.get()
            bind:value=key
          />
          <p class="text-xs text-muted-foreground">
            {move || match source.get().map(|s| s.expense_count).unwrap_or(0) {
              0 => "No bills yet, so the key can still be changed.".to_owned(),
              1 => "Locked — 1 bill uses this source.".to_owned(),
              n => format!("Locked — {n} bills use this source."),
            }}
          </p>
        </div>
        <div class="space-y-1.5">
          <Label html_for="edit-source-name">"Display name"</Label>
          <Input value=name attr:id="edit-source-name" attr:maxlength="64" attr:autocomplete="off" />
        </div>
        <div class="space-y-1.5">
          <Label html_for="edit-source-desc">
            "Description " <span class="font-normal text-muted-foreground">"(optional)"</span>
          </Label>
          <Textarea
            value=description
            attr:id="edit-source-desc"
            attr:rows="3"
            attr:maxlength="2000"
            attr:placeholder="What is this for?"
          />
        </div>
        <div class="flex items-center justify-between gap-4 rounded-2xl border px-3.5 py-3">
          <div class="min-w-0">
            <Label html_for="edit-source-active" class="text-sm">
              "Active"
            </Label>
            <p class="text-xs text-muted-foreground">
              "Inactive sources are tucked away in All and Unbilled, and can't take new bills."
            </p>
          </div>
          <Switch checked=active on_change=move |v| active.set(v) attr:id="edit-source-active" />
        </div>
        {move || error.get().map(|e| view! { <p class="text-xs text-destructive">{e}</p> })}
      </form>
      <DialogFooter>
        <Button variant=ButtonVariant::Outline on:click=move |_| close()>
          "Cancel"
        </Button>
        <Button
          submit=true
          attr:form="edit-source-form"
          disabled=Signal::derive(move || !dirty.get() || error.read().is_some() || pending.get())
        >
          <Show when=move || pending.get() fallback=|| view! { <Icon icon=LuCheck /> }>
            <Spinner />
          </Show>
          "Save changes"
        </Button>
      </DialogFooter>
    </Dialog>
  }
}

#[component]
fn DeleteSourceDialog(source: RwSignal<Option<ExpenseSourceDto>>) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let pending = RwSignal::new(false);
  let close = move || {
    if !pending.get_untracked() {
      source.set(None);
    }
  };
  let confirm = move |_| {
    let Some(target) = source.get_untracked() else {
      return;
    };
    pending.set(true);
    spawn_local(async move {
      match delete_source(target.key.clone()).await {
        Ok(()) => {
          client.update_query(
            sources_query(),
            (),
            |cached: Option<&mut ApiResult<Vec<ExpenseSourceDto>>>| {
              if let Some(Ok(list)) = cached {
                list.retain(|s| s.key != target.key);
              }
            },
          );
          toasts.success(&format!("Deleted {}", target.name));
          pending.set(false);
          source.set(None);
        }
        Err(e) => {
          pending.set(false);
          toasts.error_with("Could not delete source", &e.to_string());
        }
      }
    });
  };
  view! {
    <AlertDialog open=Signal::derive(move || source.read().is_some()) on_close=move |()| close()>
      <AlertDialogHeader>
        <AlertDialogTitle>"Delete this source?"</AlertDialogTitle>
        <AlertDialogDescription>
          {move || {
            source
              .get()
              .map(|s| {
                view! {
                  <span class="font-medium break-words text-foreground">{s.name}</span>
                  " will be removed for good and its key "
                  <span class="font-mono text-foreground">{s.key}</span>
                  " becomes free to reuse. This can't be undone."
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
