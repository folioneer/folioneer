//! AGT-062, AGT-071, AGT-075 — the price an agent records for an asset, and the prices it
//! reads, by the asset's name.

use super::*;

impl AgentTools {
    /// AGT-062 — records a price with the source `Agent`. It counts against the session's
    /// limit like a transaction (AGT-047).
    pub(super) async fn record_price(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let typed = price_of(arguments)?;
        if !granted.may_record_one_more() {
            return Err(session_limit_reached());
        }
        // As a recording (AGT-049, AGT-086): once started, the write runs to its end.
        let prices = Arc::clone(&self.prices);
        let recorded = spawn_until_recorded(async move {
            prices.record_price_named_by_agent(typed, today()).await
        })
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "agent price: the task ended early");
            portfolio_unreadable()
        })?
        .map_err(Refusal::from)?;
        granted.count_recording();
        tracing::info!(target: BACKEND, session = granted.session_id, asset = %recorded.price.asset_id, date = %recorded.price.date, "agent recorded a price");
        as_json(&serde_json::json!({
            "status": "recorded",
            "price": recorded.price,
            "asset": recorded.asset_reference,
            "currency": recorded.currency,
        }))
    }

    /// AGT-071 — the price an asset has at a date, or the closest earlier one, with its own
    /// date and its source; `no_price` when it has none up to that date. Beside it, every
    /// reported split of the asset (MKT-230), whatever the date.
    pub(super) async fn get_price(&self, arguments: &Value) -> Result<Value, Refusal> {
        let asset = text(arguments, "asset")?;
        // A date that is not text is refused, never read as today (AGT-043).
        let date = optional_text(arguments, "date").map_err(|_| Refusal {
            code: "InvalidDate".to_string(),
            message: "date is not a date written YYYY-MM-DD".to_string(),
        })?;
        let read = self
            .prices
            .price_named(asset, date.as_deref(), today())
            .await
            .map_err(Refusal::from)?;
        let reported_splits = self
            .asset_service
            .reported_splits(&read.asset.id)
            .await
            .map_err(|error| unreadable("get_price", &error))?;
        Ok(serde_json::json!({
            "status": if read.price.is_some() { "priced" } else { "no_price" },
            "asset": read.asset.reference,
            "currency": read.asset.currency,
            "date": read.date,
            // Its own date, the price of one unit and its source: what the rule lists.
            "price": read.price.map(|price| serde_json::json!({
                "date": price.date,
                "price": price.price,
                "source": price.source,
            })),
            "reported_splits": reported_splits.iter().map(|split| serde_json::json!({
                "date": split.date,
                "new": split.new,
                "old": split.old,
            })).collect::<Vec<_>>(),
        }))
    }

    /// AGT-075 — the prices of an asset over a period, oldest first, one page at a time,
    /// each with its date and its source.
    pub(super) async fn list_prices(&self, arguments: &Value) -> Result<Value, Refusal> {
        let asset = text(arguments, "asset")?;
        // A date that is not text is refused, never read as no bound (AGT-043).
        let date = |name: &str| {
            optional_text(arguments, name).map_err(|_| Refusal {
                code: "InvalidDate".to_string(),
                message: format!("{name} is not a date written YYYY-MM-DD"),
            })
        };
        let listed = self
            .prices
            .prices_listed(
                asset,
                date("from")?.as_deref(),
                date("to")?.as_deref(),
                page(arguments)?,
            )
            .await
            .map_err(Refusal::from)?;
        Ok(serde_json::json!({
            "status": "listed",
            "asset": listed.asset.reference,
            "currency": listed.asset.currency,
            "total": listed.total,
            "page": listed.page,
            "pages": listed.pages,
            "prices": listed.prices.iter().map(|price| serde_json::json!({
                "date": price.date,
                "price": price.price,
                "source": price.source,
            })).collect::<Vec<_>>(),
        }))
    }
}

/// AGT-062 — the price `record_price` records.
pub(super) fn price_of(arguments: &Value) -> Result<PriceAt, Refusal> {
    Ok(PriceAt {
        asset: text(arguments, "asset")?.to_string(),
        date: optional_date(arguments, "date")?,
        price: amount(arguments, "price")?,
    })
}

/// AGT-044 — why a price was not recorded or previewed, in the words an agent reads.
impl From<NamedPriceError> for Refusal {
    fn from(error: NamedPriceError) -> Self {
        match error {
            NamedPriceError::Name(error) => refusal_from_lookup(&error).into(),
            NamedPriceError::Asset(error) => refusal_from_asset(&error).into(),
        }
    }
}

/// AGT-071, AGT-075 — why a price was not read, in the words an agent reads.
impl From<PriceReadError> for Refusal {
    fn from(error: PriceReadError) -> Self {
        match error {
            PriceReadError::Name(error) => refusal_from_lookup(&error).into(),
            PriceReadError::NotADate { argument } => Refusal {
                code: "InvalidDate".to_string(),
                message: format!("{argument} is not a date written YYYY-MM-DD"),
            },
            PriceReadError::DateInFuture => Refusal {
                code: "InvalidDate".to_string(),
                message: "date is in the future".to_string(),
            },
            PriceReadError::Unreadable => Refusal {
                code: "DatabaseError".to_string(),
                message: "the portfolio could not be read".to_string(),
            },
        }
    }
}
