//! An asset that has a transaction keeps its currency (AST-005, AST-042, PFL-051C): the
//! scenarios AST-S1 to AST-S7, and AST-S8 and AST-S9 (AST-043), whose asset is not written.
//!
//! Exercises the full stack: the use case, the services as the application builds them, a real
//! in-memory database. The portfolio is invented data.

#[path = "common/portfolio.rs"]
mod portfolio;

use folioneer_lib::context::account::{AccountError, AmountPaid, EntryDate};
use folioneer_lib::context::asset::{
    Asset, AssetClass, AssetError, AssetInvalidReason, AssetKind, CreateAssetDTO, UpdateAssetDTO,
};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::portfolio::profile_move::ProfileMoveUseCase;
use folioneer_lib::use_cases::portfolio::update_asset::{UpdateAssetError, UpdateAssetUseCase};
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::income::IncomeUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use portfolio::Portfolio;
use std::sync::Arc;

const M: i64 = 1_000_000;

fn on(date: &str) -> EntryDate {
    EntryDate::on_the_day(date.parse().expect("a date written YYYY-MM-DD"))
}

fn cash(p: &Portfolio) -> CashUseCase {
    CashUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
    )
}

async fn stored(p: &Portfolio, asset: &str) -> Asset {
    let found = p.services.asset_service.get_asset_by_id(asset).await;
    found.expect("read").expect("asset")
}

/// The edit form of the asset as it opens: every field as stored.
async fn form(p: &Portfolio, asset: &str) -> UpdateAssetDTO {
    let asset = stored(p, asset).await;
    UpdateAssetDTO {
        asset_id: asset.id,
        kind: Some(asset.kind),
        name: asset.name,
        reference: asset.reference,
        isin: asset.isin,
        class: asset.class,
        currency: asset.currency,
        risk_level: asset.risk_level,
        exchange: asset.exchange,
        interest_bearing: asset.interest_bearing,
    }
}

async fn save(p: &Portfolio, form: UpdateAssetDTO) -> Result<Asset, UpdateAssetError> {
    UpdateAssetUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service),
    )
    .update_asset(form)
    .await
}

/// The asset edited to another currency, every other field left as it is.
async fn in_currency(
    p: &Portfolio,
    asset: &str,
    currency: &str,
) -> Result<Asset, UpdateAssetError> {
    let mut form = form(p, asset).await;
    form.currency = currency.into();
    save(p, form).await
}

fn assert_currency_kept(answer: &Result<Asset, UpdateAssetError>) {
    assert!(
        matches!(
            answer,
            Err(UpdateAssetError::Asset(AssetError::CurrencyNotEditable))
        ),
        "{answer:?}"
    );
}

// AST-S1 — the currency changed after a dividend: refused, and the dividend keeps its figures.
#[tokio::test]
async fn ast_s1_the_currency_stays_after_a_dividend() {
    let p = Portfolio::new().await;
    let account = p.account("Bank", "EUR").await;
    let cascade = p.stock("CASCADE", "USD").await;
    p.opened(&account, &cascade, "2026-01-05", 10, 100).await;
    let paid = AmountPaid::new(80 * M, Some("USD".into()), Some(920_000));
    let dividend = IncomeUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
    )
    .record_dividend(&account, cascade.clone(), on("2026-03-02"), paid, None)
    .await
    .expect("dividend");

    assert_currency_kept(&in_currency(&p, &cascade, "EUR").await);

    assert_eq!(stored(&p, &cascade).await.currency, "USD");
    let kept = p
        .services
        .account_service
        .get_transaction_by_id(&dividend.id)
        .await
        .expect("read")
        .expect("recorded");
    assert_eq!(kept.dividend_amount, Some(80 * M));
    assert_eq!(kept.dividend_currency.as_deref(), Some("USD"));
    assert_eq!(kept.exchange_rate, 920_000);
    assert_eq!(kept.total_amount, dividend.total_amount);
}

// AST-S2 — a wrong currency, corrected before any transaction.
#[tokio::test]
async fn ast_s2_an_asset_without_a_transaction_changes_currency() {
    let p = Portfolio::new().await;
    let ardent = p.stock("ARDENT", "EUR").await;

    in_currency(&p, &ardent, "USD").await.expect("edited");

    assert_eq!(stored(&p, &ardent).await.currency, "USD");
}

// AST-S3 — another field of an asset already bought: its name and its risk level change.
#[tokio::test]
async fn ast_s3_the_other_fields_of_a_bought_asset_change() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    p.opened(&account, &ardent, "2026-01-05", 5, 100).await;

    let mut form = form(&p, &ardent).await;
    form.name = "Ardent Energy".into();
    form.risk_level = 5;
    save(&p, form).await.expect("edited");

    let edited = stored(&p, &ardent).await;
    assert_eq!(edited.name, "Ardent Energy");
    assert_eq!(edited.risk_level, 5);
    assert_eq!(edited.currency, "USD");
}

// AST-S4 — a name and a currency changed together: nothing of the edit is saved.
#[tokio::test]
async fn ast_s4_a_refused_currency_saves_nothing_of_the_edit() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    p.opened(&account, &ardent, "2026-01-05", 5, 100).await;

    let mut form = form(&p, &ardent).await;
    form.name = "Ardent Energy".into();
    form.currency = "EUR".into();
    assert_currency_kept(&save(&p, form).await);

    let kept = stored(&p, &ardent).await;
    assert_eq!(kept.name, "ARDENT");
    assert_eq!(kept.currency, "USD");
}

