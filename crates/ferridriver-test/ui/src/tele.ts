// Playwright's reporter protocol (packages/playwright/src/isomorphic/teleReceiver.ts) read into
// the model, with what ferridriver adds to it under a `ferridriver` key.

import { type Attachment, type Failure, type Loads, type Location, type Result, type Step, type Test, haystackOf, verdictOf } from './model';

export type TeleEvent = { method: string; params: any };

export type ProjectInfo = { name: string; outputDir: string };

export type RunConfig = { rootDir: string; workers: number; version: string; projects: ProjectInfo[] };

const absolute = (root: string, path: string) => (/^([/\\]|[A-Za-z]:)/.test(path) ? path : `${root}/${path}`);

/** The tests that a server tells of. */
export class TestModel {
  config: RunConfig = { rootDir: '', workers: 1, version: '', projects: [] };
  readonly tests = new Map<string, Test>();
  /** Failures that belong to no test. */
  errors: Failure[] = [];
  /** How long the test files of the last listing took to load. */
  loads: Loads | undefined;
  /** Tests whose results have changed since they were last looked at. */
  private changed = new Set<Test>();
  private listing: Set<string> | undefined;
  private steps = new Map<string, Map<string, Step>>();
  private runs = new Map<string, number>();

  constructor(private urlOf: (attachment: Attachment & { base64?: string }) => string | undefined) {}

  /** Tell what changed, once for each test, and begin anew. */
  takeChanged(): Set<Test> {
    const { changed } = this;
    this.changed = new Set();
    return changed;
  }

  /** The whole list, in which what is not told of is gone. */
  list(events: TeleEvent[]) {
    this.errors = [];
    this.listing = new Set();
    for (const event of events) this.receive(event);
    for (const id of this.tests.keys()) if (!this.listing.has(id)) this.tests.delete(id);
    // In the order they are listed, which is that of the files.
    const known = [...this.listing].map(id => this.tests.get(id)!);
    this.tests.clear();
    for (const test of known) this.tests.set(test.id, test);
    this.listing = undefined;
  }

  clearResults() {
    for (const test of this.tests.values()) {
      if (!test.results.length && test.verdict === 'none') continue;
      test.results = [];
      this.settle(test);
    }
    this.steps.clear();
  }

  /** Mark tests as about to run, or as not running after all. */
  queue(ids: Iterable<string>) {
    for (const id of ids) {
      const test = this.tests.get(id);
      if (!test) continue;
      test.verdict = 'queued';
      this.changed.add(test);
    }
  }

  /** No run goes on: nothing waits or is unfinished any more. */
  endRun() {
    for (const test of this.tests.values()) {
      if (test.verdict !== 'queued' && test.verdict !== 'running') continue;
      for (const result of test.results) {
        if (!result.status) result.status = 'interrupted';
        if (result.duration < 0) result.duration = 0;
      }
      this.settle(test);
    }
  }

  receive({ method, params }: TeleEvent) {
    switch (method) {
      case 'onConfigure':
        this.configure(params.config);
        break;
      case 'onProject':
        for (const suite of params.project.suites) this.addSuite(suite, params.project.name, []);
        break;
      case 'onLoads':
        // A run loads only the files it needs.
        if (this.listing) this.loads = params.loads;
        break;
      case 'onError':
        this.errors.push(params.error);
        break;
      case 'onTestBegin':
        this.beginTest(params.testId, params.result);
        break;
      case 'onTestEnd':
        this.endTest(params.test, params.result);
        break;
      case 'onStepBegin':
        this.beginStep(params);
        break;
      case 'onStepEnd':
        this.endStep(params);
        break;
      case 'onStdIO':
        this.print(params);
        break;
      case 'onAttach':
        this.attach(params);
        break;
    }
  }

  private configure(config: any) {
    const projects = config.projects.map((project: any) => ({
      name: project.name,
      outputDir: absolute(config.rootDir, project.outputDir),
    }));
    this.config = { rootDir: config.rootDir, workers: config.workers, version: config.version, projects };
  }

  private addSuite(suite: any, project: string, path: string[]) {
    for (const entry of suite.entries) {
      if (entry.entries) this.addSuite(entry, project, [...path, entry.title]);
      else this.addTest(entry, project, path);
    }
  }

