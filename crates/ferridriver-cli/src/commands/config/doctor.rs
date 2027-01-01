//! `ferridriver doctor` — will this setup actually work?
//!
//! Every check answers a question someone would otherwise answer by running
//! the thing and reading a stack trace: is there a config, do the extensions
//! load, are the sidecars on PATH, is there a browser, will the instances
//! launch. Split from `config` because that command explains a resolution
//! and this one judges it.

use std::path::Path;

use ferridriver_config::FerridriverConfig;
use ferridriver_config::layer;

use crate::build_info;
use crate::cli;
use crate::ui;

use super::load_options;

/// What binary is answering. First line of every bug report, and the only
/// check that cannot fail — it reports rather than judges.
fn build_check() -> Check {
  let mut parts = vec![format!("{} ({})", build_info::VERSION, build_info::CHANNEL)];
  if !build_info::GIT_SHA.is_empty() {
    parts.push(format!("{}{}", build_info::GIT_SHA, build_info::DIRTY));
  }
  if !build_info::TARGET.is_empty() {
    parts.push(build_info::TARGET.to_string());
  }
  Check {
    name: "build",
    status: Status::Pass,
    detail: parts.join(" "),
  }
}

/// One doctor check outcome.
struct Check {
  name: &'static str,
  status: Status,
  detail: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
  Pass,
  Warn,
  Fail,
}

impl Status {
  /// The status column: a glyph, because the eye finds a shape in a list
  /// faster than it reads a word, and the colour carries the same meaning
  /// again for anyone who has both.
  fn glyph(self) -> String {
    match self {
      Self::Pass => ui::glyph_ok(),
      Self::Warn => ui::glyph_warn(),
      Self::Fail => ui::glyph_fail(),
    }
  }
}

/// `ferridriver doctor`: verify the setup end to end and exit non-zero
/// when something will not work.
pub(crate) async fn run(
  startup: &ferridriver_config::Startup,
  defaults: Vec<(String, serde_json::Value)>,
  args: cli::DoctorArgs,
) -> anyhow::Result<()> {
  let mut checks = vec![build_check()];

  let mut options = load_options(startup);
  options.extension_defaults = defaults;
  let resolved = match layer::resolve(&options) {
    Ok(r) => r,
    Err(e) => {
      // A config that does not parse is the whole answer; nothing
      // downstream is meaningful.
      report(&[Check {
        name: "config",
        status: Status::Fail,
        detail: e.to_string(),
      }])?;
      return Err(crate::error::AlreadyReported(ferridriver_test::exit::FAILED).into());
    },
  };

  checks.push(if resolved.layers.is_empty() {
    Check {
      name: "config",
      status: Status::Warn,
      detail: "no config file found; running on built-in defaults. \
               Add ferridriver.toml, or ~/.config/ferridriver/config.yaml for machine-wide settings."
        .to_string(),
    }
  } else {
    Check {
      name: "config",
      status: Status::Pass,
      // Short paths: a check line is scanned, not read, and the column it
      // lives in is whatever the terminal has left after the status and the
      // name — an absolute path spends all of it on the part everyone shares.
      detail: resolved
        .layers
        .iter()
        .map(|l| format!("{} ({})", ui::rel_path(&l.path), l.kind.label()))
        .collect::<Vec<_>>()
        .join(", "),
    }
  });

  for w in &resolved.warnings {
    checks.push(Check {
      name: "config keys",
      status: Status::Warn,
      detail: format!("{}: {}", w.source, w.message),
    });
  }

  checks.extend(check_extensions(&resolved.config).await);

  // The remaining checks stat the filesystem, walk PATH, and (with
  // `--instances`) run the operator's own commands, which may poll for a
  // browser for seconds. Off the reactor: a `doctor` that blocks it stalls
  // the very extension-loading tasks whose results it is about to report.
  let config = resolved.config;
  let instances = args.instances;
  let (blocking_checks, config) = tokio::task::spawn_blocking(move || {
    let mut out = check_roots(&config);
    out.extend(check_sidecars(&config));
    out.extend(check_browser(&config));
    out.extend(check_abilities(&config));
    if instances {
      out.extend(check_instances(&config));
    }
    (out, config)
  })
  .await
  .map_err(|e| anyhow::anyhow!("doctor checks failed: {e}"))?;
  drop(config);
  checks.extend(blocking_checks);

  let failed = checks.iter().any(|c| c.status == Status::Fail);
  report(&checks)?;
  if failed {
    return Err(crate::error::AlreadyReported(ferridriver_test::exit::FAILED).into());
  }
  Ok(())
}