// AST-S5 — everything sold, in an archived account: its transactions still count.
#[tokio::test]
async fn ast_s5_the_transactions_of_an_archived_account_count() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    p.opened(&account, &ardent, "2026-01-05", 5, 100).await;
    p.sold(&account, &ardent, "2026-02-02", 5, 120).await;
    cash(&p)
        .record_withdrawal(&account, on("2026-02-03"), 600 * M, None)
        .await
        .expect("withdrawal");
    let archived = p.services.account_service.archive(&account).await;
    let archived = archived.expect("archived");
    assert!(archived.archived);

    assert_currency_kept(&in_currency(&p, &ardent, "EUR").await);

    assert_eq!(stored(&p, &ardent).await.currency, "USD");
}

// AST-S6 — the only purchase deleted: the currency is editable again.
#[tokio::test]
async fn ast_s6_the_last_transaction_removed_frees_the_currency() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "EUR").await;
    cash(&p)
        .record_deposit(&account, on("2026-01-05"), 500 * M, None)
        .await
        .expect("deposit");
    let purchase = p
        .trade()
        .buy_holding(
            &account,
            TradeFigures {
                asset_id: ardent.clone(),
                date: on("2026-01-06"),
                quantity: from_surface(5 * M),
                unit_price: 100 * M,
                exchange_rate: Some(M),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("purchase");
    assert_currency_kept(&in_currency(&p, &ardent, "USD").await);

    p.recording()
        .cancel_transaction(&account, &purchase.id)
        .await
        .expect("deleted");
    in_currency(&p, &ardent, "USD").await.expect("edited");

    assert_eq!(stored(&p, &ardent).await.currency, "USD");
}

// AST-S7 — bought in another profile: its transactions count in the profile in use (PFL-051C).
#[tokio::test]
async fn ast_s7_the_transactions_of_another_profile_count() {
    let p = Portfolio::new().await;
    let ardent = p.stock("ARDENT", "USD").await;
    let theirs = p.account("Parents' broker", "EUR").await;
    p.opened(&theirs, &ardent, "2026-01-05", 5, 100).await;
    let parents = p.services.profile_service.create("Parents").await;
    ProfileMoveUseCase::new(
        Arc::clone(&p.services.profile_service),
        Arc::clone(&p.services.account_service),
    )
    .move_account(&theirs, &parents.expect("profile").id)
    .await
    .expect("moved");
    let mine = p
        .services
        .account_service
        .get_all()
        .await
        .expect("accounts");
    assert!(
        mine.is_empty(),
        "no account of the profile in use: {mine:?}"
    );

    assert_currency_kept(&in_currency(&p, &ardent, "EUR").await);

    assert_eq!(stored(&p, &ardent).await.currency, "USD");
}

// The accounts cannot be read: the edit is refused with their failure, and nothing is saved.
#[tokio::test]
async fn an_edit_is_refused_when_the_transactions_cannot_be_read() {
    let p = Portfolio::new().await;
    let ardent = p.stock("ARDENT", "EUR").await;
    p.damaged("transactions").await;

    let answer = in_currency(&p, &ardent, "USD").await;

    assert!(
        matches!(
            answer,
            Err(UpdateAssetError::Account(AccountError::DatabaseError))
        ),
        "{answer:?}"
    );
    assert_eq!(stored(&p, &ardent).await.currency, "EUR");
}

// AST-S8 — a listed asset added with neither its ISIN nor its ticker: both are told, and no
// asset is created.
#[tokio::test]
async fn ast_s8_an_asset_added_with_two_fields_empty_is_not_created() {
    let p = Portfolio::new().await;
    let refused = p
        .services
        .asset_service
        .create_asset(CreateAssetDTO {
            kind: Some(AssetKind::Listed),
            name: "Ardent".into(),
            reference: String::new(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".into(),
            risk_level: 4,
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect_err("refused");

    assert_eq!(
        refused,
        AssetError::AssetInvalid {
            reasons: vec![
                AssetInvalidReason::ReferenceEmpty,
                AssetInvalidReason::IsinRequired
            ]
        }
    );
    let assets = p.services.asset_service.get_all_assets_with_archived();
    let assets = assets.await.expect("read");
    assert!(assets.is_empty(), "{assets:?}");
}

// AST-S9 — a name emptied and a currency that does not exist: both are told, and the asset
// stays as it was.
#[tokio::test]
async fn ast_s9_an_edit_with_two_wrong_fields_leaves_the_asset_unchanged() {
    let p = Portfolio::new().await;
    let ardent = p.stock("ARDENT", "EUR").await;
    let before = stored(&p, &ardent).await;

    let mut wrong = form(&p, &ardent).await;
    wrong.name = String::new();
    wrong.currency = "EURO".into();
    let refused = save(&p, wrong).await;

    let Err(UpdateAssetError::Asset(AssetError::AssetInvalid { reasons })) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(
        reasons,
        vec![
            AssetInvalidReason::NameEmpty,
            AssetInvalidReason::InvalidCurrency {
                currency: "EURO".into()
            }
        ]
    );
    let after = stored(&p, &ardent).await;
    assert_eq!((after.name, after.currency), (before.name, before.currency));
}
