/// Integration tests for the price history backfill (MKT-190–199).
///
/// Exercises the full stack through the public API: `PriceHistoryBackfillUseCase`
/// → AccountService / AssetService → real in-memory SQLite. The external provider
/// is a scripted adapter serving a fixed daily-close series, the network being the
/// one boundary a Tier 3 test cannot cross.
#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use day::day;

use std::sync::{Arc, Mutex};

use folioneer_lib::context::asset::{
    AssetPriceSource, AssetService, DatedClose, DatedSplitFactor, PriceHistoryBackfillOutcome,
    PriceProvider, Quote,
};
use folioneer_lib::use_cases::market_data::price_history_backfill::{
    PriceHistoryBackfillError, PriceHistoryBackfillTask, PriceHistoryBackfillUseCase,
};
use jiff::civil::Date;
use portfolio::Portfolio;

/// Serves a fixed daily-close series. Every request whose window starts on or after
/// `unreachable_from` fails the way a network error does.
#[derive(Default)]
struct ScriptedProvider {
    closes: Vec<DatedClose>,
    unreachable_from: Option<&'static str>,
    /// The provider does not know the symbol.
    unknown_symbol: bool,
    /// The whole series is served whatever the window asked.
    window_ignored: bool,
    splits: Vec<DatedSplitFactor>,
    /// The split request fails, the close requests do not.
    splits_unreachable: bool,
    requested_windows: Mutex<Vec<(String, String)>>,
    split_requests: Mutex<Vec<String>>,
}

impl ScriptedProvider {
    fn serving(closes: Vec<DatedClose>) -> Self {
        Self {
            closes,
            ..Self::default()
        }
    }

    fn windows(&self) -> Vec<(String, String)> {
        self.requested_windows.lock().expect("windows lock").clone()
    }

    fn split_requests(&self) -> Vec<String> {
        self.split_requests.lock().expect("splits lock").clone()
    }
}

#[async_trait::async_trait]
impl PriceProvider for ScriptedProvider {
    async fn fetch_price(&self, _symbol: &str) -> anyhow::Result<Option<Quote>> {
        Ok(None)
    }

    async fn fetch_daily_closes(
        &self,
        symbol: &str,
        from: jiff::civil::Date,
        to: jiff::civil::Date,
    ) -> anyhow::Result<Option<Vec<DatedClose>>> {
        assert_eq!(symbol, "AI");
        self.requested_windows
            .lock()
            .expect("windows lock")
            .push((from.to_string(), to.to_string()));
        if self
            .unreachable_from
            .is_some_and(|start| from >= day(start))
        {
            anyhow::bail!("provider unreachable");
        }
        if self.unknown_symbol {
            return Ok(None);
        }
        let asked =
            |close: &&DatedClose| self.window_ignored || (close.date >= from && close.date <= to);
        Ok(Some(self.closes.iter().filter(asked).cloned().collect()))
    }

    async fn fetch_splits(
        &self,
        symbol: &str,
        from: jiff::civil::Date,
    ) -> anyhow::Result<Vec<DatedSplitFactor>> {
        assert_eq!(symbol, "AI");
        let mut requests = self.split_requests.lock().expect("splits lock");
        requests.push(from.to_string());
        if self.splits_unreachable {
            anyhow::bail!("split request failed");
        }
        Ok(self.splits.clone())
    }
}

fn close(date: &str, price: i64) -> DatedClose {
    DatedClose {
        date: day(date),
        price,
    }
}

fn two_for_one(date: &str) -> DatedSplitFactor {
    DatedSplitFactor {
        date: day(date),
        new: 2,
        old: 1,
    }
}

fn date(iso: &str) -> Date {
    day(iso)
}

struct Ctx {
    portfolio: Portfolio,
    use_case: PriceHistoryBackfillUseCase,
    asset_service: Arc<AssetService>,
    provider: Arc<ScriptedProvider>,
    account_id: String,
    asset_id: String,
}

/// One account holding one asset (reference "AI", no exchange) since `opened_on`,
/// with the use case's today fixed to `today`.
async fn build_ctx(opened_on: &str, today: &str, provider: ScriptedProvider) -> Ctx {
    let portfolio = Portfolio::new().await;
    let asset_id = portfolio.stock("AI", "EUR").await;
    let account_id = portfolio.account("Backfill", "EUR").await;
    portfolio
        .opened(&account_id, &asset_id, opened_on, 1, 100)
        .await;

    let provider = Arc::new(provider);
    let today = date(today);
    let use_case = PriceHistoryBackfillUseCase::new(
        Arc::clone(&portfolio.services.account_service),
        Arc::clone(&portfolio.services.asset_service) as _,
        provider.clone(),
        Arc::new(move || today),
    );

    Ctx {
        use_case,
        asset_service: Arc::clone(&portfolio.services.asset_service),
        provider,
        account_id,
        asset_id,
        portfolio,
    }
}

