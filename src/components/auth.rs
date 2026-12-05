//! Sign-in / no-access screens and the admin gate every page sits behind.
//!
//! The gate is a UX gate only: every admin server function re-checks the
//! session with the `AdminUser` extractor.

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;
use leptos_router::hooks::{use_location, use_query_map};

use crate::api::auth::{User, sign_in};
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::components::ui::empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle};
use crate::components::ui::icon::{Icon, LuLink2, LuShieldAlert, LuTriangleAlert};
use crate::components::ui::skeleton::Skeleton;
use crate::components::ui::spinner::Spinner;
use crate::components::ui::toast::use_toasts;
use crate::queries::session_query;
use crate::utils::browser::hard_navigate;

/// A leptos-fetch resource of the session query.
pub type SessionResource =
  Resource<crate::api::error::ApiResult<Option<User>>, codee::string::JsonSerdeCodec>;

/// The session (shared cache entry: the header and the gate read the same one).
pub fn use_session() -> SessionResource {
  let client: QueryClient = expect_context();
  client.resource(session_query(), || ())
}

/// Renders `children` for admins; the sign-in or no-access screen otherwise.
#[component]
pub fn AdminGate(children: ChildrenFn) -> impl IntoView {
  let session = use_session();
  let children = StoredValue::new(children);
  // A `Transition`, not a `Suspense`: the skeleton is only for the first
  // session load. Page resources that refetch later (a refresh, a month
  // switch) can register with this boundary too, and a `Suspense` blanked
  // the whole page behind this skeleton every time they did.
  view! {
    <Transition fallback=|| {
      view! {
        <div class="space-y-6" aria-busy="true">
          <Skeleton class="h-44 w-full rounded-2xl" />
          <Skeleton class="h-72 w-full rounded-2xl" />
        </div>
      }
    }>
      {move || Suspend::new(async move {
        match session.await {
          Ok(Some(user)) if user.is_admin() => children.read_value()().into_any(),
          Ok(Some(user)) => view! { <NoAccess user /> }.into_any(),
          Ok(None) => view! { <SignInCard /> }.into_any(),
          Err(e) => {
            view! {
              <Empty class="py-12">
                <EmptyHeader>
                  <EmptyMedia>
                    <Icon icon=LuTriangleAlert />
                  </EmptyMedia>
                  <EmptyTitle>"Couldn't check your session"</EmptyTitle>
                  <EmptyDescription>{e.to_string()}</EmptyDescription>
                </EmptyHeader>
              </Empty>
            }
              .into_any()
          }
        }
      })}
    </Transition>
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Provider {
  Google,
  Github,
}

impl Provider {
  fn id(self) -> &'static str {
    match self {
      Self::Google => "google",
      Self::Github => "github",
    }
  }
}

#[component]
pub fn SignInCard() -> impl IntoView {
  let toasts = use_toasts();
  let location = use_location();
  let query = use_query_map();
  let pending = RwSignal::new(None::<Provider>);

  // Better Auth sends failed sign-ins back with `?sign_in_error=1`.
  Effect::new(move |_| {
    if query.read().get("sign_in_error").is_some() {
      toasts.error("Sign-in failed, try again");
    }
  });

  let start = move |provider: Provider| {
    pending.set(Some(provider));
    let pathname = location.pathname.get_untracked();
    let search = location.search.get_untracked();
    // Drop a previous error flag from the return path.
    let search: Vec<&str> = search
      .trim_start_matches('?')
      .split('&')
      .filter(|p| !p.is_empty() && !p.starts_with("sign_in_error"))
      .collect();
    let return_to = if search.is_empty() {
      pathname
    } else {
      format!("{pathname}?{}", search.join("&"))
    };
    spawn_local(async move {
      match sign_in(provider.id().to_owned(), return_to).await {
        // Navigates away to the provider; keep the spinner until then.
        Ok(url) => hard_navigate(&url),
        Err(e) => {
          pending.set(None);
          toasts.error_with("Could not start sign-in", &e.to_string());
        }
      }
    });
  };

  let button = move |provider: Provider, label: &'static str| {
    view! {
      <Button
        variant=ButtonVariant::Outline
        size=ButtonSize::Lg
        class="h-11 w-full"
        disabled=Signal::derive(move || pending.get().is_some())
        on:click=move |_| start(provider)
      >
        <Show when=move || pending.get() == Some(provider) fallback=move || view! { <BrandIcon provider /> }>
          <Spinner />
        </Show>
        {label}
      </Button>
    }
  };

  view! {
    <div class="rise mx-auto flex max-w-sm flex-col items-center pt-10 text-center sm:pt-16">
      <span class="grid size-14 place-items-center rounded-2xl bg-primary text-primary-foreground shadow-md">
        <Icon icon=LuLink2 class="size-7" />
      </span>
      <h1 class="mt-6 text-2xl font-semibold tracking-tight">"Short links, managed"</h1>
      <p class="mt-2 text-sm text-muted-foreground">
        "Sign in with an admin account to create and edit short links."
      </p>
      <div class="mt-8 flex w-full flex-col gap-2.5">
        {button(Provider::Google, "Continue with Google")} {button(Provider::Github, "Continue with GitHub")}
      </div>
    </div>
  }
}

#[component]
pub fn NoAccess(user: User) -> impl IntoView {
  view! {
    <div class="rise mx-auto flex max-w-sm flex-col items-center pt-10 text-center sm:pt-16">
      <span class="grid size-14 place-items-center rounded-2xl bg-muted text-muted-foreground">
        <Icon icon=LuShieldAlert class="size-7" />
      </span>
      <h1 class="mt-6 text-xl font-semibold tracking-tight">"Admins only"</h1>
      <p class="mt-2 text-sm text-muted-foreground">
        "You're signed in as " <span class="font-medium text-foreground">{user.email}</span>
        ", which doesn't have admin access. Ask an admin to grant it, or sign in with another account."
      </p>
    </div>
  }
}

/// Brand marks (Lucide ships no brand icons): official Google "G" + GitHub mark.
#[component]
fn BrandIcon(provider: Provider) -> impl IntoView {
  match provider {
    Provider::Google => view! {
      <svg viewBox="0 0 48 48" class="size-4" aria-hidden="true" focusable="false">
        <path
          fill="#EA4335"
          d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"
        />
        <path
          fill="#4285F4"
          d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"
        />
        <path
          fill="#FBBC05"
          d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"
        />
        <path
          fill="#34A853"
          d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"
        />
      </svg>
    }
      .into_any(),
    Provider::Github => view! {
      <svg viewBox="0 0 24 24" fill="currentColor" class="size-4" aria-hidden="true" focusable="false">
        <path d="M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12" />
      </svg>
    }
      .into_any(),
  }
}
