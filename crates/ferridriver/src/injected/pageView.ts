/**
 * The page as an agent is shown it: every text a person can see, and every element they
 * can act on, in lines that `crates/ferridriver/src/snapshot` puts together for all frames.
 */

import { concealsText, isOutOfSight, sightInside, sightOf, type Sight } from './concealment';
import { refs } from './local/refs';
import * as roles from './roleUtils';

interface ViewOptions {
  /** Only what can be acted on, and what it is in. */
  controls?: boolean;
  /** Levels of lines, the first being 0. */
  depth?: number;
  /** Whether the frame is where nothing can be acted on. */
  inert?: boolean;
  /** What a reference starts with: the number of the frame. */
  prefix?: string;
  /** The last number given in documents this frame has left. */
  after?: number;
  /** What no text of the page has, made up for this view. See `mark`. */
  secret?: string;
}

interface FrameSlot {
  /** The line of the iframe. */
  line: number;
  depth: number;
  /** Its place among `window.frames`, or -1 in a shadow tree. */
  index: number;
  ref: string;
  inert: boolean;
}

/** Text, a line break, or something with a line of its own or a place in one. */
type Piece = string | Item;

interface Item {
  kind: 'control' | 'picture' | 'box' | 'row' | 'cell' | 'frame';
  /** Its role, name, reference and states. */
  head: string;
  name: string;
  value?: string;
  pieces: Piece[];
  /** Rows a cell goes over. */
  rows?: number;
  frame?: { index: number; ref: string; inert: boolean };
  /** Filled in, so that it has a line of its own where there is room. */
  isField?: boolean;
}

/** A line and what is inside it. */
interface Block {
  head: string;
  body: string;
  inside: Block[];
  /** Whether the line itself has something to act on. */
  acts: boolean;
  /** The items of a line of text, each on its own. */
  items: string[];
  frame?: Item['frame'];
}

interface Around {
  sight: Sight;
  /** The cursor of the parent, which its children inherit. */
  pointer: boolean;
  /** In a control, whose name its content is. */
  inControl: boolean;
  /** Where nothing can be acted on, whatever it looks like. */
  inert: boolean;
  /** In a row of boxes, where inline elements are boxes only by the layout. */
  inRow: boolean;
  keepsLines: boolean;
}

const BREAK = '\n';
const MATHML = 'http://www.w3.org/1998/Math/MathML';
/** Text of a link or a clickable box that is shown whole as its name. */
const LONGEST_NAME = 200;
const MOST_OPTIONS = 10;
const MAX_DEPTH = 2000;
const SMALL_PICTURE = 32;

const SKIPPED = new Set(['script', 'style', 'template', 'head', 'link', 'meta', 'title', 'datalist', 'rp', 'track', 'source', 'param', 'map', 'defs', 'symbol', 'desc', 'metadata', 'col', 'colgroup', 'x-pw-glass', 'x-fd-marks']);
/** Elements without a role of their own, so that none has to be looked for. */
const PLAIN = new Set(['div', 'span', 'b', 'i', 'u', 's', 'small', 'big', 'font', 'center', 'label', 'legend', 'figcaption', 'br', 'wbr', 'slot', 'address', 'abbr', 'cite', 'q', 'kbd', 'samp', 'var', 'bdi', 'bdo', 'dl', 'picture', 'hgroup', 'ruby', 'rt', 'body', 'html', 'noscript', 'p', 'strong', 'em', 'mark', 'sub', 'sup', 'code', 'pre', 'del', 'ins', 'time', 'dfn', 'caption', 'thead', 'tbody', 'tfoot', 'optgroup', 'g', 'text', 'tspan', 'foreignobject', 'nobr', 'strike', 'tt']);
/** Elements that sit in a line until a flex container makes boxes of them. */
const INLINE = new Set(['a', 'span', 'b', 'strong', 'i', 'em', 'small', 'time', 'button', 'label', 'code', 'img', 'input', 'select', 'del', 's', 'abbr', 'cite', 'sup', 'sub', 'mark', 'kbd', 'svg', 'u', 'font', 'data', 'output']);

const CONTROLS = new Set(['button', 'link', 'textbox', 'searchbox', 'combobox', 'listbox', 'option', 'checkbox', 'radio', 'switch', 'slider', 'spinbutton', 'tab', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'treeitem']);
/** Controls that are around others, or are filled in and not read. */
const HOLDERS = new Set(['listbox', 'treeitem', 'combobox']);
const FIELDS = new Set(['textbox', 'searchbox', 'spinbutton', 'combobox', 'slider', 'listbox']);
const BOXES = new Set(['alert', 'alertdialog', 'article', 'banner', 'blockquote', 'complementary', 'contentinfo', 'definition', 'dialog', 'directory', 'feed', 'figure', 'form', 'grid', 'group', 'heading', 'list', 'listitem', 'log', 'main', 'marquee', 'menu', 'menubar', 'navigation', 'note', 'radiogroup', 'region', 'search', 'status', 'table', 'tablist', 'tabpanel', 'term', 'timer', 'toolbar', 'tooltip', 'tree', 'treegrid']);
/** Boxes that say nothing unless they have a name. */
const NAMED_ONLY = new Set(['group', 'list', 'figure', 'radiogroup', 'directory', 'region', 'form']);
/** Boxes of one line, inside which a click counts. */
const LINES = new Set(['heading', 'listitem', 'term', 'definition', 'blockquote', 'note', 'status', 'alert']);
const CELLS = new Set(['cell', 'gridcell', 'columnheader', 'rowheader']);
const MEASURED = new Set(['progressbar', 'meter', 'scrollbar']);
const PICTURES = new Set(['img', 'svg', 'canvas', 'video', 'audio', 'object', 'embed']);