impl Ctx {
    async fn backfill(&self) -> Result<PriceHistoryBackfillOutcome, PriceHistoryBackfillError> {
        self.use_case
            .backfill(&self.account_id, &self.asset_id)
            .await
    }

    /// The code the backfill of `asset` in `account` is refused with.
    async fn refusal(&self, account: &str, asset: &str) -> String {
        let refused = self.use_case.backfill(account, asset).await;
        let error = refused.expect_err("a refusal");
        let wire = serde_json::to_value(&error).expect("serialized");
        wire["code"].as_str().expect("a code").to_string()
    }

    async fn price_days(&self) -> Vec<String> {
        self.portfolio.price_days(&self.asset_id).await
    }

    /// The days of the reported splits kept.
    async fn split_days(&self) -> Vec<String> {
        let splits = self.asset_service.reported_splits(&self.asset_id).await;
        let splits = splits.expect("splits").into_iter();
        splits.map(|split| split.date.to_string()).collect()
    }
}

fn window(from: &str, to: &str) -> (String, String) {
    (from.to_string(), to.to_string())
}

/// MKT-191/192/194 — over a held period where one day was already priced by hand,
/// the provider's closes land on the missing days only; the manual price stays as
/// it was and is counted as already priced; the close the provider serves for
/// today is never recorded.
#[tokio::test]
async fn backfill_records_only_the_days_without_a_price() {
    let ctx = build_ctx(
        "2024-01-02",
        "2024-01-05",
        ScriptedProvider::serving(vec![
            close("2024-01-02", 10_000_000),
            close("2024-01-03", 11_000_000),
            close("2024-01-04", 12_000_000),
            close("2024-01-05", 13_000_000),
        ]),
    )
    .await;
    ctx.asset_service
        .record_asset_price(&ctx.asset_id, day("2024-01-03"), 50.0)
        .await
        .expect("seed a manual price");

    let outcome = ctx
        .use_case
        .backfill(&ctx.account_id, &ctx.asset_id)
        .await
        .expect("the backfill succeeds");

    assert_eq!(outcome.written, 2);
    assert_eq!(outcome.already_priced, 1);
    let prices = ctx
        .asset_service
        .get_asset_prices(&ctx.asset_id)
        .await
        .expect("prices");
    assert_eq!(
        prices.len(),
        3,
        "one price per trading day through yesterday"
    );
    assert!(
        prices.iter().all(|price| price.date != day("2024-01-05")),
        "the provider serves a close for today (2024-01-05) and it must not be recorded"
    );
    let manual = prices
        .iter()
        .find(|price| price.date == day("2024-01-03"))
        .expect("the manual price is kept");
    assert_eq!(manual.price, 50_000_000);
    assert_eq!(manual.source, AssetPriceSource::Manual);
    let filled = prices
        .iter()
        .find(|price| price.date == day("2024-01-04"))
        .expect("the missing day is filled");
    assert_eq!(filled.price, 12_000_000);
    assert_eq!(filled.source, AssetPriceSource::YahooFinance);
}

/// MKT-192 — a second backfill over a history the first one completed writes
/// nothing and counts every served close as already priced.
#[tokio::test]
async fn backfill_over_a_complete_history_writes_nothing() {
    let ctx = build_ctx(
        "2024-01-02",
        "2024-01-05",
        ScriptedProvider::serving(vec![
            close("2024-01-02", 10_000_000),
            close("2024-01-03", 11_000_000),
        ]),
    )
    .await;
    let first = ctx
        .use_case
        .backfill(&ctx.account_id, &ctx.asset_id)
        .await
        .expect("the first backfill succeeds");
    assert_eq!(
        first.written, 2,
        "precondition: the first run fills the gaps"
    );

    let second = ctx
        .use_case
        .backfill(&ctx.account_id, &ctx.asset_id)
        .await
        .expect("the second backfill succeeds");

    assert_eq!(second.written, 0);
    assert_eq!(second.already_priced, 2);
}

