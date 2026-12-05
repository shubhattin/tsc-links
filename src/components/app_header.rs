//! Sticky header: brand, page switcher, theme menu and account menu.

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;
use leptos_router::hooks::{use_location, use_navigate};

use crate::api::auth::{User, sign_out};
use crate::components::auth::use_session;
use crate::components::theme::{ThemeMode, use_theme};
use crate::components::ui::avatar::Avatar;
use crate::components::ui::button::{Button, ButtonLink, ButtonSize, ButtonVariant};
use crate::components::ui::dropdown_menu::{
  Align, DropdownMenu, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator,
};
use crate::components::ui::icon::{
  Icon, LuLink2, LuLogOut, LuMonitor, LuMoon, LuReceiptText, LuSun,
};
use crate::components::ui::toast::use_toasts;
use crate::queries::session_query;

#[component]
pub fn AppHeader() -> impl IntoView {
  let session = use_session();
  view! {
    <header class="sticky top-0 z-30 border-b bg-background/80 backdrop-blur">
      <div class="mx-auto flex h-14 w-full max-w-3xl items-center justify-between px-4">
        <a href="/" class="flex items-center gap-2 font-semibold tracking-tight">
          <span class="grid size-7 place-items-center rounded-lg bg-primary text-primary-foreground shadow-sm">
            <Icon icon=LuLink2 class="size-4" />
          </span>
          "Links"
        </a>
        <div class="flex items-center gap-1">
          <Transition>
            {move || Suspend::new(async move {
              let user = session.await.ok().flatten();
              user.filter(User::is_admin).map(|_| view! { <PageSwitch /> })
            })}
          </Transition>
          <ThemeMenu />
          <Transition>
            {move || Suspend::new(async move {
              session.await.ok().flatten().map(|user| view! { <AccountMenu user /> })
            })}
          </Transition>
        </div>
      </div>
    </header>
  }
}

/// Show only the *other* page's link: no self-link for the page being viewed.
fn on_expenses() -> Signal<bool> {
  let location = use_location();
  Signal::derive(move || location.pathname.get().starts_with("/expenses"))
}

#[component]
fn PageSwitch() -> impl IntoView {
  let on_expenses = on_expenses();
  view! {
    <Show
      when=move || on_expenses.get()
      fallback=|| {
        view! {
          <ButtonLink href="/expenses" variant=ButtonVariant::Ghost size=ButtonSize::Sm class="max-sm:hidden">
            "Expenses"
          </ButtonLink>
        }
      }
    >
      <ButtonLink href="/" variant=ButtonVariant::Ghost size=ButtonSize::Sm class="max-sm:hidden">
        "Links"
      </ButtonLink>
    </Show>
  }
}

#[component]
fn ThemeMenu() -> impl IntoView {
  let theme = use_theme();
  let item = move |mode: ThemeMode, icon, label: &'static str| {
    view! {
      <DropdownMenuItem on_select=move |()| theme.set(mode)>
        <Icon icon=icon />
        {label}
        {move || (theme.0.get() == mode).then_some(" ✓")}
      </DropdownMenuItem>
    }
  };
  view! {
    <DropdownMenu
      align=Align::End
      trigger=move || {
        view! {
          <Button variant=ButtonVariant::Ghost size=ButtonSize::Icon attr:aria-label="Theme">
            <Icon icon=LuSun class="hidden dark:block" />
            <Icon icon=LuMoon class="dark:hidden" />
          </Button>
        }
      }
    >
      {item(ThemeMode::System, LuMonitor, "System")}
      {item(ThemeMode::Light, LuSun, "Light")}
      {item(ThemeMode::Dark, LuMoon, "Dark")}
    </DropdownMenu>
  }
}

#[component]
fn AccountMenu(user: User) -> impl IntoView {
  let client: QueryClient = expect_context();
  let toasts = use_toasts();
  let navigate = use_navigate();
  let on_expenses = on_expenses();
  let signing_out = RwSignal::new(false);
  let is_admin = user.is_admin();
  let user = StoredValue::new(user);

  let do_sign_out = move |()| {
    signing_out.set(true);
    spawn_local(async move {
      match sign_out().await {
        Ok(()) => {
          // Drop every cached admin query, then show the sign-in screen.
          client.clear();
          client.set_query(session_query(), (), Ok(None));
        }
        Err(e) => toasts.error_with("Sign-out failed", &e.to_string()),
      }
      signing_out.set(false);
    });
  };

  view! {
    <DropdownMenu
      align=Align::End
      class="w-60"
      trigger=move || {
        let user = user.get_value();
        view! {
          <button type="button" class="ml-1 cursor-pointer rounded-full" aria-label="Account">
            <Avatar image=user.image.clone() alt=user.name.clone() fallback=user.initials() class="size-8" />
          </button>
        }
      }
    >
      <DropdownMenuLabel class="flex flex-col gap-0.5 font-normal">
        <span class="truncate text-sm font-medium text-foreground">{user.get_value().name}</span>
        <span class="truncate text-xs text-muted-foreground">{user.get_value().email}</span>
        {is_admin
          .then(|| {
            view! { <span class="mt-1 text-[11px] font-medium tracking-wide text-primary uppercase">"Admin"</span> }
          })}
      </DropdownMenuLabel>
      <DropdownMenuSeparator />
      {is_admin
        .then(|| {
          let navigate = navigate.clone();
          view! {
            <Show
              when=move || on_expenses.get()
              fallback={
                let navigate = navigate.clone();
                move || {
                  let navigate = navigate.clone();
                  view! {
                    <DropdownMenuItem class="sm:hidden" on_select=move |()| navigate("/expenses", Default::default())>
                      <Icon icon=LuReceiptText />
                      "Expenses"
                    </DropdownMenuItem>
                  }
                }
              }
            >
              {
                let navigate = navigate.clone();
                view! {
                  <DropdownMenuItem class="sm:hidden" on_select=move |()| navigate("/", Default::default())>
                    <Icon icon=LuLink2 />
                    "Links"
                  </DropdownMenuItem>
                }
              }
            </Show>
            <DropdownMenuSeparator class="sm:hidden" />
          }
        })}
      <DropdownMenuItem disabled=signing_out on_select=do_sign_out>
        <Icon icon=LuLogOut />
        "Sign out"
      </DropdownMenuItem>
    </DropdownMenu>
  }
}
