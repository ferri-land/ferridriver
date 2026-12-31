import { concealsSubtree, concealsText, sightInside, sightOf, type Sight } from './concealment';

declare global {
  interface Window { __fd: any; }
}

function allElements(root?: Node): Element[] {
  root = root || document;
  const out: Element[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
  while (walker.nextNode()) {
    const el = walker.currentNode as Element;
    out.push(el);
    if (el.shadowRoot) {
      const shadowEls = allElements(el.shadowRoot);
      out.push(...shadowEls);
    }
  }
  return out;
}

function searchPage(pattern: string, isRegex: boolean, caseSensitive: boolean, contextChars: number, cssScope: string | null, maxResults: number) {
  let regex: RegExp;
  try {
    regex = isRegex ? new RegExp(pattern, caseSensitive ? 'g' : 'gi') : new RegExp(pattern.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), caseSensitive ? 'g' : 'gi');
  } catch { return JSON.stringify({ error: 'Invalid pattern' }); }
  const scope = cssScope ? document.querySelector<HTMLElement>(cssScope) : document.body;
  if (!scope)
    return JSON.stringify({ error: `No element matches "${cssScope}"` });
  const text = scope.innerText;
  const matches: { matchText: string; context: string; charPosition: number }[] = [];
  let total = 0;
  for (const m of text.matchAll(regex)) {
    if (!m[0])
      continue;
    total++;
    if (matches.length >= maxResults)
      continue;
    const start = Math.max(0, m.index - contextChars);
    const end = Math.min(text.length, m.index + m[0].length + contextChars);
    matches.push({ matchText: m[0], context: text.slice(start, end), charPosition: m.index });
  }
  return JSON.stringify({ total, matches });
}

function suggestSelectors() {
  const ids = [...document.querySelectorAll('[id]')].map(el => el.id).filter(Boolean).slice(0, 50);
  const inputs = [...document.querySelectorAll('input,textarea,select,button,a')].map(el => {
    const tag = el.tagName.toLowerCase();
    const id = el.id ? `#${el.id}` : '';
    const name = el.getAttribute('name') ? `[name="${el.getAttribute('name')}"]` : '';
    const type = el.getAttribute('type') ? `[type="${el.getAttribute('type')}"]` : '';
    return `${tag}${id}${name}${type}`;
  }).slice(0, 50);
  return JSON.stringify({ ids, inputs });
}

let consoleErrorCount = 0;
let consoleErrorsInstalled = false;
function consoleErrors(): number {
  if (!consoleErrorsInstalled) {
    consoleErrorsInstalled = true;
    const origError = console.error;
    console.error = function(...args: any[]) {
      consoleErrorCount++;
      origError.apply(console, args);
    };
  }
  return consoleErrorCount;
}

const NOT_CONTENT = new Set(['script', 'style', 'noscript', 'svg', 'iframe', 'template']);

function extractMarkdown(): string {
  function walk(node: Node, sight: Sight, shown: boolean): string {
    if (node.nodeType === 3)
      return shown ? (node.textContent || '').replace(/\s+/g, ' ') : '';
    if (node.nodeType !== 1)
      return '';
    const el = node as HTMLElement;
    const tag = el.tagName.toLowerCase();
    if (NOT_CONTENT.has(tag) || el.getAttribute('aria-hidden')?.trim().toLowerCase() === 'true')
      return '';
    const style = getComputedStyle(el);
    if (concealsSubtree(el, style, sight))
      return '';
    const inside = sightInside(el, style, sight);
    const childrenShown = !concealsText(style, inside);
    const children = [...el.childNodes].map(child => walk(child, inside, childrenShown)).join('');
    if (/^h[1-6]$/.test(tag))
      return '\n' + '#'.repeat(parseInt(tag[1])) + ' ' + children.trim() + '\n';
    if (tag === 'p' || tag === 'div')
      return '\n' + children.trim() + '\n';
    if (tag === 'br')
      return '\n';
    if (tag === 'li')
      return '- ' + children.trim() + '\n';
    if (tag === 'a')
      return `[${children.trim()}](${el.getAttribute('href') || ''})`;
    if (tag === 'strong' || tag === 'b')
      return `**${children.trim()}**`;
    if (tag === 'em' || tag === 'i')
      return `*${children.trim()}*`;
    if (tag === 'code')
      return `\`${children.trim()}\``;
    if (tag === 'pre')
      return '\n```\n' + children.trim() + '\n```\n';
    if (tag === 'img')
      return style.visibility !== 'visible' ? '' : `![${el.getAttribute('alt') || ''}](${el.getAttribute('src') || ''})`;
    return children;
  }
  return walk(document.body, sightOf(document), true).replace(/\n{3,}/g, '\n\n').trim();
}

(() => {
  const fd = window.__fd;
  if (!fd || fd.__mcpSupport)
    return;
  fd.__mcpSupport = true;
  Object.assign(fd, {
    searchPage,
    suggestSelectors,
    consoleErrors,
    extractMarkdown,
    allElements,
  });
})();
