//! `ferridriver rust-test --ui`: UI mode for `#[ferritest]` and BDD harnesses.
//!
//! It is the app and the protocol that `test --ui` and `bdd --ui` have. Only the tests are
//! elsewhere: in binaries that have to be built again when their sources change. So a call of the
//! app that needs tests starts `cargo test`, whose harnesses connect back and answer the same
//! call, each for its own tests ([`ferridriver_test::test_server::harness`]). What they tell of a
//! run goes on to the app as it is; their lists are put together here.
//!
//! A run names the targets that hold the chosen tests. A bare `cargo test` would run every
//! unrelated test and doctest of the workspace per click.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use ferridriver_config::FerridriverConfig;
use ferridriver_test::test_server::driver::housekeeping;
use ferridriver_test::test_server::harness::{HarnessUi, Stream};
use ferridriver_test::test_server::web::{self, UiSession};
use ferridriver_test::test_server::{Events, Request, TestServer, tele};
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, Lines, ReadHalf, WriteHalf};
use tokio::sync::mpsc;

use crate::cli;

#[cfg(unix)]
type Listener = tokio::net::UnixListener;
#[cfg(windows)]
type Listener = tokio::net::TcpListener;

/// How long a run that is to stop has to do so by itself.
const GRACE: Duration = Duration::from_secs(5);

/// Kill cargo, the harness binaries and their browsers: the process group
/// `pid` leads on Unix, its process tree on Windows.
pub(crate) fn kill_process_group(pid: Option<u32>) {
  if let Some(pid) = pid {
    ferridriver::backend::process::kill_process_group(pid);
  }
}

/// A harness binary that waits for its call.
struct Harness {
  /// The Cargo target that it is.
  target: String,
  lines: Lines<BufReader<ReadHalf<Stream>>>,
  write: WriteHalf<Stream>,
}

impl Harness {
  async fn meet(stream: Stream) -> Option<Self> {
    let (read, write) = tokio::io::split(stream);
    let mut lines = BufReader::new(read).lines();
    let hello: Value = serde_json::from_str(&lines.next_line().await.ok()??).ok()?;
    Some(Self {
      target: hello["params"]["binary"].as_str()?.to_string(),
      lines,
      write,
    })
  }

  async fn send(&mut self, id: u32, method: &str, params: &Value) {
    let line = json!({ "id": id, "method": method, "params": params });
    // One that is gone ends its lines too, which is where that is looked at.
    let _ = self.write.write_all(format!("{line}\n").as_bytes()).await;
  }

  /// `None` once it is gone.
  async fn next(&mut self) -> Option<Value> {
    let line = self.lines.next_line().await.ok()??;
    Some(serde_json::from_str(&line).unwrap_or_default())
  }
}

/// The next message of the harness that is on, if one is.
async fn next_of(harness: &mut Option<Harness>) -> Option<Value> {
  match harness {
    Some(harness) => harness.next().await,
    None => std::future::pending().await,
  }
}

async fn until(deadline: Option<Instant>) {
  match deadline {
    Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
    None => std::future::pending().await,
  }
}

/// What came of one `cargo test`.
#[derive(Default)]
struct Outcome {
  /// The answer of each harness.
  answers: Vec<(String, Value)>,
  errors: Vec<String>,
  is_stopped: bool,
}

/// The tests that the harnesses have.
#[derive(Default)]
struct Known {
  /// The projects that the harnesses say the config has.
  configured: Vec<Value>,
  /// `onProject` events, one for each project, with the files of all harnesses.
  projects: Vec<Value>,
  targets: FxHashMap<String, BTreeSet<String>>,
}

impl Known {
  fn of(answers: &[(String, Value)]) -> Self {
    let mut known = Self::default();
    let mut by_name: BTreeMap<String, usize> = BTreeMap::new();
    for (target, answer) in answers {
      for event in reports(answer, "onConfigure") {
        let projects = event["params"]["config"]["projects"].as_array().into_iter().flatten();
        for project in projects {
          if !known.configured.iter().any(|other| other["name"] == project["name"]) {
            known.configured.push(project.clone());
          }
        }
      }
      for event in reports(answer, "onProject") {
        let project = &event["params"]["project"];
        let suites = project["suites"].as_array().cloned().unwrap_or_default();
        for suite in &suites {
          known.index(suite, target);
        }
        let name = project["name"].as_str().unwrap_or_default().to_string();
        let Some(&at) = by_name.get(&name) else {
          by_name.insert(name, known.projects.len());
          known.projects.push(event.clone());
          continue;
        };
        if let Some(files) = known.projects[at]["params"]["project"]["suites"].as_array_mut() {
          files.extend(suites);
        }
      }
    }
    known
  }

