import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { repo } from './support.mjs';

const source = path => readFile(join(repo, path), 'utf8');

function body(text, declaration) {
  const code = text.replace(/\/\*[\s\S]*?\*\//g, '').replace(/\/\/[^\n]*/g, '');
  const start = code.indexOf(declaration);
  assert.ok(start >= 0, `missing ${declaration}`);
  const open = code.indexOf('{', start);
  return code.slice(open + 1, code.indexOf('\n}', open));
}

test('the types of an extension have every permission and hook there is', async () => {
  const rust = await source('crates/ferridriver-config/src/extensions.rs');
  const types = await source('crates/ferridriver-types/packages/extension/index.d.ts');
  const permissions = [...body(rust, 'pub struct ExtensionPermissions').matchAll(/\bpub\s+(\w+)\s*:/g)].map(match => match[1]);
  // These are asked for by having them.
  const listed = permissions.filter(name => !['hooks', 'test'].includes(name));
  assert.ok(listed.length > 4, permissions.join());
  for (const name of listed) assert.match(body(types, 'interface Permissions'), new RegExp(`\\b${name}\\?:`), name);
  const hooks = [...body(rust, 'pub enum ExtensionHook').matchAll(/rename = "([^"]+)"/g)].map(match => match[1]);
  assert.ok(hooks.length > 3, hooks.join());
  for (const name of hooks) assert.match(body(types, 'interface Hooks<'), new RegExp(`['\\s]${name}['?]`), name);
});

test('the types of an extension have no any', async () => {
  const types = await source('crates/ferridriver-types/packages/extension/index.d.ts');
  for (const [index, line] of types.split('\n').entries()) {
    assert.doesNotMatch(line.split('//')[0], /: any\b|<any\b|\bany>/, `line ${index + 1}`);
  }
});
