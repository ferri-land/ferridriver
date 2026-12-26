import { signal } from '@preact/signals';
import { useEffect, useRef, useState } from 'preact/hooks';

import type { Attachment, Snapshot, Verdict } from '../model';
import { Button, IconButton } from '../parts/button';
import { type Option, Segments } from '../parts/choice';
import { Badge } from '../parts/verdict';
import { Canvas, type Images, type Mode, modesOf, TITLES } from './canvas';

type InFull = { title: string; images: Images; mode: Mode };

/** What the lightbox shows. */
const inFull = signal<InFull | undefined>(undefined);

export function openImage(title: string, url: string) {
  inFull.value = { title, images: { actual: url }, mode: 'actual' };
}

const optionsOf = (images: Images): Option<Mode>[] => modesOf(images).map(value => ({ value, title: TITLES[value] }));

type ModesProps = { images: Images; mode: Mode; onChange: (mode: Mode) => void };

const Modes = ({ images, mode, onChange }: ModesProps) => (
  <Segments label="Ways to compare" value={mode} options={optionsOf(images)} onChange={onChange} />
);

/** An image in a window of its own. */
export function Lightbox() {
  const { value } = inFull;
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (value) dialog.current?.showModal();
  }, [!!value]);
  if (!value) return null;
  const { title, images, mode } = value;
  const setMode = (mode: Mode) => {
    inFull.value = { ...value, mode };
  };
  const onClose = () => {
    inFull.value = undefined;
  };
  return (
    <dialog ref={dialog} closedby="any" class="lightbox" aria-label={title} onClose={onClose}>
      <header>
        <strong>{title}</strong>
        {modesOf(images).length > 1 && <Modes images={images} mode={mode} onChange={setMode} />}
        <small>Wheel to zoom, drag to move, 0 to fit, 1 for its own size, g for the grid</small>
        <IconButton icon="close" title="Close" onClick={() => dialog.current?.close()} />
      </header>
      <Canvas images={images} mode={mode} isFull />
    </dialog>
  );
}

const SAID: Record<Snapshot['status'], { verdict: Verdict; text: string }> = {
  passed: { verdict: 'passed', text: 'Matches' },
  changed: { verdict: 'failed', text: 'Differs' },
  missing: { verdict: 'failed', text: 'No baseline' },
  written: { verdict: 'flaky', text: 'Baseline written' },
  updated: { verdict: 'flaky', text: 'Baseline updated' },
};

/** The images of `snapshot`, whose names are those of attachments. */
function imagesOf(snapshot: Snapshot, attachments: Attachment[], baseline: string | undefined): Images {
  const urlOf = (name: string | undefined) => attachments.find(attachment => attachment.name === name)?.url;
  const expected = urlOf(snapshot.previous ?? snapshot.expected);
  const actual = urlOf(snapshot.actual);
  const diff = urlOf(snapshot.diff);
  // One that matches leaves nothing behind but the baseline.
  if (!expected && !actual && baseline && snapshot.kind === 'screenshot') return { expected: baseline };
  return { ...(expected && { expected }), ...(actual && { actual }), ...(diff && { diff }) };
}

type DifferenceProps = { pixels: number; ratio: number | undefined };

const Difference = ({ pixels, ratio }: DifferenceProps) => (
  <small>
    {pixels.toLocaleString()} pixels{ratio !== undefined && ` (${(100 * ratio).toFixed(2)}%)`}
  </small>
);

type SnapshotCardProps = {
  snapshot: Snapshot;
  attachments: Attachment[];
  /** Where the baseline can be loaded from, on a page that can. */
  baseline?: string | undefined;
  /** Makes what is there the baseline, on a page that can. */
  accept?: (() => void) | undefined;
};

export function SnapshotCard({ snapshot, attachments, baseline, accept }: SnapshotCardProps) {
  const [chosen, setMode] = useState<Mode | undefined>();
  const images = imagesOf(snapshot, attachments, baseline);
  const mode = chosen ?? modesOf(images)[0];
  const { verdict, text } = SAID[snapshot.status];
  const isWrong = snapshot.status === 'changed' || snapshot.status === 'missing';
  const lookInFull = () => {
    if (mode) inFull.value = { title: snapshot.name, images, mode };
  };
  return (
    <section class="snapshot">
      <header>
        <strong>{snapshot.name}</strong>
        <Badge verdict={verdict}>{text}</Badge>
        {!!snapshot.diff_pixels && <Difference pixels={snapshot.diff_pixels} ratio={snapshot.diff_ratio} />}
        <span class="space" />
        {mode && <Modes images={images} mode={mode} onChange={setMode} />}
        {mode && <IconButton icon="open" title="Look at it in full" onClick={lookInFull} />}
        {accept && isWrong && (
          <Button
            look="primary"
            icon="passed"
            title={`Make this the baseline: ${snapshot.snapshot_path}`}
            onClick={accept}
          >
            Accept
          </Button>
        )}
      </header>
      {mode && <Canvas images={images} mode={mode} />}
      {!mode && snapshot.message && <pre>{snapshot.message}</pre>}
    </section>
  );
}
