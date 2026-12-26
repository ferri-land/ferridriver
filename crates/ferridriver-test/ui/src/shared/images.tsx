// Looking at an image, or at a snapshot against its baseline, down to the pixel. One canvas
// draws every way of comparing, so zoom, grid and colour are the same in all of them.

import { signal } from '@preact/signals';
import { useEffect, useRef, useState } from 'preact/hooks';
import type { Attachment, Snapshot } from '../model';
import { Badge, Icon, IconButton } from './basics';

export type Images = { expected?: string; actual?: string; diff?: string };
export type Mode = 'expected' | 'actual' | 'diff' | 'side' | 'slider' | 'onion' | 'blink';

const TITLES: Record<Mode, string> = {
  side: 'Side by side',
  slider: 'Slider',
  onion: 'Onion skin',
  blink: 'Blink',
  diff: 'Diff',
  expected: 'Expected',
  actual: 'Actual',
};

const isPair = (mode: Mode) => mode === 'side' || mode === 'slider' || mode === 'onion' || mode === 'blink';

const modesOf = (images: Images): Mode[] => [
  ...(images.expected && images.actual ? (['side', 'slider', 'onion', 'blink'] as const) : []),
  ...(['diff', 'expected', 'actual'] as const).filter(name => images[name]),
];

const shown = signal<{ title: string; images: Images; mode: Mode } | undefined>(undefined);

export const openImage = (title: string, url: string) => (shown.value = { title, images: { actual: url }, mode: 'actual' });

function useImages(images: Images) {
  const [loaded, setLoaded] = useState<Partial<Record<keyof Images, HTMLImageElement>>>({});
  useEffect(() => {
    let isCurrent = true;
    const loading = Object.entries(images).map(async ([name, url]) => {
      const image = new Image();
      image.src = url;
      await image.decode();
      return [name, image];
    });
    Promise.allSettled(loading).then(all => {
      const good = all.flatMap(one => (one.status === 'fulfilled' ? [one.value] : []));
      if (isCurrent) setLoaded(Object.fromEntries(good));
    });
    return () => {
      isCurrent = false;
    };
  }, [images.expected, images.actual, images.diff]);
  return loaded;
}

type Camera = { zoom: number; x: number; y: number };

const ZOOMS = [0.1, 0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4, 6, 8, 12, 16];
const GRID_FROM = 6;