/// MKT-196 — a held period covering only a weekend: the provider knows the
/// symbol but serves no close, so the backfill succeeds with nothing recorded
/// instead of reporting an unresolvable ticker.
#[tokio::test]
async fn backfill_over_a_weekend_only_period_succeeds_with_nothing_to_fill() {
    let ctx = build_ctx(
        "2024-06-29",
        "2024-07-01",
        ScriptedProvider::serving(vec![close("2024-06-28", 10_000_000)]),
    )
    .await;

    let outcome = ctx
        .use_case
        .backfill(&ctx.account_id, &ctx.asset_id)
        .await
        .expect("a period without a trading day is not a rejection");

    assert_eq!(outcome.written, 0);
    assert_eq!(outcome.already_priced, 0);
    assert_eq!(
        ctx.provider
            .requested_windows
            .lock()
            .expect("windows lock")
            .as_slice(),
        [("2024-06-29".to_string(), "2024-06-30".to_string())],
        "precondition: the weekend was requested"
    );
    let prices = ctx
        .asset_service
        .get_asset_prices(&ctx.asset_id)
        .await
        .expect("prices");
    assert!(prices.is_empty(), "nothing may be recorded, got {prices:?}");
}

/// MKT-191/193 — a held period longer than a year is requested in consecutive
/// windows of at most 365 days that start on the first held day and end yesterday.
#[tokio::test]
async fn backfill_requests_a_long_period_in_consecutive_windows() {
    let ctx = build_ctx(
        "2022-01-01",
        "2024-06-30",
        ScriptedProvider::serving(vec![
            close("2022-01-03", 10_000_000),
            close("2024-06-28", 20_000_000),
        ]),
    )
    .await;

    let outcome = ctx
        .use_case
        .backfill(&ctx.account_id, &ctx.asset_id)
        .await
        .expect("the backfill succeeds");

    assert_eq!(outcome.written, 2);
    let windows = ctx
        .provider
        .requested_windows
        .lock()
        .expect("windows lock")
        .clone();
    assert!(
        windows.len() >= 3,
        "two and a half years need at least three windows, got {windows:?}"
    );
    assert_eq!(windows.first().map(|w| w.0.as_str()), Some("2022-01-01"));
    assert_eq!(windows.last().map(|w| w.1.as_str()), Some("2024-06-29"));
    for (from, to) in &windows {
        assert!(
            (date(to) - date(from)).get_days() < 365,
            "window {from}..{to} is longer than 365 days"
        );
    }
    for pair in windows.windows(2) {
        assert_eq!(
            date(&pair[1].0),
            date(&pair[0].1).tomorrow().expect("next day"),
            "windows must be consecutive"
        );
    }
}

/// MKT-195 — when one window cannot be fetched the backfill is rejected and
/// records nothing, not even the closes the other windows returned.
#[tokio::test]
async fn backfill_writes_nothing_when_a_window_cannot_be_fetched() {
    let mut provider = ScriptedProvider::serving(vec![
        close("2022-01-03", 10_000_000),
        close("2024-06-28", 20_000_000),
    ]);
    provider.unreachable_from = Some("2023-06-01");
    let ctx = build_ctx("2022-01-01", "2024-06-30", provider).await;

    let error = ctx
        .use_case
        .backfill(&ctx.account_id, &ctx.asset_id)
        .await
        .expect_err("a failed window rejects the backfill");

    assert!(
        matches!(
            error,
            PriceHistoryBackfillError::Task(PriceHistoryBackfillTask::ProviderUnreachable)
        ),
        "got: {error:?}"
    );
    assert!(
        ctx.provider
            .requested_windows
            .lock()
            .expect("windows lock")
            .len()
            >= 2,
        "precondition: a window before the failing one was served"
    );
    let prices = ctx
        .asset_service
        .get_asset_prices(&ctx.asset_id)
        .await
        .expect("prices");
    assert!(prices.is_empty(), "nothing may be recorded, got {prices:?}");
}

/// MKT-196 — the refusals that ask the provider nothing: an unknown account, the system Cash
/// Asset, an unknown asset, an asset the account never held (another it holds does not count),
/// a reference no provider symbol derives from (MKT-110), a locked asset (MKT-151), an
/// archived one (AST-006); an account that cannot be read.
#[tokio::test]
async fn mkt_196_a_backfill_is_refused_before_any_request() {
    let ctx = build_ctx("2024-01-10", "2024-06-30", ScriptedProvider::default()).await;
    let p = &ctx.portfolio;
    let (account, asset) = (ctx.account_id.as_str(), ctx.asset_id.as_str());

    assert_eq!(ctx.refusal("nobody", asset).await, "AccountNotFound");
    let cash = folioneer_lib::core::cash::system_cash_asset_id("EUR");
    assert_eq!(ctx.refusal(account, &cash).await, "CashAssetNotEditable");
    assert_eq!(ctx.refusal(account, "nothing").await, "AssetNotFound");
    let never_held = p.stock("BLT", "EUR").await;
    assert_eq!(ctx.refusal(account, &never_held).await, "AssetNeverHeld");
    let no_symbol = p.stock("ZZ NOPE", "EUR").await;
    p.opened(account, &no_symbol, "2024-01-10", 1, 100).await;
    assert_eq!(ctx.refusal(account, &no_symbol).await, "TickerNotResolved");

    let assets = &ctx.asset_service;
    assets.block_price_refresh(asset).await.expect("locked");
    assert_eq!(ctx.refusal(account, asset).await, "PriceRefreshBlocked");
    assets.unblock_price_refresh(asset).await.expect("unlocked");
    assets.archive_asset(asset).await.expect("archived");
    assert_eq!(ctx.refusal(account, asset).await, "Archived");
    p.damaged("accounts").await;
    assert_eq!(ctx.refusal(account, asset).await, "DatabaseError");

    assert_eq!(ctx.provider.windows(), []);
    assert!(ctx.provider.split_requests().is_empty());
}

