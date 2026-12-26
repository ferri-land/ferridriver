// Looking at an image, or at a snapshot against its baseline, down to the pixel. One canvas draws
// every way of comparing, so zoom, grid and colour are the same in all of them.

import type { RefObject } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';

export type Images = { expected?: string; actual?: string; diff?: string };
export type Mode = 'expected' | 'actual' | 'diff' | 'side' | 'slider' | 'onion' | 'blink';

export const TITLES: Record<Mode, string> = {
  side: 'Side by side',
  slider: 'Slider',
  onion: 'Onion skin',
  blink: 'Blink',
  diff: 'Diff',
  expected: 'Expected',
  actual: 'Actual',
};

export const modesOf = (images: Images): Mode[] => [
  ...(images.expected && images.actual ? (['side', 'slider', 'onion', 'blink'] as const) : []),
  ...(['diff', 'expected', 'actual'] as const).filter(name => images[name]),
];

type Loaded = Partial<Record<keyof Images, HTMLImageElement>>;

/** The image at `url`, unless that is none. */
async function load(url: string) {
  const image = new Image();
  image.src = url;
  return image.decode().then(
    () => image,
    () => undefined,
  );
}

function useImages(images: Images): Loaded {
  const [loaded, setLoaded] = useState<Loaded>({});
  useEffect(() => {
    let isCurrent = true;
    void Promise.all(Object.entries(images).map(async ([name, url]) => [name, await load(url)] as const)).then(all => {
      if (isCurrent) setLoaded(Object.fromEntries(all.filter(([, image]) => image)));
    });
    return () => {
      isCurrent = false;
    };
  }, [images.expected, images.actual, images.diff]);
  return loaded;
}

type Point = { x: number; y: number };

/** How large the images are drawn, and where their corner is. */
type Camera = Point & { zoom: number };

type Pixel = Point & { hex: string };

type Size = { width: number; height: number };

/** Where the keys stop. */
const ZOOMS = [0.1, 0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4, 6, 8, 12, 16];
const LEAST_ZOOM = 0.05;
const MOST_ZOOM = 32;
/** From here on a pixel is large enough to have a line around it. */
const GRID_FROM = 6;
/** Between two images side by side. */
const GAP = 16;
/** How near the pointer has to be to the edge of the slider, on the screen. */
const GRIP = 12;
const BLINK_MS = 500;
/** The most that a canvas among other things is high. */
const HIGHEST = 520;

/** What is drawn, in the pixels of the images. */
type Scene = {
  mode: Mode;
  loaded: Loaded;
  width: number;
  height: number;
  /** Where the slider is, or how much the onion skin shows of the actual, from 0 to 1. */
  split: number;
  isBlinked: boolean;
};

const widthOf = ({ mode, width }: Scene) => (mode === 'side' ? 2 * width + GAP : width);

function drawPart(
  at: CanvasRenderingContext2D,
  image: HTMLImageElement | undefined,
  from: number,
  to: number,
  height: number,
) {
  if (!image) return;
  at.save();
  at.beginPath();
  at.rect(from, 0, to - from, height);
  at.clip();
  at.drawImage(image, 0, 0);
  at.restore();
}

function drawScene(at: CanvasRenderingContext2D, scene: Scene, zoom: number) {
  const { mode, loaded, width, height, split, isBlinked } = scene;
  const { expected, actual } = loaded;
  const draw = (image: HTMLImageElement | undefined, left = 0) => image && at.drawImage(image, left, 0);
  switch (mode) {
    case 'side':
      draw(expected);
      draw(actual, width + GAP);
      break;
    case 'slider': {
      const edge = width * split;
      drawPart(at, expected, 0, edge, height);
      drawPart(at, actual, edge, width, height);
      at.fillStyle = '#3b82f6';
      at.fillRect(edge - 1 / zoom, 0, 2 / zoom, height);
      break;
    }
    case 'onion':
      draw(expected);
      at.globalAlpha = split;
      draw(actual);
      at.globalAlpha = 1;
      break;
    case 'blink':
      draw(isBlinked ? actual : expected);
      break;
    default:
      draw(loaded[mode]);
  }
}

