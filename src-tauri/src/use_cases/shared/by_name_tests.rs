use super::*;
use crate::context::account::EntryDate;
use crate::shared::domain::iso_date::day;

/// A portfolio with one account, `PEA`, in euros, and one asset, `CW8`.
struct OneAccount;

#[async_trait]
impl NameLookup for OneAccount {
    async fn account_named(&self, typed: &str) -> Result<Account, NameLookupError> {
        if typed != "PEA" {
            return Err(NameLookupError::AccountNotFound {
                typed: typed.to_string(),
            });
        }
        Ok(Account::restore(
            "a1".to_string(),
            "PEA".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        ))
    }

    async fn holding_named(
        &self,
        account: &str,
        asset: &str,
    ) -> Result<NamedTarget, NameLookupError> {
        let account = self.account_named(account).await?;
        if asset != "CW8" {
            return Err(NameLookupError::AssetNotFound {
                typed: asset.to_string(),
            });
        }
        Ok(NamedTarget {
            account_id: account.id,
            account_name: account.name,
            currency: account.currency,
            asset_id: "s1".to_string(),
            asset_reference: "CW8".to_string(),
        })
    }
}

// AGT-044 — the date typed is kept; without one, the day is today.
#[tokio::test]
async fn agt_044_an_account_is_asked_on_the_date_typed_or_today() {
    let by_name = ByName::new(Arc::new(OneAccount));
    let today = day("2024-06-01");
    let typed = by_name
        .account("PEA", Some(day("2024-01-02")), today)
        .await
        .expect("account");
    assert_eq!(
        (typed.id.as_str(), typed.date),
        ("a1", EntryDate::new(day("2024-01-02"), today))
    );
    let undated = by_name.account("PEA", None, today).await.expect("account");
    assert_eq!(undated.date, EntryDate::on_the_day(today));
}

// AGT-044B — a name the lookup refuses is refused for its name, not for a rule.
#[tokio::test]
async fn agt_044b_a_name_not_found_is_a_refusal_of_the_name() {
    let refused = ByName::new(Arc::new(OneAccount))
        .account("Nowhere", None, day("2024-06-01"))
        .await;
    assert!(matches!(
        refused,
        Err(Refusal::Name(NameLookupError::AccountNotFound { typed })) if typed == "Nowhere"
    ));
}

// AGT-044, AGT-044A — an asset is asked in its account, on the date typed or today; a name the lookup
// refuses is refused for its name.
#[tokio::test]
async fn agt_044a_an_asset_is_asked_in_its_account_on_the_date_typed_or_today() {
    let by_name = ByName::new(Arc::new(OneAccount));
    let today = day("2024-06-01");
    let typed = by_name
        .holding("PEA", "CW8", Some(day("2024-01-02")), today)
        .await
        .expect("holding");
    assert_eq!(
        (typed.account.id.as_str(), typed.asset_id.as_str()),
        ("a1", "s1")
    );
    assert_eq!(typed.account.date, EntryDate::new(day("2024-01-02"), today));
    let undated = by_name
        .holding("PEA", "CW8", None, today)
        .await
        .expect("holding");
    assert_eq!(undated.account.date, EntryDate::on_the_day(today));
    let refused = by_name.holding("PEA", "Nothing", None, today).await;
    assert!(matches!(
        refused,
        Err(Refusal::Name(NameLookupError::AssetNotFound { typed })) if typed == "Nothing"
    ));
}
