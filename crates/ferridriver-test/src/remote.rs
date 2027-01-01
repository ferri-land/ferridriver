//! The tests of a harness binary as part of a run that is another process's.
//!
//! `ferridriver test` builds the binaries of `[test.rust]`, asks each what tests it has, and puts
//! them in the one plan of the run ([`Binary::tests`]). Those that are selected the binary runs
//! itself, with the config of the run, and tells of each event as it happens.
//!
//! A binary finds in its environment where to connect. The first line that it gets says what is
//! wanted. What it answers is a line each: an event as the `stream` reporter writes it, or a
//! word of its own.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use ferridriver_config::browser::BrowserSectionConfig;
use ferrijs_test_runner::remote::{RemoteEvents, RemoteRun, RemoteTests};
use ferrijs_test_runner::reporter::blob::decode_line;
use ferrijs_test_runner::reporter::stream::LineEncoder;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader, Lines, ReadHalf, WriteHalf};
use tokio::sync::mpsc;

use crate::app::HarnessRun;
use crate::config::{TestConfig, TraceOption, VideoOption};
use crate::debug::{DebugMode, Order};
use crate::exit;
use crate::model::{ExpectedStatus, SuiteScope, TestAnnotation, TestCase, TestHooks, TestId, TestPlan, TestSuite};
use crate::reporter::{Reporter, ReporterEvent};

/// Holds the path of a Unix socket, or on Windows an address.
const ENV: &str = "FERRITEST_REMOTE";

/// Holds what the binary says first. Anybody can connect to an address.
const SECRET_ENV: &str = "FERRITEST_REMOTE_SECRET";

/// What a line that is an event starts with, and one that is not.
const EVENT: char = 'e';
const WORD: char = 'w';

#[cfg(unix)]
type Stream = tokio::net::UnixStream;
#[cfg(windows)]
type Stream = tokio::net::TcpStream;
#[cfg(unix)]
type Listener = tokio::net::UnixListener;
#[cfg(windows)]
type Listener = tokio::net::TcpListener;

/// What a binary is started for.
#[derive(Serialize, Deserialize)]
struct Call {
  /// What stable ids name files from.
  root: PathBuf,
  /// What `file!()` is relative to.
  workspace: PathBuf,
  /// The `[test]` table of the project.
  config: Value,
  section: BrowserSectionConfig,
  config_dir: Option<PathBuf>,
  base_url: Option<String>,
  secrets: Vec<(String, String)>,
  connect: Option<Connect>,
  what: What,
}

#[derive(Serialize, Deserialize)]
enum What {
  List,
  Run {
    ids: Vec<String>,
    workers: u32,
    repeat_each: u32,
    /// Whether somebody looks at the traces while they are written.
    follows_traces: bool,
    /// Whether tests stop before each call.
    pauses: bool,
    debug: Option<DebugMode>,
  },
}

/// The connections that a flag asks for.
#[derive(Serialize, Deserialize)]
enum Connect {
  Url(String),
  Auto {
    channel: String,
    user_data_dir: Option<String>,
  },
}

#[derive(Serialize, Deserialize)]
enum Said {
  Tests(Vec<Suite>),
  /// Where a test stands that goes on when it is told to.
  Paused(Value),
  Failed(String),
  Done,
}

#[derive(Serialize, Deserialize)]
struct Suite {
  name: String,
  file: PathBuf,
  annotations: Vec<TestAnnotation>,
  /// The scopes that its tests are in, from the outside in: the key and the title of each.
  scopes: Vec<(String, String)>,
  tests: Vec<Test>,
}

#[derive(Serialize, Deserialize)]
struct Test {
  suite: Option<String>,
  name: String,
  line: Option<usize>,
  column: Option<usize>,
  annotations: Vec<TestAnnotation>,
  fails: bool,
  timeout: Option<std::time::Duration>,
}

/// Where a test's `file` is: that of a feature is relative to where the binary runs, and
/// `file!()` to the workspace.
fn locate(file: &str, workspace: &Path) -> PathBuf {
  let here = std::path::absolute(file).unwrap_or_else(|_| PathBuf::from(file));
  if here.is_file() { here } else { workspace.join(file) }
}