  fn index(&mut self, suite: &Value, target: &str) {
    for entry in suite["entries"].as_array().into_iter().flatten() {
      match entry["testId"].as_str() {
        Some(id) => {
          self
            .targets
            .entry(id.to_string())
            .or_default()
            .insert(target.to_string());
        },
        None => self.index(entry, target),
      }
    }
  }

  /// The targets that hold the tests `ids`, or all if none are named.
  fn targets_of(&self, ids: &[String]) -> BTreeSet<String> {
    if ids.is_empty() {
      return self.targets.values().flatten().cloned().collect();
    }
    let known = ids.iter().filter_map(|id| self.targets.get(id));
    known.flatten().cloned().collect()
  }
}

fn reports<'a>(answer: &'a Value, method: &'a str) -> impl Iterator<Item = &'a Value> {
  let events = answer["report"].as_array().into_iter().flatten();
  events.filter(move |event| event["method"] == method)
}

/// What `cargo` said was wrong: from its first error on.
fn errors_in(said: &str) -> String {
  let plain = console::strip_ansi_codes(said);
  let is_error = |line: &str| line.starts_with("error");
  let from = plain.lines().position(is_error).unwrap_or(0);
  let lines: Vec<&str> = plain.lines().skip(from).collect();
  if lines.is_empty() {
    return "cargo test failed".to_string();
  }
  lines.join("\n")
}

struct Cargo {
  args: cli::RustTestArgs,
  ui: HarnessUi,
  /// The harnesses that have connected.
  harnesses: mpsc::UnboundedReceiver<Harness>,
  config: ferridriver_test::config::RunConfig,
  known: Known,
  runs: u64,
}

impl Cargo {
  /// `cargo test` that lists the tests of `targets`, or runs them.
  fn command(&self, targets: Option<&BTreeSet<String>>) -> anyhow::Result<std::process::Command> {
    // Never nextest: it starts a process per test, and a harness answers for all of its tests.
    let mut command = if let Some(targets) = targets {
      let mut command = super::build_base_test_command(&self.args, cli::TestRunner::Cargo, false);
      for target in targets {
        command.arg("--test").arg(target);
      }
      command.arg("--no-fail-fast");
      command
    } else {
      let mut command = super::base_test_command(&self.args, cli::TestRunner::Cargo);
      if self.args.tests.is_empty() {
        command.arg("--tests");
      }
      // For the binaries that are no harness of ours: they would run their tests.
      command.arg("--").arg("--list");
      command
    };
    self.ui.export(&mut command)?;
    command
      .env("CARGO_TERM_COLOR", "always")
      .stdin(Stdio::null())
      .stderr(Stdio::piped());
    // Its own process group, so that Stop reaches the harnesses and their browsers and not us.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    Ok(command)
  }

