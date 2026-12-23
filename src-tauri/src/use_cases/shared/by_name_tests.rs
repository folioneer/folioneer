use super::*;
use crate::shared::domain::iso_date::day;

/// A portfolio with one account, `PEA`, in euros.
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
}

// CLI-011 — the date typed is kept; without one, the day is today.
#[tokio::test]
async fn cli_011_an_account_is_asked_on_the_date_typed_or_today() {
    let by_name = ByName::new(Arc::new(OneAccount));
    let today = day("2024-06-01");
    let typed = by_name
        .account("PEA", Some(day("2024-01-02")), today)
        .await
        .expect("account");
    assert_eq!((typed.id.as_str(), typed.date), ("a1", day("2024-01-02")));
    let undated = by_name.account("PEA", None, today).await.expect("account");
    assert_eq!(undated.date, today);
}

// CLI-011 — a name the lookup refuses is refused for its name, not for a rule.
#[tokio::test]
async fn cli_011_a_name_not_found_is_a_refusal_of_the_name() {
    let refused = ByName::new(Arc::new(OneAccount))
        .account("Nowhere", None, day("2024-06-01"))
        .await;
    assert!(matches!(
        refused,
        Err(Refusal::Name(NameLookupError::AccountNotFound { typed })) if typed == "Nowhere"
    ));
}
