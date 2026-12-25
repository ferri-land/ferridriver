//! The browser around the page: its tabs, dialogs and downloads, and the
//! person it is set up for.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use ferridriver::Page;
use ferridriver::events::PageEvent;
use ferridriver::options::{BrowserContextOptions, EmulateMediaOptions, Geolocation, MediaOverride};
use ferridriver_bdd_macros::{given, step, then, when};
use ferridriver_test::expect::expect_poll;

use crate::element::Element;
use crate::step::StepError;
use crate::world::BrowserWorld;

// ── Tabs ──

async fn tabs(world: &BrowserWorld) -> Result<Vec<Page>, StepError> {
  let tabs = world.context()?.discover_pages().await;
  tabs.map_err(|e| StepError::wrap("list the tabs", &e))
}

async fn switch(world: &mut BrowserWorld, page: Page) -> Result<(), StepError> {
  let front = page.bring_to_front().await;
  front.map_err(|e| StepError::wrap("switch to the tab", &e))?;
  world.set_page(page)
}

#[when("I open a new tab")]
async fn open_tab(world: &mut BrowserWorld) {
  let page = world.context()?.new_page().await;
  world.set_page(page.map_err(|e| StepError::wrap("open a tab", &e))?)?;
}

/// The one a click has opened, once it is there.
#[when("I switch to the new tab")]
async fn switch_to_new_tab(world: &mut BrowserWorld) {
  let context = world.context()?.clone();
  let current = world.page()?.clone();
  let newest = move || {
    let (context, current) = (context.clone(), current.clone());
    async move {
      let tabs = context.discover_pages().await.unwrap_or_default();
      tabs.into_iter().next_back().filter(|page| *page != current)
    }
  };
  let there = newest.clone();
  let opened = expect_poll(move || {
    let newest = there();
    async move { newest.await.is_some() }
  });
  opened
    .to_equal(true)
    .await
    .map_err(|_| StepError::from("no tab was opened"))?;
  if let Some(page) = newest().await {
    switch(world, page).await?;
  }
}

/// Counted from 1, in the order they were opened.
#[when("I switch to tab {int}")]
async fn switch_to_tab(world: &mut BrowserWorld, number: usize) {
  let Some(at) = number.checked_sub(1) else {
    return Err(StepError::from("tabs are counted from 1"));
  };
  let context = world.context()?.clone();
  // A click may be about to open it.
  let there = expect_poll(move || {
    let context = context.clone();
    async move { context.discover_pages().await.map_or(0, |tabs| tabs.len()) }
  });
  let there = there.to_be_greater_than(at).await;
  there.map_err(|_| StepError::from(format!("there is no tab {number}")))?;
  if let Some(page) = tabs(world).await?.into_iter().nth(at) {
    switch(world, page).await?;
  }
}

#[when("I close the tab")]
async fn close_tab(world: &mut BrowserWorld) {
  let close = world.page()?.close().await;
  close.map_err(|e| StepError::wrap("close the tab", &e))?;
  if let Some(page) = tabs(world).await?.into_iter().next_back() {
    switch(world, page).await?;
  }
}

#[then("there should be {int} tab(s)")]
async fn tab_count(world: &mut BrowserWorld, count: usize) {
  let context = world.context()?.clone();
  let tabs = expect_poll(move || {
    let context = context.clone();
    async move { context.discover_pages().await.map_or(0, |tabs| tabs.len()) }
  });
  tabs.to_equal(count).await?;
}

// ── Dialogs ──

/// What to do with a dialog, and what those so far have said.
#[derive(Clone, Default)]
struct Dialogs {
  answer: Arc<Mutex<Option<String>>>,
  accept: Arc<Mutex<bool>>,
  said: Arc<Mutex<Vec<String>>>,
  heard: Vec<ferridriver::page::WeakPage>,
}

fn answer_dialogs(world: &mut BrowserWorld, accept: bool, answer: Option<String>) -> Result<(), StepError> {
  let page = world.page()?.clone();
  let mut dialogs = world.take_state::<Dialogs>().unwrap_or_default();
  *dialogs.accept.lock().unwrap_or_else(PoisonError::into_inner) = accept;
  *dialogs.answer.lock().unwrap_or_else(PoisonError::into_inner) = answer;
  let heard = dialogs
    .heard
    .iter()
    .any(|known| known.upgrade().is_some_and(|known| known == page));
  if !heard {
    dialogs.heard.push(page.downgrade());
    let Dialogs {
      answer, accept, said, ..
    } = dialogs.clone();
    page.events().on("dialog", move |event: PageEvent| {
      let PageEvent::Dialog(dialog) = event else { return };
      let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
      said.push(dialog.message().to_string());
      let accept = *accept.lock().unwrap_or_else(PoisonError::into_inner);
      let answer = answer.lock().unwrap_or_else(PoisonError::into_inner).clone();
      tokio::spawn(async move {
        let done = match (accept, answer) {
          (true, Some(answer)) => dialog.accept_with(answer).await,
          (true, None) => dialog.accept().await,
          (false, _) => dialog.dismiss().await,
        };
        if let Err(error) = done {
          tracing::debug!(%error, "a dialog was gone before it was answered");
        }
      });
    });
  }
  world.set_state(dialogs);
  Ok(())
}

