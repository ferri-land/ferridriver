export const duration = (ms: number) => {
  if (ms < 0) return '';
  if (ms < 1000) return `${Math.round(ms)}ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(ms < 10_000 ? 2 : 1)}s`;
  return `${Math.floor(ms / 60_000)}m ${Math.round((ms % 60_000) / 1000)}s`;
};

/** As `duration`, for what can take less than a millisecond. */
export const fineDuration = (ms: number) => {
  if (ms < 0.1) return '<0.1ms';
  return ms < 10 ? `${ms.toFixed(1)}ms` : duration(ms);
};

/** A round time on an axis. */
export const tick = (ms: number) => (ms ? duration(ms).replace(/\.0+s$/, 's') : '0');

/** Round times from zero to `span`, about five of them. */
export function ticksOf(span: number): number[] {
  const rough = span / 5;
  const unit = 10 ** Math.floor(Math.log10(rough));
  const step = Math.max(
    1,
    [1, 2, 5, 10].map(by => by * unit).find(step => step >= rough)!,
  );
  return Array.from({ length: Math.floor(span / step) + 1 }, (_, at) => at * step);
}

export const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? '' : 's'}`;

export const baseName = (path: string) => path.replace(/.*[/\\]/, '');

/** The colours of a terminal, which begin with an escape. */
const ANSI = new RegExp(`${String.fromCharCode(27)}\\[[0-9;]*[A-Za-z]`, 'g');
export const plain = (text: string) => text.replace(ANSI, '');

/** The nth of `sorted`, as a share of it. */
export const percentile = (sorted: number[], share: number) =>
  sorted[Math.min(sorted.length - 1, Math.ceil(share * sorted.length) - 1)] ?? 0;

export const bytes = (count: number) => {
  if (count < 1024) return `${count} B`;
  if (count < 1024 * 1024) return `${(count / 1024).toFixed(1)} KB`;
  return `${(count / 1024 / 1024).toFixed(1)} MB`;
};