/// MKT-S13, MKT-152 — a price typed by hand stays the user's: filling its history is refused, no
/// price added, while the user still records, corrects and removes one.
#[tokio::test]
async fn mkt_s13_the_history_of_a_price_typed_by_hand_is_not_filled() {
    let ctx = build_ctx("2024-01-10", "2024-06-30", ScriptedProvider::default()).await;
    let (account, asset) = (ctx.account_id.as_str(), ctx.asset_id.as_str());
    let assets = &ctx.asset_service;
    let day = date("2024-03-01");
    assets
        .block_price_refresh(asset)
        .await
        .expect("typed by hand");

    assert_eq!(ctx.refusal(account, asset).await, "PriceRefreshBlocked");
    let prices = assets.get_asset_prices(asset).await.expect("prices");
    assert!(prices.is_empty(), "no price may be added, got {prices:?}");
    assert_eq!(ctx.provider.windows(), []);

    assets
        .record_asset_price(asset, day, 12.5)
        .await
        .expect("mkt_152: recorded");
    assets
        .update_asset_price(asset, day, day, 13.0)
        .await
        .expect("mkt_152: corrected");
    let prices = assets.get_asset_prices(asset).await.expect("prices");
    let recorded: Vec<i64> = prices.iter().map(|price| price.price).collect();
    assert_eq!(recorded, [13_000_000]);
    assets
        .delete_asset_price(asset, day)
        .await
        .expect("mkt_152: removed");
}

/// MKT-196 — a symbol the provider does not know, and a known one served no close over a held
/// period of a week or more, are refused as unresolvable: nothing is recorded, no split read.
#[tokio::test]
async fn mkt_196_a_symbol_without_history_is_refused() {
    let unknown = ScriptedProvider {
        unknown_symbol: true,
        ..ScriptedProvider::default()
    };
    for (opened_on, provider) in [
        ("2024-06-28", unknown),
        ("2024-06-23", ScriptedProvider::default()),
    ] {
        let ctx = build_ctx(opened_on, "2024-06-30", provider).await;
        let refusal = ctx.refusal(&ctx.account_id, &ctx.asset_id).await;
        assert_eq!(refusal, "TickerNotResolved", "{opened_on}");
        assert_eq!(ctx.provider.windows(), [window(opened_on, "2024-06-29")]);
        assert!(ctx.price_days().await.is_empty());
        assert!(ctx.provider.split_requests().is_empty());
    }
}

/// MKT-191 — a holding still held is filled from its earliest transaction through yesterday;
/// one sold out through its latest transaction, never past yesterday; one opened today has no
/// day to fill (MKT-194).
#[tokio::test]
async fn mkt_191_the_held_period_runs_from_the_first_transaction() {
    let served = || ScriptedProvider::serving(vec![close("2024-06-11", 10_000_000)]);

    let held = build_ctx("2024-02-01", "2024-06-30", served()).await;
    held.portfolio
        .opened(&held.account_id, &held.asset_id, "2024-05-01", 1, 100)
        .await;
    let outcome = held.backfill().await.expect("filled");
    assert_eq!(outcome.written, 1);
    assert_eq!(
        held.provider.windows(),
        [window("2024-02-01", "2024-06-29")]
    );

    for (sold_on, end) in [("2024-06-12", "2024-06-12"), ("2024-06-30", "2024-06-29")] {
        let closed = build_ctx("2024-06-10", "2024-06-30", served()).await;
        closed
            .portfolio
            .sold(&closed.account_id, &closed.asset_id, sold_on, 1, 100)
            .await;
        let outcome = closed.backfill().await.expect("filled");
        assert_eq!(outcome.written, 1);
        assert_eq!(closed.provider.windows(), [window("2024-06-10", end)]);
    }

    let opened_today = build_ctx("2024-06-30", "2024-06-30", served()).await;
    let outcome = opened_today.backfill().await.expect("nothing to fill");
    assert_eq!((outcome.written, outcome.already_priced), (0, 0));
    assert_eq!(opened_today.provider.windows(), []);
    assert!(opened_today.provider.split_requests().is_empty());
}

