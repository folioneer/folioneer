use super::*;
use crate::context::account::domain::MockSplitMarkRepository;
use crate::core::log_lines::{LogLines, LogLinesLayer};
use chrono::Utc;
use tracing::instrument::WithSubscriber;
use tracing_subscriber::prelude::*;

fn mark() -> SplitMark {
    SplitMark::new("account", "asset", "2026-06-12".parse().expect("a date"))
}

/// What `keep` then `remove` write in the log, over a repository that fails or not.
async fn logged(fails: bool) -> Vec<String> {
    let mut marks = MockSplitMarkRepository::new();
    let done = move || {
        if fails {
            Err(anyhow::anyhow!("the disk is full"))
        } else {
            Ok(())
        }
    };
    marks.expect_keep().returning(move |_| done());
    marks
        .expect_remove()
        .returning(move |_| done().map(|()| true));
    let service = SplitMarkService::new(Box::new(marks));
    let folder = tempfile::tempdir().expect("folder");
    let layer = LogLinesLayer::open(folder.path()).expect("log");
    async {
        assert_eq!(service.keep(&mark()).await.is_err(), fails);
        assert_eq!(service.remove(&mark()).await.is_err(), fails);
    }
    .with_subscriber(tracing_subscriber::registry().with(layer))
    .await;
    LogLines::new(folder.path())
        .latest(10, Utc::now())
        .expect("lines")
        .into_iter()
        .map(|line| line.text)
        .collect()
}

// #1217 — a mark is said kept, or removed, once it is written.
#[tokio::test]
async fn a_mark_written_is_said_so() {
    assert_eq!(
        logged(false).await,
        ["split mark kept", "split mark removed"]
    );
}

// #1217 — a write that fails is told as a failure, never as a success first.
#[tokio::test]
async fn a_mark_that_could_not_be_written_is_not_said_kept_nor_removed() {
    let failed = "split marks: repository failure";
    assert_eq!(logged(true).await, [failed, failed]);
}