export function Canvas({ images, mode, isFull }: { images: Images; mode: Mode; isFull?: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const loaded = useImages(images);
  const [camera, setCamera] = useState<Camera | undefined>();
  const [split, setSplit] = useState(0.5);
  const [isBlinked, setBlinked] = useState(false);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [pixel, setPixel] = useState<{ x: number; y: number; hex: string } | undefined>();
  const [hasGrid, setGrid] = useState(true);
  const drag = useRef<{ x: number; y: number; camera: Camera | undefined } | undefined>(undefined);

  const all = Object.values(loaded) as HTMLImageElement[];
  const width = Math.max(1, ...all.map(image => image.naturalWidth));
  const height = Math.max(1, ...all.map(image => image.naturalHeight));
  const gap = mode === 'side' ? 16 : 0;
  const wide = mode === 'side' ? width * 2 + gap : width;
  const fit = Math.min(1, size.width / wide, size.height / height) || 1;
  const fitted = { zoom: fit, x: (size.width - wide * fit) / 2, y: (size.height - height * fit) / 2 };
  const { zoom, x, y } = camera ?? fitted;

  useEffect(() => {
    const element = canvas.current!;
    const watch = new ResizeObserver(() => setSize({ width: element.clientWidth, height: element.clientHeight }));
    watch.observe(element);
    return () => watch.disconnect();
  }, []);

  useEffect(() => {
    if (mode !== 'blink') return setBlinked(false);
    const timer = setInterval(() => setBlinked(is => !is), 500);
    return () => clearInterval(timer);
  }, [mode]);

  useEffect(() => {
    const element = canvas.current!;
    const scale = devicePixelRatio;
    element.width = size.width * scale;
    element.height = size.height * scale;
    const at = element.getContext('2d')!;
    at.setTransform(zoom * scale, 0, 0, zoom * scale, x * scale, y * scale);
    at.imageSmoothingEnabled = zoom < 2;
    const { expected, actual, diff } = loaded;
    const draw = (image: HTMLImageElement | undefined, left = 0) => image && at.drawImage(image, left, 0);
    if (mode === 'side') {
      draw(expected);
      draw(actual, width + gap);
    } else if (mode === 'slider') {
      const edge = width * split;
      at.save();
      at.beginPath();
      at.rect(0, 0, edge, height);
      at.clip();
      draw(expected);
      at.restore();
      at.save();
      at.beginPath();
      at.rect(edge, 0, width - edge, height);
      at.clip();
      draw(actual);
      at.restore();
      at.fillStyle = '#3b82f6';
      at.fillRect(edge - 1 / zoom, 0, 2 / zoom, height);
    } else if (mode === 'onion') {
      draw(expected);
      at.globalAlpha = split;
      draw(actual);
      at.globalAlpha = 1;
    } else if (mode === 'blink') draw(isBlinked ? actual : expected);
    else draw({ expected, actual, diff }[mode]);
    if (hasGrid && zoom >= GRID_FROM) {
      at.strokeStyle = 'rgb(128 128 128 / 0.35)';
      at.lineWidth = 1 / zoom;
      at.beginPath();
      const from = { x: Math.max(0, Math.floor(-x / zoom)), y: Math.max(0, Math.floor(-y / zoom)) };
      const to = { x: Math.min(wide, Math.ceil((size.width - x) / zoom)), y: Math.min(height, Math.ceil((size.height - y) / zoom)) };
      for (let column = from.x; column <= to.x; column++) at.moveTo(column, from.y), at.lineTo(column, to.y);
      for (let row = from.y; row <= to.y; row++) at.moveTo(from.x, row), at.lineTo(to.x, row);
      at.stroke();
    }
  });

  const zoomTo = (next: number, at = { x: size.width / 2, y: size.height / 2 }) => {
    const by = next / zoom;
    setCamera({ zoom: next, x: at.x - (at.x - x) * by, y: at.y - (at.y - y) * by });
  };

  const onWheel = (event: WheelEvent) => {
    if (!isFull && !event.ctrlKey && !event.metaKey) return;
    event.preventDefault();
    const next = Math.min(32, Math.max(0.05, zoom * Math.exp(-event.deltaY / 300)));
    zoomTo(next, { x: event.offsetX, y: event.offsetY });
  };

  const onPointerDown = (event: PointerEvent) => {
    canvas.current!.setPointerCapture(event.pointerId);
    drag.current = { x: event.offsetX, y: event.offsetY, camera: { zoom, x, y } };
    const isEdge = mode === 'slider' && Math.abs(event.offsetX - (x + width * split * zoom)) < 12;
    if (isEdge || (!isFull && isPair(mode) && mode !== 'side')) drag.current.camera = undefined;
  };

  const onPointerMove = (event: PointerEvent) => {
    const from = drag.current;
    if (from?.camera) setCamera({ zoom, x: from.camera.x + event.offsetX - from.x, y: from.camera.y + event.offsetY - from.y });
    else if (from) setSplit(Math.min(1, Math.max(0, (event.offsetX - x) / zoom / width)));
    const at = { x: Math.floor((event.offsetX - x) / zoom), y: Math.floor((event.offsetY - y) / zoom) };
    if (at.x < 0 || at.y < 0 || at.x >= wide || at.y >= height) return setPixel(undefined);
    const scale = devicePixelRatio;
    const [red, green, blue] = canvas.current!.getContext('2d')!.getImageData(event.offsetX * scale, event.offsetY * scale, 1, 1).data;
    const hex = `#${[red, green, blue].map(part => part!.toString(16).padStart(2, '0')).join('')}`;
    setPixel({ x: mode === 'side' ? at.x % (width + gap) : at.x, y: at.y, hex });
  };

  const onKeyDown = (event: KeyboardEvent) => {
    const nearest = (by: 1 | -1) => (by > 0 ? ZOOMS.find(one => one > zoom * 1.01) : ZOOMS.findLast(one => one < zoom * 0.99)) ?? zoom;
    const act = { '0': () => setCamera(undefined), '1': () => zoomTo(1), '+': () => zoomTo(nearest(1)), '=': () => zoomTo(nearest(1)), '-': () => zoomTo(nearest(-1)), g: () => setGrid(!hasGrid) }[event.key];
    if (!act) return;
    act();
    event.preventDefault();
    event.stopPropagation();
  };

  return (
    <div class="canvas" onKeyDown={onKeyDown}>
      <canvas
        ref={canvas}
        tabIndex={0}
        aria-label={TITLES[mode]}
        style={isFull ? undefined : { height: `${Math.min(520, height * Math.min(1, (size.width || 800) / wide)) + 4}px` }}
        onWheel={onWheel}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={() => (drag.current = undefined)}
        onPointerLeave={() => setPixel(undefined)}
        onDblClick={() => setCamera(camera ? undefined : { zoom: 1, x: Math.max(0, (size.width - wide) / 2), y: 0 })}
      />
      {(isFull || pixel) && (
        <output class="pixel">
          {Math.round(zoom * 100)}%{' '}
          {pixel && (
            <>
              {pixel.x}, {pixel.y} <i style={{ background: pixel.hex }} /> {pixel.hex}
            </>
          )}
        </output>
      )}
    </div>
  );
}

const Modes = ({ images, mode, onMode }: { images: Images; mode: Mode; onMode: (mode: Mode) => void }) => (
  <div class="segments" role="group" aria-label="Ways to compare">
    {modesOf(images).map(one => (
      <button type="button" key={one} aria-pressed={one === mode} onClick={() => onMode(one)}>
        {TITLES[one]}
      </button>
    ))}
  </div>
);

export function Lightbox() {
  const { value } = shown;
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (value) dialog.current?.showModal();
  }, [!!value]);
  if (!value) return null;
  const { title, images, mode } = value;
  return (
    <dialog ref={dialog} class="lightbox" aria-label={title} onClose={() => (shown.value = undefined)}>
      <header>
        <strong>{title}</strong>
        {modesOf(images).length > 1 && <Modes images={images} mode={mode} onMode={mode => (shown.value = { ...value, mode })} />}
        <small>Wheel to zoom, drag to move, 0 to fit, 1 for its own size, g for the grid</small>
        <IconButton name="close" title="Close" onClick={() => dialog.current?.close()} />
      </header>
      <Canvas images={images} mode={mode} isFull />
    </dialog>
  );
}

