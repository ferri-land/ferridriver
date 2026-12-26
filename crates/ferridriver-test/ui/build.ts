// Puts UI mode and the HTML report in one page each, which the test server and the reporter have in
// their binary.
//
//   bun crates/ferridriver-test/ui/build.ts
//
// With --check it writes nothing, and fails if the pages are of other sources. They say which they
// are of, since another version of bun makes other text from the same.

import { createHash } from 'node:crypto';
import { join } from 'node:path';

const here = import.meta.dir;
const assets = join(here, '../src/ui_assets');

const written = [...new Bun.Glob('src/**/*').scanSync(here)].filter(
  file => /\.(tsx?|css)$/.test(file) && !file.includes('.test.'),
);
const sources = ['build.ts', 'package.json', ...written.sort()];
const hash = createHash('sha256');
for (const file of sources)
  hash.update(`${file.replaceAll('\\', '/')}\n${(await Bun.file(join(here, file)).text()).replaceAll('\r\n', '\n')}`);
const mark = `<!-- of the sources ${hash.digest('hex').slice(0, 16)}, by ui/build.ts -->`;

async function bundle(entry: string): Promise<string> {
  const built = await Bun.build({
    entrypoints: [join(here, 'src', entry)],
    target: 'browser',
    minify: true,
    define: { 'process.env.NODE_ENV': '"production"' },
  });
  if (!built.success) throw new AggregateError(built.logs, `${entry} does not build`);
  return built.outputs[0]!.text();
}

// A closing tag in a string would end the element that holds the script.
const inline = (script: string) => script.replaceAll('</script', '<\\/script');

async function put(name: string, text: string) {
  const path = join(assets, name);
  if (!process.argv.includes('--check')) return void (await Bun.write(path, text));
  if (!(await Bun.file(path).text()).includes(mark))
    throw new Error(`${name} is out of date: run bun crates/ferridriver-test/ui/build.ts`);
}

const css = await bundle('style.css');

async function page(entry: string, title: string, data = ''): Promise<string> {
  return `<!doctype html>
<html lang="en">
${mark}
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${title}</title>
<style>${css.trim()}</style>
</head>
<body>
<div id="app"></div>
${data}<script type="module">${inline(await bundle(entry)).trim()}</script>
</body>
</html>
`;
}

await put('app.html', await page('app/main.tsx', 'ferridriver UI mode'));
await put(
  'report.html',
  await page(
    'report/main.tsx',
    'Test report',
    '<script id="report-data" type="application/json">/*REPORT_DATA*/</script>\n',
  ),
);
