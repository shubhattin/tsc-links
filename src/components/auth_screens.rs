//! Signed-out and non-admin screens.

use topcoat::{
  Result,
  context::Cx,
  icon::{icon, iconify::iconify_icon},
  router::{href, request::original_uri},
  runtime::{Event, signal},
  view::{View, attributes, component, view},
};

use super::button::{ButtonSize, ButtonVariant, button};
use crate::features::auth::User;

/// Official Google "G" / GitHub mark (Lucide ships no brand icons).
#[component]
pub async fn brand_icon(cx: &Cx, brand: &str) -> Result<impl View> {
  Ok(view! {
    if brand == "google" {
        <svg viewBox="0 0 48 48" class="size-4" aria-hidden="true" focusable="false">
            <path
                fill="#EA4335"
                d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"
            ></path>
            <path
                fill="#4285F4"
                d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"
            ></path>
            <path
                fill="#FBBC05"
                d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"
            ></path>
            <path
                fill="#34A853"
                d="M24 48c6.48 0 11.93-2.130 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.160 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"
            ></path>
        </svg>
    } else {
        <svg
            viewBox="0 0 24 24"
            fill="currentColor"
            class="size-4"
            aria-hidden="true"
            focusable="false"
        >
            <path
                d="M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.040-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.910 1.23 3.220 0 4.610-2.805 5.625-5.475 5.920.42.36.81 1.096.81 2.220 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12"
            ></path>
        </svg>
    }
})
}

/// "Short links, managed" card with Google / GitHub sign-in (form POST to
/// `/auth/sign-in`; the server talks to Better Auth and redirects).
#[component]
pub async fn sign_in_card(cx: &Cx) -> Result<impl View> {
  let uri = original_uri(cx);
  // Come back to the same page (minus a previous error flag) after sign-in.
  let return_to = {
    let path = uri.path();
    let query: Vec<&str> = uri
      .query()
      .unwrap_or_default()
      .split('&')
      .filter(|kv| !kv.is_empty() && !kv.starts_with("sign_in_error="))
      .collect();
    if query.is_empty() {
      path.to_owned()
    } else {
      format!("{path}?{}", query.join("&"))
    }
  };
  let pending = signal(cx, String::new);

  Ok(view! {
    <div
        class="rise mx-auto flex max-w-sm flex-col items-center pt-10 text-center sm:pt-16"
    >
        <span
            class="grid size-14 place-items-center rounded-2xl bg-primary text-primary-foreground shadow-md"
        >
            icon(
                data: iconify_icon!("lucide:link-2"),
                attrs: attributes! { class="size-7" }
            )
        </span>
        <h1 class="mt-6 text-2xl font-semibold tracking-tight">
            "Short links, managed"
        </h1>
        <p class="mt-2 text-sm text-muted-foreground">
            "Sign in with an admin account to create and edit short links."
        </p>
        <form
            method="post"
            action=(href!(crate::features::auth::sign_in))
            class="mt-8 flex w-full flex-col gap-2.5"
        >
            <input type="hidden" name="return_to" value=(&return_to)>
            for (provider, label) in [
                ("google", "Continue with Google"),
                ("github", "Continue with GitHub"),
            ] {
                button(
                    variant: ButtonVariant::Outline,
                    size: ButtonSize::Lg,
                    attrs: attributes! {
                        type="submit"
                        name="provider"
                        value=(provider)
                        class="h-11 w-full"
                        @click=$(|_e: Event| pending.set(provider.to_owned()))
                    },
                    <span class="contents" :hidden=$(pending.get() == provider)>
                        brand_icon(brand: provider)
                    </span>
                    <span class="contents" :hidden=$(pending.get() != provider)>
                        icon(
                            data: iconify_icon!("lucide:loader-circle"),
                            attrs: attributes! { class="size-4 animate-spin" }
                        )
                    </span>
                    (label)
                )
            }
        </form>
    </div>
})
}

/// Signed in, but without the admin role.
#[component]
pub async fn no_access(cx: &Cx, user: &User) -> Result<impl View> {
  Ok(view! {
    <div
        class="rise mx-auto flex max-w-sm flex-col items-center pt-10 text-center sm:pt-16"
    >
        <span
            class="grid size-14 place-items-center rounded-2xl bg-muted text-muted-foreground"
        >
            icon(
                data: iconify_icon!("lucide:shield-alert"),
                attrs: attributes! { class="size-7" }
            )
        </span>
        <h1 class="mt-6 text-xl font-semibold tracking-tight">"Admins only"</h1>
        <p class="mt-2 text-sm text-muted-foreground">
            "You're signed in as "
            <span class="font-medium text-foreground">(&user.email)</span>
            ", which doesn't have admin access. Ask an admin to grant it, or sign in with another account."
        </p>
    </div>
})
}