const VERDICTS = { passed: 'passed', changed: 'failed', missing: 'failed', written: 'flaky', updated: 'flaky' } as const;
const WORDS = { passed: 'Matches', changed: 'Differs', missing: 'No baseline', written: 'Baseline written', updated: 'Baseline updated' };

export function SnapshotCard({ snapshot, attachments, baseline, accept }: { snapshot: Snapshot; attachments: Attachment[]; baseline?: string | undefined; accept?: () => void }) {
  const urlOf = (name: string | undefined) => attachments.find(attachment => attachment.name === name)?.url;
  const found = { expected: urlOf(snapshot.previous ?? snapshot.expected), actual: urlOf(snapshot.actual), diff: urlOf(snapshot.diff) };
  // One that matches leaves nothing behind but the baseline.
  if (!found.expected && !found.actual && snapshot.kind === 'screenshot') found.expected = baseline;
  const images = Object.fromEntries(Object.entries(found).filter(([, url]) => url)) as Images;
  const [chosen, setMode] = useState<Mode | undefined>();
  const mode = chosen ?? modesOf(images)[0];
  return (
    <section class="snapshot">
      <header>
        <strong>{snapshot.name}</strong>
        <Badge verdict={VERDICTS[snapshot.status]}>{WORDS[snapshot.status]}</Badge>
        {!!snapshot.diff_pixels && (
          <small>
            {snapshot.diff_pixels.toLocaleString()} pixels
            {snapshot.diff_ratio !== undefined && ` (${(snapshot.diff_ratio * 100).toFixed(2)}%)`}
          </small>
        )}
        <span class="space" />
        {mode && <Modes images={images} mode={mode} onMode={setMode} />}
        {mode && <IconButton name="open" title="Look at it in full" onClick={() => (shown.value = { title: snapshot.name, images, mode })} />}
        {accept && (snapshot.status === 'changed' || snapshot.status === 'missing') && (
          <button type="button" class="button primary" onClick={accept} title={`Make this the baseline: ${snapshot.snapshot_path}`}>
            <Icon name="passed" /> Accept
          </button>
        )}
      </header>
      {mode ? <Canvas images={images} mode={mode} /> : snapshot.message && <pre>{snapshot.message}</pre>}
    </section>
  );
}