/// MKT-192/193 — of what the provider serves, only the closes inside the held period are
/// recorded, one per date.
#[tokio::test]
async fn mkt_192_only_the_closes_of_the_held_period_are_recorded() {
    let provider = ScriptedProvider {
        window_ignored: true,
        ..ScriptedProvider::serving(vec![
            close("2024-06-01", 10_000_000),
            close("2024-04-30", 10_000_000),
            close("2024-05-02", 10_000_000),
            close("2024-05-02", 10_000_000),
        ])
    };
    let ctx = build_ctx("2024-05-01", "2024-06-30", provider).await;
    let outcome = ctx.backfill().await.expect("filled");
    assert_eq!((outcome.written, outcome.already_priced), (2, 0));
    assert_eq!(ctx.price_days().await, ["2024-05-02", "2024-06-01"]);
}

/// MKT-230 (#529, #609) — the splits the provider reports from the held period's start are
/// kept beside the closes, a period without a close included.
#[tokio::test]
async fn mkt_230_a_backfill_keeps_the_splits_reported_since_the_held_period_starts() {
    for (opened_on, split_on) in [("2024-02-01", "2024-04-02"), ("2024-06-29", "2024-06-29")] {
        let provider = ScriptedProvider {
            splits: vec![two_for_one(split_on)],
            ..ScriptedProvider::serving(vec![close("2024-02-02", 10_000_000)])
        };
        let ctx = build_ctx(opened_on, "2024-06-30", provider).await;
        ctx.backfill().await.expect("filled");
        assert_eq!(ctx.provider.split_requests(), [opened_on]);
        assert_eq!(ctx.split_days().await, [split_on]);
    }
}

/// MKT-230 / MKT-193B (#529, #609) — a failed split request rejects the backfill as a failed
/// close request does, whether the period has a close or not, and nothing is kept.
#[tokio::test]
async fn mkt_230_a_failed_split_reading_rejects_the_backfill_and_keeps_nothing() {
    for opened_on in ["2024-02-01", "2024-06-29"] {
        let provider = ScriptedProvider {
            splits_unreachable: true,
            ..ScriptedProvider::serving(vec![close("2024-02-02", 10_000_000)])
        };
        let ctx = build_ctx(opened_on, "2024-06-30", provider).await;
        let refusal = ctx.refusal(&ctx.account_id, &ctx.asset_id).await;
        assert_eq!(refusal, "ProviderUnreachable", "{opened_on}");
        assert!(ctx.price_days().await.is_empty());
        assert!(ctx.split_days().await.is_empty());
    }
}

/// MKT-195, MKT-232 (#529) — closes or splits that cannot be saved reject the backfill; splits
/// that cannot be kept leave no close behind.
#[tokio::test]
async fn mkt_195_what_cannot_be_saved_rejects_the_backfill() {
    for table in ["asset_prices", "reported_splits"] {
        let provider = ScriptedProvider {
            splits: vec![two_for_one("2024-04-02")],
            ..ScriptedProvider::serving(vec![close("2024-02-02", 10_000_000)])
        };
        let ctx = build_ctx("2024-02-01", "2024-06-30", provider).await;
        ctx.portfolio.unwritable(table, &ctx.asset_id).await;
        let refusal = ctx.refusal(&ctx.account_id, &ctx.asset_id).await;
        assert_eq!(refusal, "DatabaseError", "{table}");
        assert!(ctx.price_days().await.is_empty(), "{table}");
    }
}

// MKT-S17 — from the closed position, the prices of the time the asset was held are filled and
// read.
#[tokio::test]
async fn mkt_s17_the_price_of_an_asset_sold() {
    let served = ScriptedProvider::serving(vec![
        close("2024-06-11", 10_000_000),
        close("2024-06-12", 11_000_000),
    ]);
    let sold = build_ctx("2024-06-10", "2024-06-30", served).await;
    sold.portfolio
        .sold(&sold.account_id, &sold.asset_id, "2024-06-12", 1, 100)
        .await;

    sold.backfill().await.expect("filled");

    let days = sold.portfolio.price_days(&sold.asset_id).await;
    assert_eq!(days, ["2024-06-11", "2024-06-12"]);
}
