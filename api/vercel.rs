//! Vercel function: every non-static path is rewritten here (vercel.json).
//!
//! `build.sh` builds this binary, bundles its Topcoat assets into
//! `dist/assets`, and vercel.json ships that directory with the function
//! (`includeFiles`).
//!
//! The adapter is plain `vercel_runtime`: each request goes straight to
//! `Router::handle`, and the response body is streamed back through a
//! channel (Topcoat's body is `!Sync`, the runtime's must be `Sync`).

use std::pin::Pin;
use std::task::{Context, Poll};

use http_body_util::BodyExt;
use tokio::sync::mpsc;
use topcoat::router::{Body, Router, request::Request as TopcoatRequest};
use tsc_links::AssetSource;
use vercel_runtime::{Error, Request, Response, ResponseBody, service_fn};

type Frame = http_body::Frame<bytes::Bytes>;

/// `http_body::Body` over a channel of frames (`Sync`, unlike the source body).
struct ChannelBody(mpsc::Receiver<Result<Frame, Error>>);

impl http_body::Body for ChannelBody {
  type Data = bytes::Bytes;
  type Error = Error;

  fn poll_frame(
    mut self: Pin<&mut Self>,
    cx: &mut Context<'_>,
  ) -> Poll<Option<Result<Frame, Error>>> {
    self.0.poll_recv(cx)
  }
}

/// Stream a Topcoat body into a runtime body without buffering it.
fn stream_body(mut body: Body) -> ResponseBody {
  let (tx, rx) = mpsc::channel(16);
  tokio::spawn(async move {
    while let Some(frame) = body.frame().await {
      let frame = frame.map_err(|e| -> Error { e });
      let failed = frame.is_err();
      if tx.send(frame).await.is_err() || failed {
        break;
      }
    }
  });
  ResponseBody(ChannelBody(rx).boxed())
}

#[tokio::main]
async fn main() -> Result<(), Error> {
  let state = tsc_links::init_state()
    .await
    .map_err(|e| -> Error { Box::new(std::io::Error::other(e)) })?;
  // Built once per instance and shared by every request.
  let router: &'static Router = Box::leak(Box::new(tsc_links::router(
    state,
    AssetSource::Directory("dist/assets"),
  )));

  vercel_runtime::run(service_fn(move |request: Request| async move {
    let (parts, body) = request.into_parts();
    let response = router
      .handle(TopcoatRequest::from_parts(parts, Body::new(body)))
      .await;
    let (parts, body) = response.into_parts();
    Ok::<_, Error>(Response::from_parts(parts, stream_body(body)))
  }))
  .await
}
