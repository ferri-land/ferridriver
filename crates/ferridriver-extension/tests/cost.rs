//! What an extension costs. Run with
//! `cargo test --release -p ferridriver-extension --test cost -- --ignored --nocapture`.

use std::time::Instant;

use ferridriver_config::{FerridriverConfig, NamedExtension};
use ferridriver_extension::{Calling, Grant, Host, Instance, Program, Setup};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn cost() {
  let directory = tempfile::tempdir().unwrap();
  let entry = directory.path().join("extension.ts");
  let measured = |what: &str, since: Instant, times: u32| {
    println!(
      "{what:<34} {:>9.1} us",
      since.elapsed().as_secs_f64() * 1e6 / f64::from(times)
    );
  };
  for (kind, permissions) in [("nothing granted", "{}"), ("page granted", "{ page: 'control' }")] {
    let source = format!(
      "export default {{ name: 'acme', permissions: {permissions}, tools: {{ go: {{ description: 'Go', run: () => 1 }} }} }};"
    );
    std::fs::write(&entry, source).unwrap();
    let since = Instant::now();
    let program = Program::load(&entry, &Grant::Asked, json!({})).await.unwrap();
    measured(&format!("{kind}: load, compiling"), since, 1);
    let since = Instant::now();
    Program::load(&entry, &Grant::Asked, json!({})).await.unwrap();
    measured(&format!("{kind}: load, compiled before"), since, 1);
    // From a task of the runtime, as every host calls it.
    tokio::spawn(async move {
      let instances: Vec<_> = (0..50).map(|_| Instance::new(&program)).collect();
      let target = Calling::default();
      let since = Instant::now();
      for instance in &instances {
        instance.call("go", json!({}), &target).await.unwrap();
      }
      measured(&format!("{kind}: first call"), since, 50);
      let since = Instant::now();
      for _ in 0..2000 {
        instances[0].call("go", json!({}), &target).await.unwrap();
      }
      measured(&format!("{kind}: later call"), since, 2000);
    })
    .await
    .unwrap();
  }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn cost_of_hooks() {
  let directory = tempfile::tempdir().unwrap();
  let entry = directory.path().join("extension.ts");
  let source =
    "export default { name: 'acme', hooks: { 'tool:before': { filter: { tools: ['page_*'] }, run: () => {} } } };";
  std::fs::write(&entry, source).unwrap();
  let config = json!({ "extensions": { "acme": { "path": entry, "allow": { "hooks": ["tool:before"] } } } });
  let config: FerridriverConfig = serde_json::from_value(config).unwrap();
  let named: Vec<NamedExtension> = config.named_extensions();
  let host = Host::load(&named, Setup::default()).await.complete().unwrap();
  tokio::spawn(async move {
    for (what, tool) in [("no hook hears of it", "navigate"), ("a hook allows it", "page_open")] {
      host.before_tool("one", tool, &json!({})).await.unwrap();
      let since = Instant::now();
      for _ in 0..2000 {
        if host.hears_of_tool(tool) {
          host.before_tool("one", tool, &json!({})).await.unwrap();
        }
      }
      println!("{what:<34} {:>9.3} us", since.elapsed().as_secs_f64() * 1e6 / 2000.0);
    }
  })
  .await
  .unwrap();
}
