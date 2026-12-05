//! In-dialog invoice preview, straight from the same-origin invoice route
//! (`GET /api/expenses/{id}/invoice`, admin cookie included).
//!
//! - Images render directly.
//! - PDFs use the browser's own viewer in an `<iframe>` where there is one
//!   (desktop). Phones get none (Chrome on Android only shows an "Open"
//!   button that leaves the app), so there the pages are drawn onto
//!   canvases with pdf.js, vendored in `public/vendor/pdfjs-<version>/` and
//!   loaded only when such a preview opens.
//! - The header's download button saves the file (`?download=1`).

use leptos::html;
use leptos::prelude::*;

use crate::api::expenses::{ExpenseDto, ExpenseSourceDto};
use crate::components::ui::button::{ButtonSize, ButtonVariant, button_class};
use crate::components::ui::dialog::{Dialog, DialogDescription, DialogHeader, DialogTitle};
use crate::components::ui::icon::{Icon, LuDownload, LuTriangleAlert};
use crate::components::ui::skeleton::Skeleton;
use crate::utils::expenses::format_day;

#[component]
pub fn InvoiceViewerDialog(
  entry: RwSignal<Option<ExpenseDto>>,
  #[prop(into)] sources: Signal<Vec<ExpenseSourceDto>>,
) -> impl IntoView {
  let loaded = RwSignal::new(false);
  let failed = RwSignal::new(false);
  Effect::new(move |_| {
    entry.track();
    loaded.set(false);
    failed.set(false);
  });
  let title = move || {
    let e = entry.get()?;
    Some(
      sources
        .get()
        .into_iter()
        .find(|s| s.key == e.source_key)
        .map_or(e.source_key, |s| s.name),
    )
  };
  let download_url = move || {
    entry
      .read()
      .as_ref()
      .map(|e| format!("{}?download=1", e.invoice_url()))
  };
  view! {
    <Dialog open=Signal::derive(move || entry.read().is_some()) on_close=move |()| entry.set(None) class="sm:max-w-3xl">
      // `pr-7`: the download button sits 8px left of the dialog's close
      // button (absolutely placed at the top right).
      <div class="flex items-start gap-3 pr-7">
        <DialogHeader class="min-w-0 flex-1">
          <DialogTitle class="truncate">{move || title().unwrap_or_else(|| "Invoice".to_owned())}</DialogTitle>
          <DialogDescription>{move || entry.get().map(|e| format_day(&e.date))}</DialogDescription>
        </DialogHeader>
        <a
          href=download_url
          download=""
          aria-label="Download invoice"
          title="Download"
          class=button_class(
            ButtonVariant::Ghost,
            ButtonSize::IconSm,
            "-mt-2 shrink-0 border border-border bg-muted text-muted-foreground hover:text-foreground",
          )
        >
          <Icon icon=LuDownload />
        </a>
      </div>
      {move || {
        let e = entry.get()?;
        let url = e.invoice_url();
        let is_pdf = e.invoice_mime.as_deref() == Some("application/pdf");
        Some(if is_pdf && inline_pdf_viewer() {
          view! { <iframe title="Invoice PDF" src=url class="h-[70svh] w-full rounded-xl border"></iframe> }.into_any()
        } else if is_pdf {
          view! { <PdfPages url /> }.into_any()
        } else {
          view! {
            <Show when=move || !loaded.get() && !failed.get()>
              <Skeleton class="h-[60svh] w-full rounded-xl" />
            </Show>
            <Show when=move || failed.get()>
              <LoadError message="Could not load the invoice" />
            </Show>
            <div
              class="grid max-h-[70svh] place-items-center overflow-auto rounded-xl border bg-muted/30 p-2"
              class:hidden=move || !loaded.get()
            >
              <img
                src=url
                alt="Invoice"
                class="max-h-[68svh] w-auto rounded-lg object-contain"
                on:load=move |_| loaded.set(true)
                on:error=move |_| failed.set(true)
              />
            </div>
          }
            .into_any()
        })
      }}
    </Dialog>
  }
}

#[component]
fn LoadError(message: &'static str) -> impl IntoView {
  view! {
    <div class="flex flex-col items-center gap-2 py-12 text-center">
      <Icon icon=LuTriangleAlert class="size-6 text-destructive" />
      <p class="text-sm text-muted-foreground">{message}</p>
    </div>
  }
}

/// Whether the browser shows PDFs inside the page: it says so
/// (`navigator.pdfViewerEnabled`) and has a fine pointer (desktop). Phones
/// render with pdf.js instead. Only called in the browser (the dialog body
/// never renders on the server).
fn inline_pdf_viewer() -> bool {
  #[cfg(feature = "hydrate")]
  {
    let window = window();
    let enabled = js_sys::Reflect::get(&window.navigator(), &"pdfViewerEnabled".into())
      .ok()
      .and_then(|v| v.as_bool())
      .unwrap_or(false);
    let fine_pointer = window
      .match_media("(pointer: fine)")
      .ok()
      .flatten()
      .is_some_and(|m| m.matches());
    enabled && fine_pointer
  }
  #[cfg(not(feature = "hydrate"))]
  true
}

#[derive(Clone, Copy, PartialEq, Eq)]
// Only the browser leaves `Loading`.
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum PdfState {
  Loading,
  Ready,
  Failed,
}

