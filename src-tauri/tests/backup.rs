//! Integration tests for the backup (BAK spec): the portfolio saved to one file, replaced by
//! a file or by a copy this computer keeps, and put aside first.
//!
//! Exercises the full stack through the public `folioneer_lib` API — `BackupUseCase`,
//! `PortfolioStore`, the services — over a real SQLite file per computer. The only stand-in is
//! the AI agents' port. The portfolios are invented data. That a restored portfolio gives the
//! same figures is `golden_portfolio.rs`'s.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::TradeOp;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use folioneer_lib::context::asset::{
    AssetClass, AssetError, AssetPrice, AssetPriceRepository, AssetPriceSource, CreateAssetDTO,
    SqliteAssetPriceRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::core::{Database, PortfolioStore, SideEffectEventBus};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::shared::infrastructure::container::AppContainer;
use folioneer_lib::use_cases::files::backup::{
    BackupError, BackupSummary, BackupUseCase, KeptCopy, KeptCopyOrigin, RestoreSource,
};
use folioneer_lib::use_cases::shared::agents_connected::{AgentsConnected, AgentsKeptOut};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{ConnectOptions, Connection, SqlitePool};

const VERSION: &str = "0.29.0";

struct NoAgent;
struct Nobody;
impl AgentsKeptOut for Nobody {}

#[async_trait::async_trait]
impl AgentsConnected for NoAgent {
    fn names(&self) -> Vec<String> {
        Vec::new()
    }
    async fn end_sessions(&self) {}

    async fn disconnect(&self) -> Box<dyn AgentsKeptOut> {
        Box::new(Nobody)
    }
}

/// Folioneer on one computer.
struct Computer {
    folder: tempfile::TempDir,
    pool: SqlitePool,
    services: AppContainer,
    backup: BackupUseCase,
}

async fn computer() -> Computer {
    computer_running(VERSION).await
}

async fn computer_running(version: &'static str) -> Computer {
    let folder = tempfile::tempdir().expect("data folder");
    let pool = Database::new(folder.path().to_path_buf())
        .await
        .expect("portfolio")
        .pool;
    let store = PortfolioStore::new(pool.clone(), folder.path().to_path_buf(), version);
    Computer {
        services: AppContainer::for_headless(pool.clone()),
        backup: BackupUseCase::new(
            Arc::new(store),
            Arc::new(NoAgent),
            Arc::new(SideEffectEventBus::new()),
        ),
        pool,
        folder,
    }
}

impl Computer {
    /// An account that holds `transactions` deposits, the last on `2026-03-{transactions}`.
    async fn add_account(&self, name: &str, transactions: u32) -> String {
        let accounts = &self.services.account_service;
        self.services
            .asset_service
            .seed_cash_asset("EUR")
            .await
            .expect("cash");
        let account = accounts
            .create(name.into(), "Bank".into(), "EUR".into(), true)
            .await
            .expect("account")
            .id;
        for day in 1..=transactions {
            self.deposit(&account, &format!("2026-03-{day:02}")).await;
        }
        account
    }

    async fn deposit(&self, account: &str, date: &str) {
        self.services
            .account_service
            .record_deposit(
                account,
                EntryDate::on_the_day(day(date)),
                1_000_000_000,
                None,
            )
            .await
            .expect("deposit");
    }

