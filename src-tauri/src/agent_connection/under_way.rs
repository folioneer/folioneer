//! The tool calls under way, so that a restore waits for the last of them (BAK-027): a
//! recording, once started, runs to its end whatever becomes of the call that asked for it
//! (AGT-049), and counts until then.

use std::future::Future;
use std::sync::Arc;

use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::context::profile::spawn_within_profile;

tokio::task_local! {
    /// The call the current work serves.
    static CALL: Arc<Call>;
}

/// How many calls are under way.
#[derive(Debug)]
pub(super) struct CallsUnderWay(watch::Sender<usize>);

impl Default for CallsUnderWay {
    fn default() -> Self {
        Self(watch::Sender::new(0))
    }
}

impl CallsUnderWay {
    /// One more call, until what is returned and every copy of it are dropped.
    pub(super) fn begin(&self) -> Arc<Call> {
        self.0.send_modify(|calls| *calls += 1);
        Arc::new(Call(self.0.clone()))
    }

    /// Waits until no call is under way.
    pub(super) async fn none_left(&self) {
        // The sender lives in `self`: the wait ends on the count alone.
        let _ = self.0.subscribe().wait_for(|calls| *calls == 0).await;
    }
}

/// A call under way.
#[derive(Debug)]
pub(super) struct Call(watch::Sender<usize>);

impl Drop for Call {
    fn drop(&mut self) {
        self.0.send_modify(|calls| *calls -= 1);
    }
}

/// Runs `work` as what `call` serves.
pub(super) async fn serving<F: Future>(call: Arc<Call>, work: F) -> F::Output {
    CALL.scope(call, work).await
}

/// AGT-049 — runs a recording to its end on a task of its own, whatever becomes of the call
/// that asked for it, which stays under way until then.
pub(super) fn spawn_until_recorded<F>(work: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let call = CALL.try_with(Arc::clone).ok();
    spawn_within_profile(async move {
        let _under_way = call;
        work.await
    })
}
