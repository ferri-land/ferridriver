//! `frameLocator` enter-frame and any-frame selector resolution helpers.

use crate::error::Result;
use crate::selectors;

/// `frameLocator()` without a selector: the rest of the selector may
/// match in any frame below the one it starts from.
#[doc(hidden)]
pub const ANY_FRAME: &str = "internal:control=any-frame";

/// [`ANY_FRAME`] with one of the frames picked, which is not to be had.
pub(super) const ANY_FRAME_NTH: &str = "internal:control=any-frame-nth";

pub(super) const NO_NTH_FRAME: &str = "Selecting the nth frame is not allowed on frameLocator().";

/// What an any-frame locator runs when no frame matches yet: a selector
/// that cannot match, so actions keep waiting and counts read zero.
pub(crate) const MATCHES_NOTHING: &str = ":not(*)";

/// Whether what `selector` matches may be in another frame than the one it is asked in.
pub(crate) fn enters_frame(selector: &str) -> bool {
  selector.contains("internal:control=enter-frame") || selector.contains(ANY_FRAME)
}

/// The engines whose body is another selector.
const COMPOSITE: [&str; 10] = [
  "internal:has",
  "internal:has-not",
  "internal:and",
  "internal:or",
  "internal:chain",
  "left-of",
  "right-of",
  "above",
  "below",
  "near",
];

pub(super) const ENTER_FRAME: &str = "internal:control=enter-frame";

/// `selector` with what a locator inside it says of the frames taken away,
/// where that is the way the whole selector goes: Playwright's
/// `parseSelector`. Any other way into a frame is refused.
pub(super) fn share_frames(selector: &str) -> Result<std::borrow::Cow<'_, str>> {
  if !enters_frame(selector) {
    return Ok(selector.into());
  }
  let parts = selectors::split_by_chain(selector);
  let mut shared: Vec<String> = Vec::with_capacity(parts.len());
  for part in parts {
    let composite = part.split_once('=').filter(|(name, _)| COMPOSITE.contains(name));
    let Some((name, body)) = composite.filter(|(_, body)| enters_frame(body)) else {
      shared.push(part.to_owned());
      continue;
    };
    let mut body: Vec<serde_json::Value> = serde_json::from_str(&format!("[{body}]"))?;
    if let Some(serde_json::Value::String(inner)) = body.first_mut() {
      *inner = without_shared_frames(inner, &shared, selector)?;
    }
    let body: Vec<String> = body.iter().map(ToString::to_string).collect();
    shared.push(format!("{name}={}", body.join(",")));
  }
  Ok(shared.join(" >> ").into())
}

/// Whether two parts ask the same, however they are written and whichever is captured.
fn same_part(one: &str, other: &str) -> bool {
  let (Ok(one), Ok(other)) = (selectors::parse(one), selectors::parse(other)) else {
    return false;
  };
  let same = |(one, other): (&selectors::SelectorPart, &selectors::SelectorPart)| {
    one.engine == other.engine && one.body == other.body
  };
  one.parts.len() == other.parts.len() && one.parts.iter().zip(&other.parts).all(same)
}

fn without_shared_frames(inner: &str, outer: &[String], whole: &str) -> Result<String> {
  let refuse = |reason: &str| {
    let shown = crate::locator_generator::as_locator(whole);
    let reason = format!("{reason} inside composite locators, while querying \"{shown}\"");
    Err(crate::error::FerriError::invalid_selector(whole, reason))
  };
  let inner = share_frames(inner)?;
  let mut parts = selectors::split_by_chain(&inner);
  let outer = match outer {
    [first, rest @ ..] if first == ANY_FRAME => rest,
    outer => outer,
  };
  if let Some(last) = parts.iter().rposition(|part| *part == ENTER_FRAME)
    && outer.get(..=last).is_some_and(|outer| {
      outer
        .iter()
        .zip(&parts[..=last])
        .all(|(outer, inner)| same_part(outer, inner))
    })
  {
    if parts[..=last].iter().any(|part| part.starts_with('*')) {
      return Err(crate::error::FerriError::invalid_selector(
        inner.as_ref(),
        "Can not capture the selector before diving into the frame. Only use * after the last frame has been selected",
      ));
    }
    parts.drain(..=last);
  }
  if parts.iter().any(|part| part.starts_with(ANY_FRAME)) {
    return refuse("frameLocator() is not allowed");
  }
  if parts.contains(&ENTER_FRAME) {
    return refuse("Frame locators are not allowed");
  }
  Ok(parts.join(" >> "))
}

