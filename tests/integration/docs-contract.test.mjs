import assert from 'node:assert/strict';
import { readFile, readdir, stat } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { test } from '@ferridriver/test';
import { repo } from './support.mjs';

const read = path => readFile(join(repo, path), 'utf8');

test('the guide to extensions has every key, permission and hook there is', async () => {
  const guide = await read('site/docs/scripting/extensions.md');
  const types = await read('crates/ferridriver-types/packages/extension/index.d.ts');
  const body = name => types.slice(types.indexOf(`export interface ${name}`)).split('\n}\n')[0].replace(/\/\*[\s\S]*?\*\//g, '');
  for (const name of ['Permissions', 'Hooks<', 'ExtensionDefinition<']) {
    const keys = [...body(name).matchAll(/^  '?([a-z:]+)'?\??:/gm)].map(match => match[1]);
    assert.ok(keys.length > 3, name);
    for (const key of keys) assert.ok(guide.includes('`' + key + '`') || guide.includes(`${key}: `), `${name} ${key}`);
  }
});

async function markdown(dir) {
  const result = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) result.push(...await markdown(path));
    else if (path.endsWith('.md')) result.push(path);
  }
  return result;
}
async function exists(path) {
  try { await stat(path); return true; }
  catch (error) { if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return false; throw error; }
}

test('internal documentation links resolve to repository files', async () => {
  const files = (await Promise.all(['docs', 'site/docs'].map(dir => markdown(join(repo, dir))))).flat();
  const dangling = [];
  for (const file of files) {
    const source = await readFile(file, 'utf8');
    const targets = new Set([...source.matchAll(/\]\(([^)]*)\)/g)].map(match => match[1].trim().split(/\s/)[0].split('#')[0]));
    for (const target of targets) {
      if (!target || target.startsWith('http') || target.startsWith('mailto:') || target.startsWith('/') || !target.includes('.')) continue;
      if (!await exists(join(dirname(file), target)) && !await exists(join(repo, target))) dangling.push(`${file} -> ${target}`);
    }
  }
  assert.deepEqual(dangling, []);
});
