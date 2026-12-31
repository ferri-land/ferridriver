//! Pictures of a page, and its accessibility tree.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

use super::page::JugglerPage;
use super::protocol::JugglerEvent;
use super::protocol::page::{
  Rect, ScreencastFrameAck, ScreencastFrameEvent, Screenshot, ScreenshotMimeType, StartScreencast, StopScreencast,
};
use crate::backend::screencast::{RawScreencast, RawScreencastFrame};
use crate::backend::{BackgroundColor, ImageFormat, ScreenshotCapture, ScreenshotScale};
use crate::error::{FerriError, Result};

/// From one picture to the next where the browser does not film: 15 a second.
const FILMING_INTERVAL: Duration = Duration::from_millis(66);

/// Film with single pictures until nobody takes them any more or the page is
/// closed. One that fails is left out: the page may be going elsewhere.
fn film<F>(
  is_closed: impl Fn() -> bool + Send + 'static,
  mut shoot: impl FnMut() -> F + Send + 'static,
) -> RawScreencast
where
  F: Future<Output = Result<RawScreencastFrame>> + Send,
{
  let (frames, taken) = tokio::sync::mpsc::unbounded_channel();
  let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
  tokio::spawn(async move {
    let mut due = tokio::time::interval(FILMING_INTERVAL);
    due.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    while !is_closed() {
      let picture = async {
        due.tick().await;
        shoot().await
      };
      let picture = tokio::select! {
        biased;
        _ = &mut stopped => break,
        picture = picture => picture,
      };
      match picture {
        Ok(picture) => {
          if frames.send(picture).is_err() {
            break;
          }
        },
        Err(error) => tracing::debug!(%error, "a picture of the screencast is left out"),
      }
    }
  });
  (taken, stop)
}

fn frame(event: ScreencastFrameEvent) -> Option<RawScreencastFrame> {
  Some(RawScreencastFrame {
    data: BASE64.decode(event.data).ok()?,
    timestamp: event.timestamp,
    device_width: Some(pixels(event.device_width)),
    device_height: Some(pixels(event.device_height)),
  })
}

#[expect(
  clippy::cast_possible_truncation,
  clippy::cast_sign_loss,
  reason = "a cast from a float stops at the ends of the integer, and a picture is no larger"
)]
fn pixels(length: f64) -> u32 {
  length.round() as u32
}

impl JugglerPage {
  /// # Errors
  /// For any colour: Firefox draws no page without its background.
  pub fn set_background_color(color: Option<BackgroundColor>) -> Result<()> {
    match color {
      None => Ok(()),
      Some(_) => Err(FerriError::unsupported("omitBackground is not supported in Firefox")),
    }
  }

  /// # Errors
  /// When the page goes away, or has nothing at that place.
  pub async fn take_screenshot(&self, capture: ScreenshotCapture) -> Result<Vec<u8>> {
    let rect = match (capture.document_rect, capture.viewport_rect) {
      (Some(rect), _) => rect,
      (None, Some(mut rect)) => {
        // The browser counts from the top of the document.
        let scrolled = self
          .evaluate("[window.scrollX, window.scrollY]")
          .await?
          .unwrap_or_default();
        let (x, y): (f64, f64) = serde_json::from_value(scrolled).unwrap_or_default();
        rect.x += x;
        rect.y += y;
        rect
      },
      (None, None) => return Err(FerriError::backend("screenshot: no rect to capture")),
    };
    let picture = self
      .send(&Screenshot {
        mime_type: match capture.format {
          ImageFormat::Png => ScreenshotMimeType::Png,
          ImageFormat::Jpeg => ScreenshotMimeType::Jpeg,
          ImageFormat::Webp => ScreenshotMimeType::Webp,
        },
        clip: Rect {
          x: rect.x,
          y: rect.y,
          width: rect.width,
          height: rect.height,
        },
        quality: capture.quality.map(Into::into),
        omit_device_scale_factor: Some(capture.scale == ScreenshotScale::Css),
      })
      .await?;
    BASE64
      .decode(picture.data)
      .map_err(|error| FerriError::protocol("Page.screenshot", error.to_string()))
  }