/** Around text that is struck through: characters no text has. */
const [STRUCK, STRUCK_END] = ['\uFDD0', '\uFDD1'];
/** Glyphs of icon fonts, and the characters above. */
const PRIVATE_USE = /[\uE000-\uF8FF\uFDD0-\uFDEF]/g;
const ICON_FONT = /^[^,]*(icon|glyph|awesome|material symbols)/i;

const style = (element: Element, pseudo?: string) => (element.ownerDocument.defaultView ?? window).getComputedStyle(element, pseudo);
const clean = (text: string) =>
  text.replace(/[\s\u00AD\u200B-\u200D\u2060\uFEFF]+/g, ' ').replace(/\uFDD0 ?/g, '~~').replace(/ ?\uFDD1/g, '~~').trim();
let open = '';
/**
 * What the view says about a thing, which the host puts in brackets. Text of the page comes
 * from too many places to be sure of each, so the host trusts none that is not marked so.
 */
const mark = (said: string) => ` ${open}${said}\uFDD3`;
const acts = (head: string) => head.includes(`${open}ref=`);
const escaped = (text: string) => text.replace(/(\\*)"/g, '$1$1\\"').replace(/\\+$/, '$&$&');
const inQuotes = (text: string) => `"${escaped(text)}"`;
const isItem = (piece: Piece): piece is Item => typeof piece !== 'string';
const parentOf = (element: Element): Element | null => element.assignedSlot ?? element.parentElement ?? ((element.getRootNode() as ShadowRoot).host || null);

class View {
  frames: FrameSlot[] = [];
  /** Lines that were left out for what the caller asked. */
  left = 0;
  private lines: string[] = [];
  private labels = new Map<Element, Element>();
  /** For each table body, the rows that the cell of each column still goes over. */
  private cellsAbove = new Map<Element, number[]>();
  private registry = refs();
  private modal: Element | null = null;
  private frameworkKey: string | undefined;

  constructor(private options: ViewOptions, private page: Document) {
    this.registry.last = Math.max(this.registry.last, options.after ?? 0);
    for (const [ref, element] of this.registry.given) {
      if (!element.isConnected)
        this.registry.given.delete(ref);
    }
    try {
      this.modal = [...page.querySelectorAll('dialog:modal')].pop() ?? null;
    } catch {
      // Not every browser has the pseudo-class.
    }
    for (const field of page.querySelectorAll('[aria-labelledby]')) {
      for (const label of FIELDS.has(roles.getAriaRole(field) ?? '') ? roles.getAriaLabelledByElements(field) ?? [] : [])
        this.labels.set(label, field);
    }
  }

  /** The lines of `root`, or `undefined` when none of it can be seen. */
  take(root: Element): string[] | undefined {
    const chain: Element[] = [];
    for (let e = parentOf(root); e; e = parentOf(e))
      chain.unshift(e);
    let sight = sightOf(this.page);
    let pointer = false;
    for (const ancestor of chain) {
      const computed = style(ancestor);
      const inside = sightInside(ancestor, computed, computed.display, sight);
      if (!inside)
        return undefined;
      sight = inside;
      pointer = computed.cursor === 'pointer';
    }
    const inert = !!this.options.inert || (this.modal ? !this.modal.contains(root) : !!root.closest('[inert]'));
    const pieces: Piece[] = [];
    this.element(root, { sight, pointer, inControl: false, inert, inRow: false, keepsLines: false }, pieces, 0, true);
    this.print(this.blocks(pieces), 0);
    return this.lines;
  }

  // ── From elements to pieces ──

  private children(element: Element, computed: CSSStyleDeclaration, around: Around, pieces: Piece[], depth: number) {
    if (element.localName === 'details' && !(element as HTMLDetailsElement).open) {
      const summary = [...element.children].find(child => child.localName === 'summary');
      if (summary)
        this.element(summary, around, pieces, depth + 1);
      return;
    }
    let nodes: Iterable<Node> = element.childNodes;
    if (element.shadowRoot)
      nodes = element.shadowRoot.childNodes;
    else if (element.localName === 'slot' && (element as HTMLSlotElement).assignedNodes().length)
      nodes = (element as HTMLSlotElement).assignedNodes();
    let shows: boolean | undefined;
    for (const node of nodes) {
      if (node.nodeType === 1) {
        this.element(node as Element, around, pieces, depth + 1);
      } else if (node.nodeType === 3) {
        const data = (node as Text).data;
        if (!/\S/.test(data)) {
          pieces.push(' ');
          continue;
        }
        shows ??= !concealsText(element, computed, computed.display, around.sight);
        if (shows)
          this.text(data, computed, around, pieces);
      }
    }
  }

  private text(data: string, computed: CSSStyleDeclaration, around: Around, pieces: Piece[]) {
    const text = data.replace(PRIVATE_USE, '');
    // Such a font draws a picture for the word.
    if (/^\s*\w+\s*$/.test(text) && ICON_FONT.test(computed.fontFamily))
      return;
    if (!around.keepsLines && !(data.includes('\n') && computed.whiteSpace.startsWith('pre')))
      pieces.push(text.replace(/\s+/g, ' '));
    else
      pieces.push(...text.split(/(\r?\n)/).map(line => (/^\r?\n$/.test(line) ? BREAK : line.replace(/\s+/g, ' '))));
  }

  private element(element: Element, around: Around, pieces: Piece[], depth: number, isRoot = false) {
    const tag = element.localName;
    if (SKIPPED.has(tag) || depth > MAX_DEPTH || (tag === 'noscript' && !element.firstElementChild))
      return;
    const computed = style(element);
    const display = computed.display;
    if (display === 'none' && tag !== 'input')
      return;
    if (element.hasAttribute('data-fd-internal') && /^x-fd-/.test(tag))
      return;
    const sight = sightInside(element, computed, display, around.sight);
    if (!sight) {
      // Pages hide a box to tick and draw their own beside its label.
      if (tag === 'input')
        this.byItsLabel(element as HTMLInputElement, around, pieces);
      return;
    }

    const inline = display.startsWith('inline') || display === 'contents' || display.startsWith('ruby');
    const apart = (inline && display !== 'inline' && display !== 'contents') || (around.inRow && INLINE.has(tag)) || tag === 'text' || display === 'table-cell' || element.namespaceURI === MATHML;
    const edge = apart ? ' ' : inline ? '' : BREAK;
    if (tag === 'br') {
      pieces.push(BREAK);
      return;
    }
    if (edge)
      pieces.push(edge);

    const pointer = computed.cursor === 'pointer';
    const inside: Around = {
      sight,
      // A label is clicked for its field, which is listed.
      pointer: pointer || (tag === 'label' && !!(element as HTMLLabelElement).control),
      inControl: around.inControl,
      inert: (around.inert && element !== this.modal) || element.hasAttribute('inert'),
      inRow: display.endsWith('flex') && computed.flexDirection.startsWith('row'),
      keepsLines: around.keepsLines || tag === 'pre',
    };
    const role = PLAIN.has(tag) && !element.hasAttribute('role') ? '' : roles.getAriaRole(element) ?? '';
    this.shown(element, tag, role, computed, around.inert === inside.inert ? around : { ...around, inert: inside.inert }, inside, pieces, depth, isRoot);
    if (edge)
      pieces.push(edge);
  }

  private shown(element: Element, tag: string, role: string, computed: CSSStyleDeclaration, around: Around, inside: Around, pieces: Piece[], depth: number, isRoot: boolean) {
    const visible = computed.visibility === 'visible';
    if (tag === 'iframe' || tag === 'frame') {
      if (visible)
        this.frame(element as HTMLIFrameElement, around, pieces);
      return;
    }
    if (tag === 'input' && ((element as HTMLInputElement).type === 'hidden'))
      return;
    if (tag === 'input' && (!visible || isOutOfSight(element, computed, computed.display, around.sight))) {
      this.byItsLabel(element as HTMLInputElement, around, pieces);
      return;
    }
    if (role === 'separator' || role === 'presentation' && PICTURES.has(tag) && !this.isLarge(element))
      return;
    if (CONTROLS.has(role) || tag === 'summary' || (!role && (element as HTMLElement).isContentEditable && element.hasAttribute('contenteditable'))) {
      if (visible || element.firstElementChild)
        this.control(element, tag, role || (tag === 'summary' ? 'summary' : 'textbox'), computed, around, inside, pieces, depth, isRoot);
      return;
    }
    if (PICTURES.has(tag) || role === 'img') {
      if (visible)
        this.picture(element, tag, computed, around, inside, pieces, depth);
      return;
    }
    if (MEASURED.has(role)) {
      if (visible && role !== 'scrollbar')
        this.measure(element, role, computed, inside, pieces, depth);
      return;
    }

    const reacts = !around.inControl && !inside.inert && this.reacts(element, tag, computed, around.pointer);
    const start = pieces.length;
    this.content(element, tag, computed, inside, pieces, depth);
    const isCell = CELLS.has(role);
    if (!says(pieces, start)) {
      pieces.length = start;
      const own: Piece[] = [];
      this.standIn(element, tag, computed, around, own, reacts);
      // A cell without text still keeps its column.
      if (isCell)
        pieces.push(...this.cell(element, role, own, false));
      else
        pieces.push(...own);
      return;
    }
    if (computed.textDecorationLine?.includes('line-through')) {
      let [from, to] = [start, pieces.length];
      const blank = (piece: Piece) => !isItem(piece) && !piece.trim();
      while (blank(pieces[from]))
        ++from;
      while (blank(pieces[to - 1]))
        --to;
      pieces.splice(to, 0, STRUCK_END);
      pieces.splice(from, 0, STRUCK);
    }
    const field = tag === 'label' ? (element as HTMLLabelElement).control : this.labels.get(element);
    if (!reacts && !field && role !== 'row' && !isCell && !BOXES.has(role))
      return;
    const own = pieces.splice(start);

    if (role === 'row') {
      const states = this.states(element, role);
      const ref = reacts && !this.holdsControls(own) ? this.ref(element, 'row', '') : '';
      pieces.push({ kind: 'row', head: 'row' + ref + states, name: '', pieces: tag === 'tr' ? this.withCellsAbove(element, own) : own });
    } else if (isCell) {
      pieces.push(...this.cell(element, role, own, reacts));
    } else if (BOXES.has(role) && !around.inControl) {
      const level = role === 'heading' ? mark(`level=${roles.getAriaLevel(element)}`) : '';
      const name = role === 'heading' || LINES.has(role) && !element.hasAttribute('aria-label') ? '' : this.nameOf(element);
      if (!name && NAMED_ONLY.has(role)) {
        append(pieces, reacts ? this.clickable(element, own) : own);
        return;
      }
      const isModal = element === this.modal || element.getAttribute('aria-modal') === 'true';
      const head = role + (name ? ' ' + inQuotes(name) : '') + level + (isModal ? mark('modal') : '') + this.states(element, role);
      pieces.push({ kind: 'box', head, name, pieces: reacts && LINES.has(role) ? this.clickable(element, own) : own });
    } else {
      // The name of its field says it already.
      if (field && this.isListed(field) && this.nameHas(field, own))
        append(pieces, own.filter(isItem));
      else
        append(pieces, reacts ? this.clickable(element, own) : own);
    }
  }

  private content(element: Element, tag: string, computed: CSSStyleDeclaration, inside: Around, pieces: Piece[], depth: number) {
    this.drawn(element, '::before', computed, inside, pieces);
    this.children(element, computed, inside, pieces, depth);
    this.drawn(element, '::after', computed, inside, pieces);
  }

  /** Text that a style sheet adds. */
  private drawn(element: Element, pseudo: '::before' | '::after', computed: CSSStyleDeclaration, inside: Around, pieces: Piece[]) {
    const content = style(element, pseudo).content;
    if (!content || content === 'none' || content === 'normal' || content === '""' || content.startsWith('url('))
      return;
    const text = roles.getCSSContent(element, pseudo)?.replace(PRIVATE_USE, '');
    if (text && /[\p{L}\p{N}]/u.test(text) && !ICON_FONT.test(style(element, pseudo).fontFamily) && !concealsText(element, computed, computed.display, inside.sight))
      pieces.push(text);
  }

  private cell(element: Element, role: string, pieces: Piece[], reacts: boolean): Item[] {
    const { colSpan = 1, rowSpan = 1 } = element as HTMLTableCellElement;
    const states = this.states(element, role) + this.sorting(element);
    const cells: Item[] = [{ kind: 'cell', head: 'cell', name: '', value: states, pieces: reacts ? this.clickable(element, pieces) : pieces, rows: rowSpan }];
    for (let more = Math.min(colSpan, 50); more > 1; --more)
      cells.push({ kind: 'cell', head: 'cell', name: '', pieces: [], rows: rowSpan });
    return cells;
  }

  /** The cells of a row, with one for each cell of an earlier row that goes over this one. */
  private withCellsAbove(row: Element, pieces: Piece[]): Piece[] {
    const group = row.parentElement!;
    const open = this.cellsAbove.get(group) ?? [];
    if (!open.length && !pieces.some(piece => isItem(piece) && (piece.rows ?? 1) !== 1))
      return pieces;
    this.cellsAbove.set(group, open);
    const cells: Piece[] = [];
    let column = 0;
    const fill = () => {
      for (; open[column] > 0; ++column) {
        --open[column];
        cells.push({ kind: 'cell', head: 'cell', name: '', pieces: ['(as above)'] });
      }
    };
    for (const piece of pieces) {
      if (isItem(piece) && piece.kind === 'cell') {
        fill();
        open[column++] = (piece.rows || Infinity) - 1;
      }
      cells.push(piece);
    }
    fill();
    return cells;
  }

  /** Whether a field has a line of its own, so that its label needs none. */
  private isListed(field: Element): boolean {
    const shows = field.checkVisibility?.() !== false;
    return shows || ['checkbox', 'radio', 'file'].includes((field as HTMLInputElement).type);
  }

  private nameHas(field: Element, pieces: Piece[]): boolean {
    const text = clean(pieces.filter(piece => !isItem(piece)).join(''));
    return !text || roles.getElementAccessibleNameText(field, false).includes(text);
  }

  // ── Controls ──

  private control(element: Element, tag: string, role: string, computed: CSSStyleDeclaration, around: Around, inside: Around, pieces: Piece[], depth: number, isRoot: boolean) {
    const native = tag === 'input' || tag === 'textarea' || tag === 'select';
    if (native) {
      pieces.push({ ...this.field(element, role, around, isRoot), isField: role !== 'button' });
      return;
    }
    const own: Piece[] = [];
    this.content(element, tag, computed, { ...inside, inControl: !HOLDERS.has(role) }, own, depth);
    if (role === 'textbox' || role === 'searchbox') {
      const value = flat(own);
      const name = this.nameOf(element);
      pieces.push({ kind: 'control', head: this.head(element, role, name, around, value ? '' : this.placeholder(element, name)), name, value, pieces: [], isField: true });
      return;
    }
    const given = element.hasAttribute('aria-label') || element.hasAttribute('aria-labelledby') || element.hasAttribute('title');
    if (HOLDERS.has(role) || this.holdsControls(own)) {
      const name = given || HOLDERS.has(role) && role !== 'treeitem' ? this.nameOf(element) : '';
      if (role === 'combobox' && !this.holdsControls(own)) {
        pieces.push({ kind: 'control', head: this.head(element, role, name, around), name, value: flat(own), pieces: [], isField: true });
        return;
      }
      pieces.push({ kind: 'box', head: this.head(element, role, name, around), name, pieces: own });
      return;
    }
    const shown = flat(own);
    let name = shown;
    let rest: string | undefined;
    if (!shown || given) {
      name = this.nameOf(element);
      if (!name || (shown && shown.includes(name)))
        name = shown;
      else if (shown && !name.includes(shown))
        rest = shown;
    }
    if (shown.length > LONGEST_NAME && name === shown) {
      pieces.push({ kind: 'box', head: this.head(element, role, '', around), name: '', pieces: own });
      return;
    }
    pieces.push({ kind: 'control', head: this.head(element, role, name, around, name ? '' : this.hint(element)), name, value: rest, pieces: [] });
  }

  private field(element: Element, role: string, around: Around, isRoot: boolean): Item {
    const field = element as HTMLInputElement;
    const name = this.nameOf(element);
    let value: string | undefined;
    let hint = '';
    if (element.localName === 'select') {
      const select = element as unknown as HTMLSelectElement;
      const options = [...select.options].filter(option => !option.hidden);
      const label = (option: HTMLOptionElement) => clean(option.label || option.text);
      if (role === 'listbox' || isRoot) {
        const inside = options.map((option): Item => {
          const head = `option ${inQuotes(label(option))}${option.selected ? mark('selected') : ''}${option.disabled ? mark('disabled') : ''}`;
          return { kind: 'control', head, name: label(option), pieces: [] };
        });
        return { kind: 'box', head: this.head(element, role, name, around), name, pieces: inside.flatMap(option => [option, BREAK]) };
      }
      const head = this.head(element, role, name, around);
      const listed = options.slice(0, MOST_OPTIONS).map(option => label(option)).join(' | ');
      const more = options.length - MOST_OPTIONS;
      const ref = acts(head) ? this.number(element, role, name) : '';
      const rest = more > 0 ? ` |${mark(ref ? `${more} more: selector "aria-ref=${ref}"` : `${more} more`)}` : '';
      value = `${[...select.selectedOptions].map(label).join(', ')} (options: ${listed}${rest})`;
      return { kind: 'control', head, name, value, pieces: [] };
    }
    if (['checkbox', 'radio', 'switch'].includes(role))
      return { kind: 'control', head: this.head(element, role, name, around), name, pieces: [] };
    if (field.type === 'file')
      value = [...(field.files ?? [])].map(file => file.name).join(', ') || 'no file chosen';
    else if (role !== 'button')
      value = field.type === 'password' ? '•'.repeat(Math.min(field.value.length, 8)) : field.value.replace(/\r?\n/g, '\\n');
    if (!value)
      hint = this.placeholder(element, name);
    return { kind: 'control', head: this.head(element, field.type === 'file' ? 'button' : role, name, around, hint), name, value, pieces: [] };
  }

  /** A box to tick that only its label shows. A click there ticks it. */
  private byItsLabel(input: HTMLInputElement, around: Around, pieces: Piece[]) {
    if (!['checkbox', 'radio', 'file'].includes(input.type) || input.disabled && input.type === 'file')
      return;
    const label = [...(input.labels ?? [])].find(each => {
      const computed = style(each);
      return computed.display !== 'none' && computed.visibility === 'visible' && !isOutOfSight(each, computed, computed.display, around.sight);
    });
    if (!label)
      return;
    const role = input.type === 'file' ? 'button' : roles.getAriaRole(input) ?? input.type;
    const name = this.nameOf(input);
    const value = input.type === 'file' ? [...(input.files ?? [])].map(file => file.name).join(', ') || 'no file chosen' : undefined;
    pieces.push({ kind: 'control', head: this.head(input, role, name, around, '', label), name, value, pieces: [], isField: true });
  }

  private nameOf(element: Element): string {
    return clean(roles.getElementAccessibleNameText(element, false).replace(PRIVATE_USE, ''));
  }

  private placeholder(element: Element, name: string): string {
    const text = clean(element.getAttribute('placeholder') ?? element.getAttribute('aria-placeholder') ?? '');
    return text && text !== name ? mark(`placeholder=${inQuotes(text)}`) : '';
  }

  /** What tells a control without a name from another. */
  private hint(element: Element): string {
    const href = element.getAttribute('href');
    const image = element.querySelector('img[src], use');
    const told = (href && href !== '#' && !href.startsWith('javascript:') && href) || (image && fileOf(image)) || '';
    return mark(`no text${told ? ', ' + told.slice(0, 100) : ''}`);
  }

  private head(element: Element, role: string, name: string, around: Around, hint = '', target = element): string {
    return role + (name ? ' ' + inQuotes(name) : '') + (around.inert ? '' : this.ref(target, role, name)) + this.states(element, role) + hint;
  }

  /** ` [ref=e1]`, the one it had if it is still what it was. */
  private ref(element: Element, role: string, name: string): string {
    return style(element).pointerEvents === 'none' ? '' : mark(`ref=${this.number(element, role, name)}`);
  }

  private number(element: Element, role: string, name: string): string {
    const known = (element as any)._ariaRef;
    let ref = known?.ref as string | undefined;
    if (!known || known.role !== role || known.name !== name) {
      ref = `${this.options.prefix ?? ''}e${++this.registry.last}`;
      (element as any)._ariaRef = { role, name, ref };
    }
    this.registry.given.set(ref!, element);
    return ref!;
  }

  private states(element: Element, role: string): string {
    let states = '';
    const add = (state: string) => states += mark(state);
    const input = element as HTMLInputElement;
    if (roles.kAriaCheckedRoles.includes(role)) {
      const checked = roles.getAriaChecked(element);
      if (checked)
        add(checked === 'mixed' ? 'checked=mixed' : 'checked');
    }
    if (roles.kAriaPressedRoles.includes(role)) {
      const pressed = roles.getAriaPressed(element);
      if (pressed)
        add(pressed === 'mixed' ? 'pressed=mixed' : 'pressed');
    }
    if (roles.kAriaSelectedRoles.includes(role) && roles.getAriaSelected(element))
      add('selected');
    if (role === 'summary') {
      add((element.parentElement as HTMLDetailsElement | null)?.open ? 'expanded' : 'collapsed');
    } else if (roles.kAriaExpandedRoles.includes(role)) {
      const expanded = roles.getAriaExpanded(element);
      if (expanded !== undefined)
        add(expanded ? 'expanded' : 'collapsed');
    }
    const current = element.getAttribute('aria-current');
    if (current && current !== 'false')
      add('current');
    if (CONTROLS.has(role)) {
      if (roles.getAriaDisabled(element))
        add('disabled');
      if (roles.kAriaRequiredRoles.includes(role) && roles.getAriaRequired(element))
        add('required');
      if (input.readOnly || element.getAttribute('aria-readonly') === 'true')
        add('readonly');
      if (roles.getAriaInvalid(element) !== 'false' || FIELDS.has(role) && matches(element, ':user-invalid'))
        add('invalid');
      const root = element.getRootNode() as Document | ShadowRoot;
      if (root.activeElement === element)
        add('focused');
    }
    return states;
  }

  private sorting(element: Element): string {
    const sorted = element.getAttribute('aria-sort');
    return sorted && ['ascending', 'descending', 'other'].includes(sorted) ? mark(`sorted ${sorted}`) : '';
  }

  /** Whether a click on it does something, as far as a document tells. */
  private reacts(element: Element, tag: string, computed: CSSStyleDeclaration, pointer: boolean): boolean {
    if (tag === 'body' || tag === 'html' || tag === 'label')
      return false;
    return (computed.cursor === 'pointer' && !pointer) || typeof (element as HTMLElement).onclick === 'function' || this.listens(element);
  }

  /** Frameworks keep what they call on the element: Vue, Svelte, Solid, Angular, jQuery, React. */
  private listens(element: Element): boolean {
    const own = element as any;
    if (own._vei?.onClick || own.__click || own.$$click || own.__zone_symbol__clickfalse)
      return true;
    this.frameworkKey ??= Object.keys(element).find(key => /^(__reactProps\$|jQuery\d)/.test(key));
    const kept = this.frameworkKey && own[this.frameworkKey];
    return !!(kept && (kept.onClick || kept.onMouseDown || kept.onPointerDown || kept.events?.click));
  }

  /** `pieces` as something to click, unless the controls in them are what is clicked. */
  private clickable(element: Element, pieces: Piece[]): Piece[] {
    const holds = this.holdsControls(pieces);
    const text = flat(holds ? pieces.filter(piece => !isItem(piece) || piece.kind === 'picture') : pieces);
    if (holds && (!text || text.length > LONGEST_NAME))
      return pieces;
    if (!holds && text.length <= LONGEST_NAME && !pieces.some(piece => isItem(piece) && ['row', 'box', 'frame'].includes(piece.kind))) {
      const name = text || clean(element.getAttribute('aria-label') || element.getAttribute('title') || '');
      const head = `clickable${name ? ' ' + inQuotes(name) : ''}${this.ref(element, 'clickable', name)}${name ? '' : this.hint(element)}`;
      return [{ kind: 'control', head, name, pieces: [] }];
    }
    return [{ kind: 'box', head: 'clickable' + this.ref(element, 'clickable', ''), name: '', pieces }];
  }

  private holdsControls(pieces: Piece[]): boolean {
    return pieces.some(piece => isItem(piece) && (piece.kind === 'control' || piece.kind === 'frame' || this.holdsControls(piece.pieces)));
  }

  // ── What has no text ──

  private picture(element: Element, tag: string, computed: CSSStyleDeclaration, around: Around, inside: Around, pieces: Piece[], depth: number) {
    const name = clean(roles.getElementAccessibleNameText(element, false) || element.getAttribute('aria-label') || '');
    const reacts = !around.inControl && !around.inert && this.reacts(element, tag, computed, around.pointer);
    const { width, height } = element.getBoundingClientRect();
    if (width <= 2 || height <= 2 || isOutOfSight(element, computed, computed.display, around.sight)) {
      if (!(tag === 'img' && name && !(element as HTMLImageElement).complete))
        return;
    }
    const own: Piece[] = [];
    if (tag === 'svg' ? element.querySelector('text, foreignObject, a') : tag !== 'canvas' && tag !== 'video' && tag !== 'audio' && tag !== 'object')
      this.children(element, computed, { ...inside, inControl: around.inControl || inside.inControl }, own, depth);
    const text = flat(own);
    if (around.inControl) {
      pieces.push(' ', text || name, ' ');
      return;
    }
    const role = tag === 'svg' || tag === 'img' || !PICTURES.has(tag) ? 'img' : tag;
    const moves = tag === 'canvas' || tag === 'video' || tag === 'audio' || tag === 'object' || tag === 'embed';
    const size = `${Math.round(width)}x${Math.round(height)}`;
    if (this.holdsControls(own)) {
      pieces.push({ kind: 'box', head: role + (name ? ' ' + inQuotes(name) : ''), name, pieces: own });
      return;
    }
    if (name || text) {
      const ref = moves || reacts ? this.ref(element, role, name) : '';
      pieces.push({ kind: reacts ? 'control' : 'picture', head: role + (name ? ' ' + inQuotes(name) : '') + ref + (moves ? mark(size) : ''), name: name || text, value: text && text !== name ? text : undefined, pieces: [] });
      return;
    }
    if (!moves && !reacts) {
      const decorative = element.getAttribute('alt') === '' || element.getAttribute('aria-hidden') === 'true' || ['none', 'presentation'].includes(element.getAttribute('role') ?? '');
      const small = width <= SMALL_PICTURE && height <= SMALL_PICTURE;
      if (decorative && !this.isLarge(element) || small && parentOf(element)?.textContent?.trim())
        return;
    }
    const file = fileOf(tag === 'svg' ? element.querySelector('use') ?? element : element);
    pieces.push({ kind: reacts ? 'control' : 'picture', head: role + this.ref(element, role, '') + mark(`no text, ${size}${file ? ', ' + file : ''}`), name: '', pieces: [] });
  }

  private isLarge(element: Element): boolean {
    const { width, height } = element.getBoundingClientRect();
    return width >= 200 && height >= 200;
  }

  /** What an element says that holds nothing to read. */
  private standIn(element: Element, tag: string, computed: CSSStyleDeclaration, around: Around, pieces: Piece[], reacts: boolean) {
    if (computed.visibility !== 'visible' || (!reacts && !element.hasAttributes() && !tag.includes('-')))
      return;
    const label = around.inControl ? '' : clean(element.getAttribute('aria-label') || element.getAttribute('title') || '');
    const background = !element.firstElementChild && !around.inControl && computed.backgroundImage.startsWith('url(') ? computed.backgroundImage.slice(4, -1).replace(/["']/g, '') : '';
    const closed = tag.includes('-') && !element.shadowRoot && !element.firstElementChild && !around.inControl;
    if (!label && !background && !closed && !reacts)
      return;
    const { width, height } = element.getBoundingClientRect();
    if (width <= 2 || height <= 2 || isOutOfSight(element, computed, computed.display, around.sight))
      return;
    const size = `${Math.round(width)}x${Math.round(height)}`;
    if (reacts)
      pieces.push({ kind: 'control', head: `clickable${label ? ' ' + inQuotes(label) : ''}${this.ref(element, 'clickable', label)}${label ? '' : mark(`no text, ${size}`)}`, name: label, pieces: [] });
    else if (label)
      pieces.push({ kind: 'picture', head: `img ${inQuotes(label)}`, name: label, pieces: [] });
    else if (width > SMALL_PICTURE && height > SMALL_PICTURE)
      pieces.push({ kind: 'picture', head: (closed ? tag : 'img') + this.ref(element, 'img', '') + mark(`${closed ? 'cannot be read' : 'no text'}, ${size}${background && !background.startsWith('data:') ? ', ' + lastOf(background) : ''}`), name: '', pieces: [] });
  }

  private measure(element: Element, role: string, computed: CSSStyleDeclaration, inside: Around, pieces: Piece[], depth: number) {
    const own: Piece[] = [];
    if (element.localName !== 'progress' && element.localName !== 'meter')
      this.children(element, computed, inside, own, depth);
    const bar = element as HTMLProgressElement;
    const now = element.hasAttribute('value') ? bar.value : Number.parseFloat(element.getAttribute('aria-valuenow') ?? '');
    const most = element.hasAttribute('value') ? bar.max : Number.parseFloat(element.getAttribute('aria-valuemax') ?? '100');
    const told = clean(element.getAttribute('aria-valuetext') ?? '') || (Number.isNaN(now) ? '' : `${now} of ${most}`);
    const name = this.nameOf(element);
    const text = flat(own);
    pieces.push({ kind: 'picture', head: role + (name ? ' ' + inQuotes(name) : ''), name, value: [told, text].filter(Boolean).join(', '), pieces: [] });
  }

  private frame(element: HTMLIFrameElement, around: Around, pieces: Piece[]) {
    if (element.clientWidth <= 2 || element.clientHeight <= 2)
      return;
    const view = element.ownerDocument.defaultView;
    let index = -1;
    for (let i = 0; view && i < view.length && index < 0; ++i)
      index = view[i] === element.contentWindow ? i : -1;
    const name = clean(element.title || element.getAttribute('aria-label') || element.name);
    pieces.push({ kind: 'frame', head: `iframe${name ? ' ' + inQuotes(name) : ''}`, name, pieces: [], frame: { index, ref: this.number(element, 'iframe', ''), inert: around.inert } });
  }

  // ── From pieces to lines ──

  private blocks(pieces: Piece[]): Block[] {
    const blocks: Block[] = [];
    let run: Piece[] = [];
    const flush = () => {
      append(blocks, this.line(run));
      run = [];
    };
    for (const piece of pieces) {
      if (piece === BREAK) {
        flush();
      } else if (isItem(piece) && piece.isField && piece.kind === 'control') {
        flush();
        append(blocks, this.line([piece]));
      } else if (!isItem(piece) || piece.kind === 'control' || piece.kind === 'picture') {
        run.push(piece);
      } else {
        flush();
        append(blocks, this.box(piece));
      }
    }
    flush();
    return blocks;
  }

  /** One line of text with the items in it, or a line for each item where there is no text. */
  private line(run: Piece[]): Block[] {
    const items = run.filter(isItem);
    const hasText = run.some(piece => !isItem(piece) && piece.trim());
    if (!hasText)
      return items.map(item => ({ head: item.head, body: item.value ?? '', inside: [], acts: item.kind === 'control', items: [] }));
    return [{ head: 'text', body: sentence(run), inside: [], acts: false, items: items.filter(item => item.kind === 'control').map(told) }];
  }

  private box(item: Item): Block[] {
    const head = item.head + (item.kind === 'cell' ? item.value ?? '' : '');
    if (item.kind === 'frame')
      return [{ head, body: '', inside: [], acts: false, items: [], frame: item.frame }];
    const clicks = acts(head);
    const row = item.kind === 'row' ? this.row(item) : undefined;
    if (row)
      return row.body.replace(/[| ]/g, '') ? [{ head, body: row.body, inside: [], acts: clicks || row.acts, items: [] }] : [];
    const all = this.blocks(item.pieces);
    if (!all.length && !clicks)
      return [];
    const repeats = (block: Block) => !block.acts && !block.inside.length && !block.items.length
      && (block.body === item.name || (!block.body && block.head.startsWith(`heading ${inQuotes(item.name)}`)));
    const repeated = item.name ? all.findIndex(repeats) : -1;
    const inside = repeated < 0 ? all : all.filter((_, at) => at !== repeated);
    const [only] = inside;
    if (inside.length !== 1 || only.inside.length || only.frame || (only.head !== 'text' && clicks))
      return [{ head, body: '', inside, acts: clicks, items: [] }];
    // A line of its own for the one thing inside would say nothing more.
    if (only.head !== 'text')
      return [head === 'listitem' ? only : { ...only, head, body: only.head + (only.body ? `: ${only.body}` : '') }];
    if (head.startsWith('heading') && !only.items.length)
      return [{ ...only, head: `heading ${inQuotes(only.body)}${head.slice('heading'.length)}`, body: '', acts: clicks }];
    return [{ ...only, head, acts: clicks }];
  }

  /** A row in one line, unless a cell has more than a line in it. */
  private row(item: Item): { body: string; acts: boolean } | undefined {
    const cells: Item[] = [];
    const controls = (pieces: Piece[]) => pieces.some(piece => isItem(piece) && piece.kind === 'control');
    for (const piece of item.pieces) {
      if (isItem(piece) ? piece.kind !== 'cell' || piece.pieces.some(inner => isItem(inner) && inner.kind !== 'control' && inner.kind !== 'picture') : piece.trim())
        return undefined;
      if (isItem(piece))
        cells.push(piece);
    }
    return { body: cells.map(cell => sentence(cell.pieces) + (cell.value ?? '')).join(' | ').replace(/  +/g, ' ').trim(), acts: cells.some(cell => controls(cell.pieces)) };
  }

  private print(blocks: Block[], depth: number) {
    const indent = '  '.repeat(depth);
    for (const [at, block] of blocks.entries()) {
      if (this.options.controls && !holds(block) && !isAbove(blocks, at)) {
        this.left += count(block);
        continue;
      }
      if (this.options.controls && block.items.length && !block.acts) {
        for (const item of block.items)
          this.lines.push(`${indent}- ${item}`);
        this.left += 1;
        continue;
      }
      const line = `${indent}- ${block.head}${block.body ? `: ${block.body}` : ''}`;
      if (block.frame)
        this.frames.push({ line: this.lines.length, depth, ...block.frame });
      if (block.inside.length && this.options.depth !== undefined && depth >= this.options.depth) {
        const deeper = block.inside.reduce((sum, inner) => sum + count(inner), 0);
        this.left += deeper;
        this.lines.push(line + mark(`${deeper} more inside`));
        continue;
      }
      this.lines.push(line);
      this.print(block.inside, depth + 1);
    }
  }
}

function append<T>(list: T[], more: T[]) {
  for (const each of more)
    list.push(each);
}

/** Whether there is anything to read or to act on from `start` on. */
function says(pieces: Piece[], start: number): boolean {
  for (let at = start; at < pieces.length; ++at) {
    const piece = pieces[at];
    if (isItem(piece) || piece.trim())
      return true;
  }
  return false;
}

const count = (block: Block): number => block.inside.reduce((sum, inner) => sum + count(inner), 1);
const holds = (block: Block): boolean => block.acts || !!block.frame || block.items.length > 0 || block.inside.some(holds);
const levelOf = (block: Block) => Number(block.head.startsWith('heading') && block.head.split(`${open}level=`)[1]?.split('\uFDD3')[0] || 0);

/** Whether the block at `at` is the heading of something to act on. */
function isAbove(blocks: Block[], at: number): boolean {
  const level = levelOf(blocks[at]);
  for (let next = at + 1; level && next < blocks.length; ++next) {
    const other = levelOf(blocks[next]);
    if (other && other <= level)
      return false;
    if (holds(blocks[next]))
      return true;
  }
  return false;
}

const told = (item: Item) => item.head + (item.value ? `: ${item.value}` : '');

/** Text with the items in it where they are, as one line. */
function sentence(pieces: Piece[]): string {
  let line = '';
  for (const piece of pieces) {
    if (isItem(piece)) {
      line += ` ${told(piece)} `;
    } else {
      const text = piece === BREAK ? ' ' : piece;
      line = /^[.,;:!?)\]]/.test(text) && line.endsWith('\uFDD3 ') ? line.slice(0, -1) + text : line + text;
    }
  }
  return clean(line);
}

/** What can be read of `pieces`, without what it is. */
function flat(pieces: Piece[]): string {
  const text = clean(pieces.map(piece => (isItem(piece) ? ` ${piece.name} ${piece.value ?? ''} ${flat(piece.pieces)} ` : piece)).join(''));
  return text.includes(open) ? clean(text.split(open).map((part, at) => (at ? part.slice(part.indexOf('\uFDD3') + 1) : part)).join('')) : text;
}

function matches(element: Element, selector: string): boolean {
  try {
    return element.matches(selector);
  } catch {
    return false;
  }
}

const lastOf = (url: string) => url.split(/[?#]/)[0].split('/').pop()!.slice(0, 60);

function fileOf(element: Element): string {
  const url = element.getAttribute('src') || element.getAttribute('data') || element.getAttribute('href') || element.getAttribute('xlink:href') || '';
  if (url.startsWith('data:') || url.startsWith('blob:'))
    return '';
  return url.includes('#') && element.localName === 'use' ? url.split('#').pop()!.slice(0, 60) : lastOf(url);
}

const rootOf = (page: Document): Element | null => page.body ?? page.documentElement;

Object.defineProperty(window, '__fdView', {
  configurable: true,
  value: {
    /** Which of `given`, references, are of elements that the window shows. */
    inWindow(given: string[]): string {
      return given.filter(ref => {
        const box = refs().given.get(ref)?.getBoundingClientRect();
        return box && box.width > 0 && box.bottom > 0 && box.right > 0 && box.top < innerHeight && box.left < innerWidth;
      }).join();
    },
    take(root: Element | null, options: ViewOptions): string {
      open = `\uFDD2${options.secret ?? ''}`;
      roles.beginAriaCaches();
      try {
        const top = root ?? rootOf(document);
        const view = new View(options, document);
        const lines = top ? view.take(top) : [];
        return JSON.stringify({
          title: document.title,
          scroll: [Math.round(scrollY), document.documentElement?.scrollHeight ?? 0, innerHeight],
          loading: document.readyState === 'loading',
          unseen: !lines,
          last: refs().last,
          left: view.left,
          frames: view.frames,
          lines: (lines ?? []).join('\n'),
        });
      } finally {
        roles.endAriaCaches();
      }
    },
  },
});
