use crate::context::currency::domain::cross_rate::cross_rate_micros;
use crate::context::currency::domain::rate_provider::{
    EurSnapshot, RateHistoryProvider, RateProvider,
};
use crate::context::currency::domain::{
    CurrencyPair, CurrencyPairRepository, CurrencyPairSummary, CurrencyRate,
    CurrencyRateRepository, CurrencyRateSource, PortfolioSettingRepository,
};
use crate::context::currency::error::CurrencyError;
use crate::core::{Event, SideEffectEventBus, BACKEND};
use std::result::Result as StdResult;
use std::sync::Arc;

/// Micros representation of `1.0` — the EUR→EUR identity leg used in cross-rate
/// computation (FXR-080).
const ONE_UNIT_MICROS: i64 = 1_000_000;

/// A resolved conversion rate plus the date of the rate observation it came from
/// (FXR-035/090). `rate_date` is `None` for an identity pair (`from == to`),
/// whose `1.0` rate is synthesized and has no observation date.
#[derive(Debug)]
pub struct ResolvedRate {
    /// Conversion rate in micros (1.0 = 1_000_000), ADR-001.
    pub rate_micros: i64,
    /// ISO date of the rate observation used, or `None` for an identity pair.
    pub rate_date: Option<String>,
}

/// Orchestrates the manual rate CRUD operations for the `currency` bounded context.
pub struct CurrencyService {
    pair_repo: Box<dyn CurrencyPairRepository>,
    rate_repo: Box<dyn CurrencyRateRepository>,
    pub(super) event_bus: Option<Arc<SideEffectEventBus>>,
    rate_provider: Option<Arc<dyn RateProvider>>,
    rate_history_provider: Option<Arc<dyn RateHistoryProvider>>,
    pub(super) setting_repo: Option<Box<dyn PortfolioSettingRepository>>,
}

impl CurrencyService {
    /// Creates a new CurrencyService with the given repositories.
    pub fn new(
        pair_repo: Box<dyn CurrencyPairRepository>,
        rate_repo: Box<dyn CurrencyRateRepository>,
    ) -> Self {
        Self {
            pair_repo,
            rate_repo,
            event_bus: None,
            rate_provider: None,
            rate_history_provider: None,
            setting_repo: None,
        }
    }

    /// Attaches an event bus for side-effect notifications.
    pub fn with_event_bus(mut self, bus: Arc<SideEffectEventBus>) -> Self {
        self.event_bus = Some(bus);
        self
    }

    /// Attaches the external rate provider chain used by `refresh_all_rates`
    /// (ADR-009, FXR-070). Without it, the launch rate refresh is a no-op.
    pub fn with_rate_provider(mut self, provider: Arc<dyn RateProvider>) -> Self {
        self.rate_provider = Some(provider);
        self
    }

    /// Attaches the date-range history provider used by `refresh_all_rates_range`
    /// (SPF-036). Without it, the scheduled-fetch FX backfill is a no-op.
    pub fn with_rate_history_provider(mut self, provider: Arc<dyn RateHistoryProvider>) -> Self {
        self.rate_history_provider = Some(provider);
        self
    }

