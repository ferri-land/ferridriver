// What the test server and its clients say to each other: Playwright's messages
// (packages/playwright/src/isomorphic/{teleReceiver,testServerInterface}.ts), with what ferridriver
// adds under a `ferridriver` key. Only what the page reads or sends is here.

import type { Annotation, Loads, Location, Snapshot, Status } from './model';

type WireError = {
  message: string;
  stack?: string;
  snippet?: string;
  diff?: string;
  errorContext?: string;
  location?: Location;
};

export type WireTest = {
  testId: string;
  title: string;
  location: Location;
  tags: string[];
  annotations?: Annotation[];
};

export type WireSuite = { title: string; entries: (WireSuite | WireTest)[] };

export type WireAttachment = { name: string; contentType: string; path?: string; base64?: string };

export type WireConfig = {
  rootDir: string;
  workers: number;
  version: string;
  projects: { name: string; outputDir: string }[];
};

/** Which attempt an event is about. */
type OfResult = { testId: string; resultId: string };

export type ResultStart = {
  id: string;
  retry: number;
  startTime: number;
  parallelIndex: number;
  ferridriver?: { run: number; repeat: number };
};

export type ResultEnd = {
  id: string;
  status: Status;
  duration: number;
  errors?: WireError[];
  annotations?: Annotation[];
  ferridriver?: { snapshots?: Snapshot[] };
};

type StepStart = {
  id: string;
  parentStepId?: string | null;
  title: string;
  subtitle?: string;
  category: string;
  startTime: number;
  location?: Location;
};

type StepEnd = { id: string; duration: number; error?: { message: string }; annotations?: Annotation[] };

/** The parameters of each event of a run. */
type TeleEvents = {
  onConfigure: { config: WireConfig };
  onProject: { project: { name: string; suites: WireSuite[] } };
  onLoads: { loads: Loads };
  onBegin: object;
  onEnd: object;
  onError: { error: WireError };
  onTestBegin: { testId: string; result: ResultStart };
  onTestEnd: { test: { testId: string; expectedStatus: Status }; result: ResultEnd };
  onStepBegin: OfResult & { step: StepStart };
  onStepEnd: OfResult & { step: StepEnd };
  onStdIO: Partial<OfResult> & { type: 'stdout' | 'stderr'; data: string; isBase64?: boolean };
  onAttach: OfResult & { attachments: WireAttachment[] };
};

type Named<Events> = { [Name in keyof Events]: { method: Name; params: Events[Name] } }[keyof Events];

export type TeleEvent = Named<TeleEvents>;

/** What the event `Name` tells. */
export type Told<Name extends keyof TeleEvents> = TeleEvents[Name];

/** Where a test stands still, before a call. */
export type PausedAt = { test: string; title: string; location?: Location };

export type ServerEvent = Named<{
  report: TeleEvent;
  stdio: { type: 'stdout' | 'stderr'; text?: string; buffer?: string };
  resultsCleared: object;
  testFilesChanged: { testFiles: string[] };
  testPaused: { at?: PausedAt | null };
}>;

export type SnapshotUpdate = 'none' | 'missing' | 'changed' | 'all' | 'default';

export type RunRequest = {
  testIds: string[];
  projects: string[];
  headed: boolean;
  trace: 'on';
  repeatEach: number;
  updateSnapshots: SnapshotUpdate;
  workers?: number;
  maxFailures?: number;
  pauseAtStart?: boolean;
};

type Nothing = Record<string, never>;

/** The calls of the server: what each is given, and what it answers. */
export type Calls = {
  initialize: [{ interceptStdio: boolean; watchTestDirs: boolean }, Nothing];
  listTests: [Nothing, { report: TeleEvent[] }];
  results: [Nothing, { report: TeleEvent[] }];
  clearResults: [Nothing, Nothing];
  runTests: [RunRequest, { status: string; error?: string }];
  stopTests: [Nothing, Nothing];
  stepTest: [Nothing, Nothing];
  resumeTest: [Nothing, Nothing];
  open: [{ location: Location }, Nothing];
  acceptSnapshot: [{ actual: string; snapshot: string }, Nothing];
};
