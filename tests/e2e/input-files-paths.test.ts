// A path is of the runner's working directory, not of the browser's.

import { mkdirSync, writeFileSync } from 'node:fs';
import { relative } from 'node:path';
import { test, expect } from '@ferridriver/test';

const input = `<input type="file" onchange="this.files[0].text().then(t => document.title = t, e => document.title = String(e))">`;

test('a relative path', async ({ page }, info) => {
  const file = info.outputPath('a.txt');
  mkdirSync(info.outputDir, { recursive: true });
  const path = relative(process.cwd(), file);
  for (const [text, set] of [
    ['one', () => page.locator('input').setInputFiles(path)],
    ['two', async () => (await page.locator('input').elementHandle())!.setInputFiles([path])],
    ['three', async () => {
      const chooser = page.waitForEvent('filechooser');
      await page.locator('input').click();
      await (await chooser).setFiles(path);
    }],
  ] as const) {
    writeFileSync(file, text);
    await page.setContent(input);
    await set();
    await expect(page).toHaveTitle(text);
  }
});

test('a file that is not there', async ({ page }) => {
  await page.setContent(input);
  for (const path of ['files/none.txt', '/nowhere/none.txt'])
    await expect(page.locator('input').setInputFiles(path)).rejects.toThrow(/none\.txt/);
  expect(await page.evaluate(() => document.querySelector('input')!.files!.length)).toBe(0);
});

test('a label leads to its input', async ({ page }, info) => {
  mkdirSync(info.outputDir, { recursive: true });
  const file = info.outputPath('b.txt');
  writeFileSync(file, 'by path');
  await page.setContent(`<label>File ${input}</label>`);
  const name = () => page.locator('input').evaluate((e) => (e as HTMLInputElement).files![0].name);
  await page.locator('label').setInputFiles(file);
  expect(await name()).toBe('b.txt');
  await page.locator('label').setInputFiles({ name: 'c.txt', mimeType: 'text/plain', buffer: Buffer.from('c') });
  expect(await name()).toBe('c.txt');
  await (await page.$('label'))!.setInputFiles(file);
  expect(await name()).toBe('b.txt');
});

test('files and folders an input does not take', async ({ page }, info) => {
  const folder = info.outputPath('folder');
  mkdirSync(folder, { recursive: true });
  const file = info.outputPath('folder/one.txt');
  writeFileSync(file, 'one');
  await page.setContent('<input id="file" type="file"><input id="folder" type="file" webkitdirectory>');
  const refused = (selector: string, files: string | string[]) => expect(page.locator(selector).setInputFiles(files)).rejects;
  await refused('#file', folder).toThrow('File input does not support directories, pass individual files instead');
  await refused('#file', [file, file]).toThrow('Non-multiple file input can only accept single file');
  await refused('#folder', file).toThrow('[webkitdirectory] input requires passing a path to a directory');
  await refused('#folder', [folder, file]).toThrow('File paths must be all files or a single directory');
  await refused('#folder', [folder, folder]).toThrow('Multiple directories are not supported');
});