/** A line around each pixel that can be seen. */
function drawGrid(at: CanvasRenderingContext2D, scene: Scene, { zoom, x, y }: Camera, size: Size) {
  const left = Math.max(0, Math.floor(-x / zoom));
  const top = Math.max(0, Math.floor(-y / zoom));
  const right = Math.min(widthOf(scene), Math.ceil((size.width - x) / zoom));
  const bottom = Math.min(scene.height, Math.ceil((size.height - y) / zoom));
  at.strokeStyle = 'rgb(128 128 128 / 0.35)';
  at.lineWidth = 1 / zoom;
  at.beginPath();
  for (let column = left; column <= right; column++) {
    at.moveTo(column, top);
    at.lineTo(column, bottom);
  }
  for (let row = top; row <= bottom; row++) {
    at.moveTo(left, row);
    at.lineTo(right, row);
  }
  at.stroke();
}

const clamp = (value: number, least: number, most: number) => Math.min(most, Math.max(least, value));

function colourAt(canvas: HTMLCanvasElement, { x, y }: Point) {
  const { data } = canvas.getContext('2d')!.getImageData(x * devicePixelRatio, y * devicePixelRatio, 1, 1);
  return `#${[...data.slice(0, 3)].map(part => part.toString(16).padStart(2, '0')).join('')}`;
}

/** The size on the screen of what `ref` holds. */
function useSize(ref: RefObject<HTMLElement | null>): Size {
  const [size, setSize] = useState<Size>({ width: 0, height: 0 });
  useEffect(() => {
    const element = ref.current!;
    const watch = new ResizeObserver(() => setSize({ width: element.clientWidth, height: element.clientHeight }));
    watch.observe(element);
    return () => watch.disconnect();
  }, []);
  return size;
}

/** Changes twice a second, for as long as it `isOn`. */
function useBlink(isOn: boolean) {
  const [isBlinked, setBlinked] = useState(false);
  useEffect(() => {
    if (!isOn) return setBlinked(false);
    const timer = setInterval(() => setBlinked(is => !is), BLINK_MS);
    return () => clearInterval(timer);
  }, [isOn]);
  return isBlinked;
}

/** Where a drag began, and the camera then. Without one, the drag moves the slider. */
type Drag = Point & { camera: Camera | undefined };

const pointOf = ({ offsetX, offsetY }: PointerEvent | WheelEvent): Point => ({ x: offsetX, y: offsetY });

type CanvasProps = {
  images: Images;
  mode: Mode;
  /** Whether it has a window to itself, and so may take the wheel. */
  isFull?: boolean;
};