/// Load every configured extension. Nothing less tells whether it works: a module
/// that is there can still not compile, or ask for more than it is granted.
async fn check_extensions(config: &FerridriverConfig) -> Vec<Check> {
  let check = |status, detail| Check {
    name: "extensions",
    status,
    detail,
  };
  if config.extensions.is_empty() {
    return vec![check(Status::Pass, "none configured".to_owned())];
  }
  let setup = match crate::commands::extensions::setup(config) {
    Ok(setup) => setup,
    Err(error) => return vec![check(Status::Fail, error.to_string())],
  };
  let host = Box::pin(ferridriver_extension::Host::load(&config.named_extensions(), setup)).await;
  let host = std::sync::Arc::new(host);
  let failures = host.failures().iter();
  let mut checks: Vec<Check> = failures
    .map(|(name, problem)| check(Status::Fail, format!("{name}: {problem}")))
    .collect();
  if let Err(problem) = host.for_tests().await {
    checks.push(check(Status::Fail, problem));
  }
  let loaded = host.extensions().iter().map(|extension| extension.name.as_str());
  let loaded: Vec<&str> = loaded.collect();
  if !loaded.is_empty() {
    let detail = format!("{} ({} tool(s))", loaded.join(", "), host.tools().count());
    checks.push(check(Status::Pass, detail));
  }
  checks
}

/// Report whether the sandbox roots exist or could be created.
///
/// Read-only on purpose: a diagnostic that silently creates directories
/// makes the setup look healthier than it is, and leaves `.ferridriver/`
/// trees behind in whatever directory the operator happened to run it
/// from. The nearest existing ancestor's writability answers the same
/// question without touching the disk.
fn check_roots(config: &FerridriverConfig) -> Vec<Check> {
  let mut checks = Vec::new();
  let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
  for (name, path) in [
    ("[scripting] root", config.script_root()),
    ("[artifacts] dir", config.artifacts_root()),
  ] {
    // The defaults (`.ferridriver/scripts`) are relative to the run's
    // directory. Walking a relative path's ancestors bottoms out at the
    // empty path, which is no directory at all — reported as "no existing
    // parent" for a root that would have been created fine.
    let absolute = if path.is_absolute() {
      path.clone()
    } else {
      cwd.join(&path)
    };
    let (status, detail) = if absolute.is_dir() {
      if writable(&absolute) {
        (Status::Pass, format!("{name} {}", path.display()))
      } else {
        (
          Status::Fail,
          format!("{name} {} exists but is not writable", path.display()),
        )
      }
    } else {
      match absolute.ancestors().find(|a| a.is_dir()) {
        Some(base) if writable(base) => (Status::Pass, format!("{name} {} (will be created)", path.display())),
        Some(base) => (
          Status::Fail,
          format!(
            "{name} {} cannot be created: {} is not writable",
            path.display(),
            base.display()
          ),
        ),
        None => (
          Status::Fail,
          format!("{name} {} has no existing parent directory", path.display()),
        ),
      }
    };
    checks.push(Check {
      name: "sandbox roots",
      status,
      detail,
    });
  }
  checks
}

/// Whether this process may create entries in `dir`.
///
/// A real create, because the mode bits alone answer the wrong question:
/// a directory owned by another user is `0755` and reads as writable
/// while every write fails. The probe file removes itself on drop, so
/// nothing is left behind and no configured directory is created.
fn writable(dir: &Path) -> bool {
  tempfile::Builder::new()
    .prefix(".ferridriver-doctor-")
    .tempfile_in(dir)
    .is_ok()
}

