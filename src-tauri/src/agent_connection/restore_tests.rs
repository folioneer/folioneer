use std::sync::Arc;

use serde_json::json;

use super::super::end_to_end_tests::{session, workbench, Workbench};
use super::ServedAgents;
use crate::core::event_bus::Event;
use crate::core::{PortfolioStore, SideEffectEventBus};
use crate::use_cases::files::backup::{BackupUseCase, RestoreSource};

fn backup_of(
    bench: &Workbench,
    folder: &std::path::Path,
) -> (BackupUseCase, Arc<SideEffectEventBus>) {
    let bus = Arc::new(SideEffectEventBus::new());
    let backup = BackupUseCase::new(
        Arc::new(PortfolioStore::new(
            bench.pool.clone(),
            folder.to_path_buf(),
            "0.29.0",
        )),
        Arc::new(ServedAgents::new(Arc::clone(&bench.connections))),
        Arc::clone(&bus),
    );
    (backup, bus)
}

async fn transactions(bench: &Workbench) -> usize {
    let accounts = bench.accounts.get_all().await.expect("accounts");
    bench
        .accounts
        .get_all_transactions_for_account(&accounts[0].id)
        .await
        .expect("transactions")
        .len()
}

// BAK-S15, BAK-S16 — told which agent is connected, the owner may give the restore up: the
// agent goes on recording. Restored, the portfolio holds what the backup held, the copy put
// aside every recording, the agent has to ask again, and the window is told (BAK-026).
#[tokio::test(flavor = "multi_thread")]
async fn bak_s15_s16_an_agent_is_disconnected_by_a_restore_only() {
    let data_dir = tempfile::tempdir().expect("data folder");
    let key = tempfile::tempdir().expect("chosen folder");
    let bench = workbench(data_dir.path()).await;
    let (backup, bus) = backup_of(&bench, data_dir.path());
    let held = transactions(&bench).await;
    let file = RestoreSource::File {
        path: backup.save(key.path()).await.expect("saved").written_to,
    };
    let granted = session(&bench.connections).await;
    let record = || async {
        bench
            .tools
            .call(
                &granted,
                "record_deposit",
                &json!({ "account": "PEA", "date": "2026-02-01", "amount": 100 }),
            )
            .await
            .expect("recorded");
    };
    record().await;

    let compared = backup.compare(&file).await.expect("compared");
    assert_eq!(compared.connected_agents, ["claude-code"]);
    assert_eq!(bench.connections.sessions().len(), 1);
    record().await;
    assert_eq!(transactions(&bench).await, held + 2);

    let mut events = bus.subscribe();
    backup.restore(&file).await.expect("restored");

    assert!(matches!(
        events.next().await,
        Some(Event::PortfolioRestored)
    ));
    assert!(bench.connections.sessions().is_empty());
    assert_eq!(transactions(&bench).await, held);
    let kept = backup.kept_copies().expect("listed");
    let put_aside = RestoreSource::KeptCopy {
        id: kept[0].id.clone(),
    };
    backup.restore(&put_aside).await.expect("restored");
    assert_eq!(transactions(&bench).await, held + 2);
}
