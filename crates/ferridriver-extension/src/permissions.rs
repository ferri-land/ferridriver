//! What an extension asks for, and what it was granted.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Everything an extension can hold. Empty is nothing at all.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Permissions {
  /// Hosts `fetch` may reach: `api.example.com`, `*.example.com`, `localhost:3000`.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub net: Vec<String>,
  /// Programs it may run, each with the arguments they must start with: `git`,
  /// or `git status`. One of these runs with all the rights of the user.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub run: Vec<String>,
  /// Files and directories it may read.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub read: Vec<String>,
  /// Files and directories it may write.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub write: Vec<String>,
  /// The page a tool was called on.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub page: Option<PageAccess>,
}

/// How much of a page an extension gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageAccess {
  /// All of it, and with it whatever the browser can reach.
  Control,
}

/// What the user lets an extension have.
#[derive(Debug, Clone)]
pub enum Grant {
  /// Whatever it asks for: the user's own code, in the user's own project.
  Asked,
  Only(Permissions),
}

impl Grant {
  /// What `asked` has that this does not cover.
  pub(crate) fn missing(&self, asked: &Permissions) -> Vec<String> {
    let Self::Only(granted) = self else {
      return Vec::new();
    };
    let mut missing = Vec::new();
    let mut need = |kind: &str, asked: &[String], covered: &dyn Fn(&str) -> bool| {
      let lacking = asked.iter().filter(|entry| !covered(entry));
      missing.extend(lacking.map(|entry| format!("{kind} `{entry}`")));
    };
    need("net", &asked.net, &|host| {
      ferridriver_script::net_entry_subsumed(host, &granted.net)
    });
    need("run", &asked.run, &|command| {
      granted.run.iter().any(|allowed| starts_with(&words(command), allowed))
    });
    need("read", &asked.read, &|path| within(path, &granted.read));
    need("write", &asked.write, &|path| within(path, &granted.write));
    if asked.page.is_some() && granted.page.is_none() {
      missing.push("page".to_owned());
    }
    missing
  }
}

fn within(path: &str, roots: &[String]) -> bool {
  let path = Path::new(path);
  let climbs = path.components().any(|part| part == std::path::Component::ParentDir);
  !climbs && roots.iter().any(|root| path.starts_with(root))
}

pub(crate) fn words(command: &str) -> Vec<&str> {
  command.split_whitespace().collect()
}

/// Whether `command` begins with every word of `allowed`.
pub(crate) fn starts_with(command: &[&str], allowed: &str) -> bool {
  let allowed = words(allowed);
  !allowed.is_empty() && command.starts_with(&allowed)
}

impl Permissions {
  /// Whether `program` may be run with `args`.
  pub(crate) fn may_run(&self, program: &str, args: &[String]) -> bool {
    let command: Vec<&str> = std::iter::once(program)
      .chain(args.iter().map(String::as_str))
      .collect();
    self.run.iter().any(|allowed| starts_with(&command, allowed))
  }

  /// The policy of a realm that holds these. Relative paths are of `root`, by the
  /// name the user gave it and by the one the system has for it.
  pub(crate) fn policy(&self, root: &Path) -> std::result::Result<ferrijs::Permissions, String> {
    let resolved = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let absolute = |paths: &[String]| {
      let under = |root: &Path| paths.iter().map(|path| root.join(path)).collect::<Vec<_>>();
      [under(root), under(&resolved)].concat()
    };
    let mut policy = ferrijs::Permissions::none();
    if !self.net.is_empty() {
      policy = policy.allow_net(&self.net)?;
    }
    if !self.read.is_empty() {
      policy = policy.allow_read(absolute(&self.read));
    }
    if !self.write.is_empty() {
      policy = policy.allow_write(absolute(&self.write));
    }
    Ok(policy)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn list(entries: &[&str]) -> Vec<String> {
    entries.iter().map(|entry| (*entry).to_owned()).collect()
  }

  #[test]
  fn a_grant_covers_what_is_narrower_than_it() {
    let grant = Grant::Only(Permissions {
      net: list(&["*.example.com"]),
      run: list(&["git status"]),
      read: list(&["fixtures"]),
      ..Default::default()
    });
    let covered = Permissions {
      net: list(&["api.example.com"]),
      run: list(&["git status --short"]),
      read: list(&["fixtures/users"]),
      ..Default::default()
    };
    assert_eq!(grant.missing(&covered), Vec::<String>::new());

    let wider = Permissions {
      net: list(&["example.org"]),
      run: list(&["git", "git statusx"]),
      read: list(&["fixtures/../.."]),
      write: list(&["fixtures"]),
      page: Some(PageAccess::Control),
    };
    assert_eq!(
      grant.missing(&wider),
      [
        "net `example.org`",
        "run `git`",
        "run `git statusx`",
        "read `fixtures/../..`",
        "write `fixtures`",
        "page"
      ]
    );
  }

  #[test]
  fn a_program_is_run_with_the_arguments_it_was_granted() {
    let permissions = Permissions {
      run: list(&["git status"]),
      ..Default::default()
    };
    assert!(permissions.may_run("git", &list(&["status", "--short"])));
    assert!(!permissions.may_run("git", &list(&["push"])));
    assert!(!permissions.may_run("git", &[]));
    // One argument with a space in it is not two.
    assert!(!permissions.may_run("git status", &[]));
    assert!(!Permissions::default().may_run("git", &[]));
  }
}