  /// Have `cargo` start the harnesses, make the call `method` to each, and pass on what they say.
  async fn call(
    &mut self,
    targets: Option<&BTreeSet<String>>,
    (method, params): (&str, &Value),
    server: &mut TestServer,
    deferred: &mut VecDeque<Request>,
  ) -> anyhow::Result<Outcome> {
    let mut child = tokio::process::Command::from(self.command(targets)?)
      .kill_on_drop(true)
      .spawn()?;
    let pid = child.id();
    let stderr = child.stderr.take().map(|stderr| BufReader::new(stderr).lines());
    let (tell, mut said) = mpsc::unbounded_channel();
    if let Some(mut lines) = stderr {
      tokio::spawn(async move {
        while let Ok(Some(line)) = lines.next_line().await {
          let _ = tell.send(line);
        }
      });
    }

    let mut outcome = Outcome::default();
    let mut output = String::new();
    let mut harness: Option<Harness> = None;
    let mut deadline = None;
    let status = loop {
      tokio::select! {
        status = child.wait() => break status?,
        () = until(deadline) => {
          deadline = None;
          kill_process_group(pid);
        },
        Some(line) = said.recv() => tell_line(&line, &mut output, &server.events),
        Some(mut met) = self.harnesses.recv(), if harness.is_none() => {
          met.send(1, method, params).await;
          harness = Some(met);
        },
        message = next_of(&mut harness) => match message {
          Some(message) if message["id"] == 1 => {
            // It exits once nobody is connected to it.
            let Some(done) = harness.take() else { continue };
            if let Some(error) = message["error"].as_str() {
              outcome.errors.push(error.to_string());
            }
            outcome.answers.push((done.target, message["result"].clone()));
            if outcome.is_stopped {
              kill_process_group(pid);
            }
          },
          Some(message) => pass_on(&message, &server.events),
          None => {
            if let Some(gone) = harness.take().filter(|_| !outcome.is_stopped) {
              outcome.errors.push(format!("the test binary `{}` ended before its tests did", gone.target));
            }
          },
        },
        Some(request) = server.requests.recv() => match request.method.as_str() {
          "stopTests" => {
            // Asked a second time, it is not to take its time.
            match harness.as_mut().filter(|_| !outcome.is_stopped) {
              Some(harness) => {
                harness.send(2, "stopTests", &json!({})).await;
                deadline = Some(Instant::now() + GRACE);
              },
              None => kill_process_group(pid),
            }
            outcome.is_stopped = true;
            request.respond(json!({}));
          },
          "stepTest" | "resumeTest" => {
            if let Some(harness) = &mut harness {
              harness.send(2, &request.method, &json!({})).await;
            }
            request.respond(json!({}));
          },
          "ping" | "resizeTerminal" => request.respond(json!({})),
          _ => deferred.push_back(request),
        },
      }
    };
    while let Ok(Some(line)) = tokio::time::timeout(Duration::from_millis(100), said.recv()).await {
      tell_line(&line, &mut output, &server.events);
    }
    if !status.success() && !outcome.is_stopped && outcome.errors.is_empty() {
      outcome.errors.push(errors_in(&output));
    }
    Ok(outcome)
  }

  fn configure(&self) -> Value {
    let mut event = tele::configure(&self.config, &self.ui.root, &[]);
    event["params"]["config"]["projects"] = json!(self.known.configured);
    event
  }

  async fn list(&mut self, server: &mut TestServer, deferred: &mut VecDeque<Request>) -> Value {
    let called = self.call(None, ("listTests", &json!({})), server, deferred).await;
    let mut errors = match called {
      Ok(outcome) => {
        // What does not build has no list: the last one stands.
        if !outcome.answers.is_empty() {
          self.known = Known::of(&outcome.answers);
        }
        let of_answers = outcome
          .answers
          .iter()
          .flat_map(|(_, answer)| reports(answer, "onError"));
        let mut errors: Vec<Value> = of_answers.cloned().collect();
        errors.extend(outcome.errors.iter().map(|error| tele::error(error)));
        errors
      },
      Err(error) => vec![tele::error(&error.to_string())],
    };
    let status = if errors.is_empty() { "passed" } else { "failed" };
    if errors.is_empty() {
      let ids: FxHashSet<String> = self.known.targets.keys().cloned().collect();
      server.events.keep_results_of(&ids);
    }
    let mut report = vec![self.configure()];
    report.extend(self.known.projects.iter().cloned());
    report.push(tele::begin());
    report.append(&mut errors);
    report.push(tele::end(status, tele::wall_ms(), Duration::ZERO));
    json!({ "report": report, "status": status })
  }