    /// Publishes `CurrencyRateUpdated` when an event bus is attached (FXR-026).
    fn notify_rate_updated(&self) {
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::CurrencyRateUpdated);
        }
    }

    /// Publishes `CurrencyPairUpdated` when an event bus is attached (FXR-054).
    fn notify_pair_updated(&self) {
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::CurrencyPairUpdated);
        }
    }

    /// Idempotently declares a currency pair (FXR-054).
    /// Returns the existing pair if it is already present; creates it otherwise.
    pub async fn declare_currency_pair(
        &self,
        from_currency: String,
        to_currency: String,
    ) -> StdResult<CurrencyPair, CurrencyError> {
        let pair = CurrencyPair::new(from_currency, to_currency)?;
        let pair = self.pair_repo.upsert_pair(pair).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "declare_currency_pair: repository failure");
            CurrencyError::DatabaseError
        })?;
        self.notify_pair_updated();
        Ok(pair)
    }

    /// Records a rate for a pair, ensuring the pair exists first (FXR-013 ergonomics).
    /// Sets `source = Manual` (FXR-101). Upserts by `(from, to, date)` (FXR-025).
    /// Publishes `CurrencyRateUpdated` on success (FXR-026).
    pub async fn record_currency_rate(
        &self,
        from_currency: String,
        to_currency: String,
        date: String,
        rate_micros: i64,
    ) -> StdResult<CurrencyRate, CurrencyError> {
        self.write_rate(
            from_currency,
            to_currency,
            date,
            rate_micros,
            CurrencyRateSource::Manual,
        )
        .await
    }

    /// AGT-104 — records the rate an AI agent gave, as the window's form records one,
    /// with the source `Agent` (FXR-103).
    pub async fn record_currency_rate_by_agent(
        &self,
        from_currency: String,
        to_currency: String,
        date: String,
        rate_micros: i64,
    ) -> StdResult<CurrencyRate, CurrencyError> {
        self.write_rate(
            from_currency,
            to_currency,
            date,
            rate_micros,
            CurrencyRateSource::Agent,
        )
        .await
    }

    /// AGT-103 — the rate a pair holds on `as_of` or the closest earlier one (FXR-035),
    /// with its own date and its source; the pair's codes checked first (FXR-023).
    pub async fn rate_as_of(
        &self,
        from_currency: &str,
        to_currency: &str,
        as_of: &str,
    ) -> StdResult<Option<CurrencyRate>, CurrencyError> {
        CurrencyPair::new(from_currency.to_string(), to_currency.to_string())?;
        self.rate_repo
            .latest_rate_on_or_before(from_currency, to_currency, as_of)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "rate_as_of: repository failure");
                CurrencyError::DatabaseError
            })
    }

    /// AGT-105 — the rates of a pair whose dates the two optional bounds keep, both
    /// included, oldest first (FXR-050); the pair's codes checked first (FXR-023).
    pub async fn rates_between(
        &self,
        from_currency: &str,
        to_currency: &str,
        from_date: Option<&str>,
        to_date: Option<&str>,
    ) -> StdResult<Vec<CurrencyRate>, CurrencyError> {
        CurrencyPair::new(from_currency.to_string(), to_currency.to_string())?;
        let mut kept: Vec<CurrencyRate> = self
            .list_currency_rates(from_currency.to_string(), to_currency.to_string())
            .await?
            .into_iter()
            .filter(|rate| {
                from_date.is_none_or(|from| rate.date.as_str() >= from)
                    && to_date.is_none_or(|to| rate.date.as_str() <= to)
            })
            .collect();
        kept.sort_by(|a, b| a.date.cmp(&b.date));
        Ok(kept)
    }

    /// FXR-025 / FXR-013 — validates and upserts a rate with its source, ensuring its pair.
    async fn write_rate(
        &self,
        from_currency: String,
        to_currency: String,
        date: String,
        rate_micros: i64,
        source: CurrencyRateSource,
    ) -> StdResult<CurrencyRate, CurrencyError> {
        let rate = CurrencyRate::new(from_currency, to_currency, date, rate_micros, source)?;

        // The rate's currencies are already validated by `CurrencyRate::new`, so the
        // pair is reconstructed without re-validation (FXR-013 ensure-pair side-effect).
        let pair = CurrencyPair::from_storage(rate.from_currency.clone(), rate.to_currency.clone());
        self.pair_repo.upsert_pair(pair).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "record_currency_rate: pair upsert failure");
            CurrencyError::DatabaseError
        })?;

        let saved = self.rate_repo.upsert_rate(rate).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "record_currency_rate: rate upsert failure");
            CurrencyError::DatabaseError
        })?;

        self.notify_rate_updated();
        Ok(saved)
    }

    /// Updates an existing rate (FXR-052).
    ///
    /// - Same date: in-place overwrite of the rate value.
    /// - Different date: deletes the original record and upserts at the new date.
    ///
    /// Returns `RateNotFound` when the original `(from, to, original_date)` does not exist.
    /// Sets `source = Manual` (FXR-101). Publishes `CurrencyRateUpdated` on success (FXR-052).
    pub async fn update_currency_rate(
        &self,
        from_currency: String,
        to_currency: String,
        original_date: String,
        new_date: String,
        new_rate_micros: i64,
    ) -> StdResult<(), CurrencyError> {
        self.rate_repo
            .get_by_key(&from_currency, &to_currency, &original_date)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "update_currency_rate: get_by_key failure");
                CurrencyError::DatabaseError
            })?
            .ok_or_else(|| CurrencyError::RateNotFound {
                from_currency: from_currency.clone(),
                to_currency: to_currency.clone(),
                date: original_date.clone(),
            })?;

        let new_rate = CurrencyRate::new(
            from_currency.clone(),
            to_currency.clone(),
            new_date.clone(),
            new_rate_micros,
            CurrencyRateSource::Manual,
        )?;

        if original_date != new_date {
            self.rate_repo
                .delete_rate(&from_currency, &to_currency, &original_date)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, err = ?e, "update_currency_rate: delete_rate failure");
                    CurrencyError::DatabaseError
                })?;
        }

        self.rate_repo.upsert_rate(new_rate).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "update_currency_rate: upsert_rate failure");
            CurrencyError::DatabaseError
        })?;

        self.notify_rate_updated();
        Ok(())
    }

    /// Deletes the rate at `(from_currency, to_currency, date)` (FXR-053).
    /// Returns `RateNotFound` when the record does not exist.
    /// Never removes the pair (FXR-014).
    /// Publishes `CurrencyRateUpdated` on success (FXR-053).
    pub async fn delete_currency_rate(
        &self,
        from_currency: String,
        to_currency: String,
        date: String,
    ) -> StdResult<(), CurrencyError> {
        self.rate_repo
            .get_by_key(&from_currency, &to_currency, &date)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "delete_currency_rate: get_by_key failure");
                CurrencyError::DatabaseError
            })?
            .ok_or_else(|| CurrencyError::RateNotFound {
                from_currency: from_currency.clone(),
                to_currency: to_currency.clone(),
                date: date.clone(),
            })?;

        self.rate_repo
            .delete_rate(&from_currency, &to_currency, &date)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "delete_currency_rate: delete_rate failure");
                CurrencyError::DatabaseError
            })?;

        self.notify_rate_updated();
        Ok(())
    }

    /// Returns all persisted pairs enriched with their most-recent rate (FXR-051).
    pub async fn list_currency_pairs(&self) -> StdResult<Vec<CurrencyPairSummary>, CurrencyError> {
        self.pair_repo
            .list_pairs_with_latest_rate()
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "list_currency_pairs: repository failure");
                CurrencyError::DatabaseError
            })
    }

    /// Returns all rates for the given pair ordered by date descending (FXR-050).
    /// Returns an empty list for an unknown pair — never `RateNotFound`.
    pub async fn list_currency_rates(
        &self,
        from_currency: String,
        to_currency: String,
    ) -> StdResult<Vec<CurrencyRate>, CurrencyError> {
        self.rate_repo
            .list_rates_for_pair(&from_currency, &to_currency)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "list_currency_rates: repository failure");
                CurrencyError::DatabaseError
            })
    }

    /// Resolves only the micros component of the conversion rate; see
    /// [`Self::resolve_rate`] for the full contract (FXR-035).
    pub async fn resolve_rate_micros(
        &self,
        from_currency: &str,
        to_currency: &str,
        as_of: &str,
    ) -> StdResult<Option<i64>, CurrencyError> {
        Ok(self
            .resolve_rate(from_currency, to_currency, as_of)
            .await?
            .map(|resolved| resolved.rate_micros))
    }

    /// Resolves the conversion rate for valuing a holding priced in
    /// `from_currency` into `to_currency`, as of `as_of`, together with the date
    /// of the rate observation used (FXR-035/090). Returns the most-recent rate
    /// on or before that date, or `None` when no usable rate exists (FXR-034). An
    /// identity pair (`from == to`) resolves to `1.0` (1_000_000 micros) with
    /// `rate_date = None`, without touching the repository. Read-only: never
    /// writes or publishes events.
    pub async fn resolve_rate(
        &self,
        from_currency: &str,
        to_currency: &str,
        as_of: &str,
    ) -> StdResult<Option<ResolvedRate>, CurrencyError> {
        if from_currency == to_currency {
            return Ok(Some(ResolvedRate {
                rate_micros: ONE_UNIT_MICROS,
                rate_date: None,
            }));
        }
        let rate = self
            .rate_repo
            .latest_rate_on_or_before(from_currency, to_currency, as_of)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "resolve_rate: repository failure");
                CurrencyError::DatabaseError
            })?;
        Ok(rate.map(|r| ResolvedRate {
            rate_micros: r.rate,
            rate_date: Some(r.date),
        }))
    }

    /// Ensures each `scope_pairs` entry persists (FXR-071/013), before a rate refresh
    /// lists the persisted pairs.
    async fn ensure_pairs(&self, scope_pairs: Vec<CurrencyPair>) -> StdResult<(), CurrencyError> {
        for pair in scope_pairs {
            self.pair_repo.upsert_pair(pair).await.map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "ensure_pairs: pair ensure failure");
                CurrencyError::DatabaseError
            })?;
        }
        Ok(())
    }

    /// Fetches and stores current rates for every persisted pair (FXR-070–075).
    ///
    /// Ensures each `scope_pairs` entry persists first (FXR-071/013), then refreshes
    /// all persisted pairs from one EUR-base snapshot (FXR-080/081). A pair whose
    /// EUR leg is absent is skipped (FXR-073/083); a total provider failure or an
    /// empty pair set leaves the stored rates untouched and is not an error
    /// (FXR-070/072). Each stored rate publishes `CurrencyRateUpdated` (FXR-074).
    pub async fn refresh_all_rates(
        &self,
        scope_pairs: Vec<CurrencyPair>,
    ) -> StdResult<(), CurrencyError> {
        self.ensure_pairs(scope_pairs).await?;

        let pairs = self
            .pair_repo
            .list_pairs_with_latest_rate()
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "refresh_all_rates: list pairs failure");
                CurrencyError::DatabaseError
            })?;
        if pairs.is_empty() {
            return Ok(()); // FXR-072 — nothing to fetch
        }

        let Some(provider) = &self.rate_provider else {
            tracing::warn!(target: BACKEND, "refresh_all_rates: no rate provider configured; skipping fetch");
            return Ok(());
        };

        let snapshot = match provider.fetch_eur_snapshot().await {
            Ok(snapshot) => snapshot,
            Err(e) => {
                // FXR-070 — total external failure: keep cached rates, no error.
                tracing::warn!(target: BACKEND, err = ?e, "refresh_all_rates: all providers failed; keeping cached rates");
                return Ok(());
            }
        };

        let eur_leg = |currency: &str| -> Option<i64> {
            if currency == "EUR" {
                Some(ONE_UNIT_MICROS)
            } else {
                snapshot.rates.get(currency).copied()
            }
        };

        for pair in pairs {
            let Some(rate_micros) =
                cross_rate_micros(eur_leg(&pair.from_currency), eur_leg(&pair.to_currency))
            else {
                // FXR-073/083 — a missing EUR leg makes the pair unfetchable; skip it.
                tracing::warn!(
                    target: BACKEND,
                    from_currency = %pair.from_currency,
                    to_currency = %pair.to_currency,
                    "refresh_all_rates: no rate published for the pair; skipping"
                );
                continue;
            };
            // FXR-073 — a rate the factory refuses is not stored; skip the pair.
            let rate = match CurrencyRate::new(
                pair.from_currency,
                pair.to_currency,
                snapshot.date.clone(),
                rate_micros,
                snapshot.source.clone(),
            ) {
                Ok(rate) => rate,
                Err(refused) => {
                    tracing::warn!(target: BACKEND, err = ?refused, "refresh_all_rates: rate refused; skipping pair");
                    continue;
                }
            };
            match self.rate_repo.upsert_rate(rate).await {
                Ok(_) => self.notify_rate_updated(),
                Err(e) => {
                    // FXR-073 — a per-pair write failure is logged and skipped.
                    tracing::warn!(target: BACKEND, err = ?e, "refresh_all_rates: rate upsert failed; skipping pair");
                }
            }
        }
        Ok(())
    }

    /// Backfills dated FX reference rates for every persisted pair over
    /// `[from, to]` (SPF-035/036), mirroring `refresh_all_rates`'s pair-ensure
    /// step and per-pair EUR-leg skip (SPF-038), but writing one dated rate per
    /// day the history provider actually published (SPF-037) instead of a
    /// single latest snapshot. A missing history provider, an empty pair set,
    /// or a total provider failure leaves stored rates untouched — not an
    /// error (mirrors FXR-070/072, SPF-039 — never fails the caller's run).
    pub async fn refresh_all_rates_range(
        &self,
        scope_pairs: Vec<CurrencyPair>,
        from: &str,
        to: &str,
    ) -> StdResult<(), CurrencyError> {
        self.ensure_pairs(scope_pairs).await?;

        let pairs = self
            .pair_repo
            .list_pairs_with_latest_rate()
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "refresh_all_rates_range: list pairs failure");
                CurrencyError::DatabaseError
            })?;
        if pairs.is_empty() {
            return Ok(());
        }

        let Some(provider) = &self.rate_history_provider else {
            tracing::warn!(target: BACKEND, "refresh_all_rates_range: no history provider configured; skipping fetch");
            return Ok(());
        };

        let snapshots = match provider.fetch_eur_range(from, to).await {
            Ok(snapshots) => snapshots,
            Err(e) => {
                // SPF-039 — total external failure: keep stored rates, no error.
                tracing::warn!(target: BACKEND, err = ?e, "refresh_all_rates_range: history provider failed; keeping stored rates");
                return Ok(());
            }
        };

        self.write_snapshot_rates(&pairs, snapshots).await;
        Ok(())
    }

    /// FXR-110–114 — strict variant of [`Self::refresh_all_rates_range`] for
    /// the user-triggered history backfill: ensures each `scope_pairs` entry
    /// persists (FXR-071), fetches the dated daily series for every persisted
    /// pair over `[from, to]` and returns the number of rate
    /// rows written. A total provider failure is surfaced (FXR-114) instead of
    /// swallowed; per-pair/per-day skips stay silent (FXR-112).
    pub async fn backfill_rates_range(
        &self,
        scope_pairs: Vec<CurrencyPair>,
        from: &str,
        to: &str,
    ) -> StdResult<u32, CurrencyError> {
        self.ensure_pairs(scope_pairs).await?;
        let pairs = self
            .pair_repo
            .list_pairs_with_latest_rate()
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "backfill_rates_range: list pairs failure");
                CurrencyError::DatabaseError
            })?;
        if pairs.is_empty() {
            return Ok(0);
        }
        let Some(provider) = &self.rate_history_provider else {
            tracing::warn!(target: BACKEND, "backfill_rates_range: no history provider configured");
            return Ok(0);
        };
        let snapshots = provider.fetch_eur_range(from, to).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "backfill_rates_range: history provider unreachable");
            CurrencyError::ProviderUnreachable
        })?;
        let written = self.write_snapshot_rates(&pairs, snapshots).await;
        // FXR-074 — one notice for the whole update, when it wrote anything.
        if written > 0 {
            self.notify_rate_updated();
        }
        Ok(written)
    }

    /// Writes one cross-rate row per `(pair, published day)` from the EUR
    /// snapshots (FXR-080–083); missing legs and per-row write failures are
    /// skipped silently (SPF-038, FXR-073). Returns the written-row count.
    async fn write_snapshot_rates(
        &self,
        pairs: &[CurrencyPairSummary],
        snapshots: Vec<EurSnapshot>,
    ) -> u32 {
        let mut written: u32 = 0;
        for snapshot in snapshots {
            let eur_leg = |currency: &str| -> Option<i64> {
                if currency == "EUR" {
                    Some(ONE_UNIT_MICROS)
                } else {
                    snapshot.rates.get(currency).copied()
                }
            };
            for pair in pairs {
                let Some(rate_micros) =
                    cross_rate_micros(eur_leg(&pair.from_currency), eur_leg(&pair.to_currency))
                else {
                    // SPF-038 — a missing EUR leg makes the pair unfetchable that day; skip it.
                    continue;
                };
                // SPF-038 — a rate the factory refuses is not stored that day.
                let rate = match CurrencyRate::new(
                    pair.from_currency.clone(),
                    pair.to_currency.clone(),
                    snapshot.date.clone(),
                    rate_micros,
                    snapshot.source.clone(),
                ) {
                    Ok(rate) => rate,
                    Err(refused) => {
                        tracing::warn!(target: BACKEND, err = ?refused, "write_snapshot_rates: rate refused; skipping pair");
                        continue;
                    }
                };
                match self.rate_repo.upsert_rate(rate).await {
                    Ok(_) => written += 1,
                    Err(e) => {
                        // A per-pair write failure is logged and skipped (mirrors FXR-073).
                        tracing::warn!(target: BACKEND, err = ?e, "write_snapshot_rates: rate upsert failed; skipping pair");
                    }
                }
            }
        }
        written
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