    async fn add_asset(&self, name: &str) -> String {
        self.services
            .asset_service
            .create_asset(CreateAssetDTO {
                kind: None,
                name: name.into(),
                reference: name.to_uppercase(),
                isin: None,
                class: AssetClass::Stocks,
                currency: "EUR".into(),
                risk_level: 3,
                category_id: SYSTEM_CATEGORY_ID.into(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .expect("asset")
            .id
    }

    async fn save(&self) -> (tempfile::TempDir, PathBuf) {
        let key = tempfile::tempdir().expect("chosen folder");
        let report = self.backup.save(key.path()).await.expect("saved");
        (key, PathBuf::from(report.written_to))
    }

    async fn restore(&self, file: &Path) -> Result<bool, BackupError> {
        self.backup
            .restore(&from(file))
            .await
            .map(|report| report.put_aside)
    }

    /// Restores the kept copy at `position` of the list.
    async fn restore_kept(&self, position: usize) {
        let id = self.kept()[position].id.clone();
        self.backup
            .restore(&RestoreSource::KeptCopy { id })
            .await
            .expect("restored");
    }

    /// Starts this version on the portfolio `last` opened before: an update.
    async fn start_after(&self, last: &str) {
        sqlx::query("UPDATE portfolio_settings SET value = ? WHERE name = 'last_opened_by'")
            .bind(last)
            .execute(&self.pool)
            .await
            .expect("last version");
        Database::new(self.folder.path().to_path_buf())
            .await
            .expect("started");
    }

    /// The copies kept on this computer, as the window lists them.
    fn kept(&self) -> Vec<KeptCopy> {
        self.backup.kept_copies().expect("listed")
    }

    /// Whether the portfolio counts as saved to a backup (FST-014).
    async fn was_backed_up(&self) -> bool {
        PortfolioStore::new(self.pool.clone(), self.folder.path().into(), VERSION)
            .was_backed_up()
            .await
            .expect("read")
    }

    async fn accounts(&self) -> Vec<String> {
        let mut names: Vec<String> = sqlx::query_scalar("SELECT name FROM accounts")
            .fetch_all(&self.pool)
            .await
            .expect("accounts");
        names.sort();
        names
    }

    /// Every row of the portfolio (BAK-010), as text: what a restore must bring back.
    async fn content(&self) -> Vec<String> {
        const NOT_THE_PORTFOLIO: [&str; 7] = [
            "_sqlx_migrations",
            "import_mapper_choices",
            "price_fetch_failures",
            "price_fetch_log",
            "profile_in_use",
            "scheduled_fetch_configuration",
            "scheduled_fetch_runs",
        ];
        let tables: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        )
        .fetch_all(&self.pool)
        .await
        .expect("tables");
        let mut rows = Vec::new();
        for table in tables {
            if NOT_THE_PORTFOLIO.contains(&table.as_str()) {
                continue;
            }
            let columns: Vec<String> = sqlx::query_scalar("SELECT name FROM pragma_table_info(?)")
                .bind(&table)
                .fetch_all(&self.pool)
                .await
                .expect("columns");
            let quoted: Vec<String> = columns.iter().map(|c| format!("quote(\"{c}\")")).collect();
            let read: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT '{table}: ' || {} FROM \"{table}\"",
                quoted.join(" || ', ' || ")
            )))
            .fetch_all(&self.pool)
            .await
            .expect("rows");
            rows.extend(
                read.into_iter()
                    .filter(|row| !row.contains("last_opened_by") && !row.contains("backed_up")),
            );
        }
        rows.sort();
        rows
    }
}

fn from(file: &Path) -> RestoreSource {
    RestoreSource::File {
        path: file.to_string_lossy().into_owned(),
    }
}

async fn open(file: &Path) -> SqliteConnection {
    SqliteConnectOptions::new()
        .filename(file)
        .create_if_missing(true)
        .connect()
        .await
        .expect("opened")
}

