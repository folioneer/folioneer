//! The percentage of one asset's position, read on what was really invested in it (PRF-083A to
//! PRF-083E): a line of the account's details, and its performance year by year. Then why a
//! percentage is absent (PRF-087, PRF-089).
//!
//! Exercises the full stack through the container the application is wired with, over real
//! in-memory SQLite. The portfolio is invented data.

#[path = "common/day.rs"]
mod day;

use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::TradeOp;
use std::sync::Arc;

use day::day;
use folioneer_lib::context::account::AccountError;
use folioneer_lib::context::asset::{AssetClass, CreateAssetDTO, SYSTEM_CATEGORY_ID};
use folioneer_lib::core::today::reading_at;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::shared::infrastructure::container::AppContainer;
use folioneer_lib::use_cases::performance::account_performance::AccountPerformanceUseCase;
use folioneer_lib::use_cases::performance::global_performance::GlobalPerformanceUseCase;
use folioneer_lib::use_cases::portfolio::account_details::{
    AccountDetailsUseCase, HoldingPeriodPerformance,
};
use folioneer_lib::use_cases::portfolio::account_summary::AccountSummaryUseCase;
use folioneer_lib::use_cases::shared::performance::{
    AccountPerformanceResponse, LifetimeUnavailable, PerformancePeriod,
};
use folioneer_lib::use_cases::shared::valuation::PerformanceMetric;
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use jiff::civil::Date;

const EURO: i64 = 1_000_000;

/// This computer's day.
fn this_day() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// The today a read is made on.
fn date(text: &str) -> Date {
    text.parse().expect("a date written YYYY-MM-DD")
}

struct Ctx {
    services: AppContainer,
    ardent: String,
}