fn check_sidecars(config: &FerridriverConfig) -> Vec<Check> {
  config
    .sidecars
    .iter()
    .map(|s| {
      let program = s.command.first().cloned().unwrap_or_default();
      match which::which(&program) {
        Ok(p) => Check {
          name: "sidecars",
          status: Status::Pass,
          detail: format!("{} -> {}", s.name, ui::rel_path(&p)),
        },
        Err(_) => Check {
          name: "sidecars",
          status: Status::Fail,
          detail: format!("{}: `{program}` is not on PATH", s.name),
        },
      }
    })
    .collect()
}

fn check_browser(config: &FerridriverConfig) -> Vec<Check> {
  let selection = match config.mcp.browser_selection() {
    Ok(selection) => selection,
    Err(error) => {
      return vec![Check {
        name: "browser",
        status: Status::Fail,
        detail: error.to_string(),
      }];
    },
  };
  let backend = selection.backend;
  let explicit = config.mcp.browser.executable_path.clone();
  if let Some(path) = explicit {
    let exists = Path::new(&path).is_file();
    return vec![Check {
      name: "browser",
      status: if exists { Status::Pass } else { Status::Fail },
      detail: format!(
        "{:?}: executablePath {path}{}",
        backend,
        if exists { "" } else { " does not exist" }
      ),
    }];
  }

  vec![match installed_browser(selection) {
    Some(path) => Check {
      name: "browser",
      status: Status::Pass,
      detail: format!("{backend:?} -> {}", ui::rel_path(Path::new(&path))),
    },
    None => Check {
      name: "browser",
      status: Status::Fail,
      detail: format!(
        "{backend:?}: no browser found. Install one with `ferridriver install --with-deps {}`",
        selection.browser.name()
      ),
    },
  }]
}

/// What each configured browser can do, as far as is known before it runs.
fn check_abilities(config: &FerridriverConfig) -> Vec<Check> {
  let mut browsers: Vec<(String, ferridriver::options::BrowserSelection)> = Vec::new();
  let mut wrong = Vec::new();
  let mut add = |who: &str, selection: ferridriver::Result<ferridriver::options::BrowserSelection>| match selection {
    Ok(selection) => match browsers.iter_mut().find(|(_, known)| *known == selection) {
      Some((names, _)) => {
        names.push_str(", ");
        names.push_str(who);
      },
      None => browsers.push((who.to_owned(), selection)),
    },
    Err(error) => wrong.push(Check {
      name: "abilities",
      status: Status::Fail,
      detail: format!("{who}: {error}"),
    }),
  };
  // `check_browser` tells when this one cannot be resolved.
  let base = config.mcp.browser_selection().ok();
  if let Some(base) = base {
    add("default", Ok(base));
  }
  for name in config.mcp.browser.instances.keys() {
    // `--instances` reports one whose configuration does not hold.
    let Ok(own) = config.mcp.instance_overrides(name) else {
      continue;
    };
    let kind = own
      .kind
      .or_else(|| base.map(|base| base.browser).filter(|_| own.backend.is_none()));
    let backend = own
      .backend
      .or_else(|| base.map(|base| base.backend).filter(|_| own.kind.is_none()));
    add(name, ferridriver::options::BrowserSelection::resolve(kind, backend));
  }
  wrong.extend(browsers.into_iter().map(|(names, selection)| Check {
    name: "abilities",
    status: Status::Pass,
    detail: format!("{names}: {}", abilities(config, selection)),
  }));
  wrong
}