/// Runs `statements` on the portfolio kept in `file`, as another version could have.
async fn rewrite(file: &Path, statements: &'static str) {
    let mut conn = open(file).await;
    sqlx::raw_sql(statements)
        .execute(&mut conn)
        .await
        .expect("rewritten");
    conn.close().await.expect("closed");
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .expect("folder")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

// BAK-S1 — a wrong file restored by mistake, then the portfolio put aside: everything is back;
// both summaries are told first, and telling them changes nothing (BAK-020).
#[tokio::test]
async fn bak_s1_the_portfolio_put_aside_is_restored_whole() {
    let ana = computer().await;
    ana.add_account("PEA", 2).await;
    let (_key, old) = ana.save().await;
    ana.add_account("CTO", 5).await;
    let before = ana.content().await;

    let compared = ana.backup.compare(&from(&old)).await.expect("compared");
    assert_eq!(ana.content().await, before);
    assert!(compared.puts_aside);
    assert_eq!(
        compared.in_place,
        BackupSummary {
            app_version: Some(env!("CARGO_PKG_VERSION").into()),
            accounts: 2,
            transactions: 7,
            latest_transaction: Some("2026-03-05".into()),
        }
    );
    assert_eq!(
        (
            compared.restored.accounts,
            compared.restored.transactions,
            compared.restored.latest_transaction.as_deref()
        ),
        (1, 2, Some("2026-03-02"))
    );

    let put_aside = ana.restore(&old).await.expect("restored");
    assert!(put_aside);
    assert_eq!(ana.accounts().await, ["PEA"]);

    ana.restore_kept(0).await;
    assert_eq!(ana.content().await, before);
}

// BAK-S3 — the three latest portfolios put aside are kept, latest first (BAK-030, BAK-031).
#[tokio::test]
async fn bak_s3_only_the_last_three_put_aside_are_kept() {
    let wrong = computer().await;
    wrong.add_account("Wrong", 1).await;
    let (_key, file) = wrong.save().await;
    let ana = computer().await;
    ana.add_account("Original", 3).await;

    for _ in 0..3 {
        ana.restore(&file).await.expect("restored");
    }
    let kept = ana.kept();
    assert_eq!(kept.len(), 3);
    assert!(kept
        .windows(2)
        .all(|pair| pair[0].made_at > pair[1].made_at));
    ana.restore(&file).await.expect("restored");

    let kept = ana.kept();
    assert_eq!(kept.len(), 3);
    assert!(kept
        .iter()
        .all(|copy| copy.origin == KeptCopyOrigin::PutAside));
    for copy in kept {
        let compared = ana
            .backup
            .compare(&RestoreSource::KeptCopy { id: copy.id })
            .await
            .expect("compared");
        assert_eq!(compared.restored.transactions, 1, "Ana's own had three");
    }
}

// BAK-031 — the portfolio just put aside is kept, even when the clock went back.
#[tokio::test]
async fn bak_031_the_portfolio_just_put_aside_is_never_the_one_deleted() {
    let wrong = computer().await;
    wrong.add_account("Wrong", 1).await;
    let (_key, file) = wrong.save().await;
    let ana = computer().await;
    ana.add_account("Original", 3).await;
    for _ in 0..3 {
        ana.restore(&file).await.expect("restored");
    }
    let put_aside = ana.folder.path().join("put-aside");
    for name in names_in(&put_aside) {
        let (version, stamp) = name.rsplit_once('-').expect("stamped");
        let later = format!("{version}-2999{}", &stamp[4..]);
        std::fs::rename(put_aside.join(&name), put_aside.join(later)).expect("later");
    }

    ana.restore(&file).await.expect("restored");

    let kept = names_in(&put_aside);
    assert_eq!(kept.len(), 3);
    assert_eq!(kept.iter().filter(|name| name.contains("2999")).count(), 2);
}

// BAK-S4, BAK-032 — updates after a wrong file never delete the portfolio put aside, and
// restores never delete the copies the updates made.
#[tokio::test]
async fn bak_s4_updates_and_restores_keep_their_own_copies() {
    let wrong = computer().await;
    wrong.add_account("Wrong", 1).await;
    let (_key, file) = wrong.save().await;
    let ana = computer().await;
    ana.add_account("PEA", 2).await;
    let before = ana.content().await;
    ana.restore(&file).await.expect("restored");

    for version in ["0.1.0", "0.2.0", "0.3.0"] {
        ana.start_after(version).await;
    }
    let versions = |kept: Vec<KeptCopy>| -> Vec<String> {
        kept.into_iter()
            .filter(|copy| copy.origin == KeptCopyOrigin::BeforeUpdate)
            .filter_map(|copy| copy.app_version)
            .collect()
    };
    let kept = ana.kept();
    assert_eq!(kept.len(), 3);
    assert_eq!(kept[0].origin, KeptCopyOrigin::PutAside);
    assert_eq!(versions(kept), ["0.3.0", "0.2.0"]);

    ana.restore_kept(0).await;
    assert_eq!(ana.content().await, before);
    for _ in 0..4 {
        ana.restore(&file).await.expect("restored");
    }
    assert_eq!(versions(ana.kept()), ["0.3.0", "0.2.0"]);
}

// BAK-S5 — the copy made before an update is restored like a file, and what came after it is
// put aside (BAK-021); UPD-S7 — so is the portfolio a version is gone back with.
#[tokio::test]
async fn bak_s5_the_copy_made_before_an_update_is_restored() {
    let ana = computer().await;
    let account = ana.add_account("PEA", 2).await;
    let before = ana.content().await;
    ana.start_after("0.1.0").await;
    ana.deposit(&account, "2026-04-01").await;
    // FST-014-E2 — an update's copy is no backup.
    assert!(!ana.was_backed_up().await);

    let kept = ana.kept();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].origin, KeptCopyOrigin::BeforeUpdate);
    assert_eq!(kept[0].app_version.as_deref(), Some("0.1.0"));
    ana.restore_kept(0).await;

    assert_eq!(ana.content().await, before);
    let kept = ana.kept();
    assert_eq!(
        kept.iter().map(|copy| copy.origin).collect::<Vec<_>>(),
        [KeptCopyOrigin::PutAside, KeptCopyOrigin::BeforeUpdate]
    );
    let put_aside = ana
        .backup
        .compare(&RestoreSource::KeptCopy {
            id: kept[0].id.clone(),
        })
        .await
        .expect("compared");
    assert_eq!(put_aside.restored.transactions, 3);
}

