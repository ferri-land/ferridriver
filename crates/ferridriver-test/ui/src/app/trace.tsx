// Playwright's trace viewer in its frame (packages/trace-viewer/src/ui/uiModeTraceProtocol.ts).
// It reads traces by itself, also those that are still written, from an origin of its own.

import { useEffect, useRef, useState } from 'preact/hooks';
import type { Result, Test, Verdict } from '../model';
import { type Theme, theme as chosenTheme } from '../shared/browse';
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

const SETTINGS = 'ferridriver.trace-viewer';

/** As `web/src/theme.ts` of Playwright calls them. */
const THEMES: Record<Theme, string> = { system: 'system', light: 'light-mode', dark: 'dark-mode' };
const separator = navigator.platform.startsWith('Win') ? '\\' : '/';

const source = new URL('/trace/uiModeTrace.html', app.viewerOrigin);
source.searchParams.set('theme', THEMES[chosenTheme.peek()]);

function settingsOf(theme: Theme): Record<string, string> {
  try {
    return { ...JSON.parse(localStorage.getItem(SETTINGS) ?? '{}'), theme: THEMES[theme] };
  } catch {
    return { theme: THEMES[theme] };
  }
}

export function TraceFrame({ test, result, isShown }: { test: Test; result: Result | undefined; version: number; isShown: boolean }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const [ready, setReady] = useState(0);
  const theme = chosenTheme.value;
  const send = (request: object) => frame.current?.contentWindow?.postMessage(request, app.viewerOrigin);

  useEffect(() => {
    const listen = ({ source, origin, data }: MessageEvent) => {
      if (source !== frame.current?.contentWindow || origin !== app.viewerOrigin) return;
      if (data.method === 'ready') setReady(count => count + 1);
      else if (data.method === 'openExternally') app.openInEditor(data.location);
      else if (data.method === 'saveSettings') localStorage.setItem(SETTINGS, JSON.stringify(data.settings));
      else if (data.method === 'keydown') frame.current?.dispatchEvent(new KeyboardEvent('keydown', { ...data.event, bubbles: true, cancelable: true }));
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