/// Have the ids of `plan` name its files from `root`, as those of the run do.
fn anchor(plan: &mut TestPlan, root: &Path, workspace: &Path) {
  let tests = || plan.suites.iter().flat_map(|suite| &suite.tests);
  let named: Vec<String> = tests().map(|test| test.id.file.clone()).collect();
  for test in plan.suites.iter_mut().flat_map(|suite| &mut suite.tests) {
    test.id.file = locate(&test.id.file, workspace).to_string_lossy().into_owned();
  }
  plan.anchor(root);
  let tests = plan.suites.iter_mut().flat_map(|suite| &mut suite.tests);
  for (test, file) in tests.zip(named) {
    test.id.file = file;
  }
}

fn to_wire(plan: &TestPlan, workspace: &Path) -> Vec<Suite> {
  let suite = |suite: &TestSuite| Suite {
    name: suite.name.clone(),
    file: locate(&suite.file, workspace),
    annotations: suite.annotations.clone(),
    scopes: SuiteScope::inwards(&suite.scope)
      .iter()
      .map(|scope| (scope.key.clone(), scope.label.clone()))
      .collect(),
    tests: suite.tests.iter().map(test_to_wire).collect(),
  };
  plan.suites.iter().map(suite).collect()
}

fn test_to_wire(test: &TestCase) -> Test {
  Test {
    suite: test.id.suite.clone(),
    name: test.id.name.clone(),
    line: test.id.line,
    column: test.id.column,
    annotations: test.annotations.clone(),
    fails: test.expected_status == ExpectedStatus::Fail,
    timeout: test.timeout,
  }
}

/// The plan of `suites`, with files named from `cwd` where they are below it.
fn from_wire(suites: Vec<Suite>, binary: &str, cwd: &Path, root: &Path) -> TestPlan {
  let mut plan = TestPlan::default();
  for suite in suites {
    let file = suite.file.strip_prefix(cwd).unwrap_or(&suite.file);
    let file = file.to_string_lossy().into_owned();
    let mut scope: Option<Arc<SuiteScope>> = None;
    for (key, label) in suite.scopes {
      scope = Some(Arc::new(SuiteScope {
        key: format!("{binary}\u{1e}{file}\u{1e}{key}"),
        label,
        parent: scope,
        ..SuiteScope::default()
      }));
    }
    let tests: Vec<TestCase> = suite
      .tests
      .into_iter()
      .map(|test| test_from_wire(test, &file))
      .collect();
    plan.total_tests += tests.len();
    plan.suites.push(TestSuite {
      name: suite.name,
      file,
      tests,
      annotations: suite.annotations,
      scope: scope.unwrap_or_default(),
      remote: None,
    });
  }
  plan.anchor(root);
  plan
}

fn test_from_wire(test: Test, file: &str) -> TestCase {
  let id = TestId {
    repeat_each_index: 0,
    file: file.to_owned(),
    suite: test.suite,
    name: test.name,
    line: test.line,
    column: test.column,
    root_path: None,
  };
  // The binary has its body.
  let mut case = TestCase::new(id, |_| Box::pin(std::future::ready(Ok(()))));
  case.annotations = test.annotations;
  case.timeout = test.timeout;
  if test.fails {
    case.expected_status = ExpectedStatus::Fail;
  }
  case
}

// ── The run's side ──

/// A harness binary that Cargo has built.
#[derive(Debug, Clone)]
pub struct Binary {
  pub name: String,
  pub path: PathBuf,
  /// The directory of its package, where Cargo runs it.
  pub package: PathBuf,
  /// What `file!()` is relative to in it.
  pub workspace: PathBuf,
  /// What Cargo has in the environment of the tests that it runs, and what the config adds.
  pub env: Vec<(String, String)>,
  pub debug: Option<DebugMode>,
}

/// A binary that has connected.
struct Link {
  child: tokio::process::Child,
  lines: Lines<BufReader<ReadHalf<Stream>>>,
  orders: WriteHalf<Stream>,
  _socket: tempfile::TempDir,
}

