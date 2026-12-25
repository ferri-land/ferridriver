//! What an extension asks for, and what it was granted.

use std::path::Path;

pub use ferridriver_config::{ExtensionPermissions as Permissions, PageAccess};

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
    if asked.test && !granted.test {
      missing.push("test".to_owned());
    }
    let mut named = |kind: &str, asked: &[String], granted: &[String]| {
      let lacking = asked.iter().filter(|name| !granted.contains(name));
      missing.extend(lacking.map(|name| format!("{kind} `{name}`")));
    };
    named("secrets", &asked.secrets, &granted.secrets);
    named("sidecars", &asked.sidecars, &granted.sidecars);
    let unheard = asked.hooks.iter().filter(|hook| !granted.hooks.contains(hook));
    missing.extend(unheard.map(|hook| format!("hooks `{}`", hook.name())));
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

/// Whether `held` lets `program` be run with `args`.
pub(crate) fn may_run(held: &Permissions, program: &str, args: &[String]) -> bool {
  let command: Vec<&str> = std::iter::once(program)
    .chain(args.iter().map(String::as_str))
    .collect();
  held.run.iter().any(|allowed| starts_with(&command, allowed))
}

/// The policy of a realm that holds these. Relative paths are of `root`, by the
/// name the user gave it and by the one the system has for it.
pub(crate) fn policy(held: &Permissions, root: &Path) -> std::result::Result<ferrijs::Permissions, String> {
  let resolved = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
  let absolute = |paths: &[String]| {
    let under = |root: &Path| paths.iter().map(|path| root.join(path)).collect::<Vec<_>>();
    [under(root), under(&resolved)].concat()
  };
  let mut policy = ferrijs::Permissions::none();
  if !held.net.is_empty() {
    policy = policy.allow_net(&held.net)?;
  }
  if !held.read.is_empty() {
    policy = policy.allow_read(absolute(&held.read));
  }
  if !held.write.is_empty() {
    policy = policy.allow_write(absolute(&held.write));
  }
  Ok(policy)
}

#[cfg(test)]
mod tests {
  use ferridriver_config::ExtensionHook;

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
      hooks: vec![ExtensionHook::Approval],
      test: true,
      secrets: list(&["API_TOKEN"]),
      sidecars: list(&["mailbox"]),
    };
    assert_eq!(
      grant.missing(&wider),
      [
        "net `example.org`",
        "run `git`",
        "run `git statusx`",
        "read `fixtures/../..`",
        "write `fixtures`",
        "page",
        "test",
        "secrets `API_TOKEN`",
        "sidecars `mailbox`",
        "hooks `approval`"
      ]
    );
  }

  #[test]
  fn a_program_is_run_with_the_arguments_it_was_granted() {
    let permissions = Permissions {
      run: list(&["git status"]),
      ..Default::default()
    };
    assert!(may_run(&permissions, "git", &list(&["status", "--short"])));
    assert!(!may_run(&permissions, "git", &list(&["push"])));
    assert!(!may_run(&permissions, "git", &[]));
    // One argument with a space in it is not two.
    assert!(!may_run(&permissions, "git status", &[]));
    assert!(!may_run(&Permissions::default(), "git", &[]));
  }
}