// BAK-S6 — the portfolio cannot be put aside: nothing is replaced.
#[tokio::test]
async fn bak_s6_nothing_is_replaced_before_it_is_put_aside() {
    let other = computer().await;
    other.add_account("Other", 1).await;
    let (_key, file) = other.save().await;
    let ana = computer().await;
    ana.add_account("PEA", 2).await;
    let before = ana.content().await;
    // A file where the folder goes: no copy can be written there.
    std::fs::write(ana.folder.path().join("put-aside"), "").expect("file");

    assert_eq!(ana.restore(&file).await, Err(BackupError::NotPutAside));

    assert_eq!(ana.content().await, before);
}

// BAK-S18 (BAK-034) — no room even to read the backup apart: it is told so, on its summary as
// on its restore, and nothing changes.
#[tokio::test]
async fn bak_s18_a_backup_that_cannot_be_copied_apart_is_told_so() {
    let other = computer().await;
    other.add_account("Other", 1).await;
    let (_key, file) = other.save().await;
    let ines = computer().await;
    ines.add_account("PEA", 2).await;
    let before = ines.content().await;
    // A file where the folder goes: no copy can be written there.
    std::fs::write(ines.folder.path().join("restoring"), "").expect("file");

    let compared = ines.backup.compare(&from(&file)).await;
    assert_eq!(compared.map(|_| ()), Err(BackupError::NotCopied));
    assert_eq!(ines.restore(&file).await, Err(BackupError::NotCopied));

    assert_eq!(ines.content().await, before);
}

