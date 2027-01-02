use super::*;
use crate::command_line::args::{parse, Invocation};
use crate::command_line::output::{REFUSED, WRONG_USAGE};
use crate::context::account::entered;
use crate::context::account::AccountEntry;
use crate::context::asset::{AssetClass, AssetKind, CreateAssetDTO};
use crate::shared::infrastructure::window_lock::WindowLock;
use crate::use_cases::portfolio::account_creation::AccountCreationUseCase;
use std::sync::Arc;
use tempfile::TempDir;

const M: i64 = 1_000_000;

/// An empty folder of its own for one test, removed when the test ends.
fn fresh_dir() -> TempDir {
    tempfile::tempdir().expect("temp dir")
}

fn command(line: &str) -> (Command, bool) {
    let args: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    match parse(&args).expect("valid command") {
        Invocation::Run { command, json } => (command, json),
        Invocation::Help(_) => panic!("help"),
    }
}

async fn run_line(dir: &TempDir, line: &str) -> Printed {
    let (command, json) = command(line);
    run_in(dir.path(), command, json).await
}

async fn asset(container: &AppContainer, name: &str, reference: &str) {
    container
        .asset_service
        .create_asset(CreateAssetDTO {
            kind: Some(AssetKind::Custom),
            name: name.to_string(),
            reference: reference.to_string(),
            isin: None,
            class: AssetClass::ETF,
            currency: "EUR".to_string(),
            risk_level: 3,
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset");
}

/// A portfolio with the account "PEA" holding 5,000 EUR of cash, and two assets:
/// "Amundi MSCI World" (CW8) and "Amundi Euro Stoxx" (C50).
async fn portfolio() -> TempDir {
    let dir = fresh_dir();
    let database = Database::new(dir.path().to_path_buf())
        .await
        .expect("database");
    let container = AppContainer::for_headless(database.pool);
    let accounts = Arc::clone(&container.account_service);
    let assets: Arc<dyn crate::context::asset::AssetServiceContract> =
        Arc::clone(&container.asset_service) as _;
    let account =
        AccountCreationUseCase::new(accounts, assets, Arc::clone(&container.transactions))
            .create_with_method(
                AccountEntry {
                    name: "PEA".to_string(),
                    bank_name: String::new(),
                    currency: "EUR".to_string(),
                    management_fees_enabled: false,
                    country: None,
                    wrapper: None,
                },
                None,
                None,
                None,
            )
            .await
            .expect("account");
    container
        .account_service
        .record_deposit(&account.id, entered("2026-01-02"), 5_000 * M, None)
        .await
        .expect("deposit");
    asset(&container, "Amundi MSCI World", "CW8").await;
    asset(&container, "Amundi Euro Stoxx", "C50").await;
    dir
}

// TRX-024B — eight decimals on a quantity.
#[tokio::test]
async fn trx_024b_a_satoshi_is_recorded_and_read_back_by_the_command_line() {
    let dir = portfolio().await;
    let bought = run_line(
        &dir,
        "holding open --account PEA --asset CW8 --quantity 0.00000001 --total-cost 1 --date 2026-02-01 --json",
    )
    .await;
    let value: serde_json::Value =
        serde_json::from_str(bought.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["transaction"]["quantity"], "0.00000001");
}

// CLI-010 / CLI-012 / CLI-020 / CLI-022 — an opening balance, a purchase and a sale are
// recorded through the window's rules; a sale above the holding is refused like the Sell
// dialog refuses it, and nothing is written.
#[tokio::test]
async fn cli_021_a_quantity_and_a_dividends_amount_read_as_decimal_text() {
    let dir = portfolio().await;

    let bought = run_line(
        &dir,
        "holding open --account PEA --asset CW8 --quantity 2.5 --total-cost 250 --date 2026-02-01 --json",
    )
    .await;
    let value: serde_json::Value =
        serde_json::from_str(bought.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["transaction"]["quantity"], "2.5");
    assert_eq!(value["transaction"]["total_amount"], "250");

    let dividend = run_line(
        &dir,
        "holding dividend --account PEA --asset CW8 --amount 12.5 --date 2026-03-01 --json",
    )
    .await;
    let value: serde_json::Value =
        serde_json::from_str(dividend.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["transaction"]["quantity"], "12.5");
}

#[tokio::test]
async fn cli_012_records_through_the_window_rules() {
    let dir = portfolio().await;

    let opened = run_line(
        &dir,
        "holding open --account pea --asset cw8 --quantity 10 --total-cost 4950 --date 2026-02-01",
    )
    .await;
    assert_eq!(opened.exit_code, RECORDED);
    assert_eq!(
        opened.stdout.as_deref(),
        Some("Recorded: opened 10 CW8 in PEA on 2026-02-01 — 4950.00 EUR")
    );

    let bought = run_line(&dir, "holding buy --account PEA --asset CW8 --quantity 2 --price 495.10 --fees 1.99 --date 2026-03-01").await;
    assert_eq!(
        bought.stdout.as_deref(),
        Some("Recorded: bought 2 CW8 in PEA on 2026-03-01 — 992.19 EUR")
    );

    let oversold = run_line(
        &dir,
        "holding sell --account PEA --asset CW8 --quantity 20 --price 500 --date 2026-04-01",
    )
    .await;
    assert_eq!(oversold.exit_code, REFUSED);
    assert_eq!(
        oversold.stderr.as_deref(),
        Some("Refused: only 12 held on that date, not 20")
    );

    let sold = run_line(
        &dir,
        "holding sell --account PEA --asset CW8 --quantity 2 --total 990 --date 2026-04-01 --json",
    )
    .await;
    assert_eq!(sold.exit_code, RECORDED);
    let value: serde_json::Value =
        serde_json::from_str(sold.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["status"], "recorded");
    assert_eq!(value["transaction"]["transaction_type"], "Sell");
    assert_eq!(value["transaction"]["total_amount"], "990");
}

// CLI-029 — a price is recorded as the owner's own, through the rules of a price: it
// replaces the one at that date, and a price of zero or a future date is refused.
#[tokio::test]
async fn cli_029_records_a_price_as_the_owners_own() {
    use crate::context::asset::AssetPriceSource;

    let dir = portfolio().await;
    let first = run_line(
        &dir,
        "asset price --asset cw8 --price 500 --date 2025-12-31",
    )
    .await;
    assert_eq!(first.exit_code, RECORDED);
    assert_eq!(
        first.stdout.as_deref(),
        Some("Recorded: price of CW8 on 2025-12-31 — 500 EUR")
    );
    let again = run_line(
        &dir,
        "asset price --asset CW8 --price 512.30 --date 2025-12-31 --json",
    )
    .await;
    let value: serde_json::Value =
        serde_json::from_str(again.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["status"], "recorded");
    assert_eq!(value["price"]["price"], "512.3");
    assert_eq!(value["price"]["source"], "Manual");

    for (line, code) in [
        (
            "asset price --asset CW8 --price 0 --date 2025-12-31 --json",
            "NotPositive",
        ),
        (
            "asset price --asset CW8 --price 1 --date 2999-01-01 --json",
            "DateInFuture",
        ),
        ("asset price --asset NOPE --price 1 --json", "AssetNotFound"),
    ] {
        let refused = run_line(&dir, line).await;
        assert_eq!(refused.exit_code, REFUSED, "{line}");
        let value: serde_json::Value =
            serde_json::from_str(refused.stdout.as_deref().expect("json")).expect("valid json");
        assert_eq!(value["code"], code, "{line}");
    }

    let database = Database::new(dir.path().to_path_buf())
        .await
        .expect("database");
    let container = AppContainer::for_headless(database.pool);
    let asset = container
        .asset_service
        .get_non_cash_assets()
        .await
        .expect("assets")
        .into_iter()
        .find(|asset| asset.reference == "CW8")
        .expect("CW8");
    let prices = container
        .asset_service
        .get_asset_prices(&asset.id)
        .await
        .expect("prices");
    assert_eq!(prices.len(), 1);
    assert_eq!(
        (prices[0].price, prices[0].source.clone()),
        (512_300_000, AssetPriceSource::Manual)
    );
}

// CLI-029 — the price of an archived asset is refused as archived, never as an asset
// that is not found; the JSON names the asset's id and the date; the line prints a
// unit price with the decimals it has.
#[tokio::test]
async fn cli_029_an_archived_asset_is_found_and_refused_and_a_price_is_printed_as_typed() {
    let dir = portfolio().await;
    {
        let database = Database::new(dir.path().to_path_buf())
            .await
            .expect("database");
        let container = AppContainer::for_headless(database.pool);
        let asset = container
            .asset_service
            .get_non_cash_assets()
            .await
            .expect("assets")
            .into_iter()
            .find(|asset| asset.reference == "C50")
            .expect("C50");
        container
            .asset_service
            .archive_asset(&asset.id)
            .await
            .expect("archived");
    }
    let archived = run_line(
        &dir,
        "asset price --asset C50 --price 10 --date 2025-12-31 --json",
    )
    .await;
    assert_eq!(archived.exit_code, REFUSED);
    let value: serde_json::Value =
        serde_json::from_str(archived.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["code"], "Archived");

    let printed = run_line(
        &dir,
        "asset price --asset CW8 --price 512.30 --date 2025-12-31",
    )
    .await;
    assert_eq!(
        printed.stdout.as_deref(),
        Some("Recorded: price of CW8 on 2025-12-31 — 512.3 EUR")
    );
    let json = run_line(
        &dir,
        "asset price --asset CW8 --price 0.004500 --date 2025-12-30 --json",
    )
    .await;
    let value: serde_json::Value =
        serde_json::from_str(json.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["price"]["date"], "2025-12-30");
    assert_eq!(value["price"]["price"], "0.0045");
    let database = Database::new(dir.path().to_path_buf())
        .await
        .expect("database");
    let container = AppContainer::for_headless(database.pool);
    let cw8 = container
        .asset_service
        .get_non_cash_assets()
        .await
        .expect("assets")
        .into_iter()
        .find(|asset| asset.reference == "CW8")
        .expect("CW8");
    assert_eq!(value["price"]["asset_id"], cw8.id);
}

// `command-line.md § holding dividend` / DIV-011 — a dividend counts what the account held on its date or before
// it: paid while the position was open, or after it was sold, it is recorded; dated
// before the purchase, it is refused.
#[tokio::test]
async fn cli_028_a_dividend_counts_what_was_held_on_its_date_or_before() {
    let dir = portfolio().await;
    for line in [
        "holding buy --account PEA --asset CW8 --quantity 2 --price 100 --date 2026-02-01",
        "holding sell --account PEA --asset CW8 --quantity 2 --price 110 --date 2026-03-01",
        "holding dividend --account PEA --asset CW8 --amount 5 --date 2026-02-15",
        "holding dividend --account PEA --asset CW8 --amount 5 --date 2026-03-15",
    ] {
        assert_eq!(run_line(&dir, line).await.exit_code, RECORDED, "{line}");
    }
    for date in ["2026-01-15"] {
        let refused = run_line(
            &dir,
            &format!("holding dividend --account PEA --asset CW8 --amount 5 --date {date} --json"),
        )
        .await;
        assert_eq!(refused.exit_code, REFUSED, "{date}");
        let value: serde_json::Value =
            serde_json::from_str(refused.stdout.as_deref().expect("json")).expect("valid json");
        assert_eq!(value["code"], "AssetNotHeld", "{date}");
    }
}

// CLI-014, its date — a command without `--date` records today, on the computer running it.
#[tokio::test]
async fn cli_014_a_command_without_a_date_records_today() {
    let dir = portfolio().await;
    let before = jiff::ZonedDateTime::now().date();
    let recorded = run_line(&dir, "account deposit --account PEA --amount 10 --json").await;
    let after = jiff::ZonedDateTime::now().date();
    assert_eq!(recorded.exit_code, RECORDED);
    let value: serde_json::Value =
        serde_json::from_str(recorded.stdout.as_deref().expect("json")).expect("valid json");
    let date = value["transaction"]["date"].as_str().expect("a date");
    assert!(
        date == before.to_string() || date == after.to_string(),
        "{date}"
    );
}

// CLI-027 / `command-line.md § holding dividend` — a deposit, a withdrawal and a dividend are recorded through the
// window's rules: a withdrawal above the cash held and a dividend of an asset not held
// are refused with the window's codes, and nothing is written.
#[tokio::test]
async fn cli_027_records_cash_and_a_dividend_through_the_window_rules() {
    let dir = portfolio().await;

    let deposited = run_line(
        &dir,
        "account deposit --account pea --amount 1500.50 --date 2026-01-15",
    )
    .await;
    assert_eq!(deposited.exit_code, RECORDED);
    assert_eq!(
        deposited.stdout.as_deref(),
        Some("Recorded: deposited 1500.50 EUR in PEA on 2026-01-15")
    );

    let overdrawn = run_line(
        &dir,
        "account withdraw --account PEA --amount 7000 --date 2026-01-20 --json",
    )
    .await;
    assert_eq!(overdrawn.exit_code, REFUSED);
    let refusal: serde_json::Value =
        serde_json::from_str(overdrawn.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(refusal["code"], "InsufficientCash");
    assert_eq!(refusal["message"], "not enough cash in the account");

    let withdrawn = run_line(
        &dir,
        "account withdraw --account PEA --amount 500 --date 2026-01-20",
    )
    .await;
    assert_eq!(
        withdrawn.stdout.as_deref(),
        Some("Recorded: withdrew 500.00 EUR from PEA on 2026-01-20")
    );

    let not_held = run_line(
        &dir,
        "holding dividend --account PEA --asset CW8 --amount 12 --date 2026-02-01 --json",
    )
    .await;
    assert_eq!(not_held.exit_code, REFUSED);
    let refusal: serde_json::Value =
        serde_json::from_str(not_held.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(refusal["code"], "AssetNotHeld");

    run_line(
        &dir,
        "holding buy --account PEA --asset CW8 --quantity 2 --price 100 --date 2026-02-01",
    )
    .await;
    let paid = run_line(
        &dir,
        "holding dividend --account PEA --asset CW8 --amount 12.5 --date 2026-03-01",
    )
    .await;
    assert_eq!(
        paid.stdout.as_deref(),
        Some("Recorded: dividend of CW8 in PEA on 2026-03-01 — 12.50 EUR")
    );
    let nothing = run_line(
        &dir,
        "account deposit --account PEA --amount 0 --date 2026-03-02 --json",
    )
    .await;
    let refusal: serde_json::Value =
        serde_json::from_str(nothing.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(refusal["code"], "AmountNotPositive");
    assert_eq!(refusal["message"], "the amount must be above zero");

    // The refused ones wrote nothing.
    let database = Database::new(dir.path().to_path_buf())
        .await
        .expect("database");
    let container = AppContainer::for_headless(database.pool);
    let account = container
        .account_service
        .get_all()
        .await
        .expect("accounts")
        .remove(0);
    let kinds: Vec<String> = container
        .account_service
        .get_all_transactions_for_account(&account.id)
        .await
        .expect("transactions")
        .iter()
        .map(|transaction| transaction.transaction_type.to_string())
        .collect();
    assert_eq!(kinds.iter().filter(|kind| *kind == "Deposit").count(), 2);
    assert_eq!(kinds.iter().filter(|kind| *kind == "Withdrawal").count(), 1);
    assert_eq!(kinds.iter().filter(|kind| *kind == "Dividend").count(), 1);
}

// CLI-011 — an unknown account, an unknown asset and an ambiguous name are refused,
// naming only what was typed.
#[tokio::test]
async fn cli_011_refuses_what_it_cannot_find_naming_only_what_was_typed() {
    let dir = portfolio().await;

    let no_account = run_line(
        &dir,
        "holding open --account PEA2 --asset CW8 --quantity 1 --total-cost 1",
    )
    .await;
    assert_eq!(no_account.exit_code, REFUSED);
    assert_eq!(
        no_account.stderr.as_deref(),
        Some("Refused: no account named \"PEA2\"")
    );

    let no_asset = run_line(
        &dir,
        "holding open --account PEA --asset CW9 --quantity 1 --total-cost 1 --json",
    )
    .await;
    let value: serde_json::Value =
        serde_json::from_str(no_asset.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["code"], "AssetNotFound");
    assert_eq!(
        value["message"],
        "no asset matches \"CW9\" by name, reference or ISIN"
    );
    assert_eq!(value.as_object().map(|object| object.len()), Some(3));

    let database = Database::new(dir.path().to_path_buf())
        .await
        .expect("database");
    let container = AppContainer::for_headless(database.pool);
    asset(&container, "Twin", "TW1").await;
    asset(&container, "Twin", "TW2").await;
    let ambiguous = run_line(
        &dir,
        "holding open --account PEA --asset twin --quantity 1 --total-cost 1",
    )
    .await;
    assert_eq!(
        ambiguous.stderr.as_deref(),
        Some("Refused: \"twin\" matches more than one asset — use its name, its ISIN, or its reference with its exchange (ASML@XAMS)")
    );
    let by_reference = run_line(
        &dir,
        "holding open --account PEA --asset TW2 --quantity 1 --total-cost 1",
    )
    .await;
    assert_eq!(by_reference.exit_code, RECORDED);
}

// CLI-012 / CLI-013 / TRX-014 — an opening balance between two currencies is refused without
// its rate, and recorded with it.
#[tokio::test]
async fn cli_013_an_opening_balance_takes_its_rate() {
    let dir = portfolio().await;
    let add = "asset add --name Ardent --reference ARD --kind custom --class Stocks --currency USD";
    assert_eq!(run_line(&dir, add).await.exit_code, RECORDED);
    let open = "holding open --account PEA --asset ARD --quantity 10 --total-cost 800";

    let refused = run_line(&dir, open).await;
    assert_eq!(refused.exit_code, REFUSED);
    assert_eq!(
        refused.stderr.as_deref(),
        Some("Refused: the exchange rate is missing: give the USD to EUR rate")
    );

    let opened = run_line(&dir, &format!("{open} --rate 0.9 --date 2026-02-01")).await;
    assert_eq!(
        opened.stdout.as_deref(),
        Some("Recorded: opened 10 ARD in PEA on 2026-02-01 — 800.00 EUR")
    );
}

/// How many transactions the portfolio's first account holds.
async fn recorded(dir: &TempDir) -> usize {
    let database = Database::new(dir.path().to_path_buf())
        .await
        .expect("database");
    let container = AppContainer::for_headless(database.pool);
    let accounts = &container.account_service;
    let account = accounts.get_all().await.expect("accounts").remove(0);
    let all = accounts.get_all_transactions_for_account(&account.id).await;
    all.expect("transactions").len()
}

// TRX-S6 / CLI-012 / CLI-014 — a purchase, a sale or a dividend between two currencies without
// its rate records nothing and says the rate is missing.
#[tokio::test]
async fn trx_s6_a_script_that_forgets_the_rate_records_nothing() {
    let dir = portfolio().await;
    for line in [
        "asset add --name Ardent --reference ARD --kind custom --class Stocks --currency USD",
        "holding open --account PEA --asset ARD --quantity 10 --total-cost 800 --rate 0.9 --date 2026-02-01",
    ] {
        assert_eq!(run_line(&dir, line).await.exit_code, RECORDED, "{line}");
    }
    for line in [
        "holding buy --account PEA --asset ARD --quantity 10 --price 100",
        "holding sell --account PEA --asset ARD --quantity 1 --price 100",
        "holding dividend --account PEA --asset ARD --amount 10 --currency USD",
    ] {
        let before = recorded(&dir).await;
        let refused = run_line(&dir, line).await;
        assert_eq!(recorded(&dir).await, before, "{line}");
        assert_eq!(refused.exit_code, REFUSED, "{line}");
        assert_eq!(
            refused.stderr.as_deref(),
            Some("Refused: the exchange rate is missing: give the USD to EUR rate"),
            "{line}"
        );
        let given = run_line(&dir, &format!("{line} --rate 0.9 --date 2026-03-02")).await;
        assert_eq!(given.exit_code, RECORDED, "{line}: {:?}", given.stderr);
        assert_eq!(recorded(&dir).await, before + 1, "{line}");
    }
}

// CLI-030 — while a window holds the lock, a command refuses and writes nothing.
#[tokio::test]
async fn cli_030_refuses_while_the_window_is_open() {
    let dir = portfolio().await;
    let window = WindowLock::acquire(dir.path())
        .expect("acquire")
        .expect("free lock");

    let refused = run_line(
        &dir,
        "holding open --account PEA --asset CW8 --quantity 1 --total-cost 1 --json",
    )
    .await;
    assert_eq!(refused.exit_code, REFUSED);
    let value: serde_json::Value =
        serde_json::from_str(refused.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["code"], "WindowOpen");

    drop(window);
    let recorded = run_line(
        &dir,
        "holding open --account PEA --asset CW8 --quantity 1 --total-cost 1",
    )
    .await;
    assert_eq!(recorded.exit_code, RECORDED);
}

// CLI-032 — a command never creates a portfolio: with none yet, it refuses.
#[tokio::test]
async fn cli_032_refuses_where_there_is_no_portfolio() {
    let dir = fresh_dir();
    let refused = run_line(
        &dir,
        "holding open --account PEA --asset CW8 --quantity 1 --total-cost 1 --json",
    )
    .await;
    assert_eq!(refused.exit_code, REFUSED);
    let value: serde_json::Value =
        serde_json::from_str(refused.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["code"], "NoPortfolio");
    assert!(!Database::exists_in(dir.path()));
}

// CLI-011 — the account's cash is never an asset a command buys or sells.
#[tokio::test]
async fn cli_011_never_matches_the_cash_asset() {
    let dir = portfolio().await;
    let refused = run_line(
        &dir,
        "holding buy --account PEA --asset EUR --quantity 1 --price 1",
    )
    .await;
    assert_eq!(refused.exit_code, REFUSED);
    assert_eq!(
        refused.stderr.as_deref(),
        Some("Refused: no asset matches \"EUR\" by name, reference or ISIN")
    );
}

// CLI-018 — the accounts as a table of what `--account` takes: name and currency, with
// a header; as JSON with `--json`. A list answers while the window is open (CLI-030).
#[tokio::test]
async fn cli_018_lists_the_accounts_even_while_the_window_is_open() {
    let dir = portfolio().await;
    let _window = WindowLock::acquire(dir.path())
        .expect("acquire")
        .expect("free lock");

    let listed = run_line(&dir, "account list").await;
    assert_eq!(listed.exit_code, RECORDED);
    assert_eq!(
        listed.stdout.as_deref(),
        Some("NAME   CURRENCY\nPEA    EUR")
    );

    let json = run_line(&dir, "account list --json").await;
    let value: serde_json::Value =
        serde_json::from_str(json.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(
        value,
        serde_json::json!({ "status": "listed", "accounts": [{ "name": "PEA", "currency": "EUR" }] })
    );
}

// CLI-019 — the assets as a table of what `--asset` takes: name and reference, sorted
// by name; never a Cash Asset; an archived asset only with `--archived`; every field as
// JSON.
#[tokio::test]
async fn cli_019_lists_the_assets_a_command_can_name() {
    let dir = portfolio().await;
    {
        let database = Database::new(dir.path().to_path_buf())
            .await
            .expect("database");
        let container = AppContainer::for_headless(database.pool);
        let assets = container
            .asset_service
            .get_non_cash_assets()
            .await
            .expect("assets");
        let world = assets
            .iter()
            .find(|asset| asset.reference == "CW8")
            .expect("CW8");
        container
            .asset_service
            .archive_asset(&world.id)
            .await
            .expect("archived");
        asset(&container, "amundi alpha", "ALP").await;
    }

    let listed = run_line(&dir, "asset list").await;
    assert_eq!(
        listed.stdout.as_deref(),
        Some("NAME                REFERENCE\namundi alpha        ALP\nAmundi Euro Stoxx   C50")
    );

    let with_archived = run_line(&dir, "asset list --archived").await;
    assert_eq!(
        with_archived.stdout.as_deref(),
        Some("NAME                REFERENCE\namundi alpha        ALP\nAmundi Euro Stoxx   C50\nAmundi MSCI World   CW8")
    );

    let json = run_line(&dir, "asset list --archived --json").await;
    let value: serde_json::Value =
        serde_json::from_str(json.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["status"], "listed");
    assert_eq!(
        value["assets"][2],
        serde_json::json!({
            "name": "Amundi MSCI World",
            "reference": "CW8",
            "kind": "Custom",
            "class": "ETF",
            "currency": "EUR",
            "isin": null,
            "exchange": null,
            "archived": true
        })
    );
    assert_eq!(value["assets"].as_array().map(Vec::len), Some(3));
}

// CLI-018 — a list reads a portfolio the window closed cleanly, and leaves the portfolio
// file byte for byte as it found it.
#[tokio::test]
async fn cli_018_a_list_never_changes_the_portfolio_file() {
    let dir = portfolio().await;
    Database::new(dir.path().to_path_buf())
        .await
        .expect("database")
        .pool
        .close()
        .await;
    let portfolio_file = dir.path().join("portfolio");
    let before = std::fs::read(&portfolio_file).expect("portfolio file");

    let listed = run_line(&dir, "account list").await;

    assert_eq!(
        listed.stdout.as_deref(),
        Some("NAME   CURRENCY\nPEA    EUR")
    );
    assert_eq!(
        std::fs::read(&portfolio_file).expect("portfolio file"),
        before
    );
}

// TRX-065 / CLI-020 — an opening balance of zero cost is recorded and said so, as the
// window's form warns; one with a cost is recorded without a word more.
#[tokio::test]
async fn trx_065_a_zero_cost_opening_balance_is_recorded_with_a_warning() {
    let dir = portfolio().await;

    let free = run_line(
        &dir,
        "holding open --account PEA --asset CW8 --quantity 3 --total-cost 0 --date 2026-02-01",
    )
    .await;
    assert_eq!(free.exit_code, RECORDED);
    assert_eq!(
        free.stdout.as_deref(),
        Some("Recorded: opened 3 CW8 in PEA on 2026-02-01 — 0.00 EUR")
    );
    assert!(free.stderr.as_deref().is_some_and(
        |text| text.starts_with("Warning: a total cost of 0 declares no invested amount;")
    ));

    let json = run_line(
        &dir,
        "holding open --account PEA --asset C50 --quantity 3 --total-cost 0 --json",
    )
    .await;
    let value: serde_json::Value =
        serde_json::from_str(json.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["warning"], "ZeroCostOpeningBalance");

    let paid = run_line(
        &dir,
        "holding open --account PEA --asset C50 --quantity 1 --total-cost 50",
    )
    .await;
    assert_eq!(paid.exit_code, RECORDED);
    assert!(paid.stderr.is_none());
}

// CLI-026 — an asset is added with what the command left out decided by the core (its
// class's risk level), can then be named by a command, and is
// refused while the window is open.
#[tokio::test]
async fn cli_026_adds_an_asset_with_the_core_defaults() {
    let dir = portfolio().await;
    let line = "asset add --kind custom --name ASML --reference asml --class stocks --currency EUR";
    {
        let _window = WindowLock::acquire(dir.path())
            .expect("acquire")
            .expect("free lock");
        let refused = run_line(&dir, line).await;
        assert_eq!(
            refused.stderr.as_deref(),
            Some("Refused: close Folioneer first — it is open and owns the portfolio")
        );
    }

    let added = run_line(&dir, line).await;
    assert_eq!(added.exit_code, RECORDED);
    assert_eq!(
        added.stdout.as_deref(),
        Some("Recorded: added ASML (ASML) — Stocks, EUR")
    );

    let database = Database::new(dir.path().to_path_buf())
        .await
        .expect("database");
    let container = AppContainer::for_headless(database.pool);
    let assets = container
        .asset_service
        .get_non_cash_assets()
        .await
        .expect("assets");
    let asml = assets
        .iter()
        .find(|asset| asset.reference == "ASML")
        .expect("ASML");
    assert_eq!(asml.risk_level, AssetClass::Stocks.default_risk());
    assert!(!asml.is_archived);

    let opened = run_line(
        &dir,
        "holding open --account PEA --asset ASML --quantity 1 --total-cost 600",
    )
    .await;
    assert_eq!(opened.exit_code, RECORDED);
}

// CLI-026 — every optional figure is taken as typed: the
// exchange by its code, with case ignored; the result as JSON.
#[tokio::test]
async fn cli_026_takes_the_optional_figures_as_typed() {
    let dir = portfolio().await;

    let added = run_line(
        &dir,
        "asset add --name Apple --reference AAPL --class Stocks --currency USD --isin US0378331005 --exchange xnas --risk 5 --json",
    )
    .await;

    assert_eq!(added.exit_code, RECORDED);
    let value: serde_json::Value =
        serde_json::from_str(added.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(
        value,
        serde_json::json!({
            "status": "recorded",
            "asset": {
                "name": "Apple",
                "reference": "AAPL",
                "kind": "Listed",
                "class": "Stocks",
                "currency": "USD",
                "isin": "US0378331005",
                "exchange": "XNAS",
                "archived": false
            }
        })
    );
    let database = Database::new(dir.path().to_path_buf())
        .await
        .expect("database");
    let container = AppContainer::for_headless(database.pool);
    let assets = container
        .asset_service
        .get_non_cash_assets()
        .await
        .expect("assets");
    let apple = assets
        .iter()
        .find(|asset| asset.reference == "AAPL")
        .expect("AAPL");
    assert_eq!(apple.risk_level, 5);
    assert_eq!(
        apple
            .exchange
            .as_ref()
            .map(|exchange| exchange.code.as_str()),
        Some("XNAS")
    );
}

// CLI-026 / CLI-011 — the command line creates each kind, and an asset is then named by
// its ISIN or, when its reference is shared, by its reference with its exchange; what
// matches two assets is refused without listing them.
#[tokio::test]
async fn cli_026_each_kind_is_added_and_named_by_isin_or_reference_at_exchange() {
    let dir = portfolio().await;
    let json = |printed: Printed| -> serde_json::Value {
        serde_json::from_str(printed.stdout.as_deref().expect("json")).expect("valid json")
    };
    let add = |options: &str| format!("asset add {options} --json");

    for (options, kind, class) in [
        (
            "--name ASML_Amsterdam --reference ASML --kind listed --isin NL0010273215 --exchange XAMS --currency EUR",
            "Listed",
            "Stocks",
        ),
        (
            "--name ASML_Nasdaq --reference ASML --kind Listed --isin NL0010273215 --exchange XNAS --currency USD",
            "Listed",
            "Stocks",
        ),
        (
            "--name Apple --reference AAPL --class Stocks --isin US0378331005 --currency USD",
            "Listed",
            "Stocks",
        ),
        (
            "--name Bitcoin --reference btc --kind crypto --currency EUR",
            "Crypto",
            "DigitalAsset",
        ),
        (
            "--name Flat --reference FLAT-PARIS --kind custom --currency EUR",
            "Custom",
            "RealEstate",
        ),
        (
            "--name Fund --reference FUND --kind custom --class MutualFunds --currency EUR",
            "Custom",
            "MutualFunds",
        ),
    ] {
        let added = json(run_line(&dir, &add(options)).await);
        assert_eq!(added["status"], "recorded", "{options}");
        assert_eq!(added["asset"]["kind"], kind, "{options}");
        assert_eq!(added["asset"]["class"], class, "{options}");
    }

    for (options, expected) in [
        (
            "--name NoIsin --reference NOI --kind listed --currency EUR",
            "IsinRequired",
        ),
        (
            "--name Coin --reference COIN --kind crypto --isin US0378331005 --currency EUR",
            "IsinNotAllowed",
        ),
        (
            "--name Stock --reference STK --kind crypto --class Stocks --currency EUR",
            "ClassNotAllowed",
        ),
        (
            "--name Bitcoin2 --reference BTC --kind crypto --currency USD",
            "AssetAlreadyExists",
        ),
    ] {
        let refused = run_line(&dir, &add(options)).await;
        assert_eq!(refused.exit_code, REFUSED, "{options}");
        let refused = json(refused);
        let field = format!("({expected})");
        assert!(
            refused["code"] == expected
                || refused["message"]
                    .as_str()
                    .is_some_and(|told| told.contains(&field)),
            "{options}: {refused}"
        );
    }

    let open = |asset: &str| {
        format!("holding open --account PEA --asset {asset} --quantity 1 --total-cost 1 --rate 1")
    };
    for shared in ["ASML", "nl0010273215"] {
        let refused = run_line(&dir, &open(shared)).await;
        assert_eq!(refused.exit_code, REFUSED, "{shared}");
        assert_eq!(
            refused.stderr,
            Some(format!(
                "Refused: \"{shared}\" matches more than one asset — use its name, its ISIN, or its reference with its exchange (ASML@XAMS)"
            ))
        );
    }
    for one in ["asml@xnas", "ASML@XAMS", "us0378331005", "BTC"] {
        assert_eq!(
            run_line(&dir, &open(one)).await.exit_code,
            RECORDED,
            "{one}"
        );
    }
    let nowhere = run_line(&dir, &open("ASML@XPAR")).await;
    assert_eq!(
        nowhere.stderr.as_deref(),
        Some("Refused: no asset matches \"ASML@XPAR\" by name, reference or ISIN")
    );
}

// CLI-041 — a reference another asset has is added and said: one ticker, several
// markets. A command then names that asset by its name.
#[tokio::test]
async fn cli_041_a_shared_reference_is_recorded_with_a_warning() {
    let dir = portfolio().await;

    let added = run_line(
        &dir,
        "asset add --name World_USD --reference cw8 --isin IE00B53L3W79 --class ETF --currency USD",
    )
    .await;
    assert_eq!(added.exit_code, RECORDED);
    assert_eq!(
        added.stdout.as_deref(),
        Some("Recorded: added World_USD (CW8) — ETF, USD")
    );
    assert_eq!(
        added.stderr.as_deref(),
        Some("Warning: another asset has the reference CW8; name this one in --asset by its name or its ISIN.")
    );

    let json = run_line(
        &dir,
        "asset add --name World_GBP --reference CW8 --isin IE00B53L3W79 --class ETF --currency GBP --json",
    )
    .await;
    let value: serde_json::Value =
        serde_json::from_str(json.stdout.as_deref().expect("json")).expect("valid json");
    assert_eq!(value["warning"], "ReferenceShared");

    let by_reference = run_line(
        &dir,
        "holding open --account PEA --asset CW8 --quantity 1 --total-cost 1 --json",
    )
    .await;
    let refusal: serde_json::Value =
        serde_json::from_str(by_reference.stdout.as_deref().expect("json")).expect("json");
    assert_eq!(refusal["code"], "AssetAmbiguous");
    let by_name = run_line(
        &dir,
        "holding open --account PEA --asset World_USD --quantity 1 --total-cost 1 --rate 0.9",
    )
    .await;
    assert_eq!(by_name.exit_code, RECORDED);
}

// CLI-026 / CLI-012 — an asset that the window's rules reject is refused with its code and not added.
#[tokio::test]
async fn cli_026_refuses_what_the_core_refuses() {
    let dir = portfolio().await;
    let message = |printed: Printed| -> String {
        assert_eq!(printed.exit_code, REFUSED);
        let value: serde_json::Value =
            serde_json::from_str(printed.stdout.as_deref().expect("json")).expect("json");
        assert_eq!(value["code"], "AssetInvalid");
        value["message"].as_str().expect("message").to_string()
    };
    let add = |options: &str| format!("asset add {options} --json");

    for (options, expected) in [
        (
            "--name New --reference NEW --class ETF --currency EURO",
            "InvalidCurrency",
        ),
        (
            "--name New --reference NEW --class ETF --currency EUR --isin 123",
            "InvalidIsinFormat",
        ),
        (
            "--name New --reference NEW --class ETF --currency EUR --isin US0378331005 --exchange XXXX",
            "InvalidExchange",
        ),
        (
            "--name New --reference NEW --class ETF --currency EUR --risk 9",
            "InvalidRiskLevel",
        ),
    ] {
        let told = message(run_line(&dir, &add(options)).await);
        assert!(told.contains(&format!("({expected})")), "{options}: {told}");
    }
    // AST-043 — every field to correct, in one answer.
    let both = message(
        run_line(
            &dir,
            &add("--name New --reference NEW --kind listed --currency EURO --risk 9"),
        )
        .await,
    );
    for expected in ["InvalidCurrency", "InvalidRiskLevel", "IsinRequired"] {
        assert!(both.contains(&format!("({expected})")), "{both}");
    }

    let listed = run_line(&dir, "asset list").await;
    assert_eq!(
        listed.stdout.as_deref(),
        Some("NAME                REFERENCE\nAmundi Euro Stoxx   C50\nAmundi MSCI World   CW8")
    );
}

// CLI-032 — a list refuses where no portfolio exists, and creates none.
#[tokio::test]
async fn cli_032_a_list_refuses_where_there_is_no_portfolio() {
    let dir = fresh_dir();

    let refused = run_line(&dir, "asset list").await;

    assert_eq!(refused.exit_code, REFUSED);
    assert_eq!(
        refused.stderr.as_deref(),
        Some("Refused: no portfolio for this user on this computer")
    );
    assert!(!Database::exists_in(dir.path()));
}

// CLI-016 / CLI-024 / CLI-022 — help prints its page on standard output and exits 0; a
// wrong command line exits 2 with the mistake and the help to run, not the help itself.
#[tokio::test]
async fn cli_024_help_and_wrong_usage() {
    let line =
        |text: &str| -> Vec<String> { text.split_whitespace().map(str::to_string).collect() };

    let help = run("folioneer", &line("holding buy --help")).await;
    assert_eq!(help.exit_code, RECORDED);
    assert!(help.stderr.is_none());
    assert!(help
        .stdout
        .as_deref()
        .is_some_and(|text| text.contains("Usage: folioneer holding buy ")));

    let wrong = run("folioneer-cli", &line("holding buy --account PEA --ASML")).await;
    assert_eq!(wrong.exit_code, WRONG_USAGE);
    assert!(wrong.stdout.is_none());
    assert_eq!(
        wrong.stderr.as_deref(),
        Some("error: unknown option \"--ASML\"\nTry 'folioneer-cli holding buy --help'.")
    );

    let mistyped = run("folioneer", &line("holding buuy")).await;
    assert_eq!(
        mistyped.stderr.as_deref(),
        Some(
            "error: unknown command \"holding buuy\". Did you mean \"holding buy\"?\nTry 'folioneer --help'."
        )
    );
}

// ACC-S8 — the command line records nothing in an archived account, and says why.
#[tokio::test]
async fn acc_s8_the_command_line_records_in_an_archived_account() {
    let dir = portfolio().await;
    let database = Database::new(dir.path().to_path_buf())
        .await
        .expect("database");
    let accounts = AppContainer::for_headless(database.pool).account_service;
    let pea = accounts.get_all().await.expect("accounts").remove(0).id;
    accounts
        .record_withdrawal(&pea, entered("2026-01-03"), 5_000 * M, None)
        .await
        .expect("emptied");
    accounts.archive(&pea).await.expect("archived");

    let refused = run_line(
        &dir,
        "account deposit --account PEA --amount 50 --date 2026-01-05",
    )
    .await;
    assert_eq!(refused.exit_code, REFUSED);
    assert_eq!(
        refused.stderr.as_deref(),
        Some("Refused: the account \"PEA\" is archived: nothing is written in it until the owner unarchives it")
    );
    let recorded = accounts
        .get_all_transactions_for_account(&pea)
        .await
        .expect("read");
    assert_eq!(recorded.len(), 2);
}

// DIV-029 / CLI-012 — a dividend in the account's currency says it and gives no rate; one that says
// no currency records nothing.
#[tokio::test]
async fn div_029_a_script_says_the_currency_of_a_dividend() {
    let dir = portfolio().await;
    for line in [
        "asset add --name Ardent --reference ARD --kind custom --class Stocks --currency USD",
        "holding open --account PEA --asset ARD --quantity 10 --total-cost 800 --rate 0.9 --date 2026-02-01",
    ] {
        assert_eq!(run_line(&dir, line).await.exit_code, RECORDED, "{line}");
    }
    let paid = "holding dividend --account PEA --asset ARD --amount 73.60 --date 2026-03-02";
    let before = recorded(&dir).await;
    let refused = run_line(&dir, paid).await;
    assert_eq!(refused.exit_code, REFUSED);
    assert_eq!(
        refused.stderr.as_deref(),
        Some("Refused: the currency of the amount is missing: say USD or EUR")
    );
    assert_eq!(recorded(&dir).await, before);
    let given = run_line(&dir, &format!("{paid} --currency EUR")).await;
    assert_eq!(given.exit_code, RECORDED);
    assert_eq!(recorded(&dir).await, before + 1);
}
