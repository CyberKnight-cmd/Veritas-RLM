use runtime::deadline::{within, Budget, BudgetCfg};
use std::time::Duration;
use tokio::time::Instant;

#[test]
fn budget_20s() {
    let start = Instant::now();
    let b = Budget::new(start, Duration::from_secs(20), &BudgetCfg::default());
    assert_eq!(b.t_stop_plan - start, Duration::from_millis(12_500));
    assert_eq!(b.t_cut - start, Duration::from_millis(18_500));
    assert_eq!(b.deadline - start, Duration::from_secs(20));
}

#[test]
fn budget_3s_clamps() {
    let start = Instant::now();
    let b = Budget::new(start, Duration::from_secs(3), &BudgetCfg::default());
    assert_eq!(b.t_stop_plan, start);
    assert_eq!(b.t_cut - start, Duration::from_millis(1_500));
}

#[test]
fn left_saturates() {
    let start = Instant::now();
    let b = Budget::new(start, Duration::from_secs(3), &BudgetCfg::default());
    assert_eq!(b.left(start - Duration::from_secs(1)), Duration::ZERO);
}

#[tokio::test]
async fn within_times_out() {
    let t = Instant::now();
    let r = within(t + Duration::from_millis(50), tokio::time::sleep(Duration::from_secs(1))).await;
    assert!(r.is_none());
    assert!(t.elapsed() < Duration::from_millis(100));
}