  async fn run(&mut self, request: &Request, server: &mut TestServer, deferred: &mut VecDeque<Request>) -> Value {
    if self.known.targets.is_empty() {
      self.list(server, deferred).await;
    }
    let targets = self.known.targets_of(&request.string_list("testIds"));
    if targets.is_empty() {
      return json!({ "status": "passed" });
    }
    // Each harness is a process that counts from one.
    self.runs += 1;
    let mut params = request.params.clone();
    params["run"] = json!(self.runs);
    let (started, start_wall) = (Instant::now(), tele::wall_ms());
    server.events.report(self.configure());
    server.events.report(tele::begin());
    let called = self.call(Some(&targets), ("runTests", &params), server, deferred).await;
    let (errors, has_passed) = match called {
      Ok(outcome) => {
        let is_passed = |(_, answer): &(String, Value)| answer["status"] == "passed";
        let has_passed = !outcome.is_stopped && outcome.answers.iter().all(is_passed);
        (outcome.errors, has_passed)
      },
      Err(error) => (vec![error.to_string()], false),
    };
    for error in &errors {
      server.events.report(tele::error(error));
    }
    let status = if errors.is_empty() && has_passed {
      "passed"
    } else {
      "failed"
    };
    server.events.report(tele::end(status, start_wall, started.elapsed()));
    json!({ "status": status })
  }

  async fn handle(&mut self, request: Request, server: &mut TestServer, deferred: &mut VecDeque<Request>) {
    let places: [&Path; 2] = [&self.ui.root, &self.ui.output_dir];
    let Some(request) = housekeeping(request, &server.events, &places).await else {
      return;
    };
    match request.method.as_str() {
      "listTests" | "listFiles" => {
        let listed = self.list(server, deferred).await;
        request.respond(listed);
      },
      "runTests" => {
        let result = self.run(&request, server, deferred).await;
        request.respond(result);
      },
      "runGlobalSetup" => {
        request.respond(json!({ "report": [self.configure()], "env": [], "status": "passed" }));
      },
      // Any source may matter to any test, so there is nothing to leave out.
      "watch" => request.respond(json!({})),
      other => {
        let message = format!("unknown method {other}");
        request.fail(message);
      },
    }
  }
}

fn tell_line(line: &str, output: &mut String, events: &Events) {
  crate::ui::stderrln!("{line}");
  output.push_str(line);
  output.push('\n');
  events.send("stdio", json!({ "type": "stderr", "text": format!("{line}\n") }));
}

/// Tell the app what a harness said of its run. Where a run begins and ends is for all of them.
fn pass_on(message: &Value, events: &Events) {
  let Some(method) = message["method"].as_str() else {
    return;
  };
  let params = message["params"].clone();
  if method != "report" {
    return events.send(method, params);
  }
  if !matches!(params["method"].as_str(), Some("onConfigure" | "onBegin" | "onEnd")) {
    events.report(params);
  }
}

/// The directory that `file!()` is relative to in the tests: that of the workspace.
fn workspace_root() -> anyhow::Result<PathBuf> {
  let found = std::process::Command::new("cargo")
    .args(["locate-project", "--workspace", "--message-format", "plain"])
    .stderr(Stdio::inherit())
    .output()?;
  let manifest = PathBuf::from(String::from_utf8(found.stdout)?.trim());
  let root = manifest.parent().filter(|_| found.status.success());
  Ok(
    root
      .ok_or_else(|| anyhow::anyhow!("no Cargo workspace here"))?
      .to_path_buf(),
  )
}

#[cfg(unix)]
fn listen(at: &Path) -> anyhow::Result<(PathBuf, Listener)> {
  Ok((at.to_path_buf(), Listener::bind(at)?))
}

// Windows has no Unix sockets in std; the harnesses connect to loopback.
#[cfg(windows)]
fn listen(_at: &Path) -> anyhow::Result<(PathBuf, Listener)> {
  let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
  listener.set_nonblocking(true)?;
  let address = PathBuf::from(listener.local_addr()?.to_string());
  Ok((address, Listener::from_std(listener)?))
}

