use super::asset::Asset;
use super::asset_kind::AssetKind;

/// The symbol the provider is asked for an asset's prices with: a crypto asset's pair
/// (MKT-123), any other's as MKT-110 derives it. `None`: the asset is skipped (MKT-114).
pub(crate) fn provider_symbol(asset: &Asset) -> Option<String> {
    match asset.kind {
        AssetKind::Crypto => crypto_pair(&asset.reference, &asset.currency),
        AssetKind::Listed | AssetKind::Custom | AssetKind::Cash => {
            derive_yahoo_symbol_with_exchange(&asset.reference, asset.exchange.as_ref())
        }
    }
}

/// `BTC` in euros is `BTC-EUR`; a symbol that already ends with its currency after a separator
/// is the pair (MKT-123).
fn crypto_pair(reference: &str, currency: &str) -> Option<String> {
    let symbol = derive_yahoo_symbol(reference)?;
    let quoted_in = format!("-{currency}");
    if symbol.ends_with(&quoted_in) {
        Some(symbol)
    } else {
        Some(symbol + &quoted_in)
    }
}

/// Derives the Yahoo Finance provider symbol using the MKT-110 precedence rule.
///
/// Precedence:
///   1. `exchange` is `Some` AND the mapper returns a suffix:
///      - non-empty suffix → `{BASE}.{suffix}` (e.g. `VOD.L`)
///      - empty suffix (US venues) → `{BASE}` (bare ticker, e.g. `AAPL`)
///   2. `exchange` is `None` → `{BASE}` (legacy / US happy path)
///   3. mapper returns `None` (exchange outside the table) → `None` (skip, MKT-114)
///
/// `BASE` is the trimmed reference with a class-share `/` translated to Yahoo's
/// `-` convention (`BRK/B` → `BRK-B`). Returns `None` for empty or non-ASCII
/// references regardless of the exchange.
fn derive_yahoo_symbol_with_exchange(
    reference: &str,
    exchange: Option<&super::exchange::Exchange>,
) -> Option<String> {
    let base = derive_yahoo_symbol(reference)?;
    match exchange {
        None => Some(base),
        Some(exchange) => {
            let suffix = super::yahoo_exchange_mapper::exchange_to_yahoo_suffix(exchange)?;
            if suffix.is_empty() {
                Some(base)
            } else {
                Some(format!("{base}.{suffix}"))
            }
        }
    }
}

