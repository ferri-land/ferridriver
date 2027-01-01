import type { Page } from '@ferridriver/test';

/** The lines of a view, without the header. */
export const view = (snapshot: { full: string }) => snapshot.full.slice(snapshot.full.indexOf('### Snapshot')).split('\n').slice(1).join('\n');

/** `shown`, with each note in it replaced by what its call gives in views of `maxChars`. */
export async function follow(page: Page, whole: string, shown: string, maxChars: number): Promise<string> {
  for (let calls = 0; ; ++calls) {
    const note = /(\n?) *… [^\n]*page\.snapshotForAI\(\{ offset: (\d+)(?:, end: (\d+))? \}\)/.exec(shown);
    if (!note) return shown;
    if (calls === 300) throw new Error(`no end of notes, the last is ${note[0]}`);
    const [text, newline, offset, end] = note;
    const rest = view(await page.snapshotForAI({ offset: Number(offset), ...(end && { end: Number(end) }), maxChars }));
    // A part that ends in a line goes on in the same one.
    const before = shown.slice(0, note.index) + (whole[Number(offset) - 1] === '\n' ? newline : '');
    shown = before + rest + shown.slice(note.index + text.length);
  }
}