/// A selector that starts in the element an `ElementHandle` has marked, and
/// goes on in any frame: the mark, and the rest.
pub(super) fn any_frame_below(selector: &str) -> Option<(&str, &str)> {
  let (scope, rest) = selector.split_once(" >> ")?;
  let rest = rest.strip_prefix(ANY_FRAME)?.trim_start().strip_prefix(">>")?;
  scope.starts_with("[data-fd-eh=").then(|| (scope, rest.trim()))
}

/// The selector after `frameLocator()`'s token, or `None` when the
/// selector does not start in any frame.
pub(super) fn any_frame_rest(selector: &str) -> Result<Option<&str>> {
  check_frames(selector)?;
  if selector.trim_start().starts_with(ANY_FRAME_NTH) {
    return Err(crate::error::FerriError::InvalidSelector {
      selector: selector.to_string(),
      reason: NO_NTH_FRAME.into(),
      call_log: Vec::new(),
    });
  }
  let Some(rest) = selector.trim().strip_prefix(ANY_FRAME) else {
    return Ok(None);
  };
  match rest.trim_start().strip_prefix(">>").map(str::trim) {
    Some(rest) if !rest.is_empty() => Ok(Some(rest)),
    _ => Err(crate::error::FerriError::InvalidSelector {
      selector: selector.to_string(),
      reason: "Selector cannot be empty after frameLocator()".into(),
      call_log: Vec::new(),
    }),
  }
}

/// Refuse a selector that goes into frames where it cannot: Playwright's
/// `splitSelectorByFrame`.
fn check_frames(selector: &str) -> Result<()> {
  if !enters_frame(selector) {
    return Ok(());
  }
  let wrong = |reason: &str| Err(crate::error::FerriError::invalid_selector(selector, reason));
  let parts = selectors::parse(selector)?.parts;
  let control = |part: &selectors::SelectorPart, what: &str| {
    part.body == what && part.engine == selectors::Engine::Other("internal:control".into())
  };
  // Of the frame the parts so far end up in.
  let mut within = 0;
  let mut any = false;
  let mut captured = false;
  for (index, part) in parts.iter().enumerate() {
    if control(part, "any-frame") {
      if index != 0 {
        return wrong("\"any-frame\" is only allowed as the first selector token");
      }
      any = true;
    } else if control(part, "enter-frame") {
      if within == 0 {
        return wrong("Selector cannot start with entering frame, select the iframe first");
      }
      if captured {
        return wrong(
          "Can not capture the selector before diving into the frame. Only use * after the last frame has been selected",
        );
      }
      within = 0;
    } else {
      within += 1;
      captured |= part.capture;
    }
  }
  match within {
    0 if any && parts.len() == 1 => wrong("Selector cannot be empty after frameLocator()"),
    0 => wrong("Selector cannot end with entering frame"),
    _ => Ok(()),
  }
}

