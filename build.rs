fn main() {
  // Scan `src/` for Tailwind classes and compile `styles.css` (theme + utilities).
  topcoat::tailwind::BuildConfig::new()
    .input("styles.css")
    .render()
    .unwrap();

  // Stage the Lucide icon set for `iconify_icon!("lucide:...")`.
  topcoat::icon::iconify::BuildConfig::new()
    .icon_set("lucide")
    .stage()
    .unwrap();
}
