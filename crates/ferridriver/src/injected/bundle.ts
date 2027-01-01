/** Bundling shared by every crate that injects scripts into pages. */

import { mkdirSync, readFileSync } from 'fs';
import { resolve as resolvePath, dirname } from 'path';
import type { BunPlugin } from 'bun';

const inlineCssPlugin: BunPlugin = {
  name: 'inline-css',
  setup(builder) {
    builder.onResolve({ filter: /\.css\?inline$/ }, args => {
      const cleanPath = args.path.replace(/\?inline$/, '');
      const absolute = cleanPath.startsWith('.')
        ? resolvePath(dirname(args.importer), cleanPath)
        : cleanPath;
      return { path: absolute, namespace: 'inline-css' };
    });
    builder.onLoad({ filter: /\.css$/, namespace: 'inline-css' }, args => {
      const css = readFileSync(args.path, 'utf8');
      return { contents: `export default ${JSON.stringify(css)};`, loader: 'js' };
    });
  },
};

// The entry points sit beside the script that names them, wherever it is run from.
process.chdir(dirname(Bun.main));
mkdirSync('./dist', { recursive: true });

/** Give `importer` the module `instead` for every import of `specifiers`. */
export function replaceImports(importer: string, specifiers: string[], instead: string): BunPlugin {
  const replaced = new Set(specifiers);
  return {
    name: 'replace-imports',
    setup(builder) {
      builder.onResolve({ filter: /.*/ }, args =>
        replaced.has(args.path) && args.importer.endsWith(importer) ? { path: resolvePath(instead) } : undefined);
    },
  };
}

/** Change `file` as it is bundled, and fail where it no longer says what is to be changed. */
export function replaceText(file: string, changes: Record<string, string>): BunPlugin {
  return {
    name: 'replace-text',
    setup(builder) {
      builder.onLoad({ filter: /\.ts$/ }, args => {
        if (!args.path.endsWith(file))
          return undefined;
        let contents = readFileSync(args.path, 'utf8');
        for (const [from, to] of Object.entries(changes)) {
          if (!contents.includes(from))
            throw new Error(`${file} has no ${JSON.stringify(from)}`);
          contents = contents.replace(from, to);
        }
        return { contents, loader: 'ts' };
      });
    },
  };
}

/**
 * JavaScript engines keep a source with one character past Latin-1 as two
 * bytes a character, which doubles what is copied and hashed for a document.
 */
function ascii(source: string): string {
  return source.replace(/[^\x00-\x7f]/g, char => `\\u${char.charCodeAt(0).toString(16).padStart(4, '0')}`);
}

export async function build(entrypoint: string, outfile: string, wrap: (source: string) => string, plugins: BunPlugin[] = []) {
  const result = await Bun.build({
    entrypoints: [entrypoint],
    target: 'browser',
    // Everything bun has: `minify: true` is this triple today, spelled
    // out so a future default change cannot quietly cost us bundle size.
    // A bundle is sent to and compiled in every document that uses it.
    minify: { whitespace: true, identifiers: true, syntax: true },
    format: 'iife',
    sourcemap: 'none',
    drop: ['debugger'],
    plugins: [inlineCssPlugin, ...plugins],
  });

  if (!result.success) {
    console.error(`Build failed for ${entrypoint}:`);
    for (const log of result.logs) {
      console.error(log);
    }
    process.exit(1);
  }

  const output = await result.outputs[0].text();
  const wrapped = ascii(wrap(output));
  await Bun.write(outfile, wrapped);

  const size = new Blob([wrapped]).size;
  console.log(`Built ${outfile} (${(size / 1024).toFixed(1)} KB)`);
}
