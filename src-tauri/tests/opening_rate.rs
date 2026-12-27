//! An opening balance between two currencies takes its exchange rate, which values what the
//! account holds and never changes its cost (TRX-S4, TRX-S5, TRX-S7, FXR-S9, TRX-014, TRX-015,
//! TRX-047, TRX-051, TRX-066).

#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use day::day;
use folioneer_lib::use_cases::transaction::correction::CorrectionFields;

use folioneer_lib::context::account::EntryDate;
use std::sync::Arc;

use folioneer_lib::context::account::{AccountError, Transaction};
use folioneer_lib::core::today::reading_at;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::portfolio::account_details::{AccountDetailsUseCase, HoldingDetail};
use folioneer_lib::use_cases::transaction::shared::{code_of, TransactionDraftError};
use folioneer_lib::use_cases::transaction::trade::{OpenHoldingError, OpeningBalanceDraft};
use portfolio::Portfolio;

const TODAY: &str = "2026-04-15";
const OPENED: &str = "2025-06-02";
const EURO: i64 = 1_000_000;

/// Ten shares in dollars held in an account in euros, that cost 800.00 €.
struct Held {
    p: Portfolio,
    account: String,
    ardent: String,
}

impl Held {
    async fn none_yet() -> Self {
        let p = Portfolio::new().await;
        let account = p.account("Broker", "EUR").await;
        let ardent = p.stock("ARDENT", "USD").await;
        Self { p, account, ardent }
    }

    /// Entered at `rate` (micro-units), as a person enters them today.
    async fn entered(&self, rate: Option<i64>) -> Result<Transaction, OpenHoldingError> {
        self.p
            .trade()
            .open_holding(
                &self.account,
                self.ardent.clone(),
                EntryDate::on_the_day(OPENED.parse().expect("a date")),
                from_surface(10 * EURO),
                800 * EURO,
                rate,
            )
            .await
    }

    /// Kept as they were when no rate was asked for.
    async fn kept_without_a_rate(&self) -> Transaction {
        self.p
            .opened(&self.account, &self.ardent, OPENED, 10, 80)
            .await;
        self.transaction().await
    }

    async fn transaction(&self) -> Transaction {
        let service = &self.p.services.account_service;
        let all = service
            .get_all_transactions_for_account(&self.account)
            .await;
        all.expect("transactions").remove(0)
    }

    async fn corrected(
        &self,
        units: i64,
        total: Option<i64>,
        rate: Option<i64>,
    ) -> Result<Transaction, AccountError> {
        let stored = self.transaction().await;
        self.p
            .recording()
            .correct_transaction(
                &self.account,
                &stored.id,
                CorrectionFields {
                    date: EntryDate::on_the_day(stored.date),
                    quantity: from_surface(units * EURO),
                    unit_price: 0,
                    currency: None,
                    exchange_rate: rate,
                    fees: 0,
                    total,
                    note: None,
                },
            )
            .await
    }

    /// The line of the shares on the account's page, which counts for as much as the account.
    async fn line(&self) -> HoldingDetail {
        self.line_as_of(None).await
    }

    async fn line_as_of(&self, date: Option<&str>) -> HoldingDetail {
        let details = AccountDetailsUseCase::new(
            Arc::clone(&self.p.services.account_service),
            Arc::clone(&self.p.services.asset_service) as _,
            Arc::clone(&self.p.services.currency_service),
        );
        let page = reading_at(
            TODAY.parse().expect("a date"),
            details.get_account_details(
                &self.account,
                date.map(|date| date.parse().expect("a date")),
            ),
        )
        .await
        .expect("details");
        let line = page
            .holdings
            .into_iter()
            .find(|h| h.asset_id == self.ardent);
        let line = line.expect("line");
        assert_eq!(line.market_value, page.total_global_value);
        line
    }

    fn draft(&self, rate: Option<i64>) -> OpeningBalanceDraft {
        OpeningBalanceDraft {
            account_id: self.account.clone(),
            asset_id: self.ardent.clone(),
            date: OPENED.into(),
            quantity: from_surface(10 * EURO),
            total_cost: Some(800 * EURO),
            exchange_rate: rate,
        }
    }
}

fn code<T>(checked: Result<T, TransactionDraftError>) -> String {
    checked
        .err()
        .map_or("recordable".to_string(), |error| code_of(&error))
}

// TRX-S4 — TRX-014, TRX-047, FXR-038: refused without its rate; the rate typed values the
// shares and leaves their cost.
#[tokio::test]
async fn trx_s4_shares_already_held_are_valued_at_the_rate_entered() {
    let held = Held::none_yet().await;
    let refused = held.entered(None).await;
    assert!(
        matches!(
            &refused,
            Err(OpenHoldingError::Account(AccountError::ExchangeRateMissing { from_currency, to_currency }))
                if from_currency == "USD" && to_currency == "EUR"
        ),
        "{refused:?}"
    );
    assert_eq!(
        code(
            held.p
                .trade()
                .validate_opening_balance_draft(&held.draft(None))
                .await
        ),
        "ExchangeRateMissing"
    );

    let stored = held.entered(Some(900_000)).await.expect("opened");
    assert_eq!(stored.total_amount, 800 * EURO);
    assert_eq!(stored.unit_price, 80 * EURO);
    held.p.priced(&held.ardent, TODAY, 100.0).await;
    let line = held.line().await;
    assert_eq!(line.cost_basis, 800 * EURO);
    assert_eq!(line.market_value, 900 * EURO);
    assert_eq!(line.unrealized_pnl, Some(100 * EURO));
}

