//! `ferridriver test` — the TypeScript/JavaScript suite runner.

use ferridriver_config::FerridriverConfig;

use crate::cli;
use crate::commands::{script_setup, suite};

pub(crate) async fn run(config: FerridriverConfig, args: cli::TestRunArgs) -> anyhow::Result<()> {
  let caps = suite::caps(&config);
  ferridriver_script::test_files::set_test_script_caps(caps.clone());
  ferridriver_script::test_files::set_test_sidecars(script_setup::sidecar_specs(&config));
  let (extensions, reload) = Box::pin(crate::commands::extensions::for_suite(&config)).await?;
  ferridriver_script::test_files::set_test_extensions(extensions);
  ferridriver_script::test_files::set_test_extension_reload(reload);

  let (test_files, locations) = suite::split_locations(args.files);
  let mut overrides = ferridriver_test::config::CliOverrides {
    quiet: crate::ui::quiet(),
    only_changed: args.only_changed,
    fail_fast: args.runner.fail_fast,
    module_aliases: args.module_alias,
    run: ferridriver_test::config::RunOverrides {
      test_files,
      locations,
      grep: args.grep,
      grep_invert: args.grep_invert,
      tag: args.tag,
      // A bare `--shuffle` picks a seed, which the run header then reports.
      shuffle: args.shuffle.map(|seed| {
        if seed.is_empty() {
          (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos())
            % 1_000_000_000)
            .to_string()
        } else {
          seed
        }
      }),
      retries: args.retries.map(Into::into),
      timeout: args.timeout,
      last_failed: args.last_failed,
      max_failures: args.max_failures,
      repeat_each: args.repeat_each,
      forbid_only: args.forbid_only,
      list_only: args.list,
      ..ferridriver_test::config::CliOverrides::default().run
    },
    ..ferridriver_test::config::CliOverrides::default()
  };
  suite::apply_shared(&mut overrides, &args.runner, &args.browser)?;

  let test_config = Box::pin(suite::resolve(config, &caps, args.runner.debug, &mut overrides)).await?;
  let exit_code = Box::pin(ferridriver_script::test_files::run_ts_tests_with(
    test_config,
    overrides,
  ))
  .await;
  crate::error::reported_status(exit_code)
}