impl Binary {
  /// The tests that it has, for the plan of a run with `config` whose files are named from `cwd`.
  /// `None` for a binary that is no harness of ours.
  ///
  /// # Errors
  ///
  /// Answers what the binary says is wrong with its tests.
  pub async fn tests(self, config: &TestConfig, cwd: &Path) -> Result<Option<TestPlan>, String> {
    let root = crate::identity::root(&config.run);
    let root = std::path::absolute(&root).unwrap_or(root);
    let call = self.call(config, &root, What::List)?;
    // One with the harness of Rust itself does not connect, and lists its tests on stdout.
    let Some(mut link) = self.start(&call, Stdio::null()).await? else {
      return Ok(None);
    };
    let mut found = None;
    while let Some(line) = link.lines.next_line().await.map_err(|error| error.to_string())? {
      let Some(word) = line.strip_prefix(WORD) else { continue };
      match serde_json::from_str(word).map_err(|error| error.to_string())? {
        Said::Tests(suites) => found = Some(suites),
        Said::Failed(error) => return Err(error),
        Said::Done => break,
        Said::Paused(_) => {},
      }
    }
    let _ = link.child.wait().await;
    let suites = found.ok_or_else(|| format!("the test binary `{}` ended before it said what is in it", self.name))?;
    let of_binary = from_wire(suites, &self.name, cwd, &root);
    let remote: Arc<dyn RemoteTests> = Arc::new(Harness { binary: self, root });
    let mut plan = TestPlan::default();
    plan.add_remote(of_binary, &remote);
    Ok(Some(plan))
  }

  fn call(&self, config: &TestConfig, root: &Path, what: What) -> Result<Call, String> {
    use ferridriver::state::ConnectMode;

    let mut own = config.clone();
    own.run.projects.clear();
    own.run.shard = None;
    own.run.output_dir = std::path::absolute(&own.run.output_dir).unwrap_or(own.run.output_dir);
    own.web_server.clear();
    // What the run has settled is what its tests are recorded by.
    let used = &mut own.browser.use_options;
    used.trace.get_or_insert_with(TraceOption::default).mode = config.trace;
    used.video.get_or_insert_with(VideoOption::default).mode = config.video.mode;
    let connect = match &config.browser.connect {
      None | Some(ConnectMode::Launch) => None,
      Some(ConnectMode::ConnectUrl(url)) => Some(Connect::Url(url.clone())),
      Some(ConnectMode::AutoConnect { channel, user_data_dir }) => Some(Connect::Auto {
        channel: channel.clone(),
        user_data_dir: user_data_dir.clone(),
      }),
      Some(other) => return Err(format!("tests in Rust cannot be connected to {other:?}")),
    };
    Ok(Call {
      root: root.to_path_buf(),
      workspace: self.workspace.clone(),
      config: serde_json::to_value(&own).map_err(|error| error.to_string())?,
      section: config.browser.section.clone(),
      config_dir: config.run.config_dir.clone(),
      base_url: config.base_url.clone().or_else(crate::config::run_base_url),
      secrets: config.run.secrets.clone(),
      connect,
      what,
    })
  }

  /// Start it for `call`. `None` when it ended without connecting.
  async fn start(&self, call: &Call, stdout: Stdio) -> Result<Option<Link>, String> {
    let said = |error: std::io::Error| format!("{}: {error}", self.path.display());
    let socket = tempfile::Builder::new().prefix("ferritest-").tempdir().map_err(said)?;
    let (address, listener) = listen(&socket.path().join("s")).await.map_err(said)?;
    let secret = ferridriver::browser_server::random_secret();
    let mut child = tokio::process::Command::new(&self.path)
      // For one that is no harness of ours: it would run its tests.
      .arg("--list")
      .current_dir(&self.package)
      .envs(crate::config::suite_env())
      .envs(self.env.iter().map(|(name, value)| (name, value)))
      .env(ENV, address)
      .env(SECRET_ENV, &secret)
      .stdin(Stdio::null())
      .stdout(stdout)
      .kill_on_drop(true)
      .spawn()
      .map_err(said)?;
    let stream = tokio::select! {
      accepted = accept(&listener, &secret) => accepted.map_err(said)?,
      ended = child.wait() => {
        ended.map_err(said)?;
        return Ok(None);
      },
    };
    let (read, mut orders) = tokio::io::split(stream);
    let mut line = serde_json::to_vec(call).map_err(|error| error.to_string())?;
    line.push(b'\n');
    orders.write_all(&line).await.map_err(said)?;
    Ok(Some(Link {
      child,
      lines: BufReader::new(read).lines(),
      orders,
      _socket: socket,
    }))
  }
}