  private addTest(entry: any, project: string, path: string[]) {
    const known = this.tests.get(entry.testId);
    const test: Test = {
      id: entry.testId,
      project,
      title: entry.title,
      path,
      file: absolute(this.config.rootDir, entry.location.file),
      line: entry.location.line,
      tags: entry.tags,
      annotations: entry.annotations ?? [],
      expected: known?.expected ?? 'passed',
      results: known?.results ?? [],
      verdict: known?.verdict ?? 'none',
      haystack: '',
    };
    test.haystack = haystackOf(test);
    // The one that is known stays the one, so that whoever holds it sees what becomes of it.
    this.tests.set(test.id, known ? Object.assign(known, test) : test);
    this.listing?.add(test.id);
  }

  private settle(test: Test) {
    test.verdict = verdictOf(test);
    this.changed.add(test);
  }

  private beginTest(id: string, payload: any) {
    const test = this.tests.get(id);
    if (!test) return;
    const run = payload.ferridriver?.run ?? 0;
    if (this.runs.get(id) !== run || !payload.ferridriver) {
      for (const result of test.results) this.steps.delete(result.id);
      test.results = [];
      this.runs.set(id, run);
    }
    test.results.push({
      id: payload.id,
      retry: payload.retry,
      repeat: payload.ferridriver?.repeat ?? 0,
      worker: payload.parallelIndex,
      startTime: payload.startTime,
      duration: -1,
      errors: [],
      attachments: [],
      annotations: [],
      snapshots: [],
      steps: [],
      output: [],
    });
    this.steps.set(payload.id, new Map());
    this.settle(test);
  }

  private result(testId: string, resultId: string): [Test, Result] | undefined {
    const test = this.tests.get(testId);
    const result = test?.results.findLast(result => result.id === resultId);
    return test && result && [test, result];
  }

  private endTest(end: any, payload: any) {
    const found = this.result(end.testId, payload.id);
    if (!found) return;
    const [test, result] = found;
    test.expected = end.expectedStatus;
    result.duration = payload.duration;
    result.status = payload.status;
    result.errors = (payload.errors ?? []).map((error: Failure) => ({ ...error, location: this.locate(error.location) }));
    result.annotations = payload.annotations ?? [];
    result.snapshots = payload.ferridriver?.snapshots ?? [];
    this.steps.delete(result.id);
    this.settle(test);
  }

  private locate(location: Location | undefined): Location | undefined {
    return location && { ...location, file: absolute(this.config.rootDir, location.file) };
  }

  private beginStep({ testId, resultId, step }: any) {
    const found = this.result(testId, resultId);
    const known = this.steps.get(resultId);
    if (!found || !known) return;
    const [test, result] = found;
    const location = this.locate(step.location);
    const added: Step = {
      id: step.id,
      title: step.title,
      category: step.category,
      startTime: step.startTime,
      duration: -1,
      steps: [],
      ...(step.subtitle && { subtitle: step.subtitle }),
      ...(location && { location }),
    };
    known.set(step.id, added);
    (known.get(step.parentStepId)?.steps ?? result.steps).push(added);
    this.changed.add(test);
  }

  private endStep({ testId, resultId, step }: any) {
    const known = this.steps.get(resultId)?.get(step.id);
    const test = this.tests.get(testId);
    if (!known || !test) return;
    known.duration = step.duration;
    if (step.error) known.error = step.error.message;
    if (step.annotations?.some((annotation: any) => annotation.type === 'skip')) known.skipped = true;
    this.changed.add(test);
  }

  private print({ testId, resultId, type, data, isBase64 }: any) {
    const found = this.result(testId, resultId);
    if (!found) return;
    const [test, { output }] = found;
    const text = isBase64 ? atob(data) : data;
    const last = output.at(-1);
    if (last?.stream === type) last!.text += text;
    else output.push({ stream: type, text });
    this.changed.add(test);
  }

  private attach({ testId, resultId, attachments }: any) {
    const found = this.result(testId, resultId);
    if (!found) return;
    const [test, result] = found;
    for (const attachment of attachments) {
      const url = this.urlOf(attachment);
      const isText = attachment.base64 && /^(text\/|application\/json)/.test(attachment.contentType);
      result.attachments.push({
        name: attachment.name,
        contentType: attachment.contentType,
        ...(attachment.path && { path: attachment.path }),
        ...(url && { url }),
        ...(isText && { text: new TextDecoder().decode(Uint8Array.from(atob(attachment.base64), c => c.charCodeAt(0))) }),
      });
    }
    this.changed.add(test);
  }
}
