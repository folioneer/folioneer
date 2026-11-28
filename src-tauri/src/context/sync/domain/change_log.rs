//! The `ChangeLogRepository` port: this device's own change log (`changes`) and the
//! enrolment-owned half of the `sync_device` singleton — the kept key (SYN-052) and the
//! logical clock (CFR-010). The enrolment methods take the live connection so the device row,
//! the first segment's changes, and every rank stamp commit together or not at all (SYN-013),
//! the way `ChangeRecorder` rides the write it describes.

use sqlx::{Sqlite, SqliteConnection, Transaction};

use crate::context::sync::domain::device::SyncDevice;
use crate::context::sync::domain::folder::SegmentChange;
use crate::context::sync::domain::tombstone::Tombstone;
use crate::context::sync::error::SyncError;
use crate::shared::domain::{LogicalTimestamp, RecordKind};

/// Persistence for the change log, the tombstones (CFR-015), and the enrolment-owned device
/// state.
#[async_trait::async_trait]
pub trait ChangeLogRepository: Send + Sync {
    /// The tombstone this device holds for `identity`, on `conn` (CFR-015).
    async fn tombstone(
        &self,
        conn: &mut SqliteConnection,
        kind: RecordKind,
        identity: &str,
    ) -> Result<Option<Tombstone>, SyncError>;

    /// Writes (or replaces) a tombstone, on `conn` (CFR-015).
    async fn upsert_tombstone(
        &self,
        conn: &mut SqliteConnection,
        tombstone: &Tombstone,
    ) -> Result<(), SyncError>;

    /// Removes the tombstone a prevailing creation or update supersedes, on `conn` (CFR-022).
    async fn clear_tombstone(
        &self,
        conn: &mut SqliteConnection,
        kind: RecordKind,
        identity: &str,
    ) -> Result<(), SyncError>;

    /// Whether this device received the state of `identity` at `at` from another device —
    /// applied, superseded, dropped or ignored — or made it itself, on `conn` (CFR-011).
    async fn was_received(
        &self,
        conn: &mut SqliteConnection,
        kind: RecordKind,
        identity: &str,
        at: &LogicalTimestamp,
    ) -> Result<bool, SyncError>;

    /// Notes that the state of `identity` at `at` was received, on `conn` (CFR-011).
    async fn note_received(
        &self,
        conn: &mut SqliteConnection,
        kind: RecordKind,
        identity: &str,
        at: &LogicalTimestamp,
    ) -> Result<(), SyncError>;

    /// Advances the logical clock to at least `at_least`, on `conn` (CFR-010: a logical
    /// timestamp is greater than every change the device has applied).
    async fn advance_logical_clock(
        &self,
        conn: &mut SqliteConnection,
        at_least: i64,
    ) -> Result<(), SyncError>;

    /// The raw bytes of the kept key (SYN-052), or `None` while sync has never been enabled.
    async fn kept_key_bytes(&self) -> Result<Option<Vec<u8>>, SyncError>;

    /// The device's logical clock (CFR-010); 0 while sync has never been enabled.
    async fn logical_clock(&self) -> Result<i64, SyncError>;

    /// This device's unpublished changes, in sequence order (SYN-060).
    async fn list_unpublished(&self, device_id: &str) -> Result<Vec<SegmentChange>, SyncError>;

    /// Marks `first_sequence..=last_sequence` published once their segment is in the folder
    /// (SYN-031/067).
    async fn mark_published(
        &self,
        device_id: &str,
        first_sequence: i64,
        last_sequence: i64,
    ) -> Result<(), SyncError>;

    /// The highest published sequence — the manifest's `latest_sequence` (SYN-037); 0 when
    /// nothing has been published.
    async fn latest_published_sequence(&self, device_id: &str) -> Result<i64, SyncError>;

    /// Opens a sync transaction — an enrolment (SYN-013), an apply (SYN-065), a rebuild —
    /// holding the write lock from its start (SYN-064).
    async fn begin(&self) -> Result<Transaction<'static, Sqlite>, SyncError>;

    /// Writes the singleton device row with its kept key and logical clock, on `conn`.
    async fn save_enrolment(
        &self,
        conn: &mut SqliteConnection,
        device: &SyncDevice,
        derived_key: &[u8],
        logical_clock: i64,
    ) -> Result<(), SyncError>;

    /// Forgets what this device kept of the other devices' history, on `conn` (SYN-071,
    /// SYN-074): every cursor, every held-back change and every conflict notice — in the
    /// enrolment's transaction, so an enrolment that fails keeps them.
    async fn forget_received_history(&self, conn: &mut SqliteConnection) -> Result<(), SyncError>;

    /// Drops every change `device_id` recorded before this enrolment, on `conn`: the first
    /// segment replays the whole portfolio instead (SYN-026), as a history numbered from 1
    /// (SYN-025).
    async fn discard_earlier_changes(
        &self,
        conn: &mut SqliteConnection,
        device_id: &str,
    ) -> Result<(), SyncError>;

    /// The next free sequence for `device_id` (SYN-025), on `conn`.
    async fn next_sequence(
        &self,
        conn: &mut SqliteConnection,
        device_id: &str,
    ) -> Result<i64, SyncError>;

    /// Appends one change already carried by a written segment, on `conn`.
    async fn append_published_change(
        &self,
        conn: &mut SqliteConnection,
        device_id: &str,
        change: &SegmentChange,
    ) -> Result<(), SyncError>;
}