// BAK-S7 — on a new computer the whole portfolio is there, every profile included; nothing
// was put aside, as nothing was there (BAK-023); it counts as opened by the version running
// there (BAK-025), and as saved (FST-014-E3).
#[tokio::test]
async fn bak_s7_a_new_computer_gets_the_whole_portfolio() {
    let ana = computer().await;
    let account = ana.add_account("PEA", 2).await;
    let etf = ana.add_asset("World ETF").await;
    ana.services
        .asset_service
        .record_asset_price(&etf, day("2026-03-03"), 42.5)
        .await
        .expect("price");
    ana.services
        .account_service
        .buy_holding(
            &account,
            TradeOp {
                asset_id: etf,
                date: EntryDate::on_the_day(day("2026-03-03")),
                quantity: from_surface(3_000_000),
                unit_price: 42_500_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("purchase");
    ana.services
        .currency_service
        .declare_currency_pair("USD".into(), "EUR".into())
        .await
        .expect("pair");
    ana.services
        .currency_service
        .record_currency_rate("USD".into(), "EUR".into(), day("2026-03-03"), 930_000)
        .await
        .expect("rate");
    sqlx::raw_sql(
        "INSERT INTO profiles (id, name) VALUES ('p-2', 'Parent');
         INSERT INTO accounts (id, name, profile_id) VALUES ('a-2', 'Livret', 'p-2');",
    )
    .execute(&ana.pool)
    .await
    .expect("second profile");
    let (_key, file) = ana.save().await;

    let new = computer_running("0.30.0").await;
    let compared = new.backup.compare(&from(&file)).await.expect("compared");
    assert!(!compared.puts_aside);
    let put_aside = new.restore(&file).await.expect("restored");
    assert!(!put_aside);

    assert_eq!(new.content().await, ana.content().await);
    assert_eq!(new.accounts().await, ["Livret", "PEA"]);
    assert!(new.kept().is_empty());
    let compared = new.backup.compare(&from(&file)).await.expect("compared");
    assert_eq!(compared.in_place.app_version.as_deref(), Some("0.30.0"));
    assert!(new.was_backed_up().await);
}

// BAK-S8, BAK-011 — what is the computer's is not in the file, and stays on the computer
// restored to.
#[tokio::test]
async fn bak_s8_what_is_the_computers_does_not_follow() {
    const THE_COMPUTERS: &str = "SELECT 'profile ' || profile_id FROM profile_in_use
         UNION ALL SELECT 'fetched ' || last_completed_at FROM price_fetch_log
         UNION ALL SELECT 'mapper ' || folder || mapper_id FROM import_mapper_choices
         UNION ALL SELECT 'schedule ' || enabled || trigger_time FROM scheduled_fetch_configuration
         UNION ALL SELECT 'run ' || trigger_date || outcome FROM scheduled_fetch_runs
         UNION ALL SELECT 'failed ' || asset_id FROM price_fetch_failures";
    async fn the_computers(conn: &mut SqliteConnection) -> Vec<String> {
        sqlx::query_scalar(THE_COMPUTERS)
            .fetch_all(conn)
            .await
            .expect("read")
    }
    async fn settle(computer: &Computer, mark: &str) {
        let asset = computer.add_asset(mark).await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "INSERT OR REPLACE INTO profile_in_use (id, profile_id) VALUES (1, '{mark}');
             INSERT OR REPLACE INTO price_fetch_log (id, last_completed_at) VALUES (1, '{mark}');
             INSERT INTO import_mapper_choices (folder, mapper_id) VALUES ('{mark}', 'own');
             UPDATE scheduled_fetch_configuration SET enabled = 1, trigger_time = '07:15';
             INSERT INTO scheduled_fetch_runs
                 (id, executed_at, trigger_date, outcome, updated_count, skipped_count)
                 VALUES ('{mark}', '2026-03-01T07:15:00', '2026-03-01', '{mark}', 1, 0);
             INSERT INTO price_fetch_failures (asset_id, reason, failed_at)
                 VALUES ('{asset}', 'NoData', '2026-03-01');"
        )))
        .execute(&computer.pool)
        .await
        .expect("settled");
    }
    let ana = computer().await;
    settle(&ana, "ana").await;
    let (_key, file) = ana.save().await;
    assert!(the_computers(&mut open(&file).await).await.is_empty());

    let new = computer().await;
    settle(&new, "new").await;
    let mut conn = new.pool.acquire().await.expect("connection");
    let before = the_computers(&mut conn).await;
    new.restore(&file).await.expect("restored");

    // The failure of an asset that is no longer there goes with it.
    assert_eq!(before.len(), 6);
    assert_eq!(the_computers(&mut conn).await, before[..5]);
}

