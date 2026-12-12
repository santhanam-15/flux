use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::core::models::NetworkProfile;

/// Coordinates an application-wide aggregate bandwidth budget across active downloads.
///
/// Limitation: yt-dlp reads `--limit-rate` at process startup, so already-running
/// subprocesses keep their startup rate until paused/resumed, while newly started
/// or resumed jobs receive `aggregate_limit / active_count`.
#[derive(Clone)]
pub struct BandwidthManager {
    limit_kbps: Arc<RwLock<Option<u64>>>,
    profile: Arc<RwLock<NetworkProfile>>,
    active_downloads: Arc<AtomicUsize>,
}

impl BandwidthManager {
    pub fn new(initial_limit_kbps: Option<u64>, initial_profile: NetworkProfile) -> Self {
        Self {
            limit_kbps: Arc::new(RwLock::new(initial_limit_kbps)),
            profile: Arc::new(RwLock::new(initial_profile)),
            active_downloads: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub async fn set_limit(&self, limit_kbps: Option<u64>, profile: NetworkProfile) {
        *self.limit_kbps.write().await = limit_kbps;
        *self.profile.write().await = profile;
    }

    pub async fn get_limit_kbps(&self) -> Option<u64> {
        *self.limit_kbps.read().await
    }

    pub fn register_active(&self) -> usize {
        self.active_downloads.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn unregister_active(&self) -> usize {
        let prev = self.active_downloads.fetch_sub(1, Ordering::SeqCst);
        prev.saturating_sub(1)
    }

    /// Computes the per-job `--limit-rate` string (e.g. "2560K") for a job starting now.
    pub async fn per_job_rate_arg(&self, active_slots: usize) -> Option<String> {
        let limit = *self.limit_kbps.read().await;
        limit.map(|total_kbps| {
            let divisor = active_slots.max(1) as u64;
            let share = (total_kbps / divisor).max(64);
            format!("{share}K")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn divides_aggregate_limit_across_active_jobs() {
        let mgr = BandwidthManager::new(Some(5120), NetworkProfile::Balanced);
        assert_eq!(mgr.per_job_rate_arg(1).await.as_deref(), Some("5120K"));
        assert_eq!(mgr.per_job_rate_arg(2).await.as_deref(), Some("2560K"));
        assert_eq!(mgr.per_job_rate_arg(4).await.as_deref(), Some("1280K"));
    }
}