export function Canvas({ images, mode, isFull = false }: CanvasProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const drag = useRef<Drag | undefined>(undefined);
  const loaded = useImages(images);
  const size = useSize(canvas);
  const isBlinked = useBlink(mode === 'blink');
  /** Unset while the images fit what holds them. */
  const [moved, setCamera] = useState<Camera | undefined>();
  const [split, setSplit] = useState(0.5);
  const [pixel, setPixel] = useState<Pixel | undefined>();
  const [hasGrid, setGrid] = useState(true);

  const all = Object.values(loaded);
  const width = Math.max(1, ...all.map(image => image.naturalWidth));
  const height = Math.max(1, ...all.map(image => image.naturalHeight));
  const scene: Scene = { mode, loaded, width, height, split, isBlinked };
  const wide = widthOf(scene);
  const fit = Math.min(1, size.width / wide, size.height / height) || 1;
  const fitted: Camera = { zoom: fit, x: (size.width - wide * fit) / 2, y: (size.height - height * fit) / 2 };
  const camera = moved ?? fitted;
  const { zoom, x, y } = camera;

  useEffect(() => {
    const element = canvas.current!;
    const scale = devicePixelRatio;
    element.width = size.width * scale;
    element.height = size.height * scale;
    const at = element.getContext('2d')!;
    at.setTransform(zoom * scale, 0, 0, zoom * scale, x * scale, y * scale);
    at.imageSmoothingEnabled = zoom < 2;
    drawScene(at, scene, zoom);
    if (hasGrid && zoom >= GRID_FROM) drawGrid(at, scene, camera, size);
  });

  /** Keep what is at `at` there. */
  const zoomTo = (next: number, at: Point = { x: size.width / 2, y: size.height / 2 }) => {
    const by = next / zoom;
    setCamera({ zoom: next, x: at.x - (at.x - x) * by, y: at.y - (at.y - y) * by });
  };
  const zoomIn = () => zoomTo(ZOOMS.find(one => one > zoom * 1.01) ?? zoom);
  const zoomOut = () => zoomTo(ZOOMS.findLast(one => one < zoom * 0.99) ?? zoom);
  const inImage = (at: Point): Point => ({ x: (at.x - x) / zoom, y: (at.y - y) / zoom });

  const look = (at: Point) => {
    const inside = inImage(at);
    const [column, row] = [Math.floor(inside.x), Math.floor(inside.y)];
    if (column < 0 || row < 0 || column >= wide || row >= height) return setPixel(undefined);
    const inOne = mode === 'side' ? column % (width + GAP) : column;
    setPixel({ x: inOne, y: row, hex: colourAt(canvas.current!, at) });
  };

  const onWheel = (event: WheelEvent) => {
    if (!isFull && !event.ctrlKey && !event.metaKey) return;
    event.preventDefault();
    zoomTo(clamp(zoom * Math.exp(-event.deltaY / 300), LEAST_ZOOM, MOST_ZOOM), pointOf(event));
  };

  const onPointerDown = (event: PointerEvent) => {
    canvas.current!.setPointerCapture(event.pointerId);
    const at = pointOf(event);
    const isAtEdge = mode === 'slider' && Math.abs(at.x - (x + width * split * zoom)) < GRIP;
    const isOverlaid = mode === 'slider' || mode === 'onion' || mode === 'blink';
    drag.current = { ...at, camera: isAtEdge || (!isFull && isOverlaid) ? undefined : camera };
  };

  const onPointerMove = (event: PointerEvent) => {
    const at = pointOf(event);
    const from = drag.current;
    if (from?.camera) setCamera({ zoom, x: from.camera.x + at.x - from.x, y: from.camera.y + at.y - from.y });
    else if (from) setSplit(clamp(inImage(at).x / width, 0, 1));
    look(at);
  };

  const keys: Record<string, () => void> = {
    '0': () => setCamera(undefined),
    '1': () => zoomTo(1),
    '+': zoomIn,
    '=': zoomIn,
    '-': zoomOut,
    g: () => setGrid(!hasGrid),
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const act = keys[event.key];
    if (!act) return;
    act();
    event.preventDefault();
    event.stopPropagation();
  };

  const shownHeight = Math.min(HIGHEST, height * Math.min(1, (size.width || 800) / wide));
  return (
    <div class="canvas">
      <canvas
        ref={canvas}
        tabIndex={0}
        aria-label={TITLES[mode]}
        {...(!isFull && { style: { height: `${shownHeight}px` } })}
        onKeyDown={onKeyDown}
        onWheel={onWheel}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={() => {
          drag.current = undefined;
        }}
        onPointerLeave={() => setPixel(undefined)}
        onDblClick={() => setCamera(moved ? undefined : { zoom: 1, x: Math.max(0, (size.width - wide) / 2), y: 0 })}
      />
      {(isFull || pixel) && (
        <output class="pixel">
          {Math.round(zoom * 100)}%
          {pixel && (
            <>
              <span>
                {pixel.x}, {pixel.y}
              </span>
              <i style={{ background: pixel.hex }} /> {pixel.hex}
            </>
          )}
        </output>
      )}
    </div>
  );
}
