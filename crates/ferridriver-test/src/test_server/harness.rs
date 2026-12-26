//! UI mode for the tests of one binary, which `ferridriver rust-test --ui` has started.
//!
//! The binary finds in its environment where to connect. It says who it is, answers calls as any
//! test server does, a JSON message a line, and exits when the other side closes the connection.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::sync::mpsc;

use super::{TestServer, driver};
use crate::app::HarnessRun;
use crate::exit;
use crate::model::TestHooks;
use crate::runner::WatchPlanFactory;

/// Holds a [`HarnessUi`] as JSON.
const ENV: &str = "FERRITEST_UI";

#[cfg(unix)]
pub type Stream = tokio::net::UnixStream;
#[cfg(windows)]
pub type Stream = tokio::net::TcpStream;

/// What a binary is told of the UI that it runs for.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessUi {
  /// The path of a Unix socket, or on Windows an address.
  pub socket: PathBuf,
  /// What the files of tests are named from: `file!()` is relative to the workspace, and the
  /// binary runs in its package.
  pub root: PathBuf,
  /// Where all binaries put what their tests leave behind.
  pub output_dir: PathBuf,
}

impl HarnessUi {
  /// The UI that started this process, if one did.
  #[must_use]
  pub fn from_env() -> Option<Self> {
    serde_json::from_str(&std::env::var(ENV).ok()?).ok()
  }

  /// Have `command`, and what it starts, find it.
  ///
  /// # Errors
  ///
  /// Errors if a path of it is not text.
  pub fn export(&self, command: &mut std::process::Command) -> serde_json::Result<()> {
    command.env(ENV, serde_json::to_string(self)?);
    Ok(())
  }

  /// Answer the calls that come for the tests that `plans` finds, until there are no more.
  pub async fn serve(self, mut run: Box<HarnessRun>, hooks: TestHooks, plans: WatchPlanFactory) -> i32 {
    run.config.run.output_dir.clone_from(&self.output_dir);
    let stream = match connect(&self.socket).await {
      Ok(stream) => stream,
      Err(error) => {
        eprintln!("the UI that this ran for is gone ({}): {error}", self.socket.display());
        return exit::INFRASTRUCTURE;
      },
    };
    let (server, reception) = TestServer::new();
    let (read, mut write) = tokio::io::split(stream);
    let (out, mut queue) = reception.events.subscribe();
    let _ = out.send(hello().to_string());
    let writer = tokio::spawn(async move {
      while let Some(mut line) = queue.recv().await {
        line.push('\n');
        if write.write_all(line.as_bytes()).await.is_err() {
          break;
        }
      }
    });
    let reader = tokio::spawn(async move {
      let mut lines = BufReader::new(read).lines();
      while let Ok(Some(line)) = lines.next_line().await {
        if !reception.hear(&line, &out) {
          break;
        }
      }
    });

    let runner = run.into_runner(hooks);
    // Its traces are looked at while it writes them.
    runner.host().follow_traces(true);
    // Its sources change without it: another binary is built from them.
    let (_, changes) = mpsc::unbounded_channel();
    Box::pin(driver::serve(
      runner,
      plans,
      self.root,
      server,
      changes,
      std::future::pending(),
    ))
    .await;
    reader.abort();
    writer.abort();
    exit::PASSED
  }
}

async fn connect(to: &Path) -> std::io::Result<Stream> {
  #[cfg(unix)]
  return Stream::connect(to).await;
  #[cfg(windows)]
  return Stream::connect(to.to_string_lossy().as_ref()).await;
}

fn hello() -> Value {
  let path = std::env::current_exe().unwrap_or_default();
  let stem = path.file_stem().unwrap_or_default().to_string_lossy();
  json!({ "method": "hello", "params": { "binary": target_of(&stem) } })
}

/// The target that Cargo built the binary `stem` from: it names them `<target>-<hash>`, and the
/// hash changes with the code.
fn target_of(stem: &str) -> &str {
  match stem.rsplit_once('-') {
    Some((target, hash)) if hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) => target,
    _ => stem,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_binary_goes_by_its_target() {
    assert_eq!(target_of("e2e-0123456789abcdef"), "e2e");
    assert_eq!(target_of("my-tests"), "my-tests");
    assert_eq!(target_of("my-tests-0123456789abcdef"), "my-tests");
  }
}
