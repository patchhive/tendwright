//! Which jobs run in this process right now. Tendwright's front page shows them.

use chrono::Utc;
use serde::Serialize;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex, MutexGuard,
};

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize)]
pub struct Job {
    #[serde(skip)]
    number: u64,
    pub product: &'static str,
    /// Empty for a job that is not about one repository.
    pub repository: Option<String>,
    pub started_at: String,
}

/// The job lasts as long as this value does, however the work ends.
#[must_use = "the job ends when this is dropped"]
pub struct Working(u64);

/// Say that `product` has started a job.
pub fn begin(product: &'static str, repository: Option<&str>) -> Working {
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    jobs().push(Job {
        number,
        product,
        repository: repository.map(str::to_owned),
        started_at: Utc::now().to_rfc3339(),
    });
    Working(number)
}

/// Every job that has not ended, oldest first.
pub fn current() -> Vec<Job> {
    jobs().clone()
}

fn jobs() -> MutexGuard<'static, Vec<Job>> {
    JOBS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Drop for Working {
    fn drop(&mut self) {
        jobs().retain(|job| job.number != self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_is_listed_until_it_ends() {
        let mine = || {
            current()
                .into_iter()
                .filter(|job| job.product == "activity-test")
                .map(|job| job.repository)
                .collect::<Vec<_>>()
        };
        let first = begin("activity-test", Some("acme/calc"));
        let second = begin("activity-test", None);
        assert_eq!(mine(), [Some("acme/calc".to_owned()), None]);
        drop(first);
        assert_eq!(mine(), [None]);
        let _ = std::panic::catch_unwind(move || {
            let _held = second;
            panic!("the work failed");
        });
        assert!(mine().is_empty());
    }
}