/// The first connection that says `secret`. The others are hung up on.
async fn accept(listener: &Listener, secret: &str) -> std::io::Result<Stream> {
  let mut callers = tokio::task::JoinSet::new();
  loop {
    tokio::select! {
      accepted = listener.accept() => {
        let (mut stream, _) = accepted?;
        let expected = secret.to_owned();
        callers.spawn(async move {
          let mut said = vec![0; expected.len()];
          let is_known = stream.read_exact(&mut said).await.is_ok() && said == expected.as_bytes();
          is_known.then_some(stream)
        });
      },
      Some(caller) = callers.join_next() => if let Ok(Some(stream)) = caller {
        return Ok(stream);
      },
    }
  }
}

#[cfg(unix)]
async fn listen(at: &Path) -> std::io::Result<(PathBuf, Listener)> {
  Ok((at.to_path_buf(), std::future::ready(Listener::bind(at)).await?))
}

// Windows has no Unix sockets in std, so the binary connects to loopback.
#[cfg(windows)]
async fn listen(_at: &Path) -> std::io::Result<(PathBuf, Listener)> {
  let listener = Listener::bind("127.0.0.1:0").await?;
  Ok((PathBuf::from(listener.local_addr()?.to_string()), listener))
}

/// Runs the tests of a binary.
struct Harness {
  binary: Binary,
  root: PathBuf,
}

impl Link {
  async fn order(&mut self, order: Order) {
    let Ok(mut line) = serde_json::to_vec(&order) else {
      return;
    };
    line.push(b'\n');
    // One that is gone ends its lines too, which is where that is looked at.
    let _ = self.orders.write_all(&line).await;
  }
}

#[async_trait::async_trait]
impl RemoteTests for Harness {
  async fn run(&self, run: RemoteRun) -> Result<(), String> {
    let config = crate::browser_host::settings(&run.config).ok_or("this run has no browsers")?;
    let (orders, mut ordered) = mpsc::unbounded_channel();
    let hook = crate::debug::debug_hook();
    let paused = hook.as_ref().and_then(|hook| hook.relay(orders));
    let what = What::Run {
      ids: run.ids(),
      workers: run.workers,
      repeat_each: run.repeat_each,
      follows_traces: config.command_line.follows_traces,
      pauses: paused.is_some(),
      debug: self.binary.debug,
    };
    let call = self.binary.call(&config, &self.root, what)?;
    let gone = || format!("the test binary `{}` ended before its tests did", self.binary.name);
    let mut link = self.binary.start(&call, Stdio::inherit()).await?.ok_or_else(gone)?;
    let known = Known::new(&run);
    let (mut is_stopping, mut is_interrupted) = (false, false);
    loop {
      tokio::select! {
        said = link.lines.next_line() => {
          let said = said.map_err(|error| error.to_string())?.ok_or_else(gone)?;
          if let Some(event) = said.strip_prefix(EVENT) {
            known.tell(decode_line(event)?, &run.events);
            continue;
          }
          match serde_json::from_str(said.strip_prefix(WORD).unwrap_or(&said)).map_err(|error| error.to_string())? {
            Said::Done => break,
            Said::Failed(error) => return Err(error),
            Said::Paused(at) => if let Some(paused) = &paused {
              paused(at);
            },
            Said::Tests(_) => {},
          }
        },
        Some(order) = ordered.recv() => link.order(order).await,
        () = run.stop.requested(), if !is_stopping => {
          is_stopping = true;
          link.order(Order::Stop).await;
        },
        () = run.stop.interrupted(), if !is_interrupted => {
          is_interrupted = true;
          link.order(Order::Interrupt).await;
        },
      }
    }
    let _ = link.child.wait().await;
    Ok(())
  }
}

/// The tests of a run by their stable ids, as the run calls them.
struct Known {
  project: String,
  ids: FxHashMap<String, TestId>,
}

impl Known {
  fn new(run: &RemoteRun) -> Self {
    let ids = run.tests.iter();
    Self {
      project: run.project.clone(),
      ids: ids.map(|id| (id.stable_id(&run.project), id.clone())).collect(),
    }
  }

  fn rename(&self, id: &mut TestId) {
    if let Some(known) = self.ids.get(&id.stable_id(&self.project)) {
      id.clone_from(known);
    }
  }

