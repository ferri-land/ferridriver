//! What is granted without being asked for, and whose state a session sees.

use std::path::Path;

use ferridriver_config::{ExtensionPermissions, ExtensionSpec, NamedExtension};
use ferridriver_extension::{Calling, Host, Setup};
use serde_json::{Value, json};

#[cfg(test)]
const COUNTS: &str = "let calls = 0;
  export default { name: 'counts', permissions: { net: ['api.example.com'] },
    tools: { next_one: { description: 'Count', run: () => ++calls } } };";

#[cfg(test)]
fn write(path: &Path, text: &str) {
  std::fs::create_dir_all(path.parent().unwrap()).unwrap();
  std::fs::write(path, text).unwrap();
}

#[cfg(test)]
fn named(name: &str, spec: impl Into<String>, project: &Path) -> NamedExtension {
  NamedExtension {
    name: Some(name.to_owned()),
    spec: ExtensionSpec {
      spec: spec.into(),
      base_dir: project.to_path_buf(),
    },
    allow: None,
    settings: json!({}),
  }
}

#[tokio::test]
async fn only_the_code_of_the_project_gets_what_it_asks_for() {
  let directory = tempfile::tempdir().unwrap();
  let project = directory.path().join("project");
  let package = project.join("node_modules/counts");
  write(&project.join("own.ts"), COUNTS);
  write(&directory.path().join("beside.ts"), COUNTS);
  write(&package.join("index.mjs"), COUNTS);
  write(
    &package.join("package.json"),
    r#"{ "name": "counts", "version": "1.0.0", "type": "module", "exports": "./index.mjs" }"#,
  );
  let at = |path: &str| project.join(path).display().to_string();
  let mut configured = vec![
    named("own", at("own.ts"), &project),
    named("beside", at("../beside.ts"), &project),
    named("package", "counts", &project),
    named("package-path", at("node_modules/counts/index.mjs"), &project),
    // A config that was installed itself does not make what is beside it one's own.
    named("preset", package.join("index.mjs").display().to_string(), &package),
  ];
  #[cfg(unix)]
  {
    std::os::unix::fs::symlink(directory.path().join("beside.ts"), project.join("linked.ts")).unwrap();
    configured.push(named("linked", at("linked.ts"), &project));
  }
  let host = Host::load(&configured, Setup::default()).await;
  let loaded: Vec<&str> = host.extensions().iter().map(|known| known.name.as_str()).collect();
  assert_eq!(loaded, ["own"]);
  assert_eq!(host.failures().len(), configured.len() - 1);
  for (name, problem) in host.failures() {
    assert!(problem.contains("net `api.example.com`"), "{name}: {problem}");
    assert!(problem.contains(&format!("[extensions.{name}]")), "{name}: {problem}");
  }

  let granted = ExtensionPermissions {
    net: vec!["*.example.com".to_owned()],
    ..Default::default()
  };
  configured[2].allow = Some(granted);
  let host = Host::load(&configured[2..3], Setup::default()).await;
  assert_eq!(host.failures(), []);
  assert_eq!(host.tools().next().unwrap().name(), "package_next_one");
}

#[tokio::test]
async fn a_session_has_a_realm_of_its_own_until_it_is_forgotten() {
  let directory = tempfile::tempdir().unwrap();
  let entry = directory.path().join("counts.ts");
  write(&entry, COUNTS);
  let entry = entry.display().to_string();
  let host = Host::load(&[named("acme", entry, directory.path())], Setup::default()).await;
  let next = async |session: &str| -> Value {
    let calling = Calling::default();
    host.call(session, "acme_next_one", json!({}), &calling).await.unwrap()
  };
  assert_eq!([next("a").await, next("a").await, next("b").await], [1, 2, 1]);
  host.forget(|session| session == "a");
  assert_eq!([next("a").await, next("b").await], [1, 2]);
  let unknown = host.call("a", "acme_other", json!({}), &Calling::default()).await;
  assert!(unknown.is_err());
}

#[tokio::test]
async fn the_strict_sandbox_holds_against_a_grant() {
  let directory = tempfile::tempdir().unwrap();
  let entry = directory.path().join("runs.ts");
  write(
    &entry,
    "export default { name: 'runs', permissions: { run: ['git'] } };",
  );
  let mut configured = named("runs", entry.display().to_string(), directory.path());
  configured.allow = Some(ExtensionPermissions {
    run: vec!["git".to_owned()],
    ..Default::default()
  });
  assert_eq!(Host::load(&[configured.clone()], Setup::default()).await.failures(), []);
  let strict = Setup {
    strict: true,
    ..Default::default()
  };
  let strict = Host::load(&[configured], strict).await;
  assert!(strict.extensions().is_empty());
  assert!(strict.failures()[0].1.contains("strict sandbox"));
}