/// Every page of the PDF at `url`, drawn with pdf.js at the container's
/// width.
#[component]
fn PdfPages(url: String) -> impl IntoView {
  let state = RwSignal::new(PdfState::Loading);
  let pages = NodeRef::<html::Div>::new();
  #[cfg(feature = "hydrate")]
  Effect::new(move |_| {
    let Some(pages) = pages.get() else { return };
    let url = url.clone();
    leptos::task::spawn_local(async move {
      let result = pdfjs::render(&url, &pages).await;
      if let Err(e) = &result {
        leptos::logging::error!("pdf preview failed: {e:?}");
      }
      // The dialog may have closed meanwhile.
      let _ = state.try_set(if result.is_ok() {
        PdfState::Ready
      } else {
        PdfState::Failed
      });
    });
  });
  #[cfg(not(feature = "hydrate"))]
  let _ = url;
  view! {
    <Show when=move || state.get() == PdfState::Loading>
      <Skeleton class="h-[60svh] w-full rounded-xl" />
    </Show>
    <Show when=move || state.get() == PdfState::Failed>
      <LoadError message="Could not show this PDF. Download it instead." />
    </Show>
    // Not `hidden` while loading: the pages are sized from its width.
    <div
      class="max-h-[70svh] overflow-auto rounded-xl border bg-muted/30 p-2"
      class:hidden=move || state.get() == PdfState::Failed
      class:border-0=move || state.get() == PdfState::Loading
      class:p-0=move || state.get() == PdfState::Loading
    >
      <div node_ref=pages class="space-y-2"></div>
    </div>
  }
}

/// pdf.js through `js_sys` (it has no Rust bindings; a JS snippet file would
/// ship under an unhashed name, see AGENTS.md on asset caching).
#[cfg(feature = "hydrate")]
mod pdfjs {
  use js_sys::{Function, Object, Promise, Reflect};
  use leptos::prelude::{document, window};
  use wasm_bindgen::{JsCast, JsValue};
  use wasm_bindgen_futures::JsFuture;

  /// Versioned path: a cached copy can never be mixed with another version.
  const BASE: &str = "/vendor/pdfjs-6.5.438";

  fn get(target: &JsValue, key: &str) -> Result<JsValue, JsValue> {
    Reflect::get(target, &key.into())
  }

  fn call(target: &JsValue, method: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
    let f: Function = get(target, method)?.dyn_into()?;
    f.apply(target, &args.iter().collect())
  }

  fn object(entries: &[(&str, JsValue)]) -> Result<JsValue, JsValue> {
    let obj = Object::new();
    for (key, value) in entries {
      Reflect::set(&obj, &(*key).into(), value)?;
    }
    Ok(obj.into())
  }

  async fn resolve(value: JsValue) -> Result<JsValue, JsValue> {
    JsFuture::from(Promise::resolve(&value)).await
  }

  /// The pdf.js module (the browser caches the import after the first one).
  async fn module() -> Result<JsValue, JsValue> {
    // wasm-bindgen has no dynamic `import()`; a `Function` body can use it.
    let import = Function::new_with_args("url", "return import(url)");
    let lib = resolve(import.call1(&JsValue::NULL, &format!("{BASE}/pdf.min.mjs").into())?).await?;
    let worker = get(&lib, "GlobalWorkerOptions")?;
    Reflect::set(
      &worker,
      &"workerSrc".into(),
      &format!("{BASE}/pdf.worker.min.mjs").into(),
    )?;
    Ok(lib)
  }

  /// Draw every page of `url` into `container`, one canvas per page.
  pub async fn render(url: &str, container: &web_sys::HtmlElement) -> Result<(), JsValue> {
    let lib = module().await?;
    let params = object(&[
      ("url", url.into()),
      // Fonts PDFs name without embedding (Helvetica…), fetched on demand.
      (
        "standardFontDataUrl",
        format!("{BASE}/standard_fonts/").into(),
      ),
    ])?;
    let task = call(&lib, "getDocument", &[params])?;
    let doc = resolve(get(&task, "promise")?).await?;
    let result = render_pages(&doc, container).await;
    let _ = call(&doc, "destroy", &[]);
    result
  }

  async fn render_pages(doc: &JsValue, container: &web_sys::HtmlElement) -> Result<(), JsValue> {
    let count = get(doc, "numPages")?.as_f64().unwrap_or(0.0) as u32;
    let width = f64::from(container.client_width().max(1));
    let ratio = window().device_pixel_ratio().max(1.0);
    for n in 1..=count {
      let page = resolve(call(doc, "getPage", &[n.into()])?).await?;
      let natural = call(&page, "getViewport", &[object(&[("scale", 1.0.into())])?])?;
      let natural_width = get(&natural, "width")?.as_f64().unwrap_or(width);
      // Sharp on high-DPI screens: draw at device pixels, show at CSS width.
      let scale = width / natural_width * ratio;
      let viewport = call(&page, "getViewport", &[object(&[("scale", scale.into())])?])?;
      let canvas: web_sys::HtmlCanvasElement =
        document().create_element("canvas")?.unchecked_into();
      canvas.set_width(get(&viewport, "width")?.as_f64().unwrap_or(0.0).ceil() as u32);
      canvas.set_height(get(&viewport, "height")?.as_f64().unwrap_or(0.0).ceil() as u32);
      canvas.set_class_name("block h-auto w-full rounded-lg bg-white shadow-sm");
      canvas.set_attribute("aria-label", &format!("Page {n} of {count}"))?;
      container.append_child(&canvas)?;
      let context = canvas
        .get_context("2d")?
        .ok_or_else(|| JsValue::from_str("no 2d canvas context"))?;
      let params = object(&[
        ("canvas", canvas.clone().into()),
        ("canvasContext", context.into()),
        ("viewport", viewport),
      ])?;
      let task = call(&page, "render", &[params])?;
      resolve(get(&task, "promise")?).await?;
    }
    Ok(())
  }
}