/// Where `query`, a part of `selector`, is to be asked: a ref names the frame
/// of its element, and any other query stays in `frame`.
fn frame_of_ref(frame: crate::frame::Frame, query: &str, selector: &str) -> Result<crate::frame::Frame> {
  let first = selectors::split_by_chain(query).into_iter().next().unwrap_or_default();
  let numbered = first.strip_prefix("aria-ref=f").and_then(|rest| rest.split_once('e'));
  let Some((Ok(seq), Ok(_))) = numbered.map(|(seq, element)| (seq.parse::<u32>(), element.parse::<u32>())) else {
    return Ok(frame);
  };
  let page = frame.page();
  match page.with_frame_cache(|frames| frames.numbered(seq)) {
    Some(id) => Ok(crate::frame::Frame::new(page.clone(), id)),
    None => Err(crate::error::FerriError::invalid_selector(
      selector,
      "Invalid frame in aria-ref selector: the frame is gone. Take a new snapshot and use the ref it gives",
    )),
  }
}

/// Resolve `frameLocator` enter-frame hops from `start` into the deepest
/// frame plus the selector to run inside it.
pub(super) async fn resolve_frame_hops(
  start: crate::frame::Frame,
  selector: &str,
  strict: bool,
) -> Result<(crate::frame::Frame, String)> {
  const MARK: &str = ">> internal:control=enter-frame >>";
  if !selector.contains("internal:control=enter-frame") {
    return Ok((frame_of_ref(start, selector, selector)?, selector.to_string()));
  }
  let mut parts = selector.split(MARK).map(str::trim);
  let mut pending = parts.next().unwrap_or("").to_string();
  let mut cur = frame_of_ref(start, &pending, selector)?;
  for next in parts {
    let page_arc = cur.page().clone();
    let fid = cur.child_id();
    page_arc.inner().ensure_engine_injected().await?;
    let query = selectors::build_selone_js(&page_arc.inner().shared().selectors(), &pending, "window.__fd", strict)?;
    let found = selectors::query_one_prebuilt(page_arc.inner(), &query, &pending, fid.as_deref()).await;
    let el = match found {
      Ok(el) => el,
      Err(error) => {
        let Some(count) = selectors::parse_strict_violation_count(&error) else {
          return Err(error);
        };
        let error = crate::error::FerriError::strict(pending.clone(), count);
        return Err(selectors::matches_named(error, page_arc.inner(), &pending, fid.as_deref()).await);
      },
    };
    let handle = crate::element_handle::ElementHandle::from_any_element(page_arc.clone(), el).await?;
    let hidden = handle.frame_hidden().await?.map_err(|preview| {
      let refused = format!("Selector \"{pending}\" resolved to {preview}, <iframe> was expected");
      crate::error::FerriError::InvalidState(refused)
    })?;
    cur = handle
      .content_frame()
      .await?
      .ok_or_else(|| crate::error::FerriError::protocol("frameLocator", "<iframe> has no content frame"))?;
    if let Some(hidden) = hidden {
      cur.page().inner().ensure_engine_injected().await?;
      let told = format!("window.__fd.frameHidden({hidden})");
      cur.page().inner().evaluate_in_frame(&told, &cur.id()).await?;
    }
    pending = next.to_string();
    cur = frame_of_ref(cur, &pending, selector)?;
  }
  Ok((cur, pending))
}

/// Try `selector` from `root` and every frame below it, keeping the
/// frames it matches in. A start frame whose hops lead nowhere, or whose
/// document is between loads, is skipped as Playwright's no-stall pass
/// skips it.
pub(super) async fn resolve_in_any_frame(
  root: &crate::frame::Frame,
  selector: &str,
  strict: bool,
) -> Result<(crate::frame::Frame, String)> {
  let starts = vec![root.clone()];
  match_in_one(root, starts, selector, strict).await
}

