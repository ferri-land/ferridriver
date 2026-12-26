//! The tests of a run, of every kind, as one plan.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use ferridriver_bdd::{BddPlans, PlanError};
use ferridriver_script::test_files::{SessionPool, build_ts_plan};
use ferridriver_script::{Extensions, ReloadExtensions};
use ferridriver_test::config::TestConfig;
use ferridriver_test::files::{is_feature, is_rust};
use ferridriver_test::model::TestPlan;
use ferridriver_test::runner::{PlanBuild, ProjectPlans, WatchPlanFactory};
use ferridriver_test::tags::{TagExpression, filter_by_tags};

use super::rust::Rust;

/// The realms that the specs of a plan run in, to be torn down after it.
pub(super) type LivePool = Arc<Mutex<Option<Arc<SessionPool>>>>;

pub(super) struct Suite {
  pub config: Box<TestConfig>,
  pub cwd: PathBuf,
  /// `--tag`.
  pub tags: Option<TagExpression>,
  /// `--project`.
  pub projects: Vec<String>,
  /// Leave out what is not a feature file: `--dry-run` is about steps.
  pub only_features: bool,
  /// Loads the extensions as they are on disk now.
  pub reload: ReloadExtensions,
  pub pool: LivePool,
  /// The tests that Cargo builds, where the run has some.
  pub rust: Option<Rust>,
}

/// Every realm has them, of whatever kind its tests are.
pub(super) fn set_extensions(extensions: &Extensions) {
  ferridriver_script::test_files::set_test_extensions(extensions.clone());
  ferridriver_bdd::js::set_bdd_extensions(extensions.clone());
}

pub(super) async fn tear_down(pool: &LivePool) {
  let pool = pool.lock().unwrap_or_else(PoisonError::into_inner).take();
  if let Some(pool) = pool {
    pool.teardown().await;
  }
}

impl Suite {
  /// Find the tests, or where `changed` names files only what they may have.
  pub(super) async fn plans(&self, changed: Option<&[PathBuf]>) -> Result<BddPlans, PlanError> {
    let in_rust = match &self.rust {
      Some(rust) if !self.only_features && changed.is_none_or(|changed| changed.iter().any(|file| is_rust(file))) => {
        rust.plan(&self.config, &self.cwd).await.map_err(PlanError::Suite)?
      },
      _ => TestPlan::default(),
    };
    let specs = if self.only_features {
      TestPlan::default()
    } else {
      self.specs().await?
    };
    let extensions = ferridriver_bdd::js::bdd_extensions().await.map_err(PlanError::Suite)?;
    let features = changed.map(|changed| {
      let is_feature = |path: &&PathBuf| is_feature(path);
      changed.iter().filter(is_feature).cloned().collect::<Vec<_>>()
    });
    // A feature that a binary runs has its steps there.
    let mut config = self.config.clone();
    let elsewhere = in_rust.suites.iter().filter(|suite| is_feature(Path::new(&suite.file)));
    let elsewhere = elsewhere.map(|suite| ferridriver_test::files::only(&self.cwd.join(&suite.file)));
    config.run.test_ignore.extend(elsewhere);
    let planned = ferridriver_bdd::build_bdd_plans(&config, &extensions, features.as_deref());
    let mut plans = Box::pin(planned).await?;
    for plan in std::iter::once(&mut plans.shared).chain(plans.per_project.values_mut()) {
      plan.total_tests += in_rust.total_tests;
      plan.suites.extend(in_rust.suites.iter().cloned());
    }
    for plan in std::iter::once(&mut plans.shared).chain(plans.per_project.values_mut()) {
      plan.total_tests += specs.total_tests;
      plan.suites.splice(0..0, specs.suites.iter().cloned());
      plan.fully_parallel = self.config.run.fully_parallel;
    }
    if let Some(tags) = &self.tags {
      self.keep_tagged(&mut plans, tags);
    }
    Ok(plans)
  }

  /// Leave the tests that `tags` is for. A project that others need runs all of its own, as with
  /// every other selection.
  fn keep_tagged(&self, plans: &mut BddPlans, tags: &TagExpression) {
    let projects = &self.config.run.projects;
    let is_asked = |name: &str| self.projects.is_empty() || self.projects.iter().any(|asked| asked == name);
    let mut asked: Vec<_> = projects.iter().filter(|project| is_asked(&project.name)).collect();
    let mut needed: Vec<&String> = Vec::new();
    while let Some(project) = asked.pop() {
      for name in project.dependencies.iter().chain(&project.teardown) {
        if !needed.contains(&name) {
          needed.push(name);
          asked.extend(projects.iter().filter(|other| other.name == *name));
        }
      }
    }
    for name in &needed {
      if !plans.per_project.contains_key(*name) {
        plans.per_project.insert((*name).clone(), plans.shared.clone());
      }
    }
    let own = plans.per_project.iter_mut();
    let own = own.filter(|(name, _)| !needed.contains(name)).map(|(_, plan)| plan);
    for plan in std::iter::once(&mut plans.shared).chain(own) {
      filter_by_tags(plan, tags);
    }
  }

  async fn specs(&self) -> Result<TestPlan, PlanError> {
    let built = build_ts_plan(&self.config, &self.cwd).await;
    let Some((plan, pool)) = built.map_err(|error| PlanError::Suite(error.to_string()))? else {
      return Ok(TestPlan::default());
    };
    *self.pool.lock().unwrap_or_else(PoisonError::into_inner) = Some(pool);
    Ok(plan)
  }

  /// Finds them again for each cycle of `--watch` and `--ui`.
  pub(super) fn factory(self: Box<Self>, of_projects: ProjectPlans) -> WatchPlanFactory {
    let suite: Arc<Self> = Arc::from(self);
    let planned = std::sync::atomic::AtomicBool::new(false);
    Box::new(move |changed| {
      let (suite, of_projects) = (Arc::clone(&suite), of_projects.clone());
      let again = planned.swap(true, std::sync::atomic::Ordering::Relaxed);
      Box::pin(async move {
        match suite.cycle(changed.as_deref(), again).await {
          Ok(plans) => {
            of_projects.set(plans.per_project);
            PlanBuild::ok(plans.shared)
          },
          Err(error) => PlanBuild::failed(TestPlan::default(), error.to_string()),
        }
      })
    })
  }

  async fn cycle(&self, changed: Option<&[PathBuf]>, again: bool) -> Result<BddPlans, PlanError> {
    // The fixtures of the last cycle's workers end before its realms do.
    tear_down(&self.pool).await;
    if again {
      set_extensions(&(self.reload)().await.map_err(PlanError::Suite)?);
    }
    Box::pin(self.plans(changed)).await
  }
}
