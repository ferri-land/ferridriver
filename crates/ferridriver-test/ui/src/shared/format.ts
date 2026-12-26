export const duration = (ms: number) => {
  if (ms < 0) return '';
  if (ms < 1000) return `${Math.round(ms)}ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(ms < 10_000 ? 2 : 1)}s`;
  return `${Math.floor(ms / 60_000)}m ${Math.round((ms % 60_000) / 1000)}s`;
};

export const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? '' : 's'}`;

export const baseName = (path: string) => path.replace(/.*[/\\]/, '');

const ANSI = /\u001b\[[0-9;]*[A-Za-z]/g;
export const plain = (text: string) => text.replace(ANSI, '');

/** The nth of `sorted`, as a share of it. */
export const percentile = (sorted: number[], share: number) =>
  sorted[Math.min(sorted.length - 1, Math.ceil(share * sorted.length) - 1)] ?? 0;

export const bytes = (count: number) => {
  if (count < 1024) return `${count} B`;
  if (count < 1024 * 1024) return `${(count / 1024).toFixed(1)} KB`;
  return `${(count / 1024 / 1024).toFixed(1)} MB`;
};
