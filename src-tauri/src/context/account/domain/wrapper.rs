//! ACC-040/041 — the tax wrapper an account sits in: a label from a generic list or from its
//! country's list, never a tax rule. A country's list lives in its file (ADR-025).

use serde::Serialize;

use std::sync::LazyLock;

use super::country::COUNTRY_RULES;
use specta::Type;

/// ACC-041A — where the account context reads the portfolio's country, a portfolio setting
/// another context keeps; an account without a
/// country of its own takes it.
#[async_trait::async_trait]
pub trait PortfolioCountrySource: Send + Sync {
    /// The portfolio's country (ISO 3166-1 alpha-2), France until one is set.
    async fn portfolio_country(&self) -> anyhow::Result<String>;
}

/// ACC-040 — one wrapper of the lists, labelled in the three languages the lists are kept in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Wrapper {
    /// The identifier an account stores; never changes once published.
    pub id: &'static str,
    /// The country whose list holds it (ISO 3166-1 alpha-2); `None` for the generic list.
    pub country: Option<&'static str>,
    /// Its label in English.
    pub label_en: &'static str,
    /// Its label in French.
    pub label_fr: &'static str,
    /// Its label in German.
    pub label_de: &'static str,
    /// ACC-040 — the generic wrapper it stands for in its country, which is not offered beside it.
    pub replaces: Option<&'static str>,
}

impl Wrapper {
    pub(super) const fn replacing(mut self, generic: &'static str) -> Self {
        self.replaces = Some(generic);
        self
    }
}

pub(super) const fn wrapper(
    id: &'static str,
    country: Option<&'static str>,
    labels: [&'static str; 3],
) -> Wrapper {
    Wrapper {
        id,
        country,
        label_en: labels[0],
        label_fr: labels[1],
        label_de: labels[2],
        replaces: None,
    }
}

/// ACC-040 — the generic list, offered to every country but for what its own list replaces.
const GENERIC_WRAPPERS: &[Wrapper] = &[
    wrapper("brokerage", None, ["Brokerage", "Compte-titres", "Depot"]),
    wrapper("savings", None, ["Savings", "Épargne", "Sparkonto"]),
    wrapper("pension", None, ["Pension", "Retraite", "Altersvorsorge"]),
    wrapper(
        "life_insurance",
        None,
        ["Life insurance", "Assurance vie", "Lebensversicherung"],
    ),
    wrapper(
        "crypto_wallet",
        None,
        ["Crypto wallet", "Portefeuille crypto", "Krypto-Wallet"],
    ),
    wrapper("other", None, ["Other", "Autre", "Sonstiges"]),
];

/// ACC-040 — the lists, gathered once: the generic one, then each country's from its file,
/// in the order of `COUNTRY_RULES` (ADR-025).
static ALL_WRAPPERS: LazyLock<Vec<Wrapper>> = LazyLock::new(|| {
    GENERIC_WRAPPERS
        .iter()
        .chain(COUNTRY_RULES.iter().flat_map(|rules| rules.wrappers()))
        .cloned()
        .collect()
});

/// ACC-040 — the lists: the generic one, then each country's (ADR-025).
pub fn all_wrappers() -> &'static [Wrapper] {
    &ALL_WRAPPERS
}

/// ACC-045 — every country, ISO 3166-1 alpha-2 in code order (from the iso-codes data); the
/// window names each in its language.
pub const COUNTRIES: &[&str] = &[
    "AD", "AE", "AF", "AG", "AI", "AL", "AM", "AO", "AQ", "AR", "AS", "AT", "AU", "AW", "AX", "AZ",
    "BA", "BB", "BD", "BE", "BF", "BG", "BH", "BI", "BJ", "BL", "BM", "BN", "BO", "BQ", "BR", "BS",
    "BT", "BV", "BW", "BY", "BZ", "CA", "CC", "CD", "CF", "CG", "CH", "CI", "CK", "CL", "CM", "CN",
    "CO", "CR", "CU", "CV", "CW", "CX", "CY", "CZ", "DE", "DJ", "DK", "DM", "DO", "DZ", "EC", "EE",
    "EG", "EH", "ER", "ES", "ET", "FI", "FJ", "FK", "FM", "FO", "FR", "GA", "GB", "GD", "GE", "GF",
    "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS", "GT", "GU", "GW", "GY", "HK", "HM",
    "HN", "HR", "HT", "HU", "ID", "IE", "IL", "IM", "IN", "IO", "IQ", "IR", "IS", "IT", "JE", "JM",
    "JO", "JP", "KE", "KG", "KH", "KI", "KM", "KN", "KP", "KR", "KW", "KY", "KZ", "LA", "LB", "LC",
    "LI", "LK", "LR", "LS", "LT", "LU", "LV", "LY", "MA", "MC", "MD", "ME", "MF", "MG", "MH", "MK",
    "ML", "MM", "MN", "MO", "MP", "MQ", "MR", "MS", "MT", "MU", "MV", "MW", "MX", "MY", "MZ", "NA",
    "NC", "NE", "NF", "NG", "NI", "NL", "NO", "NP", "NR", "NU", "NZ", "OM", "PA", "PE", "PF", "PG",
    "PH", "PK", "PL", "PM", "PN", "PR", "PS", "PT", "PW", "PY", "QA", "RE", "RO", "RS", "RU", "RW",
    "SA", "SB", "SC", "SD", "SE", "SG", "SH", "SI", "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS",
    "ST", "SV", "SX", "SY", "SZ", "TC", "TD", "TF", "TG", "TH", "TJ", "TK", "TL", "TM", "TN", "TO",
    "TR", "TT", "TV", "TW", "TZ", "UA", "UG", "UM", "US", "UY", "UZ", "VA", "VC", "VE", "VG", "VI",
    "VN", "VU", "WF", "WS", "YE", "YT", "ZA", "ZM", "ZW",
];