  fn tell(&self, event: Option<ReporterEvent>, events: &RemoteEvents) {
    let Some(mut event) = event else { return };
    match &mut event {
      ReporterEvent::TestStarted { test_id, .. } => self.rename(test_id),
      ReporterEvent::StepStarted(step) => self.rename(&mut Arc::make_mut(step).test_id),
      ReporterEvent::StepFinished(step) => self.rename(&mut Arc::make_mut(step).test_id),
      ReporterEvent::TestOutput(output) => self.rename(&mut Arc::make_mut(output).test_id),
      ReporterEvent::TestFinished { outcome } => self.rename(&mut Arc::make_mut(outcome).test_id),
      _ => {},
    }
    events.tell(event);
  }
}

// ── The binary's side ──

/// The run that this process has tests for.
pub(crate) struct Session {
  call: Box<Call>,
  out: mpsc::UnboundedSender<Vec<u8>>,
  orders: Lines<BufReader<ReadHalf<Stream>>>,
  writer: tokio::task::JoinHandle<()>,
}

fn say(out: &mpsc::UnboundedSender<Vec<u8>>, word: &Said) {
  let mut line = vec![WORD as u8];
  if serde_json::to_writer(&mut line, word).is_ok() {
    line.push(b'\n');
    let _ = out.send(line);
  }
}

impl Session {
  /// Connect to the run that started this process, if one did.
  pub(crate) async fn from_env() -> Option<Result<Self, String>> {
    let address = std::env::var_os(ENV).filter(|address| !address.is_empty())?;
    Some(Self::connect(Path::new(&address)).await)
  }

  async fn connect(address: &Path) -> Result<Self, String> {
    let said = |error: std::io::Error| format!("the run that this has tests for is gone: {error}");
    #[cfg(unix)]
    let stream = Stream::connect(address).await.map_err(said)?;
    #[cfg(windows)]
    let stream = Stream::connect(address.to_string_lossy().as_ref())
      .await
      .map_err(said)?;
    let (read, mut write) = tokio::io::split(stream);
    let secret = std::env::var(SECRET_ENV).unwrap_or_default();
    write.write_all(secret.as_bytes()).await.map_err(said)?;
    let mut orders = BufReader::new(read).lines();
    let call = orders.next_line().await.map_err(said)?.unwrap_or_default();
    let call = serde_json::from_str(&call)
      .map_err(|error| format!("this binary and `ferridriver` are of different versions: {error}"))?;
    let (out, mut queue) = mpsc::unbounded_channel::<Vec<u8>>();
    let writer = tokio::spawn(async move {
      while let Some(line) = queue.recv().await {
        if write.write_all(&line).await.is_err() {
          break;
        }
      }
      let _ = write.shutdown().await;
    });
    Ok(Self {
      call,
      out,
      orders,
      writer,
    })
  }

  pub(crate) fn is_listing(&self) -> bool {
    matches!(self.call.what, What::List)
  }

  pub(crate) fn debug(&self) -> Option<DebugMode> {
    match self.call.what {
      What::Run { debug, .. } => debug,
      What::List => None,
    }
  }

  /// The config of the run.
  pub(crate) fn config(&self) -> Result<TestConfig, String> {
    use ferridriver::state::ConnectMode;

    let call = &self.call;
    let mut config = TestConfig::deserialize(&call.config).map_err(|error| error.to_string())?;
    config.browser.section = call.section.clone();
    config.browser.connect = call.connect.as_ref().map(|connect| match connect {
      Connect::Url(url) => ConnectMode::ConnectUrl(url.clone()),
      Connect::Auto { channel, user_data_dir } => ConnectMode::AutoConnect {
        channel: channel.clone(),
        user_data_dir: user_data_dir.clone(),
      },
    });
    config.run.config_dir.clone_from(&call.config_dir);
    config.run.secrets.clone_from(&call.secrets);
    // The run reports, and stops what is too much.
    config.run.reporter = vec![crate::config::ReporterConfig::named("null")];
    config.run.max_failures = 0;
    config.run.global_timeout = 0;
    config.run.forbid_only = false;
    if let What::Run { follows_traces, .. } = call.what {
      config.command_line.follows_traces = follows_traces;
    }
    config.apply_use_options();
    if call.base_url.is_some() {
      config.base_url.clone_from(&call.base_url);
    }
    if let What::Run { workers, .. } = &call.what {
      config.run.workers = Some(*workers);
    }
    Ok(config)
  }

