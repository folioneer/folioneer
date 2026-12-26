use super::*;

// TRX-024B — a draft's quantity is read by what it carries: money, at six decimals, for a
// dividend's amount and a return of capital's total received; a quantity of a non-cash asset,
// at eight, for a trade.
#[test]
fn trx_024b_a_drafts_quantity_is_read_by_what_it_carries() {
    let read = |kind: DraftKind| {
        let dto = TransactionDraftDTO {
            kind,
            account_id: "account".into(),
            asset_id: "asset".into(),
            date: "2026-05-12".into(),
            quantity: "45".into(),
            currency: None,
            entered: EnteredAmount::UnitPrice {
                unit_price: 0,
                exchange_rate: 920_000,
                fees: 0,
            },
            correcting: None,
        };
        dto.into_draft().map(|draft| draft.quantity).ok()
    };
    assert_eq!(read(DraftKind::ReturnOfCapital), Some(45_000_000));
    assert_eq!(read(DraftKind::Dividend), Some(45_000_000));
    assert_eq!(read(DraftKind::Purchase), Some(4_500_000_000));
    assert_eq!(read(DraftKind::Sell), Some(4_500_000_000));
}
