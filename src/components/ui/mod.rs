//! UI primitives: rust-ui components (https://leptos.rust-ui.com, added with
//! `ui add`, see `ui_config.toml`), adapted for this app:
//!
//! - **Classes** are the old shadcn-svelte ("rhea" style) class strings, so
//!   the app looks the same as the SvelteKit version.
//! - **Controlled state**: rust-ui's dialog, dropdown, popover and switch keep
//!   their own state or wire themselves up with inline `<script>`s. Here they
//!   take signals/callbacks instead (`open`, `on_close`, `checked`), because
//!   the app opens dialogs from code (edit *this* link, close after saving).
//! - **Stable Rust**: rust-ui's helper crates (`leptos_ui`, `icons`) enable
//!   Leptos' `nightly` feature. Their `clx!` macro is vendored in [`macros`]
//!   and icons come from `icondata_lu` through [`icon::Icon`].

#[macro_use]
pub mod macros;

pub mod alert_dialog;
pub mod avatar;
pub mod badge;
pub mod button;
pub mod calendar;
pub mod card;
pub mod dialog;
pub mod dropdown_menu;
pub mod empty;
pub mod icon;
pub mod input;
pub mod input_group;
pub mod kbd;
pub mod label;
pub mod popover;
pub mod select;
pub mod separator;
pub mod skeleton;
pub mod spinner;
pub mod switch;
pub mod textarea;
pub mod toast;
pub mod tooltip;

/// Merge Tailwind classes; later classes win (`tw_merge`).
pub fn cn(base: &str, extra: &str) -> String {
  tw_merge::tw_merge!(base, extra)
}