/// Derives the base Yahoo symbol from an asset reference string (MKT-110).
///
/// A class-share `/` separator (OpenFIGI spells Berkshire B as `BRK/B`) is
/// translated to Yahoo's `-` convention (`BRK-B`); Yahoo addresses tickers in
/// upper case. Returns `None` (asset skipped, MKT-114) unless the result is a
/// clean ticker of `[A-Z0-9.-]` only — this allow-list rejects any reference
/// carrying URL path/query characters (`?`, `#`, `%`, `@`, …) so they cannot be
/// interpolated into the fetch URL.
fn derive_yahoo_symbol(reference: &str) -> Option<String> {
    let symbol = reference.trim().replace('/', "-").to_uppercase();
    if symbol.is_empty()
        || !symbol
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '.' || c == '-')
    {
        return None;
    }
    Some(symbol)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::asset::AssetClass;

    fn xpar_exchange() -> crate::context::asset::Exchange {
        crate::context::asset::exchange::lookup("XPAR").expect("XPAR must be in the curated set")
    }

    fn xlon_exchange() -> crate::context::asset::Exchange {
        crate::context::asset::exchange::lookup("XLON").expect("XLON must be in the curated set")
    }

    fn xnas_exchange() -> crate::context::asset::Exchange {
        crate::context::asset::exchange::lookup("XNAS").expect("XNAS must be in the curated set")
    }

    fn non_curated_exchange() -> crate::context::asset::Exchange {
        crate::context::asset::Exchange {
            code: "XBOG".to_string(),
            label: "Bogus Exchange".to_string(),
        }
    }

    fn asset_of(kind: AssetKind, class: AssetClass, reference: &str, currency: &str) -> Asset {
        let isin = (kind == AssetKind::Listed).then(|| "US0378331005".to_string());
        Asset::new(
            kind,
            "Some asset".to_string(),
            class,
            currency.to_string(),
            3,
            reference.to_string(),
            isin,
            None,
            false,
        )
        .expect("an asset")
    }

    // MKT-123 — a crypto asset is asked for as symbol-currency, unless its symbol already ends
    // with its currency after a separator; what MKT-110 refuses in a symbol is refused.
    #[test]
    fn mkt_123_a_crypto_asset_is_asked_for_as_its_pair() {
        for (reference, currency, symbol) in [
            ("BTC", "EUR", Some("BTC-EUR")),
            ("btc", "EUR", Some("BTC-EUR")),
            ("BTC-EUR", "EUR", Some("BTC-EUR")),
            ("btc/eur", "EUR", Some("BTC-EUR")),
            ("TUSD", "USD", Some("TUSD-USD")),
            ("BTC-USD", "EUR", Some("BTC-USD-EUR")),
            ("BT C", "EUR", None),
            ("BTC?x=1", "EUR", None),
        ] {
            let asset = asset_of(
                AssetKind::Crypto,
                AssetClass::DigitalAsset,
                reference,
                currency,
            );
            assert_eq!(
                provider_symbol(&asset).as_deref(),
                symbol,
                "{reference} in {currency}"
            );
        }
    }

    // MKT-110 — a listed or a custom asset is asked for by its reference, its currency unused.
    #[test]
    fn mkt_110_any_other_asset_is_asked_for_by_its_reference() {
        for (kind, class) in [
            (AssetKind::Listed, AssetClass::Stocks),
            (AssetKind::Custom, AssetClass::RealEstate),
        ] {
            let asset = asset_of(kind, class, "BTC", "USD");
            assert_eq!(provider_symbol(&asset).as_deref(), Some("BTC"), "{kind:?}");
        }
    }

    // MKT-110 — bare ticker uppercased (e.g. "aapl" -> "AAPL")
    #[test]
    fn bare_ticker_is_uppercased() {
        assert_eq!(derive_yahoo_symbol("aapl"), Some("AAPL".to_string()));
    }

    // MKT-110 — OpenFIGI class-share slash ("BRK/B") -> Yahoo hyphen ("BRK-B")
    #[test]
    fn class_share_slash_is_normalized_to_hyphen() {
        assert_eq!(derive_yahoo_symbol("BRK/B"), Some("BRK-B".to_string()));
    }

    // MKT-110 — empty / whitespace / non-ASCII references return None
    #[test]
    fn empty_reference_returns_none() {
        assert!(derive_yahoo_symbol("").is_none());
    }

    #[test]
    fn whitespace_only_reference_returns_none() {
        assert!(derive_yahoo_symbol("   ").is_none());
    }

    #[test]
    fn non_ascii_reference_returns_none() {
        assert!(derive_yahoo_symbol("日本電信電話").is_none());
    }

    // MKT-114 / hardening — a reference carrying URL path/query characters is
    // rejected (not interpolated into the fetch URL).
    #[test]
    fn url_injection_characters_return_none() {
        assert!(derive_yahoo_symbol("AAPL?interval=5m").is_none());
        assert!(derive_yahoo_symbol("AAPL#frag").is_none());
        assert!(derive_yahoo_symbol("e@vil").is_none());
        assert!(derive_yahoo_symbol("AA PL").is_none()); // embedded space
    }

    // MKT-110 step 1 — non-US exchange yields a venue-suffixed symbol
    #[test]
    fn with_exchange_returns_suffixed_symbol_for_non_us() {
        assert_eq!(
            derive_yahoo_symbol_with_exchange("VOD", Some(&xlon_exchange())),
            Some("VOD.L".to_string())
        );
    }

    #[test]
    fn with_exchange_paris_suffix() {
        assert_eq!(
            derive_yahoo_symbol_with_exchange("MC", Some(&xpar_exchange())),
            Some("MC.PA".to_string())
        );
    }

    // MKT-110 step 1 — US exchange (empty suffix) yields the bare ticker
    #[test]
    fn with_us_exchange_returns_bare_ticker() {
        assert_eq!(
            derive_yahoo_symbol_with_exchange("AAPL", Some(&xnas_exchange())),
            Some("AAPL".to_string())
        );
    }

    // MKT-110 step 2 — exchange absent → bare reference (legacy / US happy path)
    #[test]
    fn with_exchange_none_returns_bare_reference() {
        assert_eq!(
            derive_yahoo_symbol_with_exchange("AAPL", None),
            Some("AAPL".to_string())
        );
    }

    // MKT-110 step 3 — exchange set but mapper gap → None (asset skipped, MKT-114)
    #[test]
    fn with_exchange_mapper_gap_returns_none() {
        assert!(derive_yahoo_symbol_with_exchange("TICK", Some(&non_curated_exchange())).is_none());
    }

    // MKT-110 — empty / non-ASCII reference returns None regardless of exchange
    #[test]
    fn with_exchange_empty_reference_returns_none() {
        assert!(derive_yahoo_symbol_with_exchange("", Some(&xpar_exchange())).is_none());
    }

    // MKT-110 — a reference that is empty once trimmed derives no symbol.
    #[test]
    fn an_empty_reference_derives_no_symbol() {
        assert_eq!(derive_yahoo_symbol(""), None);
        assert_eq!(derive_yahoo_symbol("   "), None);
    }
}