/// ACC-043 — whether the lists hold `wrapper_id`: a known wrapper fits an account of any
/// country (a wrapper belongs to its country, holding it elsewhere is the user's choice).
pub fn wrapper_known(wrapper_id: &str) -> bool {
    all_wrappers()
        .iter()
        .any(|wrapper| wrapper.id == wrapper_id)
}

/// ACC-045 — the wrappers an account of `country` is offered, in order: its country's list,
/// then the generic one without what its own replaces (ACC-040).
pub fn wrapper_ids_for(country: &str) -> Vec<&'static str> {
    let own: Vec<&Wrapper> = all_wrappers()
        .iter()
        .filter(|wrapper| wrapper.country == Some(country))
        .collect();
    let replaced = |id: &str| own.iter().any(|wrapper| wrapper.replaces == Some(id));
    let generic = generic_wrapper_ids().into_iter().filter(|id| !replaced(id));
    own.iter()
        .map(|wrapper| wrapper.id)
        .chain(generic)
        .collect()
}

/// ACC-040 (ADR-027) — every country once, ordered by its two-letter code; the portfolio's is
/// among them even when the list of codes does not hold it.
pub fn countries_by_code(portfolio_country: &str) -> Vec<&str> {
    let mut countries: Vec<&str> = COUNTRIES.to_vec();
    if !countries.contains(&portfolio_country) {
        countries.push(portfolio_country);
    }
    countries.sort_unstable();
    countries
}

/// ACC-040 — the generic list, which a country with no list of its own is offered.
pub fn generic_wrapper_ids() -> Vec<&'static str> {
    all_wrappers()
        .iter()
        .filter(|wrapper| wrapper.country.is_none())
        .map(|wrapper| wrapper.id)
        .collect()
}

/// ACC-040 — the wrappers each country with a list of its own, and the portfolio's, is offered,
/// the countries by code; any other country is offered `generic_wrapper_ids`.
pub fn country_offers(portfolio_country: &str) -> Vec<(&str, Vec<&'static str>)> {
    countries_by_code(portfolio_country)
        .into_iter()
        .filter(|country| {
            *country == portfolio_country
                || all_wrappers()
                    .iter()
                    .any(|wrapper| wrapper.country == Some(country))
        })
        .map(|country| (country, wrapper_ids_for(country)))
        .collect()
}

