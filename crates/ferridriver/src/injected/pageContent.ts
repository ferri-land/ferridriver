/**
 * Reads what a page says in one pass over the live document, for
 * `crates/ferridriver/src/content` to turn into Markdown, text, links and tables.
 *
 * The answer is lines, since a string is what every protocol carries whole and cheaply:
 *
 *   +<flags><tag>   an element opens; flags are `0` plus BLOCK and APART
 *   @<key><value>   an attribute of the element just opened
 *   "<text>         text whose white space means nothing
 *   '<text>         text whose white space shows, `\r` for a line feed
 *   -               the element closes
 *   !               the reading stopped at the limit
 */

import { concealsText, isOutOfSight, sightInside, sightOf, type Sight } from './concealment';

interface CaptureOptions {
  /** Class names and ids, for telling the main content from the rest. */
  hints?: boolean;
  /** Bodies of closed `<details>`. */
  collapsed?: boolean;
  /** Documents of iframes. */
  frames?: boolean;
  /** Characters after which the reading stops. */
  limit?: number;
}

type Selector = string;

interface FieldSpec {
  selector?: Selector;
  all?: boolean;
  attribute?: string;
  read: 'text' | 'markdown' | 'html' | 'outerHtml' | 'attribute' | 'fields' | 'exists' | 'count' | 'value' | 'url';
  fields?: Record<string, FieldSpec>;
}

const BLOCK = 1;
const APART = 2;
const MAX_DEPTH = 200;
const MAX_VISIT_DEPTH = 2500;
const MAX_FRAME_DEPTH = 8;

const SKIPPED = new Set(['script', 'style', 'template', 'head', 'link', 'meta', 'title', 'svg', 'canvas', 'object', 'embed', 'datalist', 'option', 'optgroup', 'rp', 'track', 'source', 'param', 'map', 'progress', 'meter']);

