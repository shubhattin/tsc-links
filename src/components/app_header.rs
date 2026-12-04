//! Sticky top bar: brand, Links/Expenses switch, theme menu, account menu.
//!
//! Theme changes and sign-out are plain form POSTs (no client code).

use topcoat::{
  Result,
  context::Cx,
  icon::{icon, iconify::iconify_icon},
  router::{href, request::original_uri},
  runtime::link,
  view::{View, attributes, component, element_id, view},
};

use super::avatar::{AvatarSize, avatar, avatar_fallback, avatar_image};
use super::button::{ButtonSize, ButtonVariant, button_variants};
use super::dropdown_menu::{
  dropdown_menu, dropdown_menu_content, dropdown_menu_label, dropdown_menu_separator,
  dropdown_menu_trigger,
};
use super::floating::FloatingAlign;
use crate::features::auth::User;
use crate::features::theme::{Theme, theme};

/// Which page the header is on (to link to the other one).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
  Links,
  Expenses,
}

const MENU_ITEM: &str = "flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm \
  whitespace-nowrap outline-none hover:bg-foreground/5 focus-visible:bg-foreground/5 \
  active:bg-foreground/10 disabled:pointer-events-none disabled:opacity-50 \
  [&_svg]:size-4 [&_svg]:shrink-0";

#[component]
pub async fn app_header(cx: &Cx, user: Option<&User>, section: Section) -> Result<impl View> {
  let current = theme(cx);
  let uri = original_uri(cx);
  let return_to = uri
    .path_and_query()
    .map_or_else(|| "/".to_owned(), ToString::to_string);
  let theme_menu = element_id(cx);
  let account_menu = element_id(cx);
  let admin = user.is_some_and(User::is_admin);

  Ok(view! {
    <header class="sticky top-0 z-30 border-b bg-background/80 backdrop-blur">
        <div
            class="mx-auto flex h-14 w-full max-w-3xl items-center justify-between px-4"
        >
            link(
                href: href!(crate::app::home),
                attrs: attributes! {
                    class="flex items-center gap-2 font-semibold tracking-tight"
                },
                <span
                    class="grid size-7 place-items-center rounded-lg bg-primary text-primary-foreground shadow-sm"
                >
                    icon(
                        data: iconify_icon!("lucide:link-2"),
                        attrs: attributes! { class="size-4" }
                    )
                </span>
                "Links"
            )
            <div class="flex items-center gap-1">
                if admin {
                    match section {
                        Section::Expenses => {
                            link(
                                href: href!(crate::app::home),
                                attrs: attributes! {
                                    class=(topcoat::view::class!(
                                        button_variants(ButtonVariant::Ghost, ButtonSize::Sm),
                                        "max-sm:hidden",
                                    ))
                                },
                                "Links"
                            )
                        }
                        Section::Links => {
                            link(
                                href: href!(crate::app::expenses::page),
                                attrs: attributes! {
                                    class=(topcoat::view::class!(
                                        button_variants(ButtonVariant::Ghost, ButtonSize::Sm),
                                        "max-sm:hidden",
                                    ))
                                },
                                "Expenses"
                            )
                        }
                    }
                }

                dropdown_menu(
                    dropdown_menu_trigger(
                        target: &theme_menu,
                        attrs: attributes! {
                            aria-label="Theme"
                            class=(button_variants(
                                ButtonVariant::Ghost,
                                ButtonSize::Icon,
                            ))
                        },
                        <span class="hidden dark:contents">
                            icon(
                                data: iconify_icon!("lucide:sun"),
                                attrs: attributes! { class="size-4" }
                            )
                        </span>
                        <span class="contents dark:hidden">
                            icon(
                                data: iconify_icon!("lucide:moon"),
                                attrs: attributes! { class="size-4" }
                            )
                        </span>
                    )
                    dropdown_menu_content(
                        id: &theme_menu,
                        align: FloatingAlign::End,
                        <form
                            method="post"
                            action=(href!(crate::features::theme::set_theme))
                        >
                            <input type="hidden" name="return_to" value=(&return_to)>
                            for option in Theme::ALL {
                                <button
                                    type="submit"
                                    name="theme"
                                    value=(option.slug())
                                    class=(MENU_ITEM)
                                    aria-pressed=(if option == current {
                                        "true"
                                    } else {
                                        "false"
                                    })
                                >
                                    match option {
                                        Theme::System => {
                                            icon(data: iconify_icon!("lucide:monitor"))
                                        }
                                        Theme::Light => {
                                            icon(data: iconify_icon!("lucide:sun"))
                                        }
                                        Theme::Dark => {
                                            icon(data: iconify_icon!("lucide:moon"))
                                        }
                                    }
                                    (option.label())
                                    if option == current {
                                        <span class="ml-auto pl-4 text-muted-foreground">
                                            "✓"
                                        </span>
                                    }
                                </button>
                            }
                        </form>
                    )
                )

                if let Some(user) = user {
                    dropdown_menu(
                        dropdown_menu_trigger(
                            target: &account_menu,
                            attrs: attributes! { aria-label="Account" class="ml-1 rounded-full" },
                            avatar(
                                size: AvatarSize::Sm,
                                attrs: attributes! { class="size-8" },
                                avatar_fallback(
                                    attrs: attributes! { class="text-xs" },
                                    (user.initials())
                                )
                                if let Some(image) = &user.image {
                                    avatar_image(
                                        alt: user.name.clone(),
                                        attrs: attributes! { src=(image) referrerpolicy="no-referrer" }
                                    )
                                }
                            )
                        )
                        dropdown_menu_content(
                            id: &account_menu,
                            align: FloatingAlign::End,
                            attrs: attributes! { class="w-60" },
                            dropdown_menu_label(
                                attrs: attributes! { class="flex flex-col gap-0.5 font-normal" },
                                <span class="truncate text-sm font-medium text-foreground">
                                    (&user.name)
                                </span>
                                <span class="truncate text-xs text-muted-foreground">
                                    (&user.email)
                                </span>
                                if admin {
                                    <span
                                        class="mt-1 text-[11px] font-medium tracking-wide text-primary uppercase"
                                    >
                                        "Admin"
                                    </span>
                                }
                            )
                            dropdown_menu_separator()
                            if admin {
                                match section {
                                    Section::Expenses => {
                                        link(
                                            href: href!(crate::app::home),
                                            attrs: attributes! { class=(topcoat::view::class!(MENU_ITEM, "sm:hidden")) },
                                            icon(data: iconify_icon!("lucide:link-2"))
                                            "Links"
                                        )
                                    }
                                    Section::Links => {
                                        link(
                                            href: href!(crate::app::expenses::page),
                                            attrs: attributes! { class=(topcoat::view::class!(MENU_ITEM, "sm:hidden")) },
                                            icon(data: iconify_icon!("lucide:receipt-text"))
                                            "Expenses"
                                        )
                                    }
                                }
                                dropdown_menu_separator(
                                    attrs: attributes! { class="sm:hidden" }
                                )
                            }
                            <form
                                method="post"
                                action=(href!(crate::features::auth::sign_out))
                            >
                                <button type="submit" class=(MENU_ITEM)>
                                    icon(data: iconify_icon!("lucide:log-out"))
                                    "Sign out"
                                </button>
                            </form>
                        )
                    )
                }
            </div>
        </div>
    </header>
})
}