// BAK-S9 — what an older version kept in another form is brought up to date, the file left
// as it was (BAK-025): a quantity kept in millionths then, in hundred-millionths now.
#[tokio::test]
async fn bak_s9_an_older_versions_backup_is_brought_up_to_date() {
    let key = tempfile::tempdir().expect("folder");
    let old = key.path().join("old.folioneer");
    let mut conn = open(&old).await;
    sqlx::migrate!("./migrations")
        .run_to(202611010001, &mut conn)
        .await
        .expect("the older form");
    sqlx::raw_sql(
        "INSERT INTO accounts (id, name) VALUES ('a-1', 'PEA');
         INSERT INTO assets (id, name, reference, asset_class, currency, risk_level)
             VALUES ('etf', 'World ETF', 'CW8', 'ETF', 'EUR', 3);
         INSERT INTO transactions
             (id, account_id, asset_id, date, quantity, unit_price, exchange_rate, total_amount)
             VALUES ('t-1', 'a-1', 'etf', '2025-12-01', 5000000, 42000000, 1000000, 210000000);
         INSERT INTO holdings (id, account_id, asset_id, quantity, average_price)
             VALUES ('h-1', 'a-1', 'etf', 5000000, 42000000);",
    )
    .execute(&mut conn)
    .await
    .expect("an old portfolio");
    conn.close().await.expect("closed");
    let written = std::fs::read(&old).expect("file");
    // As on a read-only drive.
    let mut permissions = std::fs::metadata(&old).expect("file").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&old, permissions).expect("read-only");

    let marc = computer().await;
    let compared = marc.backup.compare(&from(&old)).await.expect("compared");
    assert_eq!(compared.restored.app_version, None, "not kept then");
    marc.restore(&old).await.expect("restored");

    let held = marc
        .services
        .account_service
        .get_holdings_for_account("a-1")
        .await
        .expect("holdings");
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].quantity, from_surface(5_000_000));
    let after = std::fs::read(&old).expect("file");
    assert_eq!(after, written);
}

// BAK-S10, BAK-S11 — a newer version's backup is refused when it keeps its data in a form not
// known here, and the refusal names that version; with the same form it is restored.
#[tokio::test]
async fn bak_s10_s11_a_newer_versions_backup_is_refused_for_its_form_only() {
    let other = computer().await;
    other.add_account("Other", 1).await;
    let (_key, file) = other.save().await;
    rewrite(
        &file,
        "UPDATE portfolio_settings SET value = '9.9.9' WHERE name = 'last_opened_by'",
    )
    .await;
    let marc = computer().await;
    marc.add_account("PEA", 2).await;

    marc.restore(&file).await.expect("the same form");
    assert_eq!(marc.accounts().await, ["Other"]);

    rewrite(
        &file,
        "ALTER TABLE accounts RENAME TO accounts_of_tomorrow;
         INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
             VALUES (299912310001, 'of tomorrow', 1, x'00', 0);",
    )
    .await;
    marc.restore_kept(0).await;
    let refused = Err(BackupError::NewerVersion {
        version: Some("9.9.9".into()),
    });
    assert_eq!(
        marc.backup.compare(&from(&file)).await.map(|_| true),
        refused
    );
    assert_eq!(marc.restore(&file).await, refused);
    assert_eq!(marc.accounts().await, ["PEA"]);
}

// BAK-S12, BAK-022 — a file cut short, one that is no portfolio, one that is gone: refused,
// the portfolio untouched and nothing left of the attempt.
#[tokio::test]
async fn bak_s12_a_damaged_file_is_refused() {
    let marc = computer().await;
    marc.add_account("PEA", 28).await;
    let before = marc.content().await;
    let (key, file) = marc.save().await;
    let whole = std::fs::read(&file).expect("file");
    let cut = key.path().join("cut.folioneer");
    std::fs::write(&cut, &whole[..whole.len() / 2]).expect("cut");
    let spoilt = key.path().join("spoilt.folioneer");
    let mut bytes = whole.clone();
    let middle = bytes.len() / 2;
    bytes[middle..middle + 8192].fill(0xA5);
    std::fs::write(&spoilt, bytes).expect("spoilt");
    let text = key.path().join("text.folioneer");
    std::fs::write(&text, "accounts: 4").expect("text");
    let empty = key.path().join("empty.folioneer");
    std::fs::write(&empty, "").expect("empty");
    let another = key.path().join("another.folioneer");
    rewrite(&another, "CREATE TABLE recipes (id TEXT);").await;

    for refused in [cut, spoilt, text, empty, another, key.path().join("gone")] {
        assert_eq!(
            marc.restore(&refused).await,
            Err(BackupError::Unreadable),
            "{refused:?}"
        );
    }
    assert_eq!(
        marc.backup
            .compare(&RestoreSource::KeptCopy {
                id: "put-aside/../portfolio".into()
            })
            .await,
        Err(BackupError::CopyGone)
    );

    assert_eq!(marc.content().await, before);
    assert!(marc.kept().is_empty());
    assert!(names_in(&marc.folder.path().join("restoring")).is_empty());
}

