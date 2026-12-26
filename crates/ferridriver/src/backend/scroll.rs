//! Scrolling an element into view without moving a page that already shows it.

/// Chromium's and `WebKit`'s `Element.scrollIntoViewIfNeeded`, for the engine without one: an
/// axis the element is hidden on is centred, any other moves as little as it takes, which is not
/// at all when the element is in view. An element of `display: contents` is where its first
/// child with a box is. A JavaScript function of the element, which answers with the state it
/// lacks when it cannot be scrolled to.
///
/// `injected/index.ts` has the same function for the actions that run there.
pub(crate) const SCROLL_INTO_VIEW_IF_NEEDED: &str = r"(element) => {
  if (!element.isConnected) return 'error:notconnected';
  const boxed = (el) => {
    if (el.ownerDocument.defaultView.getComputedStyle(el).display !== 'contents')
      return el.getClientRects().length ? el : null;
    for (const child of el.childNodes) {
      const text = child.nodeType === 3 && child.data.trim();
      const found = text ? el.parentElement : child.nodeType === 1 && boxed(child);
      if (found) return found;
    }
    return null;
  };
  element = boxed(element);
  if (!element) return 'error:notvisible';
  // The page's own `scroll-behavior` holds for the browser's own call.
  const smooth = (el) => {
    for (let at = el; at && at.nodeType !== 9; at = at.parentNode || at.host)
      if (at.nodeType === 1 && getComputedStyle(at).scrollBehavior === 'smooth') return true;
    return false;
  };
  if (typeof element.scrollIntoViewIfNeeded === 'function' && !smooth(element))
    return void element.scrollIntoViewIfNeeded();
  const hidden = (el) => {
    const win = el.ownerDocument.defaultView;
    const box = el.getBoundingClientRect();
    let [left, right, top, bottom] = [0, win.innerWidth, 0, win.innerHeight];
    for (let at = el.parentNode; at && at.nodeType !== 9; at = at.parentNode || at.host) {
      if (at.nodeType !== 1 || at === el.ownerDocument.body || at === el.ownerDocument.documentElement) continue;
      const { overflowX, overflowY } = win.getComputedStyle(at);
      const outer = at.getBoundingClientRect();
      const [x, y] = [outer.left + at.clientLeft, outer.top + at.clientTop];
      if (overflowX !== 'visible') [left, right] = [Math.max(left, x), Math.min(right, x + at.clientWidth)];
      if (overflowY !== 'visible') [top, bottom] = [Math.max(top, y), Math.min(bottom, y + at.clientHeight)];
    }
    return { x: box.right <= left || box.left >= right, y: box.bottom <= top || box.top >= bottom };
  };
  let { x, y } = hidden(element);
  try {
    // An element its own frame shows may be out of sight with the frame.
    for (let at = element.ownerDocument.defaultView.frameElement; at; at = at.ownerDocument.defaultView.frameElement) {
      const frame = hidden(at);
      [x, y] = [x || frame.x, y || frame.y];
    }
  } catch {}
  element.scrollIntoView({ block: y ? 'center' : 'nearest', inline: x ? 'center' : 'nearest', behavior: 'instant' });
}";