/** Tags the converter tells apart. Any other is a block or nothing. */
const KEPT = new Set(['h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'p', 'ul', 'ol', 'menu', 'li', 'dl', 'dt', 'dd', 'blockquote', 'pre', 'table', 'caption', 'thead', 'tbody', 'tfoot', 'tr', 'td', 'th', 'hr', 'br', 'img', 'a', 'strong', 'b', 'em', 'i', 'del', 's', 'strike', 'code', 'kbd', 'samp', 'sup', 'sub', 'q', 'details', 'summary', 'figure', 'figcaption', 'main', 'article', 'section', 'nav', 'aside', 'header', 'footer', 'form', 'address', 'iframe', 'button', 'rt', 'video', 'audio', 'label', 'textarea', 'select', 'input']);

const LANDMARKS: Record<string, string> = { navigation: 'nav', main: 'main', banner: 'header', contentinfo: 'footer', complementary: 'aside', article: 'article', search: 'form' };

/** Elements that sit in a line until a flex container makes boxes of them. */
const INLINE = new Set(['a', 'span', 'b', 'strong', 'i', 'em', 'small', 'time', 'button', 'label', 'code', 'img', 'input', 'select', 'del', 's', 'abbr', 'cite', 'sup', 'sub', 'mark', 'kbd']);

const LINE_NUMBER = /(^|[\s_-])(line-?(num(ber)?s?|no|nr)|lineno|linenos|gutter|ln|hljs-ln-numbers)([\s_-]|$)/i;
const CONSENT = /cookie|consent|gdpr|datenschutz|tracking technolog|privacy (choice|preference|setting)/i;

const isBlank = (text: string) => !/[^ \t\n\f\r]/.test(text);
/** Names of pictures that only hold a place. */
const STAND_IN = /(^|[/_.-])(placeholder|spacer|blank|pixel|transparent|1x1|s)([_.-][^/]*)?\.(gif|png|svg|jpe?g|webp)([?#]|$)/i;
const collapse = (text: string) => (/[\t\n\f\r]| {2}/.test(text) ? text.replace(/[ \t\n\f\r]+/g, ' ') : text);
const oneLine = (value: string) => value.replace(/[\s\u0000-\u001f]+/g, ' ').trim();

class Capture {
  lines: string[] = [];
  frames: Element[] = [];
  private spent = 0;
  private stopped = false;
  /** Whether white space here would only separate blocks. */
  private atEdge = true;
  private limit: number;

  constructor(private options: CaptureOptions) {
    this.limit = options.limit || Infinity;
  }

  document(document: Document, frameDepth: number) {
    // A file of text is what it says, not the block of code a browser shows it in.
    // One that a script wrote into since keeps the type.
    const only = document.body?.childElementCount === 1 ? document.body.firstElementChild!.localName : '';
    if (only === 'pre' && /^text\/(plain|markdown|x-markdown)$/.test(document.contentType)) {
      this.open('source', BLOCK);
      this.text(document.body?.textContent ?? '', true);
      this.close(true);
      return;
    }
    const root = document.body ?? document.documentElement;
    if (root)
      this.element(root, sightOf(document), 0, frameDepth, false);
  }

  /** `root` alone, as it stands among its ancestors. */
  root(root: Element) {
    const document = root.ownerDocument;
    const chain: Element[] = [];
    for (let e = parentOf(root); e; e = parentOf(e))
      chain.push(e);
    let sight = sightOf(document);
    for (const ancestor of chain.reverse()) {
      const style = getStyle(ancestor);
      const inside = sightInside(ancestor, style, style.display, sight);
      if (!inside)
        return;
      sight = inside;
    }
    this.element(root, sight, 0, 0, false);
  }

  private open(tag: string, flags: number) {
    this.lines.push('+' + flags + tag);
    this.atEdge = !!(flags & BLOCK);
  }

  private close(block: boolean) {
    this.lines.push('-');
    this.atEdge = block;
  }

  private attribute(key: string, value: string | null | undefined) {
    if (value)
      this.lines.push('@' + key + oneLine(value));
  }

  private text(data: string, keepsSpace: boolean) {
    if (keepsSpace) {
      if (!data)
        return;
      this.lines.push("'" + data.replace(/\r\n?|\n/g, '\r'));
    } else {
      data = collapse(data);
      if (!data || (data === ' ' && this.atEdge))
        return;
      this.lines.push('"' + data);
    }
    this.atEdge = false;
    this.spent += data.length;
    if (this.spent > this.limit) {
      this.stopped = true;
      this.lines.push('!');
    }
  }

  private children(parent: Node, element: Element, style: CSSStyleDeclaration, display: string, sight: Sight, depth: number, frameDepth: number, row: boolean, inPre: boolean) {
    let shown: boolean | undefined;
    let keepsSpace: boolean | undefined;
    for (let child = parent.firstChild; child && !this.stopped; child = child.nextSibling) {
      const type = child.nodeType;
      if (type === 1) {
        this.element(child as Element, sight, depth, frameDepth, row, inPre);
        continue;
      }
      if (type !== 3)
        continue;
      const data = (child as Text).data;
      if (!inPre && isBlank(data)) {
        this.text(' ', false);
        continue;
      }
      shown ??= !concealsText(element, style, display, sight);
      if (!shown)
        continue;
      // Only a line feed tells the two apart by more than width.
      if (inPre || data.includes('\n'))
        keepsSpace ??= inPre || style.whiteSpace.startsWith('pre');
      this.text(data, !!keepsSpace);
    }
  }

  private element(element: Element, sight: Sight, depth: number, frameDepth: number, inRow: boolean, inPre = false): void {
    if (this.stopped || depth > MAX_VISIT_DEPTH)
      return;
    let tag = element.localName;
    if (SKIPPED.has(tag))
      return;
    const style = getStyle(element);
    const display = style.display;
    const inside = sightInside(element, style, display, sight);
    if (!inside || (tag === 'noscript' && !element.firstElementChild))
      return;
    let role: string | null = null;
    if (element.hasAttributes()) {
      if (element.getAttribute('aria-hidden') === 'true' && !holdsThePage(element))
        return;
      role = element.getAttribute('role');
      if (role === 'heading')
        tag = 'h' + Math.min(6, Math.max(1, Number(element.getAttribute('aria-level')) || 2));
      else if (role && !/^h[1-6]$/.test(tag))
        tag = LANDMARKS[role] ?? tag;
      if (tag === 'span' && element.classList.contains('katex') && this.formula(element))
        return;
    }
    if (inPre && (tag === 'button' || isGutter(element, style)))
      return;

    const inline = display.startsWith('inline') || display === 'contents' || display.startsWith('ruby');
    let flags = inline ? 0 : BLOCK;
    if (display !== 'inline' && inline && display !== 'contents' && !display.startsWith('ruby'))
      flags = APART;
    else if (display === 'table-cell' || (inRow && !inline && INLINE.has(element.localName)))
      flags = APART;
    const kept = KEPT.has(tag);
    // Past a depth no page reaches by meaning anything, only text is left to tell.
    const emits = (kept || flags !== 0) && depth < MAX_DEPTH;
    const struck = !emits || !kept ? isStruck(element, style, inline) : false;
    if (struck)
      this.open('del', 0);

    if (emits) {
      this.open(kept ? tag : 'div', flags);
      if (this.special(element, tag, style, display, inside, frameDepth)) {
        this.close(!!(flags & BLOCK));
        return;
      }
      if (this.options.hints)
        this.hint(element, tag, style);
      if (role === 'presentation' || role === 'none')
        this.attribute('r', 'none');
    }

    const pre = inPre || tag === 'pre';
    const row = isRow(style, display);
    const next = depth + 1;
    if (tag === 'details' && !(element as HTMLDetailsElement).open) {
      const summary = [...element.children].find(child => child.localName === 'summary');
      if (summary)
        this.element(summary, inside, next, frameDepth, false);
      if (this.options.collapsed) {
        const folded = { ...inside, folded: true };
        for (const child of element.children) {
          if (child !== summary)
            this.element(child, folded, next, frameDepth, false);
        }
      }
    } else if (element.shadowRoot) {
      this.children(element.shadowRoot, element, style, display, inside, next, frameDepth, row, pre);
    } else if (tag === 'slot' && (element as HTMLSlotElement).assignedNodes().length) {
      for (const node of (element as HTMLSlotElement).assignedNodes()) {
        if (node.nodeType === 1)
          this.element(node as Element, inside, next, frameDepth, row, pre);
        else if (node.nodeType === 3 && !concealsText(element, style, display, inside))
          this.text((node as Text).data, false);
      }
    } else {
      this.children(element, element, style, display, inside, next, frameDepth, row, pre);
    }

    if (emits)
      this.close(!!(flags & BLOCK));
    if (struck)
      this.close(false);
  }

  /** What an element says beside its children. Answers whether that was all of it. */
  private special(element: Element, tag: string, style: CSSStyleDeclaration, display: string, sight: Sight, frameDepth: number): boolean {
    switch (tag) {
      case 'a': {
        const written = element.getAttribute('href') ?? element.getAttribute('xlink:href');
        if (written !== null && written !== '#')
          this.attribute('h', link(element, written));
        this.attribute('l', element.getAttribute('aria-label') || element.getAttribute('title'));
        return false;
      }
      case 'img':
        if (style.visibility === 'visible' && !isLost(element, style, display, sight))
          this.image(element as HTMLImageElement);
        return true;
      case 'video':
      case 'audio': {
        const media = element as HTMLMediaElement;
        this.attribute('h', resolve(element, media.currentSrc || media.getAttribute('src') || element.querySelector('source')?.getAttribute('src')));
        this.attribute('l', element.getAttribute('aria-label') || element.getAttribute('title'));
        return true;
      }
      case 'ol': {
        const list = element as HTMLOListElement;
        if (list.start !== 1)
          this.attribute('n', String(list.start));
        if (list.reversed)
          this.attribute('v', '1');
        return false;
      }
      case 'li':
        if (element.hasAttribute('value'))
          this.attribute('n', element.getAttribute('value'));
        return false;
      case 'td':
      case 'th': {
        const cell = element as HTMLTableCellElement;
        if (cell.colSpan > 1)
          this.attribute('x', String(cell.colSpan));
        if (cell.rowSpan !== 1)
          this.attribute('y', String(cell.rowSpan));
        return false;
      }
      case 'pre':
      case 'code':
        this.attribute('g', language(element));
        return false;
      case 'input': {
        const input = element as HTMLInputElement;
        if (style.visibility !== 'visible')
          return true;
        if (input.type === 'checkbox' || input.type === 'radio')
          this.attribute('k', input.checked ? '1' : '0');
        else if (!['password', 'hidden', 'file', 'image', 'range', 'color'].includes(input.type) && !concealsText(element, style, display, sight))
          this.text(input.value, false);
        return true;
      }
      case 'textarea':
        if (!concealsText(element, style, display, sight))
          this.text((element as HTMLTextAreaElement).value, true);
        return true;
      case 'select':
        if (!concealsText(element, style, display, sight))
          this.text([...((element as HTMLSelectElement).selectedOptions ?? [])].map(option => oneLine(option.label || option.text)).join(', '), false);
        return true;
      case 'iframe':
        this.attribute('h', (element as HTMLIFrameElement).src);
        if (this.options.frames !== false && frameDepth < MAX_FRAME_DEPTH && style.visibility === 'visible' && !isLost(element, style, display, sight))
          this.frame(element as HTMLIFrameElement, frameDepth);
        return true;
    }
    return false;
  }

  private frame(frame: HTMLIFrameElement, frameDepth: number) {
    let inner: Document | null = null;
    try {
      inner = frame.contentDocument;
    } catch {
      // Another origin's: its own turn reads it.
    }
    if (inner) {
      this.document(inner, frameDepth + 1);
    } else {
      this.attribute('f', String(this.frames.length));
      this.frames.push(frame);
    }
  }

  private image(image: HTMLImageElement) {
    const alt = image.getAttribute('alt');
    // An empty name says it is decoration, unless it is all a link has.
    if (alt !== null && !alt.trim() && !image.closest('a'))
      return;
    if (!alt) {
      const { width, height } = image.getBoundingClientRect();
      const unloaded = !image.complete || !image.naturalWidth;
      const told = Number(image.getAttribute('width') ?? 100) > 2 && Number(image.getAttribute('height') ?? 100) > 2;
      if (width <= 2 && height <= 2 && !(unloaded && told))
        return;
    }
    const lazy = ['data-src', 'data-lazy-src', 'data-original', 'data-lazy'].map(name => image.getAttribute(name)).find(Boolean);
    const candidates = image.getAttribute('data-srcset') || image.getAttribute('srcset') || image.closest('picture')?.querySelector('source[srcset]')?.getAttribute('srcset');
    const shown = image.currentSrc || resolve(image, image.getAttribute('src'));
    const url = [shown, resolve(image, lazy), resolve(image, candidates?.trim().split(/[\s,]/)[0])].find(each => each && !each.startsWith('data:') && !each.startsWith('blob:'));
    if (!alt && url && STAND_IN.test(url))
      return;
    this.attribute('h', url);
    this.attribute('l', alt);
  }

  /**
   * KaTeX draws a formula in boxes and keeps its source beside it, unseen. The source is
   * what reads well, and stands for the boxes only when it says nothing they do not.
   */
  private formula(element: Element): boolean {
    const source = element.querySelector('annotation[encoding="application/x-tex"]')?.textContent?.trim();
    const drawn = element.querySelector('.katex-html')?.textContent ?? '';
    if (!source)
      return false;
    const words = source.replace(/\\[a-zA-Z]+/g, ' ').match(/\p{L}{3,}/gu) ?? [];
    const squeezed = drawn.replace(/\s/g, '');
    const text = words.every(word => squeezed.includes(word)) ? source : drawn;
    this.open('math', 0);
    if (element.parentElement?.classList.contains('katex-display'))
      this.attribute('d', '1');
    this.text(text, false);
    this.close(false);
    return true;
  }

  private hint(element: Element, tag: string, style: CSSStyleDeclaration) {
    const name = `${element.getAttribute('class') ?? ''} ${element.id}`.trim();
    if (name)
      this.attribute('c', name.slice(0, 120));
    const position = style.position;
    if ((position === 'fixed' || position === 'sticky' || element.getAttribute('role') === 'dialog' || tag === 'dialog') && asksConsent(element))
      this.attribute('o', '1');
  }
}

function getStyle(element: Element): CSSStyleDeclaration {
  return element.ownerDocument === document ? getComputedStyle(element) : (element.ownerDocument.defaultView ?? window).getComputedStyle(element);
}

function parentOf(element: Element): Element | null {
  return element.assignedSlot ?? element.parentElement ?? ((element.getRootNode() as ShadowRoot).host || null);
}

/** Whether a picture or a frame is off the page. One without a size yet is not. */
function isLost(element: Element, style: CSSStyleDeclaration, display: string, sight: Sight): boolean {
  const { width, height } = element.getBoundingClientRect();
  return !!(width || height) && isOutOfSight(element, style, display, sight);
}

/** An open dialog hides the page behind it from assistive technology, not from sight. */
function holdsThePage(element: Element): boolean {
  return !!element.querySelector('main, [role="main"], h1');
}

function isRow(style: CSSStyleDeclaration, display: string): boolean {
  return display.endsWith('flex') && style.flexDirection.startsWith('row');
}

function isStruck(element: Element, style: CSSStyleDeclaration, inline: boolean): boolean {
  if (!inline && element.childElementCount)
    return false;
  return (style.textDecorationLine || '').includes('line-through') && !!element.textContent!.trim();
}

function isGutter(element: Element, style: CSSStyleDeclaration): boolean {
  if (LINE_NUMBER.test(element.getAttribute('class') ?? ''))
    return /^[\s\d]*$/.test(element.textContent!);
  return (style.userSelect || style.webkitUserSelect) === 'none' && element.localName !== 'code';
}

function asksConsent(element: Element): boolean {
  const text = `${element.id} ${element.getAttribute('class') ?? ''} ${element.textContent!.slice(0, 5000)}`;
  return CONSENT.test(text) && !!element.querySelector('button, [role="button"], a, input[type="button"], input[type="submit"]');
}

function resolve(element: Element, url: string | null | undefined): string | undefined {
  if (!url)
    return undefined;
  try {
    return new URL(url, element.baseURI).href;
  } catch {
    return undefined;
  }
}

function link(element: Element, written: string): string | undefined {
  written = written.trim();
  // An address in full stays as the page has it.
  if (/^https?:\/\/\S+$/i.test(written))
    return written;
  const href = (element as HTMLAnchorElement).href as unknown;
  const url = typeof href === 'string' && href ? href : resolve(element, written);
  return url && /^(https?|mailto|tel|ftp|file):/i.test(url) ? url : undefined;
}

const LANGUAGE = /(?:^|\s)(?:language-|lang-|highlight-source-|highlight-|brush:\s*)([\w#+.-]+)/i;

function language(element: Element): string | undefined {
  const own = (e: Element | null | undefined) => {
    if (!e)
      return undefined;
    const told = e.getAttribute('data-language') || e.getAttribute('data-lang');
    if (told)
      return told;
    const found = LANGUAGE.exec(e.getAttribute('class') ?? '')?.[1];
    return found && !/^(source|text|none|plaintext|default|block|wrapper|container|box)$/i.test(found) ? found : undefined;
  };
  if (element.localName === 'code')
    return element.closest('pre') ? own(element) : undefined;
  return own(element) ?? own(element.parentElement) ?? own(element.parentElement?.parentElement);
}

// ─── What the page says about itself ────────────────────────────────────────

function metadata() {
  const attribute = (selector: string, name: string) => document.querySelector(selector)?.getAttribute(name)?.trim() || undefined;
  const meta: [string, string][] = [];
  for (const element of document.querySelectorAll('meta[content]')) {
    const name = element.getAttribute('property') || element.getAttribute('name') || element.getAttribute('itemprop') || element.getAttribute('http-equiv');
    const content = element.getAttribute('content')!.trim();
    if (name && content)
      meta.push([name.trim(), content]);
  }
  const links = [...document.querySelectorAll('link[rel][href]')]
    .filter(element => /\b(canonical|alternate|icon|apple-touch-icon|next|prev|author|license|amphtml|search)\b/i.test(element.getAttribute('rel')!))
    .map(element => ({
      rel: element.getAttribute('rel')!.toLowerCase(),
      url: resolve(element, element.getAttribute('href')) ?? '',
      type: element.getAttribute('type') || undefined,
      title: element.getAttribute('title') || undefined,
      language: element.getAttribute('hreflang') || undefined,
      sizes: element.getAttribute('sizes') || undefined,
    }));
  return {
    url: document.location.href,
    title: oneLine(document.title),
    language: document.documentElement?.getAttribute('lang')?.trim() || undefined,
    published: attribute('time[datetime][itemprop="datePublished"], article time[datetime], time[datetime][pubdate]', 'datetime'),
    meta,
    links,
    jsonLd: [...document.querySelectorAll('script[type="application/ld+json"]')].map(script => script.textContent!.trim()).filter(Boolean),
    microdata: [...document.querySelectorAll('[itemscope]:not([itemprop])')].slice(0, 200).map(item => microdata(item, 0)),
  };
}

function microdata(item: Element, depth: number): unknown {
  const properties = new Map<string, unknown[]>();
  const visit = (element: Element) => {
    for (const child of element.children) {
      const names = child.getAttribute('itemprop')?.trim().split(/\s+/);
      const nested = child.hasAttribute('itemscope');
      if (names?.[0]) {
        const value = nested && depth < 8 ? microdata(child, depth + 1) : itemValue(child);
        for (const name of names)
          properties.set(name, [...(properties.get(name) ?? []), value]);
      }
      if (!nested)
        visit(child);
    }
  };
  visit(item);
  return { type: item.getAttribute('itemtype') || undefined, id: item.getAttribute('itemid') || undefined, properties: Object.fromEntries(properties) };
}

function itemValue(element: Element): string {
  switch (element.localName) {
    case 'meta':
      return element.getAttribute('content') ?? '';
    case 'a':
    case 'link':
    case 'area':
      return resolve(element, element.getAttribute('href')) ?? '';
    case 'img':
    case 'audio':
    case 'video':
    case 'iframe':
    case 'source':
      return resolve(element, element.getAttribute('src')) ?? '';
    case 'time':
      return element.getAttribute('datetime') ?? oneLine(element.textContent!);
    case 'data':
    case 'meter':
      return element.getAttribute('value') ?? '';
    default:
      return oneLine(element.getAttribute('content') ?? element.textContent!);
  }
}

function forms(root: ParentNode) {
  return [...root.querySelectorAll('form')].slice(0, 100).map(form => ({
    name: form.getAttribute('name') || form.id || undefined,
    label: form.getAttribute('aria-label') || undefined,
    action: resolve(form, form.getAttribute('action') || form.ownerDocument.location.href),
    method: (form.getAttribute('method') || 'get').toLowerCase(),
    fields: [...form.elements]
      .filter(field => !['fieldset', 'object', 'output'].includes(field.localName))
      .slice(0, 500)
      .map(each => {
        const field = each as HTMLInputElement;
        const type = field.type || field.localName;
        const choices = field.localName === 'select' ? [...(each as unknown as HTMLSelectElement).options].slice(0, 500).map(option => ({ value: option.value, label: oneLine(option.label || option.text) })) : undefined;
        const label = field.labels?.length ? field.labels[0].textContent! : field.getAttribute('aria-label') || field.getAttribute('title') || (field.localName === 'button' ? field.textContent! : '');
        return {
          name: field.name || undefined,
          type,
          label: oneLine(label) || undefined,
          // What a page put in a password or a hidden field is not for reading out.
          value: type === 'password' || type === 'hidden' || type === 'file' ? undefined : field.value || undefined,
          checked: type === 'checkbox' || type === 'radio' ? field.checked : undefined,
          placeholder: field.getAttribute('placeholder') || undefined,
          required: field.required || undefined,
          disabled: field.disabled || undefined,
          options: choices,
        };
      }),
  }));
}

// ─── Extraction ─────────────────────────────────────────────────────────────

const MAX_MATCHES = 100_000;

class Extraction {
  private visits = 0;

  read(root: Element | Document, spec: FieldSpec): unknown {
    const matches = !spec.selector || spec.selector === ':scope' ? [root] : this.query(root, spec.selector, !spec.all && spec.read !== 'count');
    if (spec.read === 'count')
      return matches.length;
    if (spec.read === 'exists')
      return matches.length > 0;
    if (spec.all)
      return matches.map(match => this.value(match, spec));
    return matches.length ? this.value(matches[0], spec) : null;
  }

  private query(root: Element | Document, selector: string, first: boolean): (Element | Document)[] {
    const engine = window.__fd._injected;
    const parsed = engine.parseSelector(selector);
    return first ? [engine.querySelector(parsed, root, false)].filter(Boolean) : engine.querySelectorAll(parsed, root);
  }

  private value(node: Element | Document, spec: FieldSpec): unknown {
    if (++this.visits > MAX_MATCHES)
      throw new Error(`more than ${MAX_MATCHES} values matched`);
    const element = node.nodeType === 9 ? (node as Document).documentElement : (node as Element);
    switch (spec.read) {
      case 'fields': {
        const out: [string, unknown][] = [];
        for (const [name, field] of Object.entries(spec.fields ?? {}))
          out.push([name, this.read(node, field)]);
        return Object.fromEntries(out);
      }
      case 'attribute':
        return element.getAttribute(spec.attribute!);
      case 'url': {
        const written = element.getAttribute(spec.attribute ?? (element.hasAttribute('href') ? 'href' : 'src'));
        return resolve(element, written) ?? null;
      }
      case 'value':
        return (element as HTMLInputElement).value ?? null;
      case 'html':
        return element.innerHTML;
      case 'outerHtml':
        return element.outerHTML;
      default: {
        const capture = new Capture({ frames: false });
        capture.root(element);
        return { captured: capture.lines.join('\n') };
      }
    }
  }
}

(() => {
  if (window.__fdContent instanceof Object)
    return;
  const content = {
    /** The iframes of the last reading whose documents it could not reach. */
    frames: [] as Element[],

    /** One answer for everything asked of a document: a line of JSON, then the capture. */
    read(root: Element | null, asked: { capture?: CaptureOptions; metadata?: boolean; forms?: boolean }): string {
      const head = JSON.stringify({
        metadata: asked.metadata ? metadata() : undefined,
        forms: asked.forms ? forms(root ?? document) : undefined,
      });
      if (!asked.capture)
        return head;
      const capture = new Capture(asked.capture);
      if (root)
        capture.root(root);
      else
        capture.document(document, 0);
      content.frames = capture.frames;
      return head + '\n' + capture.lines.join('\n');
    },

    extract(root: Element | null, spec: FieldSpec): string {
      return JSON.stringify(new Extraction().read(root ?? document, spec) ?? null);
    },
  };
  window.__fdContent = content;
})();

declare global {
  interface Window {
    __fd: any;
    __fdContent: any;
  }
}
