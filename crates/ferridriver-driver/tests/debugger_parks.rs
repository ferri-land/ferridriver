//! In a program of its own: a park holds every deadline of the process, those of other tests too.

use std::time::Duration;

use ferridriver_driver::operation_budget::OperationBudget;

#[tokio::test]
async fn debugger_parks_suspend_shared_budgets_without_extending_nested_or_cleanup_limits() {
  let budget = OperationBudget::new(30).unwrap();
  let cleanup = OperationBudget::wall_clock(30).unwrap();
  budget
    .wait(async {
      let park = ferridriver_driver::pause::park();
      tokio::time::sleep(Duration::from_millis(80)).await;
      drop(park);
    })
    .await
    .unwrap();
  assert!(cleanup.remaining_ms().is_err());
  budget
    .scope(async {
      assert_eq!(OperationBudget::operation(5).unwrap().timeout_ms(), 5);
    })
    .await;
  assert!(
    budget
      .wait(tokio::time::sleep(Duration::from_millis(80)))
      .await
      .is_err()
  );
}
