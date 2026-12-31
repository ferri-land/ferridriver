import { Lexer, type Token, type Tokens } from 'marked';

/**
 * One thing a page says, and where: `["heading", 1, "Title"]`. What each kind means is
 * in `docs/data-tools.md`.
 */
export type Fact = [kind: string, ...expected: any[]];

export interface Facts {
  facts: Fact[];
  main?: { keep: string[]; drop: string[] };
}

interface Found {
  headings: [number, string][];
  paragraphs: string[];
  items: { depth: number; text: string; number?: number; checked?: boolean }[];
  tables: string[][][];
  code: { lang: string; text: string }[];
  quotes: string[];
  links: { text: string; url: string }[];
  images: { text: string; url: string }[];
  spans: Record<'strong' | 'em' | 'del' | 'codespan', string[]>;
  rules: number;
  /** All of it as a reader sees it, in order, a line for each block. */
  text: string;
}

const squash = (text: string) => text.replace(/[\s\u00a0]+/g, ' ').trim();

const decode = (text: string) =>
  text
    .replace(/&#(\d+);/g, (_, code) => String.fromCodePoint(Number(code)))
    .replace(/&#x([\da-f]+);/gi, (_, code) => String.fromCodePoint(parseInt(code, 16)))
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&nbsp;/g, ' ')
    .replace(/&amp;/g, '&');

/** Read Markdown the way a renderer would, whichever tool wrote it. */
export function read(markdown: string): Found {
  const found: Found = {
    headings: [],
    paragraphs: [],
    items: [],
    tables: [],
    code: [],
    quotes: [],
    links: [],
    images: [],
    spans: { strong: [], em: [], del: [], codespan: [] },
    rules: 0,
    text: '',
  };
  const lines: string[] = [];

  const inline = (tokens: Token[] | undefined): string => {
    let out = '';
    let tag: { name: 'strong' | 'em' | 'del'; from: number } | undefined;
    for (const token of tokens ?? []) {
      switch (token.type) {
        case 'strong':
        case 'em':
        case 'del': {
          const text = inline((token as Tokens.Strong).tokens);
          found.spans[token.type].push(squash(text));
          out += text;
          break;
        }
        case 'codespan':
          found.spans.codespan.push(decode((token as Tokens.Codespan).text));
          out += decode((token as Tokens.Codespan).text);
          break;
        case 'link': {
          const text = inline((token as Tokens.Link).tokens);
          found.links.push({ text: squash(text), url: decode((token as Tokens.Link).href) });
          out += text;
          break;
        }
        case 'image':
          found.images.push({ text: squash(decode((token as Tokens.Image).text)), url: decode((token as Tokens.Image).href) });
          break;
        case 'br':
          out += '\n';
          break;
        case 'html': {
          const open = /^<(strong|em|del)>$/.exec(token.raw.trim());
          if (open) tag = { name: open[1] as 'strong', from: out.length };
          else if (tag && token.raw.trim() === `</${tag.name}>`) {
            found.spans[tag.name].push(squash(out.slice(tag.from)));
            tag = undefined;
          } else if (/^<br\s*\/?>$/i.test(token.raw.trim())) out += '\n';
          break;
        }
        case 'escape':
          out += decode((token as Tokens.Escape).text);
          break;
        default:
          out += 'tokens' in token && token.tokens ? inline(token.tokens) : decode((token as Tokens.Text).text ?? '');
      }
    }
    return out;
  };

  const block = (tokens: Token[], depth: number): string => {
    const own: string[] = [];
    const say = (text: string) => {
      own.push(text);
      lines.push(text);
    };
    for (const token of tokens) {
      switch (token.type) {
        case 'heading': {
          const text = inline((token as Tokens.Heading).tokens);
          found.headings.push([(token as Tokens.Heading).depth, squash(text)]);
          say(text);
          break;
        }
        case 'paragraph':
        case 'text': {
          const text = inline((token as Tokens.Paragraph).tokens ?? [token]);
          if (token.type === 'paragraph') found.paragraphs.push(squash(text));
          say(text);
          break;
        }
        case 'list': {
          const list = token as Tokens.List;
          list.items.forEach((item, index) => {
            const at = found.items.length;
            found.items.push({
              depth: depth + 1,
              text: '',
              number: list.ordered ? Number(list.start || 1) + index : undefined,
              checked: item.task ? !!item.checked : undefined,
            });
            const text = block(item.tokens.filter(child => child.type !== 'checkbox'), depth + 1);
            found.items[at].text = squash(text);
            own.push(text);
          });
          break;
        }
        case 'blockquote': {
          const text = block((token as Tokens.Blockquote).tokens, depth);
          found.quotes.push(squash(text));
          own.push(text);
          break;
        }
        case 'code': {
          const { lang, text } = token as Tokens.Code;
          found.code.push({ lang: lang ?? '', text });
          say(text);
          break;
        }
        case 'table': {
          const table = token as Tokens.Table;
          const rows = [table.header, ...table.rows].map(row => row.map(cell => squash(inline(cell.tokens))));
          found.tables.push(rows);
          for (const row of rows) say(row.join(' '));
          break;
        }
        case 'hr':
          found.rules++;
          break;
        case 'html':
          say(token.raw.replace(/<[^>]*>/g, ''));
          break;
      }
    }
    return own.join('\n');
  };

  block(Lexer.lex(markdown), 0);
  found.text = lines.join('\n');
  return found;
}

/** The facts that `markdown` does not state. */
export function missing(markdown: string, facts: Fact[]): Fact[] {
  const found = read(markdown);
  const text = squash(found.text);
  const url = (actual: string, expected: string, partial: boolean) => {
    if (!/^(https?|mailto|tel):/.test(actual)) return false;
    return partial ? actual.includes(expected) : decodeURI(actual).replace(/^https?:\/\/[^/]+/, '') === expected;
  };
  const holds = ([kind, ...want]: Fact): boolean => {
    switch (kind) {
      case 'heading':
        return found.headings.some(([level, title]) => level === want[0] && title.startsWith(want[1]));
      case 'paragraph':
        return found.paragraphs.includes(want[0]);
      case 'text':
        return text.includes(want[0]);
      case 'absent':
        return !text.includes(want[0]) && !markdown.includes(want[0]);
      case 'absentWord':
        return !new RegExp(`${want[0]}(?!\\d)`).test(markdown);
      case 'lines':
        return want[0].every((line: string) => found.text.split('\n').map(squash).includes(line));
      case 'order': {
        let at = -1;
        return want[0].every((part: string) => (at = text.indexOf(part, at + 1)) >= 0);
      }
      case 'item':
        return found.items.some(
          item => item.depth === want[0] && item.text.startsWith(want[1]) && (want[2] === undefined || item.number === want[2]),
        );
      case 'task':
        return found.items.some(item => item.checked === want[0] && item.text.startsWith(want[1]));
      case 'table':
        return found.tables.some(rows =>
          rows.some((_, at) => want[0].every((row: string[], i: number) => row.every((cell, j) => rows[at + i]?.[j] === cell))),
        );
      case 'cell':
        return found.tables.some(rows => rows.some(row => row.some(cell => (want[1] ? cell.includes(want[0]) : cell === want[0]))));
      case 'code':
        return found.code.some(({ lang, text: code }) => (want[0] === null || lang === want[0]) && code.includes(want[1]));
      case 'quote':
        return found.quotes.some(quote => quote.includes(want[0]));
      case 'rule':
        return found.rules > 0;
      case 'link':
        return found.links.some(
          link =>
            (want[2] === 'contains' ? link.text.includes(want[0]) : link.text === want[0]) &&
            url(link.url, want[1], want[2] === 'partial'),
        );
      case 'image':
        return found.images.some(image => image.text.startsWith(want[0]) && url(image.url, want[1], want[2] === 'partial'));
      case 'strong':
      case 'em':
      case 'del':
      case 'codespan':
        return found.spans[kind].includes(want[0]);
    }
    throw new Error(`no such fact: ${kind}`);
  };
  return facts.filter(fact => !holds(fact));
}

/** How much of the main content is there, and how much of the rest is not. */
export function mainContent(markdown: string, main: NonNullable<Facts['main']>): { lost: string[]; noise: string[] } {
  const text = squash(read(markdown).text);
  return {
    lost: main.keep.filter(part => !text.includes(part)),
    noise: main.drop.filter(part => text.includes(part)),
  };
}
