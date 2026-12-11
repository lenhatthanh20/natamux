//! The small types of `stale.rs`: the wait after a failed read, and the body of a part's message.

use natamux_proto::agents::activity::{TaskActivity, TaskUsage};
use natamux_proto::tasks::job::Job;
use serde::Deserialize;
use tokio::time::Instant;

use crate::terminals::backoff::reconnect_delay;

/// The wait before a part is read again after a read that did not get an answer.
#[derive(Clone, Copy)]
pub(crate) struct Retry {
    pub(crate) tries: u32,
    pub(crate) not_before: Instant,
}

impl Retry {
    /// The wait after one more read with no answer.
    pub(crate) fn after(before: Option<Retry>) -> Retry {
        let tries = before.map_or(0, |retry| retry.tries);
        Retry {
            tries: tries.saturating_add(1),
            not_before: Instant::now() + reconnect_delay(tries, fastrand::f64()),
        }
    }
}

/// The data an `activity.changed`, `usage.changed` or `jobs.changed` carries. The daemon builds
/// it from the same state as the GET of that part (`DaemonMessage::to_json`): one task's whole
/// activity or usage, or every job.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PartBody {
    pub(crate) task_id: Option<String>,
    pub(crate) activity: Option<TaskActivity>,
    pub(crate) usage: Option<TaskUsage>,
    pub(crate) jobs: Option<Vec<Job>>,
}

impl PartBody {
    pub(crate) fn of(text: &str) -> Option<PartBody> {
        serde_json::from_str(text).ok()
    }
}
