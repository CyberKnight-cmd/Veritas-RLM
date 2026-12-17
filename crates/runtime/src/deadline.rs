//! Deadline budget (SRS §5.3): stop planning, cut synthesis, return by the deadline.
use std::future::Future;
use std::time::Duration;
use tokio::time::Instant;

#[derive(Debug, Clone)]
pub struct BudgetCfg {
    pub synthesis: Duration,
    pub verify: Duration,
}

impl Default for BudgetCfg {
    fn default() -> Self {
        BudgetCfg { synthesis: Duration::from_secs(6), verify: Duration::from_millis(1_500) }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Budget {
    pub start: Instant,
    pub t_stop_plan: Instant,
    pub t_cut: Instant,
    pub deadline: Instant,
}

impl Budget {
    pub fn new(start: Instant, deadline: Duration, cfg: &BudgetCfg) -> Budget {
        let at = |reserve: Duration| start + deadline.saturating_sub(reserve);
        Budget { start, t_stop_plan: at(cfg.synthesis + cfg.verify), t_cut: at(cfg.verify), deadline: start + deadline }
    }

    /// Time left until `until`, zero if already past.
    pub fn left(&self, until: Instant) -> Duration {
        until.saturating_duration_since(Instant::now())
    }
}

/// Runs `f` until `until`; `None` if it did not finish in time (the future is dropped).
pub async fn within<F: Future>(until: Instant, f: F) -> Option<F::Output> {
    tokio::time::timeout_at(until, f).await.ok()
}