impl Ctx {
    /// Ardent, worth 1.00 € a unit.
    async fn new() -> Self {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        let services = AppContainer::for_headless(pool);
        let ardent = services
            .asset_service
            .create_asset(CreateAssetDTO {
                kind: None,
                name: "Ardent".to_string(),
                reference: "ARD".to_string(),
                isin: None,
                class: AssetClass::Stocks,
                currency: "EUR".to_string(),
                risk_level: 3,
                category_id: SYSTEM_CATEGORY_ID.to_string(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .expect("asset")
            .id;
        let ctx = Self { services, ardent };
        ctx.priced("2010-01-01", EURO).await;
        ctx
    }

    async fn priced(&self, date: &str, price: i64) {
        self.services
            .asset_service
            .record_asset_price_in_micros(&self.ardent, day(date), price)
            .await
            .expect("price");
    }

    /// An account with `cash` euros paid in on `date`.
    async fn account(&self, name: &str, date: &str, cash: i64) -> String {
        self.services
            .asset_service
            .seed_cash_asset("EUR")
            .await
            .expect("cash asset");
        let id = self
            .services
            .account_service
            .create(name.into(), String::new(), "EUR".into(), false)
            .await
            .expect("account")
            .id;
        self.cash()
            .record_deposit(&id, EntryDate::on_the_day(day(date)), cash * EURO, None)
            .await
            .expect("deposit");
        id
    }

    /// Ardent's performance across every account.
    async fn whole_portfolio(&self) -> AccountPerformanceResponse {
        self.across_accounts(Some(&self.ardent)).await
    }

    /// The year to date of each account of the list.
    async fn accounts_list(&self) -> Vec<Option<i64>> {
        AccountSummaryUseCase::new(
            Arc::clone(&self.services.account_service),
            Arc::clone(&self.services.asset_service) as _,
            Arc::clone(&self.services.currency_service),
        )
        .get_account_summaries_for_holder(None)
        .await
        .expect("the accounts list")
        .summaries
        .iter()
        .map(|account| account.ytd_performance_pct)
        .collect()
    }

    /// The performance of every account together, or of one `asset` in them.
    async fn across_accounts(&self, asset: Option<&str>) -> AccountPerformanceResponse {
        GlobalPerformanceUseCase::new(
            Arc::clone(&self.services.account_service),
            Arc::clone(&self.services.asset_service) as _,
            Arc::clone(&self.services.currency_service),
        )
        .get_global_performance(None, asset)
        .await
        .expect("performance")
    }

    /// `factor` new units for one old, in micros.
    async fn split(&self, account: &str, date: &str, factor: i64) {
        self.services
            .account_service
            .record_split(
                account,
                self.ardent.clone(),
                EntryDate::on_the_day(day(date)),
                factor,
                None,
            )
            .await
            .expect("split");
    }

    fn cash(&self) -> CashUseCase {
        CashUseCase::new(
            Arc::clone(&self.services.account_service),
            Arc::clone(&self.services.asset_service) as _,
        )
    }

    /// Units worth `worth` micros at 1.00 €, bought for `total`.
    async fn buy(&self, account: &str, date: &str, worth: i64, total: i64) {
        self.traded(
            self.services
                .account_service
                .buy_holding(
                    account,
                    TradeOp {
                        asset_id: self.ardent.clone(),
                        date: EntryDate::on_the_day(day(date)),
                        quantity: from_surface(worth),
                        unit_price: (total as i128 * EURO as i128 / worth as i128) as i64,
                        exchange_rate: EURO,
                        fees: 0,
                        total_amount: Some(total),
                        note: None,
                    },
                )
                .await,
        );
    }

    async fn sell(&self, account: &str, date: &str, worth: i64, total: i64) {
        self.traded(
            self.services
                .account_service
                .sell_holding(
                    account,
                    TradeOp {
                        asset_id: self.ardent.clone(),
                        date: EntryDate::on_the_day(day(date)),
                        quantity: from_surface(worth),
                        unit_price: (total as i128 * EURO as i128 / worth as i128) as i64,
                        exchange_rate: EURO,
                        fees: 0,
                        total_amount: Some(total),
                        note: None,
                    },
                )
                .await,
        );
    }

    fn traded<T>(&self, recorded: Result<T, AccountError>) {
        assert!(recorded.is_ok(), "{:?}", recorded.err());
    }

    /// Ardent's windows in the account's details.
    async fn line(&self, account: &str) -> HoldingPeriodPerformance {
        AccountDetailsUseCase::new(
            Arc::clone(&self.services.account_service),
            Arc::clone(&self.services.asset_service) as _,
            Arc::clone(&self.services.currency_service),
        )
        .get_account_details(account, None)
        .await
        .expect("details")
        .holdings
        .into_iter()
        .find(|holding| holding.asset_id == self.ardent)
        .expect("Ardent")
        .period_performance
    }

    async fn performance(&self, account: &str, asset: Option<&str>) -> AccountPerformanceResponse {
        AccountPerformanceUseCase::new(
            Arc::clone(&self.services.account_service),
            Arc::clone(&self.services.asset_service) as _,
            Arc::clone(&self.services.currency_service),
        )
        .get_account_performance(account, asset)
        .await
        .expect("performance")
    }
}

fn year(read: &AccountPerformanceResponse, year: i32) -> &PerformancePeriod {
    read.yearly
        .iter()
        .find(|row| row.year == year)
        .expect("a row")
}

/// A figure as the window shows it, in cents and in hundredths of a percent.
fn shown(metric: &Option<PerformanceMetric>) -> (i64, Option<i64>) {
    let metric = metric.as_ref().expect("a figure");
    let hundredths = |pct: i64| (pct as f64 / 10_000.0).round() as i64;
    (metric.gain / 10_000, metric.pct.map(hundredths))
}

// ACD-S1 / ACD-056 — the account's line, dust with two round trips in a week, reads its loss
// on what was invested.
#[tokio::test]
async fn acd_s1_a_line_reads_its_windows_on_what_was_invested() {
    let ctx = Ctx::new().await;
    let on = |days_ago: i64| (this_day() - jiff::Span::new().days(days_ago)).to_string();
    let broker = ctx.account("Broker", "2015-01-02", 10_000).await;
    ctx.buy(&broker, "2015-01-05", 20_000, 20_000).await;
    ctx.buy(&broker, &on(600), 3_000 * EURO, 3_000 * EURO).await;
    ctx.sell(&broker, &on(597), 3_000 * EURO, 2_930 * EURO)
        .await;
    ctx.buy(&broker, &on(596), 3_000 * EURO, 3_000 * EURO).await;
    ctx.sell(&broker, &on(594), 3_000 * EURO, 2_935 * EURO)
        .await;

    let ardent = ctx.line(&broker).await;
    assert_eq!(ardent.five_years, Some(-4_500_000));
    assert_eq!(ardent.one_year, Some(0));
}

// ACD-S3 / ACD-057 — bought three years ago and not touched since: ten percent over two years,
// and no figure over five.
#[tokio::test]
async fn acd_s3_a_window_longer_than_the_line_has_no_figure() {
    let ctx = Ctx::new().await;
    let today = this_day();
    let bought_on = (today - jiff::Span::new().days(1_095)).to_string();
    let broker = ctx.account("Broker", &bought_on, 10_000).await;
    ctx.buy(&broker, &bought_on, 1_000 * EURO, 1_000 * EURO)
        .await;
    ctx.priced(
        &(today - jiff::Span::new().days(800)).to_string(),
        1_100_000,
    )
    .await;
    ctx.priced(&today.to_string(), 1_210_000).await;

    let ardent = ctx.line(&broker).await;
    assert_eq!(ardent.two_years, Some(10_000_000));
    assert_eq!(ardent.five_years, None);
}

// PRF-S4 / PRF-035 / PRF-083D — sold out for a year, then bought again: since the start, the
// year without it does not count.
#[tokio::test]
async fn prf_s4_sold_out_then_bought_again() {
    let ctx = Ctx::new().await;
    let broker = ctx.account("Broker", "2023-01-01", 10_000).await;
    ctx.buy(&broker, "2023-01-01", 1_000 * EURO, 1_000 * EURO)
        .await;
    ctx.sell(&broker, "2023-12-31", 1_000 * EURO, 1_500 * EURO)
        .await;
    ctx.buy(&broker, "2025-01-01", 2_000 * EURO, 2_000 * EURO)
        .await;
    ctx.priced("2025-12-31", 1_050_000).await;

    let read = ctx.performance(&broker, Some(&ctx.ardent)).await;
    let since_the_start = |of: i32| shown(&year(&read, of).since_inception);
    assert_eq!(since_the_start(2023), (50_000, Some(5_000)));
    assert_eq!(since_the_start(2024), (50_000, Some(5_000)));
    assert_eq!(since_the_start(2025), (60_000, Some(4_000)));
}

// PRF-S5 / PRF-032 — an account's percentage counts the whole year.
#[tokio::test]
async fn prf_s5_money_that_only_passed_through_an_account() {
    let ctx = Ctx::new().await;
    let broker = ctx.account("Broker", "2024-01-02", 100).await;
    ctx.cash()
        .record_withdrawal(
            &broker,
            EntryDate::on_the_day(day("2024-06-03")),
            100 * EURO,
            None,
        )
        .await
        .expect("withdrawal");
    ctx.cash()
        .record_deposit(
            &broker,
            EntryDate::on_the_day(day("2025-03-03")),
            3_000 * EURO,
            None,
        )
        .await
        .expect("deposit");
    ctx.buy(&broker, "2025-03-03", 3_000 * EURO, 3_000 * EURO)
        .await;
    ctx.sell(&broker, "2025-03-10", 3_000 * EURO, 2_930 * EURO)
        .await;
    ctx.cash()
        .record_withdrawal(
            &broker,
            EntryDate::on_the_day(day("2025-03-10")),
            2_930 * EURO,
            None,
        )
        .await
        .expect("withdrawal");

    let read = ctx.performance(&broker, None).await;
    let shown = shown(&year(&read, 2025).period_over_period);
    assert_eq!(shown, (-7_000, Some(-6_107)));
}

// PRF-S6 / GPF-031 — one asset in two accounts: held all year in the whole portfolio, one week
// in the account that traded it.
#[tokio::test]
async fn prf_s6_one_asset_in_two_accounts() {
    let ctx = Ctx::new().await;
    let bank = ctx.account("Bank", "2020-01-02", 1_000).await;
    ctx.buy(&bank, "2020-01-02", 1_000 * EURO, 1_000 * EURO)
        .await;
    let broker = ctx.account("Broker", "2025-03-03", 3_000).await;
    ctx.buy(&broker, "2025-03-03", 3_000 * EURO, 3_000 * EURO)
        .await;
    ctx.sell(&broker, "2025-03-10", 3_000 * EURO, 2_930 * EURO)
        .await;

    let whole = ctx.whole_portfolio().await;
    let (_, whole) = shown(&year(&whole, 2025).period_over_period);
    assert_eq!(whole, Some(-628));

    let broker = ctx.performance(&broker, Some(&ctx.ardent)).await;
    let (_, broker) = shown(&year(&broker, 2025).since_inception);
    assert_eq!(broker, Some(-233));
}

// GPF-031 / PRF-085 — each account records its own split: a 1-for-10 in both, then one sells
// out. The other still holds its share, so the figures of the whole portfolio go on.
#[tokio::test]
async fn gpf_031_a_reverse_split_in_two_accounts_leaves_the_position_open() {
    let ctx = Ctx::new().await;
    let bank = ctx.account("Bank", "2023-01-02", 10).await;
    let broker = ctx.account("Broker", "2023-01-02", 10).await;
    for account in [&bank, &broker] {
        ctx.buy(account, "2023-01-02", 10 * EURO, 10 * EURO).await;
        ctx.split(account, "2023-06-01", EURO / 10).await;
    }
    ctx.priced("2023-06-01", 10 * EURO).await;
    ctx.sell(&bank, "2023-07-03", EURO, 10 * EURO).await;
    ctx.priced("2024-12-31", 12 * EURO).await;
    ctx.priced("2025-12-31", 15 * EURO).await;

    let whole = ctx.whole_portfolio().await;
    let whole = year(&whole, 2025);
    // From 12 to 15 on the share still held: +25 %.
    assert_eq!(shown(&whole.period_over_period), (300, Some(2_500)));
    // 20 invested for 182 days, then 10 for 912: +5 on 11.66.
    let (gain, percent) = shown(&whole.since_inception);
    assert_eq!(gain, 500);
    assert_eq!(percent, Some(4_287));
    assert!(whole.annualized_yield.is_some());
}

// GPF-031 / PRF-085 — a 2-for-1 recorded in two accounts, everything sold: the position closes
// at the last sale, and its figures stay as they were then.
#[tokio::test]
async fn gpf_031_a_split_in_two_accounts_closes_with_the_last_sale() {
    let ctx = Ctx::new().await;
    let bank = ctx.account("Bank", "2023-01-02", 10).await;
    let broker = ctx.account("Broker", "2023-01-02", 10).await;
    for account in [&bank, &broker] {
        ctx.buy(account, "2023-01-02", 10 * EURO, 10 * EURO).await;
        ctx.split(account, "2023-06-01", 2 * EURO).await;
    }
    ctx.sell(&bank, "2023-07-03", 20 * EURO, 11 * EURO).await;
    ctx.sell(&broker, "2023-12-29", 20 * EURO, 12 * EURO).await;

    let whole = ctx.whole_portfolio().await;
    let (closed, later) = (year(&whole, 2023), year(&whole, 2025));
    assert_eq!(shown(&closed.since_inception).0, 300);
    assert_eq!(
        shown(&later.since_inception),
        shown(&closed.since_inception)
    );
    assert_eq!(
        shown(&later.annualized_yield),
        shown(&closed.annualized_yield)
    );
    assert!(later.period_over_period.is_none());
}

// GPF-031 — an asset one account holds, split: the whole portfolio reads what the account does.
#[tokio::test]
async fn gpf_031_a_split_in_one_account_reads_as_the_account_does() {
    let ctx = Ctx::new().await;
    let bank = ctx.account("Bank", "2023-01-02", 10).await;
    ctx.buy(&bank, "2023-01-02", 10 * EURO, 10 * EURO).await;
    ctx.split(&bank, "2023-06-01", 2 * EURO).await;
    ctx.sell(&bank, "2023-07-03", 5 * EURO, 6 * EURO).await;

    let whole = ctx.whole_portfolio().await;
    let alone = ctx.performance(&bank, Some(&ctx.ardent)).await;
    // 10 invested for 182 days, then 4: for 181 days at the end of 2023, 912 two years later.
    for (read, percent) in [(2023, 15_696), (2025, 22_008)] {
        let (whole, alone) = (year(&whole, read), year(&alone, read));
        assert_eq!(whole.end_value, 15 * EURO);
        assert_eq!(shown(&whole.since_inception), (1_100, Some(percent)));
        assert_eq!(shown(&whole.since_inception), shown(&alone.since_inception));
    }
}

// PRF-S9 / PRF-089 — an account opened today has no percentage yet, and no cause is named for
// it, in the account as in the whole portfolio.
#[tokio::test]
async fn prf_s9_an_account_opened_today_has_no_percentage_and_no_cause() {
    let ctx = Ctx::new().await;
    let broker = ctx.account("Broker", "2026-08-14", 1_000).await;

    for read in [
        reading_at(date("2026-08-14"), ctx.performance(&broker, None)).await,
        reading_at(date("2026-08-14"), ctx.across_accounts(None)).await,
    ] {
        assert_eq!(read.lifetime_unavailable, None);
        assert_eq!((read.yearly.len(), read.monthly.len()), (1, 1));
        for row in read.yearly.iter().chain(&read.monthly) {
            assert_eq!(shown(&row.since_inception), (0, None));
            assert!(!row.since_inception_explained);
        }
    }
}

// PRF-S11 / PRF-089 — the month whose last day is the first deposit's has no percentage and no
// cause; the month after has its percentage.
#[tokio::test]
async fn prf_s11_a_first_deposit_on_the_last_day_of_a_month_has_no_cause() {
    let ctx = Ctx::new().await;
    let broker = ctx.account("Broker", "2026-07-31", 1_000).await;

    let read = reading_at(date("2026-08-14"), ctx.performance(&broker, None)).await;

    assert_eq!(read.lifetime_unavailable, None);
    let months: Vec<_> = read
        .monthly
        .iter()
        .map(|row| (shown(&row.since_inception).1, row.since_inception_explained))
        .collect();
    assert_eq!(months, [(Some(0), false), (None, false)]);
    // PRF-034 — nor has the year to date, which starts that day.
    let year_to_date: Vec<_> = read
        .monthly
        .iter()
        .map(|row| shown(&row.year_to_date))
        .collect();
    assert_eq!(year_to_date, [(0, Some(0)), (0, None)]);
}

// PRF-089 / PRF-083E — an asset bought and sold on its first day counts that day: it has its
// percentage that day and later, and no cause is named, in the account as across accounts.
#[tokio::test]
async fn prf_089_an_asset_in_and_out_on_its_first_day_has_its_percentage() {
    let ctx = Ctx::new().await;
    let broker = ctx.account("Broker", "2026-07-01", 1_000).await;
    ctx.buy(&broker, "2026-08-14", 1_000 * EURO, 1_000 * EURO)
        .await;
    ctx.sell(&broker, "2026-08-14", 1_000 * EURO, 900 * EURO)
        .await;

    for today in ["2026-08-14", "2026-09-20"] {
        for read in [
            reading_at(date(today), ctx.performance(&broker, Some(&ctx.ardent))).await,
            reading_at(date(today), ctx.whole_portfolio()).await,
        ] {
            assert_eq!(read.lifetime_unavailable, None, "read on {today}");
            for row in read.yearly.iter().chain(&read.monthly) {
                assert_eq!(shown(&row.since_inception), (-10_000, Some(-1_000)));
            }
        }
    }
}

// PRF-S12 / PRF-087 — more taken out than paid in, all time counted: the cause is still named.
#[tokio::test]
async fn prf_s12_more_taken_out_than_paid_in_names_its_cause() {
    let ctx = Ctx::new().await;
    let broker = ctx.account("Broker", "2025-03-01", 1_000).await;
    ctx.buy(&broker, "2025-03-01", 1_000 * EURO, 1_000 * EURO)
        .await;
    ctx.sell(&broker, "2025-03-02", 1_000 * EURO, 3_000 * EURO)
        .await;
    ctx.cash()
        .record_withdrawal(
            &broker,
            EntryDate::on_the_day(day("2025-03-02")),
            3_000 * EURO,
            None,
        )
        .await
        .expect("withdrawal");

    let read = ctx.performance(&broker, None).await;

    assert_eq!(
        read.lifetime_unavailable,
        Some(LifetimeUnavailable::NoInvestedCapital)
    );
    let row = year(&read, 2025);
    assert_eq!(shown(&row.since_inception).1, None);
    assert!(row.since_inception_explained);
}

// PRF-S10 / PRF-034, ACC-024, GPF-031 — in an account's first year, the year to date starts on
// its first transaction, as the figure since inception does.
#[tokio::test]
async fn prf_s10_an_account_opened_in_july_counts_its_year_from_there() {
    let ctx = Ctx::new().await;
    let broker = ctx.account("Broker", "2026-07-01", 1_000).await;
    ctx.buy(&broker, "2026-07-01", 1_000 * EURO, 1_000 * EURO)
        .await;
    ctx.priced("2026-07-31", 1_100_000).await;
    let today = date("2026-07-31");

    for read in [
        reading_at(today, ctx.performance(&broker, None)).await,
        reading_at(today, ctx.across_accounts(None)).await,
    ] {
        let july = &read.monthly[0];
        assert_eq!(shown(&july.year_to_date), (10_000, Some(1_000)));
        assert_eq!(shown(&july.since_inception), (10_000, Some(1_000)));
    }
    let listed = reading_at(today, ctx.accounts_list()).await;
    assert_eq!(listed, [Some(10_000_000)]);
}