/// Version, level and lacks of a browser.
fn abilities(config: &FerridriverConfig, selection: ferridriver::options::BrowserSelection) -> String {
  let (browser, protocol) = (selection.browser, selection.backend.protocol());
  let configured = config.mcp.browser.executable_path.clone();
  let version = configured
    .filter(|_| config.mcp.browser_selection().is_ok_and(|base| base == selection))
    .or_else(|| installed_browser(selection))
    .and_then(|path| version_of(browser, Path::new(&path)));
  let offered = browser.features(protocol);
  let mut told = format!(
    "{}{} over {}, level {} of {}",
    browser.title(),
    version.map_or_else(String::new, |version| format!(" ({version})")),
    selection.backend.name(),
    offered.level(),
    ferridriver::Features::LEVELS
  );
  let lacks: Vec<&str> = ferridriver::Feature::ALL
    .iter()
    .filter(|feature| !offered.has(**feature))
    .map(|feature| feature.name())
    .collect();
  if !browser.is_measured(protocol) {
    told.push_str(", not checked");
  }
  if !lacks.is_empty() {
    told.push_str("; lacks ");
    told.push_str(&lacks.join(", "));
  }
  told
}

/// What a browser says its version is. `None` for one that opens a window in place of an answer,
/// and for one that has not answered in a few seconds.
fn version_of(browser: ferridriver::options::BrowserKind, path: &Path) -> Option<String> {
  use ferridriver::options::BrowserKind;
  let ask = match browser {
    BrowserKind::Lightpanda => "version",
    BrowserKind::Chromium | BrowserKind::Firefox | BrowserKind::BloodBrowser | BrowserKind::Safari => "--version",
    BrowserKind::WebKit | BrowserKind::Ladybird => return None,
  };
  let mut child = std::process::Command::new(path)
    .arg(ask)
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::null())
    .spawn()
    .ok()?;
  let limit = std::time::Instant::now() + std::time::Duration::from_secs(5);
  let ended = loop {
    match child.try_wait() {
      Ok(Some(status)) => break status.success(),
      Ok(None) if std::time::Instant::now() < limit => std::thread::sleep(std::time::Duration::from_millis(20)),
      Ok(None) | Err(_) => break false,
    }
  };
  if !ended {
    let _ = child.kill();
    let _ = child.wait();
    return None;
  }
  let mut said = String::new();
  std::io::Read::read_to_string(child.stdout.as_mut()?, &mut said).ok()?;
  said
    .lines()
    .map(str::trim)
    .find(|line| !line.is_empty())
    .map(str::to_owned)
}

/// Locate the browser binary a backend would launch.
fn installed_browser(selection: ferridriver::options::BrowserSelection) -> Option<String> {
  use ferridriver::options::BrowserKind;
  let installer = ferridriver::install::BrowserInstaller::new();
  match selection.browser {
    BrowserKind::Firefox if selection.backend != ferridriver::backend::BackendKind::Juggler => {
      ferridriver::state::detect_firefox().ok()
    },
    // Playwright's own builds are found by their launchers.
    BrowserKind::Firefox => ferridriver::backend::juggler::launcher::locate_binary()
      .ok()
      .map(|p| p.display().to_string()),
    BrowserKind::WebKit => ferridriver::backend::webkit::launcher::locate_binary()
      .ok()
      .map(|p| p.display().to_string()),
    BrowserKind::Safari => Path::new("/usr/bin/safaridriver")
      .is_file()
      .then(|| "/usr/bin/safaridriver".to_owned()),
    BrowserKind::Chromium => installer.find_installed_chromium(),
    BrowserKind::Ladybird => ferridriver::state::detect_ladybird().ok(),
    BrowserKind::Lightpanda => ferridriver::state::detect_lightpanda().ok(),
    BrowserKind::BloodBrowser => ferridriver::state::detect_blood_browser().ok(),
  }
}