/// ACC-041 — a country is written as two upper-case letters (ISO 3166-1 alpha-2); the
/// portfolio's country, which the currency context keeps, follows the same rule (ACC-041C).
pub fn country_well_formed(country: &str) -> bool {
    country.len() == 2 && country.chars().all(|c| c.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    // ACC-040 — every wrapper is listed once, and the lists hold what the entry names.
    #[test]
    fn acc_040_the_lists_hold_the_generic_french_and_german_wrappers_once() {
        let mut ids: Vec<&str> = all_wrappers().iter().map(|wrapper| wrapper.id).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count, "a wrapper identifier is listed twice");
        let of = |country: Option<&str>| {
            all_wrappers()
                .iter()
                .filter(|wrapper| wrapper.country == country)
                .count()
        };
        assert_eq!((of(None), of(Some("FR")), of(Some("DE"))), (6, 4, 3));
    }

    // ADR-025 — moving the country lists into their files changed no identifier, no label
    // and no order.
    #[test]
    fn the_lists_are_those_published() {
        let listed: Vec<(&str, Option<&str>, [&str; 3])> = all_wrappers()
            .iter()
            .map(|w| (w.id, w.country, [w.label_en, w.label_fr, w.label_de]))
            .collect();
        assert_eq!(
            listed,
            [
                ("brokerage", None, ["Brokerage", "Compte-titres", "Depot"]),
                ("savings", None, ["Savings", "Épargne", "Sparkonto"]),
                ("pension", None, ["Pension", "Retraite", "Altersvorsorge"]),
                (
                    "life_insurance",
                    None,
                    ["Life insurance", "Assurance vie", "Lebensversicherung"]
                ),
                (
                    "crypto_wallet",
                    None,
                    ["Crypto wallet", "Portefeuille crypto", "Krypto-Wallet"]
                ),
                ("other", None, ["Other", "Autre", "Sonstiges"]),
                ("fr_pea", Some("FR"), ["PEA", "PEA", "PEA"]),
                ("fr_pea_pme", Some("FR"), ["PEA-PME", "PEA-PME", "PEA-PME"]),
                (
                    "fr_assurance_vie",
                    Some("FR"),
                    ["Assurance vie", "Assurance vie", "Assurance vie"]
                ),
                ("fr_per", Some("FR"), ["PER", "PER", "PER"]),
                ("de_depot", Some("DE"), ["Depot", "Compte-titres", "Depot"]),
                (
                    "de_riester_ruerup",
                    Some("DE"),
                    ["Riester / Rürup", "Riester / Rürup", "Riester / Rürup"]
                ),
                ("de_bav", Some("DE"), ["bAV", "bAV", "bAV"]),
            ]
        );
    }

    // ACC-043 — a wrapper the lists hold is known, whatever its country; an unknown
    // identifier is not.
    #[test]
    fn acc_043_a_wrapper_of_any_list_is_known() {
        assert!(wrapper_known("brokerage"));
        assert!(wrapper_known("fr_pea"));
        assert!(wrapper_known("de_bav"));
        assert!(!wrapper_known("isa"));
    }

    // ACC-040 (ADR-027) — every country once, by its two-letter code, the portfolio's included.
    #[test]
    fn acc_040_every_country_comes_once_by_code() {
        let countries = countries_by_code("FR");
        assert_eq!(&countries[..3], &["AD", "AE", "AF"]);
        assert_eq!(countries.len(), COUNTRIES.len());
        let mut sorted = countries.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted, countries, "not in code order, or a country twice");
        assert!(COUNTRIES.iter().all(|country| country_well_formed(country)));
        let with_unassigned = countries_by_code("XX");
        assert_eq!(with_unassigned.len(), COUNTRIES.len() + 1);
        assert!(with_unassigned.contains(&"XX"));
    }

    // ACC-040 — a country with a list of its own is offered that list, then what it does not
    // replace of the generic one.
    #[test]
    fn acc_040_a_country_is_offered_its_own_list_then_the_generic_one() {
        let ids = wrapper_ids_for("DE");
        assert_eq!(ids.first(), Some(&"de_depot"));
        assert_eq!(ids.last(), Some(&"other"));
        assert_eq!(wrapper_ids_for("AD"), generic_wrapper_ids());
    }

    // ACC-S24 — a country offers no name twice, in any of the three languages.
    #[test]
    fn acc_s24_a_country_is_offered_its_own_in_place_of_the_generic_one_of_that_name() {
        assert_eq!(
            wrapper_ids_for("FR"),
            [
                "fr_pea",
                "fr_pea_pme",
                "fr_assurance_vie",
                "fr_per",
                "brokerage",
                "savings",
                "pension",
                "crypto_wallet",
                "other"
            ]
        );
        assert_eq!(
            wrapper_ids_for("DE"),
            [
                "de_depot",
                "de_riester_ruerup",
                "de_bav",
                "savings",
                "pension",
                "life_insurance",
                "crypto_wallet",
                "other"
            ]
        );
        assert_eq!(wrapper_ids_for("IT"), generic_wrapper_ids());
        let labels: [fn(&Wrapper) -> &str; 3] = [|w| w.label_en, |w| w.label_fr, |w| w.label_de];
        for (country, ids) in country_offers("FR") {
            for label in labels {
                let mut names: Vec<&str> = all_wrappers()
                    .iter()
                    .filter(|wrapper| ids.contains(&wrapper.id))
                    .map(label)
                    .collect();
                names.sort_unstable();
                names.dedup();
                assert_eq!(names.len(), ids.len(), "{country} offers a name twice");
            }
        }
    }

    // ACC-041E-E1, ACC-041B-E1 — a German portfolio is offered its own list and France's.
    #[test]
    fn acc_041e_a_german_portfolio_is_offered_both_lists() {
        let offers = country_offers("DE");
        assert!(offers
            .iter()
            .any(|(country, ids)| *country == "DE" && ids.contains(&"de_bav")));
        assert!(offers
            .iter()
            .any(|(country, ids)| *country == "FR" && ids.contains(&"fr_pea")));
    }

    // ACC-041 — a country is two upper-case letters; whether the code is assigned is not checked.
    #[test]
    fn acc_041_a_country_is_two_upper_case_letters() {
        assert!(country_well_formed("DE"));
        assert!(country_well_formed("XX"));
        assert!(!country_well_formed("de"));
        assert!(!country_well_formed("FRA"));
        assert!(!country_well_formed(""));
    }
}
