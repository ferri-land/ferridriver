//! What an extension costs. Run with
//! `cargo test --release -p ferridriver-extension --test cost -- --ignored --nocapture`.

use std::time::Instant;

use ferridriver_extension::{Calling, Grant, Instance, Program};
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