/// Run each configured instance's args/discover command. Opt-in: these
/// shell out, and a discover command may block while it polls for a
/// browser that is not running yet.
fn check_instances(config: &FerridriverConfig) -> Vec<Check> {
  let mut names: Vec<String> = config.mcp.browser.instances.keys().cloned().collect();
  names.sort();
  if names.is_empty() && config.mcp.browser.instance_args_command.is_some() {
    // Nothing is enumerable when instances come from a command; at
    // least prove the command runs for the default instance.
    names.push("default".to_string());
  }

  let mut checks = Vec::new();
  // Instance name per resolved profile directory, so a directory two
  // instances would both launch into is named rather than discovered as
  // a Chrome "profile is already in use" failure at run time.
  let mut profiles: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();

  for name in &names {
    if let Err(e) = config.mcp.instance_health(name) {
      checks.push(Check {
        name: "instances",
        status: Status::Fail,
        detail: format!("{name}: {e}"),
      });
      continue;
    }
    let overrides = match config.mcp.instance_overrides(name) {
      Ok(o) => o,
      Err(e) => {
        checks.push(Check {
          name: "instances",
          status: Status::Fail,
          detail: format!("{name}: {e}"),
        });
        continue;
      },
    };

    if let Some(dir) = overrides.user_data_dir.clone()
      && let Some(other) = profiles.insert(dir.clone(), name.clone())
    {
      checks.push(Check {
        name: "instances",
        status: Status::Fail,
        detail: format!(
          "{name} and {other} both launch with profile {dir}; a Chrome profile serves one process. \
           Put `${{INSTANCE}}` in the path, or give each instance its own userDataDir."
        ),
      });
    }

    let resolved = config.mcp.resolve_instance(name);
    checks.push(Check {
      name: "instances",
      status: Status::Pass,
      detail: format!(
        "{name}: {} arg(s), profile {}, {}",
        overrides.args.len(),
        overrides.user_data_dir.as_deref().unwrap_or("(throwaway)"),
        match resolved {
          Some(ferridriver::state::ConnectMode::ConnectUrl(url)) => format!("connect {url}"),
          Some(_) => "connect (discovered)".to_string(),
          None => "would launch a new browser".to_string(),
        }
      ),
    });
  }
  checks
}

/// Print the checks.
fn report(checks: &[Check]) -> anyhow::Result<()> {
  if ui::json() {
    let payload: Vec<serde_json::Value> = checks
      .iter()
      .map(|c| {
        serde_json::json!({
          "check": c.name,
          "status": match c.status { Status::Pass => "pass", Status::Warn => "warn", Status::Fail => "fail" },
          "detail": c.detail,
        })
      })
      .collect();
    return ui::print_json(&payload);
  }

  // Wrapped, not tabulated: a failing check's detail is the whole answer, and
  // a column that truncates cuts off exactly the half that says what to do.
  let name_width = checks.iter().map(|c| c.name.len()).max().unwrap_or(0);
  let gutter = 3 + name_width + 2;
  let body = ui::width().saturating_sub(gutter);
  for c in checks {
    let lines = ui::wrap(&c.detail, body);
    let name = console::pad_str(c.name, name_width, console::Alignment::Left, None).into_owned();
    ui::say(&format!("{}  {}  {}", c.status.glyph(), ui::bold(&name), lines[0]));
    for line in &lines[1..] {
      ui::say(&format!("{}{line}", " ".repeat(gutter)));
    }
  }

  let fails = checks.iter().filter(|c| c.status == Status::Fail).count();
  let warns = checks.iter().filter(|c| c.status == Status::Warn).count();
  let total = ui::number(checks.len());
  let summary = match (fails, warns) {
    (0, 0) => ui::success(&format!("{total} check(s) passed")),
    (0, w) => ui::warning(&format!("{total} check(s), {} warning(s)", ui::number(w))),
    (f, w) => ui::failure(&format!(
      "{total} check(s), {} failed, {} warning(s)",
      ui::number(f),
      ui::number(w)
    )),
  };
  ui::say(&format!("\n{summary}"));
  if fails > 0 || warns > 0 {
    ui::next_steps(&[
      ("see what resolved", "ferridriver config".to_string()),
      ("install a browser", "ferridriver install chromium".to_string()),
    ]);
  }
  // A piped stdout is block-buffered: flushing here makes a failed write
  // fail the command rather than vanish when the process exits.
  std::io::Write::flush(&mut std::io::stdout())?;
  Ok(())
}