/// From now on. Until a step says otherwise they are dismissed.
#[step("I accept dialogs")]
async fn accept_dialogs(world: &mut BrowserWorld) {
  answer_dialogs(world, true, None)?;
}

#[step("I dismiss dialogs")]
async fn dismiss_dialogs(world: &mut BrowserWorld) {
  answer_dialogs(world, false, None)?;
}

#[step("I answer dialogs with {string}")]
async fn answer_dialogs_with(world: &mut BrowserWorld, answer: String) {
  answer_dialogs(world, true, Some(answer))?;
}

#[then("a dialog should have said {string}")]
async fn dialog_said(world: &mut BrowserWorld, text: String) {
  let dialogs = world.get_state::<Dialogs>().cloned();
  let dialogs = dialogs.ok_or_else(|| StepError::from("say what to do with dialogs first, as in: I accept dialogs"))?;
  let said = expect_poll(move || {
    let said = dialogs.said.lock().unwrap_or_else(PoisonError::into_inner);
    std::future::ready(said.iter().any(|said| said.contains(&text)))
  });
  said.to_equal(true).await?;
}

// ── Downloads ──

/// The last file that was downloaded: its name, and where it is.
struct Downloaded(String, PathBuf);

fn downloaded(world: &BrowserWorld) -> Result<&Downloaded, StepError> {
  let file = world.get_state::<Downloaded>();
  file.ok_or_else(|| StepError::from("nothing has been downloaded yet"))
}

#[when("I download a file with {element}")]
async fn download(world: &mut BrowserWorld, element: Element) {
  let button = element.locate(world)?;
  let click = world.page()?.expect_download(|| async move { button.click().await });
  let (download, ()) = click
    .await
    .map_err(|e| StepError::wrap(format!("download with {element}"), &e))?;
  let path = download
    .path()
    .await
    .map_err(|e| StepError::wrap("download the file", &e))?;
  world.set_state(Downloaded(download.suggested_filename(), path));
}

#[then("the downloaded file should be called {string}")]
async fn downloaded_name(world: &mut BrowserWorld, name: String) {
  let Downloaded(actual, _) = downloaded(world)?;
  if *actual != name {
    let message = format!("the file is called \"{actual}\", not \"{name}\"");
    return Err(StepError::mismatch(message, name, actual.clone()));
  }
}

#[then("the downloaded file should contain {string}")]
async fn downloaded_text(world: &mut BrowserWorld, part: String) {
  let Downloaded(name, path) = downloaded(world)?;
  let bytes = std::fs::read(path).map_err(|e| StepError::from(format!("read {name}: {e}")))?;
  let text = String::from_utf8_lossy(&bytes);
  if !text.contains(&part) {
    let message = format!("{name} does not contain \"{part}\"");
    return Err(StepError::mismatch(message, part, text.into_owned()));
  }
}

// ── The person and their device ──

async fn set_up(world: &BrowserWorld, what: &str, options: BrowserContextOptions) -> Result<(), StepError> {
  let set = world.page()?.apply_context_options(&options).await;
  set.map_err(|e| StepError::wrap(format!("set the {what}"), &e))
}

#[given("the window is {int}x{int}")]
async fn window_size(world: &mut BrowserWorld, width: i64, height: i64) {
  let size = world.page()?.set_viewport_size((width, height)).await;
  size.map_err(|e| StepError::wrap("set the size of the window", &e))?;
}

#[given("my language is {string}")]
async fn language(world: &mut BrowserWorld, locale: String) {
  let options = BrowserContextOptions {
    locale: Some(locale),
    ..BrowserContextOptions::default()
  };
  set_up(world, "language", options).await?;
}

#[given("my time zone is {string}")]
async fn time_zone(world: &mut BrowserWorld, time_zone: String) {
  let options = BrowserContextOptions {
    timezone_id: Some(time_zone),
    ..BrowserContextOptions::default()
  };
  set_up(world, "time zone", options).await?;
}

/// The latitude and the longitude, which the page may ask for.
#[given("I am at {float}, {float}")]
async fn location(world: &mut BrowserWorld, latitude: f64, longitude: f64) {
  let grant = world.context()?.grant_permissions(["geolocation"]).await;
  grant.map_err(|e| StepError::wrap("let the page ask where I am", &e))?;
  let options = BrowserContextOptions {
    geolocation: Some(Geolocation {
      latitude,
      longitude,
      accuracy: 1.0,
    }),
    ..BrowserContextOptions::default()
  };
  set_up(world, "location", options).await?;
}

async fn prefer(world: &BrowserWorld, options: EmulateMediaOptions) -> Result<(), StepError> {
  let media = world.page()?.emulate_media().options(options).await;
  media.map_err(|e| StepError::wrap("set the preference", &e))
}

/// `dark` or `light`.
#[given("I prefer a {word} color scheme")]
async fn color_scheme(world: &mut BrowserWorld, scheme: String) {
  let options = EmulateMediaOptions {
    color_scheme: MediaOverride::Set(scheme),
    ..EmulateMediaOptions::default()
  };
  prefer(world, options).await?;
}

#[given("I prefer reduced motion")]
async fn reduced_motion(world: &mut BrowserWorld) {
  let options = EmulateMediaOptions {
    reduced_motion: MediaOverride::Set("reduce".to_string()),
    ..EmulateMediaOptions::default()
  };
  prefer(world, options).await?;
}
