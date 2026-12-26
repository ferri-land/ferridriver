// Playwright's trace viewer in its frame (packages/trace-viewer/src/ui/uiModeTraceProtocol.ts).
// It reads traces by itself, also those that are still written, from an origin of its own.

import { useEffect, useRef, useState } from 'preact/hooks';

import type { Location, Verdict } from '../model';
import { type Theme, theme as chosenTheme } from '../shared/browse';
import type { OwnTabProps } from '../shared/detail';
import { store, stored } from '../storage';
import * as app from './state';

const STATUS: Record<Verdict, string> = {
  passed: 'passed',
  failed: 'failed',
  flaky: 'passed',
  skipped: 'skipped',
  running: 'running',
  queued: 'scheduled',
  none: 'none',
};

const SETTINGS = 'trace-viewer';

/** As `web/src/theme.ts` of Playwright calls them. */
const THEMES: Record<Theme, string> = { system: 'system', light: 'light-mode', dark: 'dark-mode' };
const separator = navigator.platform.startsWith('Win') ? '\\' : '/';

const source = new URL('/trace/uiModeTrace.html', app.viewerOrigin);
source.searchParams.set('theme', THEMES[chosenTheme.peek()]);

type Settings = Record<string, string>;

const settingsOf = (theme: Theme): Settings => ({ ...(stored(SETTINGS) as Settings | null), theme: THEMES[theme] });

/** What the viewer tells. */
type Told =
  | { method: 'ready' }
  | { method: 'openExternally'; location: Location }
  | { method: 'saveSettings'; settings: Settings }
  | { method: 'keydown'; event: KeyboardEventInit };

export function TraceFrame({ test, result, isShown }: OwnTabProps) {
  const frame = useRef<HTMLIFrameElement>(null);
  const [ready, setReady] = useState(0);
  const theme = chosenTheme.value;
  const send = (request: object) => frame.current?.contentWindow?.postMessage(request, app.viewerOrigin);

  useEffect(() => {
    const hear = (told: Told) => {
      switch (told.method) {
        case 'ready':
          return setReady(count => count + 1);
        case 'openExternally':
          return app.openInEditor(told.location);
        case 'saveSettings':
          return store(SETTINGS, told.settings);
        case 'keydown': {
          // As if it had been pressed in this page.
          const pressed = new KeyboardEvent('keydown', { ...told.event, bubbles: true, cancelable: true });
          frame.current?.dispatchEvent(pressed);
        }
      }
    };
    const listen = ({ source, origin, data }: MessageEvent<Told>) => {
      if (source === frame.current?.contentWindow && origin === app.viewerOrigin) hear(data);
    };
    addEventListener('message', listen);
    return () => removeEventListener('message', listen);
  }, []);

  useEffect(() => {
    if (ready) send({ method: 'settings', settings: settingsOf(theme) });
  }, [ready, theme]);

  const project = app.model.config.projects.find(project => project.name === test.project);
  const trace = result?.attachments.find(attachment => attachment.name === 'trace')?.path;
  const params = {
    ...(result && {
      result: {
        startTime: result.startTime,
        duration: result.duration,
        workerIndex: result.worker,
        errors: result.errors.map(error => error.message),
        ...(trace && { tracePath: trace }),
      },
    }),
    testId: test.id,
    outputDir: project?.outputDir,
    rootDir: app.model.config.rootDir,
    testFile: { file: test.file, line: test.line, column: 0 },
    status: STATUS[test.verdict],
    annotations: test.annotations,
    revealSource: false,
    pathSeparator: separator,
  };
  const said = JSON.stringify(params);
  useEffect(() => {
    if (ready) send({ method: 'update', params });
  }, [ready, said]);

  return (
    <iframe
      ref={frame}
      class="trace"
      hidden={!isShown}
      title="Trace viewer"
      src={source.href}
      allow={`clipboard-write ${app.viewerOrigin}`}
      sandbox="allow-same-origin allow-scripts allow-popups allow-popups-to-escape-sandbox allow-downloads allow-modals allow-forms"
    />
  );
}
