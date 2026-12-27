//! AGT-072 / AGT-090 — a preview refuses what the write it previews refuses, with the same
//! code: a transfer re-costed into an archived account (ACC-061B), and a figure the replay
//! takes past the largest amount (TRX-020). Neither writes anything.

#[path = "common/portfolio.rs"]
mod portfolio;

use folioneer_lib::context::account::CorrectionTerms;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::ShownReplacement;
use folioneer_lib::context::account::TransferTerms;
use folioneer_lib::context::account::{
    Account, AccountError, AccountService, FractionEntry, FractionOperation, FractionPart,
    RecordingOp, ShareExchangeEntry, SplitEntry, TradeOp, Transaction,
};
use folioneer_lib::shared::domain::quantity::from_surface;
use jiff::civil::Date;
use portfolio::Portfolio;

const ONE: i64 = 1_000_000;

fn day(date: &str) -> Date {
    date.parse().expect("a date written YYYY-MM-DD")
}

fn units(quantity: i64) -> i64 {
    from_surface(quantity * ONE)
}

/// What an operation's preview and its write answer: the refusal of each, or none.
type Answers = (&'static str, Option<AccountError>, Option<AccountError>);

macro_rules! asked {
    ($name:literal, $preview:expr, $write:expr) => {
        ($name, $preview.await.err(), $write.await.err())
    };
}

struct Accounts {
    p: Portfolio,
    bank: String,
    third: String,
    share: String,
    other: String,
}

impl Accounts {
    /// Bank, a third account, and two shares.
    async fn new() -> Self {
        let p = Portfolio::new().await;
        let account = |name: &str| {
            let (service, name) = (&p.services.account_service, name.to_string());
            async move {
                let made: Result<Account, _> = service
                    .create(name, String::new(), "EUR".to_string(), false)
                    .await;
                made.expect("account").id
            }
        };
        let (bank, third) = (account("Bank").await, account("Third").await);
        let (share, other) = (p.stock("ACM", "EUR").await, p.stock("OTH", "EUR").await);
        let assets = &p.services.asset_service;
        assets.seed_cash_asset("EUR").await.expect("cash asset");
        Self {
            p,
            bank,
            third,
            share,
            other,
        }
    }

    fn service(&self) -> &AccountService {
        &self.p.services.account_service
    }

    async fn cash(&self, account: &str, date: &str, amount: i64) -> Transaction {
        self.service()
            .record_deposit(
                account,
                EntryDate::on_the_day(day(date)),
                amount * ONE,
                None,
            )
            .await
            .expect("deposit")
    }

    async fn bought(&self, account: &str, t: TradeOp) -> Transaction {
        self.service()
            .buy_holding(
                account,
                TradeOp {
                    asset_id: t.asset_id,
                    date: t.date,
                    quantity: t.quantity,
                    unit_price: t.unit_price,
                    exchange_rate: ONE,
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("purchase")
    }

    /// Every transaction and holding of every account, as they stand.
    async fn stored(&self, accounts: &[&String]) -> String {
        let mut stored = String::new();
        for account in accounts {
            let service = self.service();
            let journal = service.get_all_transactions_for_account(account).await;
            let holdings = service.get_holdings_for_account(account).await;
            stored += &format!("{:?}{:?}", journal.expect("read"), holdings.expect("read"));
        }
        stored
    }
}

fn trade(asset: &str, date: &str, quantity: i64, price: i64) -> TradeOp {
    TradeOp {
        asset_id: asset.to_string(),
        date: EntryDate::on_the_day(day(date)),
        quantity: units(quantity),
        unit_price: price * ONE,
        exchange_rate: ONE,
        fees: 0,
        total_amount: None,
        note: None,
    }
}

/// `given` units of an asset exchanged for `received` of another, in quantity units.
fn exchange(given: &str, received: &str, date: &str, quantities: (i64, i64)) -> ShareExchangeEntry {
    ShareExchangeEntry {
        asset_given_id: given.to_string(),
        asset_received_id: received.to_string(),
        given_currency: "EUR".to_string(),
        received_currency: "EUR".to_string(),
        date: EntryDate::on_the_day(day(date)),
        quantity_given: quantities.0,
        quantity_received: quantities.1,
        cash_paid: None,
        value_received: None,
        value_rate: ONE,
        note: None,
        spin_off: false,
        spin_off_percentage: None,
        fraction: None,
    }
}

fn split(asset: &str, date: &str, factor: i64) -> FractionOperation {
    FractionOperation::Split(SplitEntry {
        asset_id: asset.to_string(),
        date: EntryDate::on_the_day(day(date)),
        factor,
        note: None,
    })
}

fn split_op(asset: &str, date: &str, factor: i64) -> RecordingOp {
    RecordingOp::Split {
        asset_id: asset.to_string(),
        date: EntryDate::on_the_day(day(date)),
        factor,
        note: None,
    }
}

/// Half a share sold for one euro.
fn half() -> FractionPart {
    FractionPart {
        quantity: from_surface(ONE / 2),
        cash: ONE,
        date: None,
    }
}

/// Shares bought in Bank, four of them gone to Old Broker, archived since.
struct GoneToArchived {
    old: String,
    purchase: Transaction,
    /// The four transactions that stood for a transfer from Third, dearer, to Bank (AGT-090).
    four: [Transaction; 4],
}

impl GoneToArchived {
    async fn of(a: &Accounts) -> Self {
        let service = a.service();
        let (bank, third, share, other) = (&a.bank, &a.third, &a.share, &a.other);
        let old = a.p.account("Old Broker", "EUR").await;
        a.cash(bank, "2019-01-01", 100_000).await;
        a.cash(third, "2019-01-01", 100_000).await;
        let purchase = a.bought(bank, trade(share, "2019-01-03", 10, 40)).await;
        a.bought(bank, trade(other, "2019-01-03", 10, 50)).await;
        a.bought(third, trade(share, "2019-01-02", 10, 80)).await;
        let sale = service
            .sell_holding(
                third,
                TradeOp {
                    asset_id: share.clone(),
                    date: EntryDate::on_the_day(day("2019-01-04")),
                    quantity: units(5),
                    unit_price: 50 * ONE,
                    exchange_rate: ONE,
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("sale");
        let withdrawal = service
            .record_withdrawal(
                third,
                EntryDate::on_the_day(day("2019-01-04")),
                250 * ONE,
                None,
            )
            .await
            .expect("withdrawal");
        let deposit = a.cash(bank, "2019-01-04", 250).await;
        let bought_again = a.bought(bank, trade(share, "2019-01-04", 5, 50)).await;
        let four = [sale, withdrawal, deposit, bought_again];

        service
            .record_transfer(
                bank,
                &old,
                share.clone(),
                TransferTerms {
                    date: EntryDate::on_the_day(day("2019-02-01")),
                    quantity_sent: units(4),
                    quantity_received: units(4),
                    exchange_rate: ONE,
                    note: None,
                },
            )
            .await
            .expect("transfer");
        a.p.sold(&old, share, "2019-03-01", 4, 60).await;
        service
            .record_withdrawal(
                &old,
                EntryDate::on_the_day(day("2019-03-02")),
                240 * ONE,
                None,
            )
            .await
            .expect("withdrawal");
        service.archive(&old).await.expect("archived");
        Self {
            old,
            purchase,
            four,
        }
    }
}

/// The same half share, sold on its own.
fn half_of(asset: &str, date: &str) -> FractionEntry {
    FractionEntry {
        asset_id: asset.to_string(),
        date: EntryDate::on_the_day(day(date)),
        quantity: half().quantity,
        cash: half().cash,
        operation_group_id: None,
        operation_id: None,
        note: None,
    }
}

// AGT-072 / ACC-061B — shares bought in Bank went to an account since archived: what would
// move their cost is refused by the preview as by the write.
#[tokio::test]
async fn agt_072_a_preview_refuses_a_cost_moved_in_an_archived_account() {
    let a = Accounts::new().await;
    let service = a.service();
    let (bank, third, share, other) = (&a.bank, &a.third, &a.share, &a.other);
    let GoneToArchived {
        old,
        purchase,
        four,
    } = GoneToArchived::of(&a).await;
    let ids: Vec<String> = four.iter().map(|t| t.id.clone()).collect();
    let accounts = [bank, third, &old];
    let before = a.stored(&accounts).await;

    let on = "2019-01-20";
    let t = trade(share, on, 10, 80);
    let answers: Vec<Answers> = vec![
        asked!(
            "purchase",
            service.preview_recording(bank, RecordingOp::Buy(t.clone())),
            service.buy_holding(
                bank,
                TradeOp {
                    asset_id: t.asset_id.clone(),
                    date: t.date,
                    quantity: t.quantity,
                    unit_price: t.unit_price,
                    exchange_rate: ONE,
                    fees: 0,
                    total_amount: None,
                    note: None
                }
            )
        ),
        asked!(
            "correction",
            service.preview_correction(
                bank,
                &purchase.id,
                CorrectionTerms {
                    date: EntryDate::on_the_day(purchase.date),
                    quantity: units(10),
                    unit_price: 55 * ONE,
                    exchange_rate: ONE,
                    fees: 0,
                    total_amount: None,
                    note: None
                }
            ),
            service.correct_transaction(
                bank,
                &purchase.id,
                CorrectionTerms {
                    date: EntryDate::on_the_day(purchase.date),
                    quantity: units(10),
                    unit_price: 55 * ONE,
                    exchange_rate: ONE,
                    fees: 0,
                    total_amount: None,
                    note: None
                }
            )
        ),
        asked!(
            "opening balance",
            service.preview_opening(
                bank,
                share.clone(),
                EntryDate::on_the_day(day("2019-01-02")),
                units(10),
                90 * ONE,
                1_000_000
            ),
            service.open_holding(
                bank,
                share.clone(),
                EntryDate::on_the_day(day("2019-01-02")),
                units(10),
                90 * ONE,
                1_000_000
            )
        ),
        asked!(
            "split",
            service.preview_recording(bank, split_op(share, on, 2 * ONE)),
            service.record_split(
                bank,
                share.clone(),
                EntryDate::on_the_day(day(on)),
                2 * ONE,
                None
            )
        ),
        asked!(
            "split and its fraction",
            service.preview_with_fraction(bank, split(share, on, 1_050_000), half()),
            service.record_with_fraction(bank, split(share, on, 1_050_000), half())
        ),
        asked!(
            "fraction",
            service.preview_fraction(bank, half_of(share, "2019-01-03")),
            service.record_fraction(bank, half_of(share, "2019-01-03"))
        ),
        asked!(
            "share exchange",
            service.preview_share_exchange(bank, exchange(other, share, on, (units(10), units(5)))),
            service.record_share_exchange(bank, exchange(other, share, on, (units(10), units(5))))
        ),
        asked!(
            "transfer in",
            service.preview_transfer(
                third,
                bank,
                share.clone(),
                TransferTerms {
                    date: EntryDate::on_the_day(day(on)),
                    quantity_sent: units(2),
                    quantity_received: units(2),
                    exchange_rate: ONE,
                    note: None
                }
            ),
            service.record_transfer(
                third,
                bank,
                share.clone(),
                TransferTerms {
                    date: EntryDate::on_the_day(day(on)),
                    quantity_sent: units(2),
                    quantity_received: units(2),
                    exchange_rate: ONE,
                    note: None
                }
            )
        ),
        asked!(
            "replacement",
            service.preview_replacement(
                &ids,
                third,
                bank,
                share.clone(),
                TransferTerms {
                    date: EntryDate::on_the_day(day("2019-01-04")),
                    quantity_sent: units(5),
                    quantity_received: units(5),
                    exchange_rate: ONE,
                    note: None
                }
            ),
            service.replace_with_transfer(
                ShownReplacement {
                    replaced: &four,
                    cost: 400 * ONE
                },
                third,
                bank,
                share.clone(),
                TransferTerms {
                    date: EntryDate::on_the_day(day("2019-01-04")),
                    quantity_sent: units(5),
                    quantity_received: units(5),
                    exchange_rate: ONE,
                    note: None
                },
                None
            )
        ),
    ];
    for (operation, previewed, written) in answers {
        assert!(
            matches!(&written, Some(AccountError::ArchivedAccount { account_name, .. })
                if account_name == "Old Broker"),
            "{operation}: {written:?}"
        );
        assert_eq!(
            format!("{previewed:?}"),
            format!("{written:?}"),
            "{operation}"
        );
    }
    assert_eq!(a.stored(&accounts).await, before, "nothing is written");
}

// ACC-061 / TRX-062 — a draft being typed does not report that archived account: recording does.
#[tokio::test]
async fn acc_061_a_draft_is_checked_on_its_own_account_alone() {
    let a = Accounts::new().await;
    let (service, bank, share) = (a.service(), &a.bank, &a.share);
    GoneToArchived::of(&a).await;
    service
        .check_draft_recording(bank, RecordingOp::Buy(trade(share, "2019-01-20", 10, 80)))
        .await
        .expect("a draft of the purchase");
    service
        .preview_split(
            bank,
            share,
            EntryDate::on_the_day(day("2019-01-20")),
            2 * ONE,
        )
        .await
        .expect("a draft of the split");
}

// AGT-072 / TRX-020 — a cost of twenty million left on almost nothing: the unit cost the replay
// computes passes the largest amount, and the preview refuses it as the write does.
#[tokio::test]
async fn agt_072_a_preview_refuses_a_figure_past_the_limit() {
    let a = Accounts::new().await;
    let service = a.service();
    let (bank, share, other) = (&a.bank, &a.share, &a.other);
    let (opened, on) = (day("2019-01-02"), "2019-01-20");
    service
        .open_holding(
            bank,
            share.clone(),
            EntryDate::on_the_day(opened),
            units(10),
            20_000_000 * ONE,
            1_000_000,
        )
        .await
        .expect("opening balance");
    // The cost of the shares, at this rate, is two trillion dollars.
    let (dollars, rate) = (a.p.account("Dollars", "USD").await, 100_000 * ONE);
    let accounts = [bank, &dollars];
    let before = a.stored(&accounts).await;

    let answers: Vec<Answers> = vec![
        asked!(
            "split",
            service.preview_recording(bank, split_op(share, on, 1)),
            service.record_split(bank, share.clone(), EntryDate::on_the_day(day(on)), 1, None)
        ),
        asked!(
            "share exchange",
            service.preview_share_exchange(bank, exchange(share, other, on, (units(10), 1))),
            service.record_share_exchange(bank, exchange(share, other, on, (units(10), 1)))
        ),
        asked!(
            "transfer",
            service.preview_transfer(
                bank,
                &dollars,
                share.clone(),
                TransferTerms {
                    date: EntryDate::on_the_day(day(on)),
                    quantity_sent: units(10),
                    quantity_received: units(10),
                    exchange_rate: rate,
                    note: None
                }
            ),
            service.record_transfer(
                bank,
                &dollars,
                share.clone(),
                TransferTerms {
                    date: EntryDate::on_the_day(day(on)),
                    quantity_sent: units(10),
                    quantity_received: units(10),
                    exchange_rate: rate,
                    note: None
                }
            )
        ),
    ];
    for (operation, previewed, written) in answers {
        assert!(
            matches!(
                written,
                Some(AccountError::UnitPriceOutOfRange | AccountError::AmountOutOfRange)
            ),
            "{operation}: {written:?}"
        );
        assert_eq!(
            format!("{previewed:?}"),
            format!("{written:?}"),
            "{operation}"
        );
    }
    assert_eq!(a.stored(&accounts).await, before, "nothing is written");
}