  /// Say that there are no tests, and why.
  pub(crate) async fn fail(self, message: String) -> i32 {
    say(&self.out, &Said::Failed(message));
    self.finish(exit::FAILED).await
  }

  async fn finish(self, code: i32) -> i32 {
    drop(self.out);
    let _ = self.writer.await;
    code
  }

  /// Do what is wanted with the tests of `plan`.
  pub(crate) async fn serve(self, mut run: Box<HarnessRun>, hooks: TestHooks, mut plan: TestPlan) -> i32 {
    anchor(&mut plan, &self.call.root, &self.call.workspace);
    let Self {
      call,
      out,
      mut orders,
      writer,
    } = self;
    let What::Run {
      ids,
      repeat_each,
      pauses,
      ..
    } = call.what
    else {
      say(&out, &Said::Tests(to_wire(&plan, &call.workspace)));
      say(&out, &Said::Done);
      drop(out);
      let _ = writer.await;
      return exit::PASSED;
    };
    run.overrides.run.test_ids = ids;
    run.overrides.run.repeat_each = Some(repeat_each);
    let pauses = pauses.then(|| crate::pauses::hold_each_call(paused_to(&out)));
    let output_dir = run.config.run.output_dir.join("stream-attachments");
    let mut runner = run.into_runner(hooks);
    runner.add_reporter(Box::new(ToRun {
      encoder: LineEncoder::new(output_dir),
      out: out.clone(),
    }));
    let stop = runner.stop_handle();
    let obeying = tokio::spawn(async move {
      while let Ok(Some(line)) = orders.next_line().await {
        match serde_json::from_str(&line) {
          Ok(Order::Stop) => stop.request(),
          Ok(Order::Interrupt) => stop.interrupt(),
          Ok(order) => {
            if let Some(pauses) = &pauses {
              pauses(order);
            }
          },
          Err(error) => eprintln!("an order that this binary does not know: {error}"),
        }
      }
      // Nobody is there to tell of what the tests do.
      stop.interrupt();
    });
    let code = Box::pin(runner.run(plan)).await;
    obeying.abort();
    drop(runner);
    say(
      &out,
      &match code {
        exit::USAGE => Said::Failed("its tests could not be run, for the reason that it gave above".to_owned()),
        _ => Said::Done,
      },
    );
    drop(out);
    let _ = writer.await;
    code
  }
}

fn paused_to(out: &mpsc::UnboundedSender<Vec<u8>>) -> impl Fn(Value) + Send + Sync + 'static {
  let out = out.clone();
  move |at| say(&out, &Said::Paused(at))
}

/// Passes on every event.
struct ToRun {
  encoder: LineEncoder,
  out: mpsc::UnboundedSender<Vec<u8>>,
}

#[async_trait::async_trait]
impl Reporter for ToRun {
  async fn on_event(&mut self, event: &ReporterEvent) {
    let mut line = vec![EVENT as u8];
    self.encoder.encode(event, &mut line);
    let _ = self.out.send(line);
  }

  fn prints_to_stdio(&self) -> bool {
    true
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[tokio::test]
  async fn a_caller_without_the_secret_is_not_taken_for_the_binary() {
    let dir = tempfile::tempdir().unwrap();
    let (address, listener) = listen(&dir.path().join("s")).await.unwrap();
    let connect = async || {
      #[cfg(unix)]
      return Stream::connect(&address).await.unwrap();
      #[cfg(windows)]
      return Stream::connect(address.to_string_lossy().as_ref()).await.unwrap();
    };
    let caller = async {
      let _silent = connect().await;
      let mut page = connect().await;
      page.write_all(b"POST / HTTP/1.1\r\nHost: 127.0.0.1\r\n").await.unwrap();
      let mut binary = connect().await;
      binary.write_all(b"the secrethello").await.unwrap();
      std::future::pending::<()>().await;
    };
    let mut heard = [0; 5];
    tokio::select! {
      taken = accept(&listener, "the secret") => {
        taken.unwrap().read_exact(&mut heard).await.unwrap();
      },
      () = caller => {},
    }
    assert_eq!(&heard, b"hello");
  }
}