  /// # Errors
  /// When the page goes away.
  pub async fn start_screencast(&self, quality: u8, width: u32, height: u32) -> Result<RawScreencast> {
    let mut events = self.session.events();
    let started = self
      .send(&StartScreencast {
        width: width.into(),
        height: height.into(),
        quality: quality.into(),
      })
      .await;
    if let Err(error) = started {
      if self.is_closed() {
        return Err(error);
      }
      // The browser films an X11 window or none at all, and so nothing on Wayland.
      tracing::debug!(%error, "the browser does not film its window; taking single pictures");
      let (page, filmed) = (self.clone(), self.clone());
      return Ok(film(
        move || page.is_closed(),
        move || {
          let page = filmed.clone();
          async move { page.viewport_picture(quality).await }
        },
      ));
    }
    let (frames, taken) = tokio::sync::mpsc::unbounded_channel();
    let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
    let session = self.session.clone();
    tokio::spawn(async move {
      loop {
        let event = tokio::select! {
          biased;
          event = events.recv() => event,
          _ = &mut stopped => break,
        };
        let Some(event) = event else { break };
        let JugglerEvent::PageScreencastFrame(event) = event else {
          continue;
        };
        if frame(event).is_some_and(|frame| frames.send(frame).is_err()) {
          break;
        }
        // The next frame comes once this one is acknowledged. The page
        // may be closing, with nobody left to hear it.
        drop(session.send(&ScreencastFrameAck {}));
      }
      while let Ok(event) = events.try_recv() {
        if let JugglerEvent::PageScreencastFrame(event) = event
          && let Some(frame) = frame(event)
        {
          let _ = frames.send(frame);
        }
      }
    });
    Ok((taken, stop))
  }

  /// What the page shows, at its CSS size.
  async fn viewport_picture(&self, quality: u8) -> Result<RawScreencastFrame> {
    let shown = self
      .evaluate("[window.scrollX, window.scrollY, window.innerWidth, window.innerHeight]")
      .await?
      .unwrap_or_default();
    let (x, y, width, height): (f64, f64, f64, f64) = serde_json::from_value(shown)?;
    let picture = self
      .send(&Screenshot {
        mime_type: ScreenshotMimeType::Jpeg,
        clip: Rect { x, y, width, height },
        quality: Some(quality.into()),
        omit_device_scale_factor: Some(true),
      })
      .await?;
    Ok(RawScreencastFrame {
      data: BASE64
        .decode(picture.data)
        .map_err(|error| FerriError::protocol("Page.screenshot", error.to_string()))?,
      timestamp: std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64(),
      device_width: Some(pixels(width)),
      device_height: Some(pixels(height)),
    })
  }

  /// # Errors
  /// Never: a page that is gone records nothing any more.
  pub async fn stop_screencast(&self) -> Result<()> {
    if let Err(error) = self.session.send(&StopScreencast {}).await {
      tracing::debug!(%error, "the screencast ended with its page");
    }
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;
  use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

  use super::*;

  #[tokio::test(start_paused = true)]
  async fn filming_leaves_out_what_fails_and_ends_with_the_page_or_its_viewer() {
    let (closed, shots) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
    let start = || {
      let (closed, shots) = (Arc::clone(&closed), Arc::clone(&shots));
      film(
        move || closed.load(Ordering::SeqCst),
        move || {
          let shot = shots.fetch_add(1, Ordering::SeqCst);
          std::future::ready(if shot == 1 {
            Err(FerriError::backend("the page is going elsewhere"))
          } else {
            Ok(RawScreencastFrame {
              data: shot.to_le_bytes().to_vec(),
              timestamp: 0.0,
              device_width: None,
              device_height: None,
            })
          })
        },
      )
    };
    let (mut frames, _stop) = start();
    assert_eq!(frames.recv().await.expect("a frame").data[0], 0);
    assert_eq!(frames.recv().await.expect("one after the failure").data[0], 2);
    closed.store(true, Ordering::SeqCst);
    while frames.recv().await.is_some() {}

    closed.store(false, Ordering::SeqCst);
    let (mut frames, stop) = start();
    frames.recv().await.expect("a frame");
    drop(stop);
    while frames.recv().await.is_some() {}
    let taken = shots.load(Ordering::SeqCst);
    tokio::time::sleep(FILMING_INTERVAL * 5).await;
    assert_eq!(shots.load(Ordering::SeqCst), taken);
  }
}
