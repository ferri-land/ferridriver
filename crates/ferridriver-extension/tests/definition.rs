//! What an extension can be written like, and what it is told when it is wrong.

use ferridriver_extension::{Calling, Error, Grant, Instance, Program};
use serde_json::{Value, json};

#[cfg(test)]
async fn load(source: &str, settings: Value) -> Result<Program, Error> {
  let directory = tempfile::tempdir().unwrap();
  let entry = directory.path().join("extension.ts");
  std::fs::write(&entry, source).unwrap();
  Program::load(&entry, &Grant::Asked, settings).await
}

#[cfg(test)]
async fn refused(source: &str) -> String {
  match load(source, json!({})).await {
    Ok(program) => panic!("loaded: {:?}", program.declaration()),
    Err(error) => error.to_string(),
  }
}

/// As `Zod` and `ArkType` make them: a validator with what it accepts in JSON Schema.
const STANDARD: &str = "const schema = {
  '~standard': { version: 1, vendor: 'test',
    validate: async (value) => typeof value.user === 'string'
      ? { value: { ...value, role: 'guest' } } : { issues: [{ message: 'user: expected a string' }] },
    jsonSchema: { input: ({ target }) => ({ $schema: target, type: 'object' }), output: () => ({ type: 'object' }) } } };";

#[tokio::test]
async fn a_tool_is_given_what_its_schema_makes_of_the_input() {
  let source = format!(
    "{STANDARD}
     export default {{ name: 'acme', tools: {{ greet: {{ description: 'Greet', input: schema,
       run: ({{ input }}) => `${{input.user}} the ${{input.role}}` }} }} }};"
  );
  let program = load(&source, json!({})).await.unwrap();
  let input = program.declaration().tools[0].input.clone();
  assert_eq!(input, Some(json!({ "$schema": "draft-2020-12", "type": "object" })));
  let instance = Instance::new(&program);
  let target = Calling::default();
  let greeted = instance.call("greet", json!({ "user": "Sam" }), &target).await.unwrap();
  assert_eq!(greeted, "Sam the guest");
  let wrong = instance.call("greet", json!({ "user": 1 }), &target).await.unwrap_err();
  assert_eq!(wrong.to_string(), "greet: user: expected a string");
}

#[tokio::test]
async fn json_schema_is_checked_before_the_extension_runs() {
  let source = "export default { name: 'acme', tools: { add: { description: 'Add',
    input: { type: 'object', properties: { a: { type: 'number' } }, required: ['a'] },
    run: ({ input }) => input.a + 1 } } };";
  let instance = Instance::new(&load(source, json!({})).await.unwrap());
  let target = Calling::default();
  assert_eq!(instance.call("add", json!({ "a": 1 }), &target).await.unwrap(), 2);
  let wrong = instance.call("add", json!({ "a": "1" }), &target).await.unwrap_err();
  assert_eq!(wrong.to_string(), r#"add: /a: "1" is not of type "number""#);
}

#[tokio::test]
async fn it_keeps_its_state_between_calls_and_gets_its_settings() {
  let source = "let calls = 0;
    export default { name: 'acme', settings: { type: 'object', required: ['by'] },
      tools: { count: { description: 'Count', run: ({ settings }) => (calls += settings.by) } } };";
  let program = load(source, json!({ "by": 2 })).await.unwrap();
  let (one, other) = (Instance::new(&program), Instance::new(&program));
  let target = Calling::default();
  assert_eq!(one.call("count", json!({}), &target).await.unwrap(), 2);
  assert_eq!(one.call("count", json!({}), &target).await.unwrap(), 4);
  assert_eq!(other.call("count", json!({}), &target).await.unwrap(), 2);
  let missing = load(source, json!({})).await.unwrap_err().to_string();
  assert_eq!(missing, r#"acme: its settings are wrong: "by" is a required property"#);
}

#[tokio::test]
async fn a_mistake_is_named_where_it_is() {
  for (definition, message) in [
    (
      "undefined",
      "its default export has to be what `defineExtension({ ... })` returns",
    ),
    (
      "{ name: 'Acme' }",
      "its name has to be lower-case letters, digits and dashes, not `Acme`",
    ),
    (
      "{ name: 'acme', tool: {} }",
      "defineExtension does not know `tool`; it takes name, permissions, settings, tools, hooks, reporters, \
       commands, config, test, modules",
    ),
    (
      "{ name: 'acme', tools: { go: { description: 'Go' } } }",
      "tools.go: run: expected a function",
    ),
    (
      "{ name: 'acme', tools: { go: { run: () => 1 } } }",
      "tools.go: description: expected a string",
    ),
    (
      "{ name: 'acme', tools: { go: { description: 'Go', input: 1, run: () => 1 } } }",
      "tools.go.input: expected a schema",
    ),
  ] {
    let told = refused(&format!("export default {definition};")).await;
    assert!(told.ends_with(&format!(": {message}")), "{definition}: {told}");
  }
  let told = refused("export default { name: 'acme', permissions: { network: ['x'] } };").await;
  assert!(told.contains("permissions: ") && told.contains("network"), "{told}");
}

#[tokio::test]
async fn a_failure_is_told_with_its_place_in_the_source() {
  let source = "const fail = () => {\n  throw new TypeError('no such user');\n};\nexport default { name: 'acme', tools: { go: { description: 'Go', run: () => fail() } } };";
  let program = load(source, json!({})).await.unwrap();
  let failed = Instance::new(&program).call("go", json!({}), &Calling::default()).await;
  let Err(Error::Tool { error, .. }) = failed else {
    panic!("{failed:?}");
  };
  assert_eq!(error.message, "no such user");
  let stack = error.stack.unwrap_or_default();
  assert!(stack.contains("extension.ts:2"), "{stack}");
}

#[tokio::test]
async fn a_tool_that_is_stopped_cleans_up_and_keeps_its_realm() {
  let source = "const seen = [];
    export default { name: 'acme', tools: {
      wait: { description: 'Wait', run: ({ signal }) => new Promise((resolve) => signal.addEventListener('abort', () => {
        seen.push(signal.reason.name); resolve(null); })) },
      brief: { description: 'Wait a little', timeoutMs: 50, run: ({ signal }) => new Promise((resolve) => signal.addEventListener('abort', () => {
        seen.push(signal.reason.name); resolve(null); })) },
      seen: { description: 'What stopped the others', run: () => seen } } };";
  let program = load(source, json!({})).await.unwrap();
  let instance = std::sync::Arc::new(Instance::new(&program));
  let cancel = ferridriver_extension::Cancel::new();
  let calling = Calling {
    cancel: Some(cancel.clone()),
    ..Default::default()
  };
  let waiting = tokio::spawn({
    let instance = std::sync::Arc::clone(&instance);
    async move { instance.call("wait", json!({}), &calling).await }
  });
  tokio::time::sleep(std::time::Duration::from_millis(50)).await;
  cancel.cancel();
  let stopped = waiting.await.unwrap();
  assert!(matches!(stopped, Err(Error::Tool { .. })), "{stopped:?}");
  let late = instance.call("brief", json!({}), &Calling::default()).await;
  assert!(matches!(late, Err(Error::Tool { .. })), "{late:?}");
  let seen = instance.call("seen", json!({}), &Calling::default()).await.unwrap();
  assert_eq!(seen, json!(["AbortError", "TimeoutError"]));
}