pub(crate) async fn run(config: FerridriverConfig, args: cli::RustTestArgs) -> anyhow::Result<()> {
  if matches!(args.runner, Some(cli::TestRunner::Nextest)) {
    anyhow::bail!(
      "--ui follows one process per harness binary, and nextest starts one per test. \
       Drop --runner nextest."
    );
  }
  let overrides = super::cli_overrides(&args, cli::TestRunner::Cargo);
  let test_config = ferridriver_test::config::resolve_config_from(*config.test, &overrides)
    .map_err(|e| anyhow::anyhow!("config error: {e}"))?;
  // A run that is killed leaves its trace spools behind; reclaim those of dead processes.
  ferridriver::trace::sweep_stale_spools();
  let root = workspace_root()?;
  let output_dir = std::path::absolute(&test_config.run.output_dir)?;
  std::fs::create_dir_all(&output_dir)?;

  let UiSession { mut server, closed } = web::open(&root, &output_dir, args.ui_port)
    .await
    .map_err(|e| anyhow::anyhow!("start UI mode: {e}"))?;

  let scratch = tempfile::Builder::new().prefix("ferridriver-ui-").tempdir()?;
  let (socket, listener) = listen(&scratch.path().join("sock"))?;
  let (tell, harnesses) = mpsc::unbounded_channel();
  tokio::spawn(async move {
    while let Ok((stream, _)) = listener.accept().await {
      let tell = tell.clone();
      tokio::spawn(async move {
        if let Some(harness) = Harness::meet(stream).await {
          let _ = tell.send(harness);
        }
      });
    }
  });

  let globs: Vec<_> = super::watch_globs(&args).into_iter().map(Into::into).collect();
  let watcher = ferridriver_test::watch::FileWatcher::new(&root, &globs, &test_config.run.test_ignore)
    .map_err(|e| anyhow::anyhow!("start file watcher: {e}"))?;
  let mut changes = watcher.into_paths();

  let mut cargo = Cargo {
    args,
    harnesses,
    config: test_config.run,
    ui: HarnessUi {
      socket,
      root,
      output_dir,
    },
    known: Known::default(),
    runs: 0,
  };

  let mut sigterm = crate::commands::lifetime::Termination::new()?;
  let mut deferred = VecDeque::new();
  let serve = async {
    loop {
      if let Some(request) = deferred.pop_front() {
        cargo.handle(request, &mut server, &mut deferred).await;
        continue;
      }
      tokio::select! {
        request = server.requests.recv() => match request {
          Some(request) => cargo.handle(request, &mut server, &mut deferred).await,
          None => break,
        },
        Some(paths) = changes.recv() => {
          let paths: Vec<String> = paths.iter().map(|path| path.display().to_string()).collect();
          server.events.send("testFilesChanged", json!({ "testFiles": paths }));
        },
      }
    }
  };
  tokio::select! {
    () = serve => {},
    () = closed => {},
    _ = tokio::signal::ctrl_c() => {},
    () = sigterm.recv() => {},
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  fn answer(project: &str, file: &str, id: &str) -> Value {
    let test = json!({ "testId": id, "title": id });
    let suite = json!({ "title": file, "entries": [{ "title": "describe", "entries": [test] }] });
    json!({ "report": [
      { "method": "onConfigure", "params": { "config": { "projects": [{ "name": project }] } } },
      { "method": "onProject", "params": { "project": { "name": project, "suites": [suite] } } },
    ] })
  }

  #[test]
  fn the_lists_of_all_binaries_are_one() {
    let known = Known::of(&[
      ("a".into(), answer("chromium", "tests/a.rs", "one")),
      ("b".into(), answer("chromium", "tests/b.rs", "two")),
      ("b".into(), answer("webkit", "tests/b.rs", "three")),
    ]);
    assert_eq!(known.projects.len(), 2);
    assert_eq!(known.configured.len(), 2);
    let files = &known.projects[0]["params"]["project"]["suites"];
    assert_eq!(files.as_array().map(Vec::len), Some(2));
    assert_eq!(known.targets_of(&["two".into()]), BTreeSet::from(["b".to_string()]));
    assert_eq!(known.targets_of(&[]).len(), 2);
    assert!(known.targets_of(&["gone".into()]).is_empty());
  }

  #[test]
  fn an_error_of_cargo_starts_at_the_error() {
    let said = "   Compiling a v0.1.0\n\u{1b}[1m\u{1b}[91merror[E0425]\u{1b}[0m: cannot find `x`\n --> a.rs:1\n";
    assert_eq!(errors_in(said), "error[E0425]: cannot find `x`\n --> a.rs:1");
  }
}
