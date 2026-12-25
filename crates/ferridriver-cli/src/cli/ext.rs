//! `ferridriver ext` arguments.

use std::path::PathBuf;

use clap::{Args, Subcommand};

#[derive(Args)]
pub(crate) struct ExtArgs {
  #[command(flatten)]
  pub config: super::ConfigSource,

  #[command(subcommand)]
  pub command: ExtCommand,
}

#[derive(Subcommand)]
pub(crate) enum ExtCommand {
  /// Load extensions and type-check them, once: what each asks for and adds, and
  /// what is wrong. Exits non-zero when anything is, for a commit hook or CI.
  #[command(after_help = "Examples:\n  \
    ferridriver ext check\n  \
    ferridriver ext check ./extensions/acme.ts --no-typecheck\n  \
    ferridriver ext check --format json")]
  Check(ExtCheckArgs),

  /// The authoring loop: `check` re-run on every save.
  #[command(after_help = "Examples:\n  ferridriver ext dev ./my-extension")]
  Dev(ExtCheckArgs),

  /// Write the `@ferridriver/extension` (and `@ferridriver/test`) type
  /// declarations this binary type-checks against, so an editor resolves
  /// the same surface. No npm install needed.
  #[command(after_help = "Examples:\n  \
    ferridriver ext types\n  \
    ferridriver ext types -o ./types")]
  Types(ExtTypesArgs),

  /// Run a command that an extension adds.
  #[command(after_help = "Examples:\n  ferridriver ext run acme deploy staging")]
  Run(ExtRunArgs),

  /// Write down what the installed extensions are, in `ferridriver.lock` beside the
  /// config. From then on one that has changed does not load.
  Lock,
}

#[derive(Args)]
pub(crate) struct ExtRunArgs {
  /// The extension, by its name in the config.
  pub extension: String,

  /// Its command and what that takes, which `<COMMAND> --help` says. Without one the
  /// commands are listed.
  #[arg(value_name = "COMMAND", trailing_var_arg = true, allow_hyphen_values = true)]
  pub words: Vec<String>,
}

#[derive(Args)]
pub(crate) struct ExtCheckArgs {
  /// Extensions, each by its module or its package. Those of the config when none
  /// is named.
  pub paths: Vec<String>,

  /// Re-run whenever a file under an extension's root changes. Implied by
  /// `ext dev`.
  #[arg(long, short = 'w')]
  pub watch: bool,

  /// Skip the TypeScript pass (only resolve + load).
  #[arg(long)]
  pub no_typecheck: bool,

  /// Let the extended `tsconfig.json` decide `strict`,
  /// `verbatimModuleSyntax` and `isolatedModules`, instead of the
  /// stricter values the check applies by default. For an extension
  /// that imports source from a project with its own rules.
  #[arg(long)]
  pub inherit_compiler_options: bool,
}

#[derive(Args)]
pub(crate) struct ExtTypesArgs {
  /// Directory to write `@ferridriver/extension/` and
  /// `@ferridriver/test/` into. Defaults to `./node_modules`, which is
  /// where TypeScript already looks.
  #[arg(long, short = 'o')]
  pub out: Option<PathBuf>,
}
