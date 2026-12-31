/**
 * What a person cannot see on the page they are looking at. Text for a reader or an
 * agent leaves it out: a page can carry instructions there that nobody would notice.
 */

/** What the ancestors of an element decided for it. */
export interface Sight {
  /** How far the scrolled boxes around it have moved it from where it can be scrolled to. */
  scrollX: number;
  scrollY: number;
  /** An ancestor paints its background through the text, so a transparent color shows. */
  paintedByBackground: boolean;
}

export function sightOf(document: Document): Sight {
  const view = document.defaultView;
  return { scrollX: view?.scrollX ?? 0, scrollY: view?.scrollY ?? 0, paintedByBackground: false };
}

/** Whether nothing inside the element shows, whatever its descendants say. */
export function concealsSubtree(element: Element, style: CSSStyleDeclaration, sight: Sight): boolean {
  if (style.display === 'none' || style.contentVisibility === 'hidden' || parseFloat(style.opacity) <= 0.01)
    return true;
  if (style.display === 'contents')
    return false;
  if (clipsEverything(style) || parseFloat(style.textIndent) <= -999)
    return true;
  const root = element.ownerDocument.documentElement;
  if (element === root || element === element.ownerDocument.body)
    return false;
  const box = element.getBoundingClientRect();
  if ((style.overflowX !== 'visible' && box.width <= 1) || (style.overflowY !== 'visible' && box.height <= 1))
    return true;
  if (!box.width && !box.height)
    return false;
  // A fixed box moves with nothing that scrolls.
  const fixed = style.position === 'fixed';
  const right = box.right + (fixed ? 0 : sight.scrollX);
  const bottom = box.bottom + (fixed ? 0 : sight.scrollY);
  if (bottom <= 0)
    return true;
  // A page written right to left scrolls to the left, and never past its right edge.
  if (root.ownerDocument.defaultView!.getComputedStyle(root).direction === 'rtl')
    return box.left + (fixed ? 0 : sight.scrollX) >= root.clientWidth;
  return right <= 0;
}

/** Whether the element's own text does not show. Descendants can still show theirs. */
export function concealsText(style: CSSStyleDeclaration, sight: Sight): boolean {
  if (style.visibility !== 'visible' || parseFloat(style.fontSize) < 1)
    return true;
  const fill = style.webkitTextFillColor || style.color;
  return isTransparent(fill) && !sight.paintedByBackground;
}

/** What the element passes on to its children. */
export function sightInside(element: Element, style: CSSStyleDeclaration, sight: Sight): Sight {
  const scrolls = style.overflowX !== 'visible' || style.overflowY !== 'visible';
  const viewport = element === element.ownerDocument.scrollingElement;
  const scrollX = scrolls && !viewport ? element.scrollLeft : 0;
  const scrollY = scrolls && !viewport ? element.scrollTop : 0;
  const painted = sight.paintedByBackground || (style.backgroundClip || style.webkitBackgroundClip || '').includes('text');
  if (!scrollX && !scrollY && painted === sight.paintedByBackground)
    return sight;
  return { scrollX: sight.scrollX + scrollX, scrollY: sight.scrollY + scrollY, paintedByBackground: painted };
}

function clipsEverything(style: CSSStyleDeclaration): boolean {
  if (style.position === 'absolute' || style.position === 'fixed') {
    const edges = /^rect\(([^)]*)\)$/.exec(style.clip)?.[1].split(/[\s,]+/).map(parseFloat);
    if (edges && (edges[2] - edges[0] <= 1 || edges[1] - edges[3] <= 1))
      return true;
  }
  const path = style.clipPath;
  if (!path || path === 'none')
    return false;
  const inset = /^inset\(([^)]*)\)/.exec(path)?.[1].split(' round ')[0].trim().split(/\s+/);
  if (inset?.every(edge => edge.endsWith('%'))) {
    const [top, right = top, bottom = top, left = right] = inset.map(parseFloat);
    return top + bottom >= 100 || left + right >= 100;
  }
  return /^circle\(0(px|%)?[\s)]/.test(path) || /^polygon\((0(px|%)? 0(px|%)?(, )?)+\)$/.test(path);
}

function isTransparent(color: string): boolean {
  return color === 'transparent' || /^rgba\(.*,\s*0\)$/.test(color) || /\/\s*0\)$/.test(color);
}