// TRX-S5 — TRX-051, FXR-038: a rate typed wrong is corrected, the cost stays.
#[tokio::test]
async fn trx_s5_a_corrected_rate_values_the_shares_again() {
    let held = Held::none_yet().await;
    held.entered(Some(9_000_000)).await.expect("opened");
    held.p.priced(&held.ardent, TODAY, 100.0).await;
    assert_eq!(held.line().await.market_value, 9_000 * EURO);

    held.corrected(10, Some(800 * EURO), Some(900_000))
        .await
        .expect("corrected");

    let line = held.line().await;
    assert_eq!(line.market_value, 900 * EURO);
    assert_eq!(line.cost_basis, 800 * EURO);
}

// TRX-S7 — TRX-014, TRX-051, FXR-043: a position kept without its rate asks for it when it is
// corrected.
#[tokio::test]
async fn trx_s7_an_old_position_asks_for_its_rate_when_corrected() {
    let held = Held::none_yet().await;
    held.kept_without_a_rate().await;
    let refused = held.corrected(12, Some(800 * EURO), None).await;
    assert!(
        matches!(refused, Err(AccountError::ExchangeRateMissing { .. })),
        "{refused:?}"
    );

    let corrected = held.corrected(12, Some(800 * EURO), Some(900_000)).await;

    let corrected = corrected.expect("corrected");
    assert_eq!(corrected.quantity, from_surface(12 * EURO));
    assert_eq!(corrected.total_amount, 800 * EURO);
    assert_eq!(corrected.exchange_rate, 900_000);
}

// TRX-051 — a correction that gives neither rate nor total keeps both.
#[tokio::test]
async fn trx_051_a_correction_keeps_the_rate_and_the_cost_it_does_not_name() {
    let held = Held::none_yet().await;
    held.entered(Some(900_000)).await.expect("opened");
    let corrected = held.corrected(16, None, None).await.expect("corrected");
    assert_eq!(corrected.exchange_rate, 900_000);
    assert_eq!(corrected.total_amount, 800 * EURO);
    assert_eq!(corrected.unit_price, 50 * EURO);
}

// TRX-015 / TRX-056 — the rate is one in the account's currency, and within the bounds of a
// rate between two.
#[tokio::test]
async fn trx_015_a_rate_the_account_cannot_take_is_refused() {
    let mut held = Held::none_yet().await;
    for (rate, refusal) in [
        (0, "ExchangeRateNotPositive"),
        (-1, "ExchangeRateNotPositive"),
        (i64::MAX, "AmountOutOfRange"),
    ] {
        let refused = held.entered(Some(rate)).await.expect_err("refused");
        assert_eq!(code_of(&refused), refusal);
        let draft = held.draft(Some(rate));
        let checked = held.p.trade().validate_opening_balance_draft(&draft).await;
        assert_eq!(code(checked), refusal);
    }

    held.ardent = held.p.stock("LOCAL", "EUR").await;
    let refused = held.entered(Some(900_000)).await.expect_err("refused");
    assert_eq!(code_of(&refused), "ExchangeRateNotOne");
    for rate in [None, Some(EURO)] {
        let stored = held.entered(rate).await.expect("opened");
        assert_eq!(stored.exchange_rate, EURO);
    }
}

// TRX-066 — the draft says the first problem: a missing rate before the figures, a rate it
// refuses after them and before the date.
#[tokio::test]
async fn trx_066_the_draft_says_the_first_problem() {
    let mut held = Held::none_yet().await;
    let trade = held.p.trade();
    let wrong = |rate, quantity, date: &str, total| OpeningBalanceDraft {
        quantity,
        date: date.into(),
        total_cost: total,
        ..held.draft(rate)
    };
    let first = |draft: OpeningBalanceDraft| {
        let trade = &trade;
        async move { code(trade.validate_opening_balance_draft(&draft).await) }
    };
    assert_eq!(first(wrong(None, 0, "?", None)).await, "TotalCostMissing");
    assert_eq!(
        first(wrong(None, 0, "?", Some(-1))).await,
        "ExchangeRateMissing"
    );
    assert_eq!(
        first(wrong(Some(0), 0, "?", Some(-1))).await,
        "QuantityNotPositive"
    );
    assert_eq!(
        first(wrong(Some(0), 1, "?", Some(-1))).await,
        "InvalidTotalCost"
    );
    assert_eq!(
        first(wrong(Some(0), 1, "?", Some(1))).await,
        "ExchangeRateNotPositive"
    );
    assert_eq!(
        first(wrong(Some(EURO), 1, OPENED, Some(1))).await,
        "recordable"
    );

    held.ardent = held.p.stock("LOCAL", "EUR").await;
    let local = OpeningBalanceDraft {
        date: "2999-01-01".into(),
        ..held.draft(Some(900_000))
    };
    assert_eq!(
        code(trade.validate_opening_balance_draft(&local).await),
        "ExchangeRateNotOne"
    );
    assert_eq!(
        code(
            trade
                .validate_opening_balance_draft(&held.draft(None))
                .await
        ),
        "recordable"
    );
}