/// [`resolve_in_any_frame`] below the element `scope` marks: in it, and in
/// the frames it holds.
pub(super) async fn resolve_in_any_frame_below(
  root: &crate::frame::Frame,
  scope: &str,
  selector: &str,
  strict: bool,
) -> Result<(crate::frame::Frame, String)> {
  let within = format!("{scope} >> {selector}");
  let mut starts = Vec::new();
  for child in root.child_frames() {
    let Ok(holder) = child.frame_element().await else {
      continue;
    };
    let held = format!(
      "el => !!el.closest({})",
      serde_json::to_string(scope).unwrap_or_default()
    );
    let argument = crate::protocol::SerializedArgument::default();
    let held = holder
      .as_js_handle()
      .evaluate_serialized(&held, argument, Some(true))
      .await;
    if matches!(held, Ok(crate::protocol::SerializedValue::Bool(true))) {
      starts.push(child);
    }
  }
  match count_in(root, &within).await {
    Ok(0) | Err(_) => match_in_one(root, starts, selector, strict).await,
    Ok(_) => {
      let (_, rest) = match_in_one(root, starts, selector, strict).await?;
      if rest == MATCHES_NOTHING {
        return Ok((root.clone(), within));
      }
      Err(in_several_frames(selector))
    },
  }
}

fn in_several_frames(selector: &str) -> crate::error::FerriError {
  crate::error::FerriError::InvalidSelector {
    selector: format!("{ANY_FRAME} >> {selector}"),
    reason: "frameLocator() matched elements in multiple frames.".into(),
    call_log: Vec::new(),
  }
}

/// The one frame of `starts` and of those below them that `selector`
/// matches in.
async fn match_in_one(
  root: &crate::frame::Frame,
  mut starts: Vec<crate::frame::Frame>,
  selector: &str,
  strict: bool,
) -> Result<(crate::frame::Frame, String)> {
  let mut next = 0;
  while next < starts.len() {
    let children = starts[next].child_frames();
    starts.extend(children);
    next += 1;
  }
  let mut matched: Vec<(crate::frame::Frame, String)> = Vec::new();
  for start in starts {
    let (frame, rest) = match resolve_frame_hops(start, selector, strict).await {
      Ok(resolved) => resolved,
      Err(error @ crate::error::FerriError::InvalidSelector { .. }) => return Err(error),
      Err(_) => continue,
    };
    if matched.iter().any(|(seen, _)| seen.id() == frame.id()) {
      continue;
    }
    match count_in(&frame, &rest).await {
      Ok(0) => {},
      Ok(_) => matched.push((frame, rest)),
      Err(error @ crate::error::FerriError::InvalidSelector { .. }) => return Err(error),
      Err(_) => {},
    }
  }
  if matched.len() > 1 {
    return Err(in_several_frames(selector));
  }
  Ok(
    matched
      .pop()
      .unwrap_or_else(|| (root.clone(), MATCHES_NOTHING.to_string())),
  )
}

/// Whether `selector`, starting with [`ANY_FRAME`], matches from `root` in
/// `frame` and in no other frame.
#[doc(hidden)]
pub async fn any_frame_resolves_to(root: &crate::frame::Frame, selector: &str, frame: &crate::frame::Frame) -> bool {
  let Ok(Some(rest)) = any_frame_rest(selector) else {
    return false;
  };
  match Box::pin(resolve_in_any_frame(root, rest, false)).await {
    Ok((resolved, rest)) => rest != MATCHES_NOTHING && resolved.id() == frame.id(),
    Err(_) => false,
  }
}

/// How many elements `selector` matches in `frame`, without strictness.
pub(super) async fn count_in(frame: &crate::frame::Frame, selector: &str) -> Result<usize> {
  let inner = frame.page().inner();
  let parts_json = inner.shared().selectors().parts_json(selector)?;
  let fd = inner.injected_script().await?;
  let js = format!("{fd}.selCount({parts_json})");
  let val = if frame.is_main_frame() {
    inner.evaluate(&js).await
  } else {
    inner.evaluate_in_frame(&js, &frame.id()).await
  }
  .map_err(|error| selectors::thrown_over(selector, error))?
  .and_then(|v| v.as_u64())
  .unwrap_or(0);
  Ok(usize::try_from(val).unwrap_or(usize::MAX))
}
