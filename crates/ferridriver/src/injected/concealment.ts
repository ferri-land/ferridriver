/**
 * What a person cannot see on the page they are looking at. Text for a reader or an
 * agent leaves it out: a page can carry instructions there that nobody would notice.
 *
 * Reading one property costs about as much as visiting the node, and a box three times
 * that, so each is read where it decides something: on every element what conceals all
 * inside it, and on those with text of their own what conceals text.
 */

/** What the ancestors of an element decided for it. */
export interface Sight {
  /** How far the scrolled boxes around it have moved it from where it can be scrolled to. */
  scrollX: number;
  scrollY: number;
  /** Where the page ends on the side it does not scroll to, when written right to left. */
  rightEdge: number | undefined;
  /** In a closed `<details>` that is read all the same: nothing there has a box. */
  folded: boolean;
}

export function sightOf(document: Document): Sight {
  const view = document.defaultView;
  const root = document.documentElement;
  const rightToLeft = !!view && !!root && view.getComputedStyle(root).direction === 'rtl';
  return {
    scrollX: view?.scrollX ?? 0,
    scrollY: view?.scrollY ?? 0,
    rightEdge: rightToLeft ? root.clientWidth : undefined,
    folded: false,
  };
}

/**
 * What the element passes on to its children, or `undefined` when nothing inside it
 * shows, whatever they say.
 */
export function sightInside(element: Element, style: CSSStyleDeclaration, display: string, sight: Sight): Sight | undefined {
  if (display === 'none' || Number(style.opacity) <= 0.01)
    return undefined;
  if (display === 'contents')
    return sight;
  const clipPath = style.clipPath;
  if (clipPath && clipPath !== 'none' && clipsEverything(clipPath))
    return undefined;
  const clip = style.clip;
  if (clip && clip !== 'auto' && clipsToNothing(clip) && /absolute|fixed/.test(style.position))
    return undefined;
  if (display === 'inline')
    return sight;
  const overflowY = style.overflowY;
  if (overflowY === 'visible' || sight.folded)
    return sight;
  const document = element.ownerDocument;
  if (element === document.body || element === document.documentElement)
    return sight;
  const { width, height } = element.getBoundingClientRect();
  if (width <= 1 || height <= 1)
    return undefined;
  const { scrollLeft, scrollTop } = element;
  return scrollLeft || scrollTop ? { ...sight, scrollX: sight.scrollX + scrollLeft, scrollY: sight.scrollY + scrollTop } : sight;
}

/** Whether the element's own text does not show. Descendants can still show theirs. */
export function concealsText(element: Element, style: CSSStyleDeclaration, display: string, sight: Sight): boolean {
  const hidden = sight.folded || display === 'contents' || !element.checkVisibility ? style.visibility !== 'visible' : !element.checkVisibility({ visibilityProperty: true });
  if (hidden || parseFloat(style.fontSize) < 1 || (!sight.folded && isOutOfSight(element, style, display, sight)))
    return true;
  if (display !== 'inline' && parseFloat(style.textIndent) <= -999)
    return true;
  return isTransparent(style.webkitTextFillColor || style.color) && !paintedByBackground(element);
}

/** Whether the element's box is nowhere a person can scroll to, or no box at all. */
export function isOutOfSight(element: Element, style: CSSStyleDeclaration, display: string, sight: Sight): boolean {
  const box = display === 'contents' ? boxOfContents(element) : element.getBoundingClientRect();
  if (!box.width && !box.height)
    return true;
  const { scrollX, scrollY, rightEdge } = sight;
  if (box.bottom + scrollY > 0 && (rightEdge === undefined ? box.right + scrollX > 0 : box.left + scrollX < rightEdge))
    return false;
  // A fixed box moves with nothing that scrolls.
  if (!isFixed(element, style))
    return true;
  return box.bottom <= 0 || (rightEdge === undefined ? box.right <= 0 : box.left >= rightEdge);
}

function boxOfContents(element: Element): DOMRect {
  const range = element.ownerDocument.createRange();
  range.selectNodeContents(element);
  return range.getBoundingClientRect();
}

function isFixed(element: Element, style: CSSStyleDeclaration): boolean {
  if (style.position === 'fixed')
    return true;
  for (let e = element.parentElement; e; e = e.parentElement) {
    if (e.ownerDocument.defaultView!.getComputedStyle(e).position === 'fixed')
      return true;
  }
  return false;
}

/** Whether an ancestor paints its background through the text, so that it shows. */
function paintedByBackground(element: Element): boolean {
  for (let e: Element | null = element; e; e = e.parentElement) {
    const style = e.ownerDocument.defaultView!.getComputedStyle(e);
    if ((style.backgroundClip || style.webkitBackgroundClip || '').includes('text'))
      return true;
  }
  return false;
}

function clipsToNothing(clip: string): boolean {
  const edges = /^rect\(([^)]*)\)$/.exec(clip)?.[1].split(/[\s,]+/).map(parseFloat);
  return !!edges && (edges[2] - edges[0] <= 1 || edges[1] - edges[3] <= 1);
}

function clipsEverything(path: string): boolean {
  const inset = /^inset\(([^)]*)\)/.exec(path)?.[1].split(' round ')[0].trim().split(/\s+/);
  if (inset?.every(edge => edge.endsWith('%'))) {
    const [top, right = top, bottom = top, left = right] = inset.map(parseFloat);
    return top + bottom >= 100 || left + right >= 100;
  }
  return /^circle\(0(px|%)?[\s)]/.test(path) || /^polygon\((0(px|%)? 0(px|%)?(, )?)+\)$/.test(path);
}

function isTransparent(color: string): boolean {
  if (color.startsWith('rgb('))
    return false;
  return color === 'transparent' || /^rgba\(.*,\s*0\)$/.test(color) || /\/\s*0\)$/.test(color);
}