// TRX-066 — recording and correcting refuse in the draft's order: a rate other than one in the
// account's currency after a quantity of 0.
#[tokio::test]
async fn trx_066_recording_and_correcting_refuse_what_the_draft_refuses_first() {
    let mut held = Held::none_yet().await;
    held.ardent = held.p.stock("LOCAL", "EUR").await;
    let trade = held.p.trade();
    let stored = held.entered(None).await.expect("opened");
    for (quantity, rate, refusal) in [
        (0, 900_000, "QuantityNotPositive"),
        (1, 0, "ExchangeRateNotPositive"),
        (1, 900_000, "ExchangeRateNotOne"),
    ] {
        let draft = OpeningBalanceDraft {
            quantity,
            ..held.draft(Some(rate))
        };
        assert_eq!(
            code(trade.validate_opening_balance_draft(&draft).await),
            refusal
        );
        let date = EntryDate::on_the_day(OPENED.parse().expect("a date"));
        let recorded = trade
            .open_holding(
                &held.account,
                held.ardent.clone(),
                date,
                quantity,
                EURO,
                Some(rate),
            )
            .await;
        assert_eq!(code_of(&recorded.expect_err("refused")), refusal);
        let corrected = held
            .p
            .recording()
            .correct_transaction(
                &held.account,
                &stored.id,
                CorrectionFields {
                    date: EntryDate::on_the_day(stored.date),
                    quantity,
                    unit_price: 0,
                    currency: None,
                    exchange_rate: Some(rate),
                    fees: 0,
                    total: None,
                    note: None,
                },
            )
            .await;
        assert_eq!(code_of(&corrected.expect_err("refused")), refusal);
    }
}

// FXR-S9 — FXR-034, FXR-035, FXR-043: a position kept without its rate counts for its cost
// until a rate is recorded.
#[tokio::test]
async fn fxr_s9_an_old_position_is_worth_its_cost_until_a_rate_is_known() {
    let held = Held::none_yet().await;
    held.kept_without_a_rate().await;
    held.p.priced(&held.ardent, TODAY, 100.0).await;
    let line = held.line().await;
    assert_eq!(line.market_value, 800 * EURO);
    assert_eq!(line.unrealized_pnl, None);
    assert_eq!(line.performance_pct, None);
    assert_eq!(line.total_return_pct, None);
    assert_eq!(line.period_performance.ytd, None);

    held.p
        .services
        .currency_service
        .record_currency_rate("USD".into(), "EUR".into(), day(TODAY), 900_000)
        .await
        .expect("rate");
    let line = held.line().await;
    assert_eq!(line.market_value, 900 * EURO);
    assert_eq!(line.unrealized_pnl, Some(100 * EURO));
}

// ACD-052B / FXR-034 — on a past date too, a priced position without a usable rate is worth its
// cost, though its price is known.
#[tokio::test]
async fn acd_052b_on_a_past_date_a_position_without_a_rate_is_worth_its_cost() {
    let held = Held::none_yet().await;
    held.kept_without_a_rate().await;
    held.p.priced(&held.ardent, "2025-07-01", 100.0).await;
    let line = held.line_as_of(Some("2025-08-01")).await;
    assert_eq!(line.current_price, Some(100 * EURO));
    assert_eq!(line.market_value, 800 * EURO);
    assert_eq!(line.unrealized_pnl, None);
}

// FEE-073 / FEE-054 — a deduction of a priced position without a usable rate counts 0, while
// what is left of the position is worth its cost.
#[tokio::test]
async fn fee_073_a_deduction_without_a_usable_rate_counts_nothing() {
    let held = Held::none_yet().await;
    let accounts = &held.p.services.account_service;
    accounts
        .update(
            held.account.clone(),
            "Broker".into(),
            String::new(),
            "EUR".into(),
            true,
        )
        .await
        .expect("fees enabled");
    held.kept_without_a_rate().await;
    held.p.priced(&held.ardent, "2025-07-01", 100.0).await;
    accounts
        .record_management_fee(
            &held.account,
            held.ardent.clone(),
            EntryDate::on_the_day("2025-08-01".parse().expect("a date")),
            10 * EURO,
            None,
        )
        .await
        .expect("deducted");
    let line = held.line().await;
    assert_eq!(line.quantity, "9");
    assert_eq!(line.management_fees, 0);
    assert_eq!(line.market_value, line.cost_basis);
}