// BAK-S13 — a save that fails leaves nothing that looks like a backup, and a folder that is
// not there is refused; the portfolio does not count as saved (FST-014).
#[tokio::test]
async fn bak_s13_a_failed_save_leaves_nothing() {
    let marc = computer().await;
    let key = tempfile::tempdir().expect("folder");
    assert_eq!(
        marc.backup.save(&key.path().join("missing")).await,
        Err(BackupError::FolderUnavailable)
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let allow = |mode| {
            std::fs::set_permissions(key.path(), std::fs::Permissions::from_mode(mode))
                .expect("permissions");
        };
        allow(0o555);
        let refused = marc.backup.save(key.path()).await;
        allow(0o755);
        assert_eq!(refused, Err(BackupError::WriteFailed));
    }
    assert!(names_in(key.path()).is_empty());
    assert!(!marc.was_backed_up().await);

    // FST-014-E1 — saved, it counts.
    marc.save().await;
    assert!(marc.was_backed_up().await);
}

// BAK-S14 — the second backup of a day is numbered beside the first, which is as it was.
#[tokio::test]
async fn bak_s14_two_backups_on_the_same_day() {
    let marc = computer().await;
    let account = marc.add_account("PEA", 1).await;
    let key = tempfile::tempdir().expect("folder");
    marc.backup.save(key.path()).await.expect("saved");
    marc.deposit(&account, "2026-03-02").await;
    marc.backup.save(key.path()).await.expect("saved");

    let today = jiff::ZonedDateTime::now().date();
    let first = format!("folioneer-backup-v{VERSION}-{today}.folioneer");
    let second = format!("folioneer-backup-v{VERSION}-{today} (2).folioneer");
    assert_eq!(names_in(key.path()), [second.clone(), first.clone()]);
    for (file, transactions) in [(first, 1), (second, 2)] {
        let compared = marc
            .backup
            .compare(&from(&key.path().join(file)))
            .await
            .expect("compared");
        assert_eq!(compared.restored.transactions, transactions);
    }
}

// BAK-S17, BAK-024 — a restore that stops half-way leaves the portfolio whole, and does not
// count among the ones put aside.
#[tokio::test]
async fn bak_s17_a_restore_that_stops_half_way_changes_nothing() {
    let marc = computer().await;
    marc.add_account("PEA", 2).await;
    let (_key, file) = marc.save().await;
    marc.add_account("CTO", 2).await;
    let before = marc.content().await;
    // One table refuses what it is given, once others were replaced.
    sqlx::raw_sql(
        "CREATE TRIGGER stops BEFORE INSERT ON transactions
         BEGIN SELECT RAISE(ABORT, 'stopped'); END;",
    )
    .execute(&marc.pool)
    .await
    .expect("trigger");

    assert_eq!(marc.restore(&file).await, Err(BackupError::NotReplaced));

    assert_eq!(marc.content().await, before);
    assert!(marc.kept().is_empty());
    // The portfolio can still be written to: nothing holds it.
    sqlx::query("DROP TRIGGER stops")
        .execute(&marc.pool)
        .await
        .expect("dropped");
    marc.restore(&file).await.expect("restored");
}

// BAK-028 — a price a fetch brings after the restore is kept for an asset the restored
// portfolio holds, and refused for one it does not.
#[tokio::test]
async fn bak_028_a_late_price_is_kept_for_the_assets_held() {
    let marc = computer().await;
    let held = marc.add_asset("Held").await;
    let (_key, file) = marc.save().await;
    let gone = marc.add_asset("Gone").await;
    marc.restore(&file).await.expect("restored");

    let prices = SqliteAssetPriceRepository::new(marc.pool.clone());
    let late = |asset: &str| {
        prices.upsert(AssetPrice::restore(
            asset.to_string(),
            day("2026-03-03"),
            42_000_000,
            AssetPriceSource::Manual,
        ))
    };
    late(&held).await.expect("kept");
    assert!(late(&gone).await.is_err());
    assert!(matches!(
        marc.services
            .asset_service
            .record_asset_price(&gone, day("2026-03-03"), 42.0)
            .await,
        Err(AssetError::AssetNotFound { .. })
    ));
}
