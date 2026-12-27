use crate::context::asset::{
    Asset, AssetPrice, AssetPriceRepository, AssetPriceSource, PriceProvider,
};
use crate::context::profile::across_profiles;
use crate::core::event_bus::{Event, UnpricedAsset};
use crate::core::logger::BACKEND;
use crate::core::SideEffectEventBus;
use chrono::NaiveDate;
use std::sync::Arc;
use std::time::Duration;

use super::guard::FetchGuardLease;
use std::collections::{HashMap, HashSet};

use super::movement_capture::PriceMovementCapture;
use crate::use_cases::market_data::shared::price_fetch_failures::{
    PriceFetchFailureReason, PriceFetchFailureRepository,
};
use crate::use_cases::market_data::shared::price_fetch_log::{
    FetchMomentClock, PriceFetchLogRepository,
};
use crate::use_cases::market_data::shared::price_movement::build_report;

/// Injectable source of "today" so tests can fix the date deterministically.
pub type Clock = Arc<dyn Fn() -> NaiveDate + Send + Sync>;

/// Politeness delay inserted between successive provider requests in a fetch task.
/// Spacing requests out keeps a launch fetch of a large portfolio from looking like
/// an abusive burst to the provider. It shapes request *cadence* only.
const INTER_FETCH_DELAY: Duration = Duration::from_millis(250);

/// Dispatches the background per-asset price-fetch task (MKT-114, MKT-102, MKT-112).
pub struct Dispatcher {
    provider: Arc<dyn PriceProvider>,
    price_repo: Arc<dyn AssetPriceRepository>,
    event_bus: Arc<SideEffectEventBus>,
    clock: Clock,
    fetch_log: Option<(Arc<dyn PriceFetchLogRepository>, FetchMomentClock)>,
    fetch_failures: Option<(Arc<dyn PriceFetchFailureRepository>, FetchMomentClock)>,
}

impl Dispatcher {
    /// Creates a new Dispatcher.
    pub fn new(
        provider: Arc<dyn PriceProvider>,
        price_repo: Arc<dyn AssetPriceRepository>,
        event_bus: Arc<SideEffectEventBus>,
        clock: Clock,
    ) -> Self {
        Self {
            provider,
            price_repo,
            event_bus,
            clock,
            fetch_log: None,
            fetch_failures: None,
        }
    }

    /// Records the moment, read from `now`, of each fetch task that priced at least one
    /// asset in this installation's fetch log (MKT-201).
    pub fn with_fetch_log(
        mut self,
        fetch_log: Arc<dyn PriceFetchLogRepository>,
        now: FetchMomentClock,
    ) -> Self {
        self.fetch_log = Some((fetch_log, now));
        self
    }

    /// Records, per asset, why the task could not price it, and forgets the failure of
    /// each asset it priced (MKT-220), at the moment read from `now`.
    pub fn with_fetch_failures(
        mut self,
        fetch_failures: Arc<dyn PriceFetchFailureRepository>,
        now: FetchMomentClock,
    ) -> Self {
        self.fetch_failures = Some((fetch_failures, now));
        self
    }

    /// MKT-220 — what the task learned of one asset: `None` when it was priced, the
    /// reason otherwise. A failed write never fails the task.
    async fn note_outcome(&self, asset_id: &str, failure: Option<PriceFetchFailureReason>) {
        let Some((failures, now)) = self.fetch_failures.as_ref() else {
            return;
        };
        let written = match failure {
            None => failures.clear(asset_id).await,
            Some(reason) => failures.record(asset_id, reason, now()).await,
        };
        if let Err(e) = written {
            tracing::warn!(target: BACKEND, asset_id = %asset_id, err = ?e, "asset_price_fetch: recording why an asset was not priced failed (MKT-220)");
        }
    }

    /// Spawns a Tokio background task that fetches prices for the pre-derived
    /// `(Asset, symbol)` scope; it fetches no exchange rate (FXR-075). The `lease`
    /// is moved into the task; its `Drop` releases the in-flight guard at task end,
    /// panic included (MKT-113).
    ///
    /// `movement_capture` is `Some` only for a user-started Global refresh
    /// (PMV-010/015). It is taken unawaited and run at the top of the task —
    /// before any price is written, so the "before" reading is still refresh
    /// start (PMV-020) while the command itself acknowledges immediately
    /// (MKT-130). The task then builds the report from that baseline and the
    /// prices it actually wrote, and carries it on the completion event.
    /// `without_symbol` are the assets whose symbol cannot be derived (MKT-110): each is
    /// skipped and listed unpriced without asking the provider, and no reason is recorded
    /// for it (MKT-114, MKT-220).
    #[expect(clippy::too_many_lines, reason = "not cut yet")]
    pub fn spawn(
        self: Arc<Self>,
        scope: Vec<(Asset, String)>,
        without_symbol: Vec<Asset>,
        lease: FetchGuardLease,
        movement_capture: Option<Arc<PriceMovementCapture>>,
    ) {
        tokio::spawn(async move {
            let _lease = lease;
            let today = (self.clock)();
            // PMV-020/021 — the "before" reading, taken before the first write.
            let movement_baseline = match movement_capture {
                Some(capture) => {
                    let scope_asset_ids: HashSet<String> =
                        scope.iter().map(|(asset, _)| asset.id.clone()).collect();
                    // PFL-051C — the accounts listed first, those of the profile in use, stay
                    // readable when another is chosen meanwhile.
                    across_profiles(capture.capture(&scope_asset_ids, today)).await
                }
                None => None,
            };
            // MKT-119 — tally the task outcome so the frontend can summarize it.
            let mut ok: u32 = 0;
            let mut skipped: u32 = 0;
            // MKT-180 — announce the task and report progress after every attempt.
            let total = (scope.len() + without_symbol.len()) as u32;
            self.event_bus
                .publish(Event::AssetPriceFetchProgress { done: 0, total });
            // MKT-170/171 — one entry per skipped asset, for the manual-fill modal.
            let mut unpriced: Vec<UnpricedAsset> = Vec::with_capacity(total as usize);
            // PMV-022/026 — what THIS refresh wrote, and which assets it could not
            // price (MKT-171). Accumulated here so the report never re-reads the
            // database and so a concurrent writer cannot enter the comparison.
            let mut fetched: HashMap<String, AssetPrice> = HashMap::new();
            let mut unpriced_asset_ids: HashSet<String> = HashSet::new();
            // MKT-114 — an asset with no symbol is skipped unasked, and no reason is kept.
            for asset in without_symbol {
                tracing::debug!(
                    target: BACKEND,
                    asset_id = %asset.id,
                    "asset_price_fetch: no symbol can be derived; skipped unasked (MKT-114)"
                );
                skipped += 1;
                unpriced_asset_ids.insert(asset.id.clone());
                unpriced.push(self.unpriced_entry(&asset).await);
                self.event_bus.publish(Event::AssetPriceFetchProgress {
                    done: ok + skipped,
                    total,
                });
            }
            for (index, (asset, symbol)) in scope.into_iter().enumerate() {
                // Space out requests after the first to avoid a burst (see
                // INTER_FETCH_DELAY); the provider is hit at most once per asset.
                if index > 0 {
                    tokio::time::sleep(INTER_FETCH_DELAY).await;
                }
                match self.provider.fetch_price(&symbol).await {
                    Ok(Some(quote)) => {
                        // MKT-021 — a price the factory refuses is not stored: the
                        // asset is left unpriced, as one that could not be saved.
                        let saved = match AssetPrice::new(
                            asset.id.clone(),
                            resolve_observation_date(quote.date.as_deref(), today),
                            quote.price,
                            AssetPriceSource::YahooFinance,
                        ) {
                            Ok(record) => self
                                .price_repo
                                .upsert(record.clone())
                                .await
                                .map(|()| record),
                            Err(refused) => {
                                Err(anyhow::Error::from(refused).context("refused by the factory"))
                            }
                        };
                        if let Err(e) = &saved {
                            self.note_outcome(&asset.id, Some(PriceFetchFailureReason::NotSaved))
                                .await;
                            skipped += 1;
                            unpriced_asset_ids.insert(asset.id.clone());
                            unpriced.push(self.unpriced_entry(&asset).await);
                            tracing::warn!(
                                target: BACKEND,
                                asset_id = %asset.id,
                                symbol = %symbol,
                                err = ?e,
                                "asset_price_fetch: the price could not be saved; skipping (MKT-114)"
                            );
                        } else if let Ok(written) = saved {
                            self.note_outcome(&asset.id, None).await;
                            ok += 1;
                            fetched.insert(asset.id.clone(), written);
                            self.event_bus.publish(Event::AssetPriceUpdated);
                        }
                    }
                    Ok(None) => {
                        self.note_outcome(&asset.id, Some(PriceFetchFailureReason::NoData))
                            .await;
                        skipped += 1;
                        unpriced_asset_ids.insert(asset.id.clone());
                        unpriced.push(self.unpriced_entry(&asset).await);
                        tracing::debug!(
                            target: BACKEND,
                            asset_id = %asset.id,
                            symbol = %symbol,
                            "asset_price_fetch: provider reports no data for symbol; skipping (MKT-114)"
                        );
                    }
                    Err(e) => {
                        self.note_outcome(
                            &asset.id,
                            Some(PriceFetchFailureReason::ProviderUnreachable),
                        )
                        .await;
                        skipped += 1;
                        unpriced_asset_ids.insert(asset.id.clone());
                        unpriced.push(self.unpriced_entry(&asset).await);
                        tracing::warn!(
                            target: BACKEND,
                            asset_id = %asset.id,
                            symbol = %symbol,
                            err = ?e,
                            "asset_price_fetch: provider fetch failed; skipping (MKT-114)"
                        );
                    }
                }
                // MKT-180 — one progress tick per attempted asset (ok or skipped).
                self.event_bus.publish(Event::AssetPriceFetchProgress {
                    done: ok + skipped,
                    total,
                });
            }

            // MKT-201 — a task that priced at least one asset is a fetch on this computer,
            // recorded before the completion event so a reader woken by the event finds
            // the new moment. A failed write never fails the task.
            if let Some((fetch_log, now)) = self.fetch_log.as_ref().filter(|_| ok > 0) {
                if let Err(e) = fetch_log.record_completed(now()).await {
                    tracing::warn!(
                        target: BACKEND,
                        err = ?e,
                        "asset_price_fetch: recording the fetch moment failed (MKT-201)"
                    );
                }
            }

            self.event_bus.publish(Event::AssetPriceFetchCompleted {
                ok,
                skipped,
                unpriced,
                movement: movement_baseline
                    .map(|baseline| build_report(baseline, &fetched, &unpriced_asset_ids)),
            });
        });
    }

    /// Builds the [`UnpricedAsset`] entry for a skipped asset (MKT-170), reading its
    /// most recently recorded price via the repository. A lookup error degrades to no
    /// prior price — the entry is for display only and is never authoritative.
    async fn unpriced_entry(&self, asset: &Asset) -> UnpricedAsset {
        let latest = self.price_repo.get_latest(&asset.id).await.ok().flatten();
        UnpricedAsset {
            asset_id: asset.id.clone(),
            name: asset.name.clone(),
            reference: asset.reference.clone(),
            isin: asset.isin.clone(),
            currency: asset.currency.clone(),
            last_price: latest.as_ref().map(|price| price.price),
            last_price_date: latest.map(|price| price.date),
        }
    }
}

/// Resolves the date a fetched price is stored under (MKT-118): the provider's
/// observation date when it is a well-formed ISO `yyyy-mm-dd` not after `today`,
/// otherwise `today`. Always returns a valid, non-future ISO date.
fn resolve_observation_date(provider_date: Option<&str>, today: NaiveDate) -> String {
    provider_date
        .and_then(|raw| NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok())
        .filter(|parsed| *parsed <= today)
        .unwrap_or(today)
        .format("%Y-%m-%d")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::resolve_observation_date;
    use chrono::NaiveDate;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, 7).expect("valid date")
    }

    #[test]
    fn uses_a_valid_past_observation_date() {
        assert_eq!(
            resolve_observation_date(Some("2026-06-05"), today()),
            "2026-06-05"
        );
    }

    #[test]
    fn uses_an_observation_date_equal_to_today() {
        assert_eq!(
            resolve_observation_date(Some("2026-06-07"), today()),
            "2026-06-07"
        );
    }

    #[test]
    fn falls_back_to_today_when_date_absent() {
        assert_eq!(resolve_observation_date(None, today()), "2026-06-07");
    }

    #[test]
    fn falls_back_to_today_when_date_malformed() {
        assert_eq!(
            resolve_observation_date(Some("not-a-date"), today()),
            "2026-06-07"
        );
        assert_eq!(
            resolve_observation_date(Some("2026-13-40"), today()),
            "2026-06-07"
        );
    }

    #[test]
    fn falls_back_to_today_when_date_in_future() {
        assert_eq!(
            resolve_observation_date(Some("2026-06-08"), today()),
            "2026-06-07"
        );
    }
}

#[cfg(test)]
mod task_tests {
    use super::*;
    use crate::context::asset::{
        AssetCategory, AssetClass, MockAssetPriceRepository, MockPriceProvider, Quote,
        SYSTEM_CATEGORY_ID,
    };
    use crate::use_cases::market_data::asset_price_fetch::guard::FetchGuard;

    fn asset(reference: &str) -> (Asset, String) {
        (
            Asset::restore(
                format!("asset-{}", reference.to_lowercase()),
                crate::context::asset::AssetKind::Custom,
                "Test Asset".to_string(),
                AssetClass::Stocks,
                AssetCategory::from_storage(
                    SYSTEM_CATEGORY_ID.to_string(),
                    "generic.uncategorized".to_string(),
                ),
                "USD".to_string(),
                1,
                reference.to_string(),
                None,
                false,
                None,
                false,
                false,
            ),
            reference.to_string(),
        )
    }

    // MKT-119/180 — a task over three assets — one priced, one whose price cannot be
    // written, one the provider has nothing for — ends with 1 priced and 2 skipped, both
    // named as unpriced, reports its progress after each asset, and pauses once between
    // two requests: twice for three assets.
    // The bus keeps the latest event only: each progress is read because the task rests
    // right after it, on one thread, with mocks that never wait.
    #[tokio::test(start_paused = true)]
    async fn mkt_119_a_task_tallies_its_assets_and_pauses_between_two_requests() {
        let mut provider = MockPriceProvider::new();
        provider.expect_fetch_price().returning(|symbol| {
            Ok((symbol != "NODATA").then_some(Quote {
                price: 100_000_000,
                date: None,
            }))
        });
        let mut price_repo = MockAssetPriceRepository::new();
        price_repo.expect_upsert().returning(|record| {
            if record.asset_id == "asset-writefail" {
                Err(anyhow::anyhow!("write failed"))
            } else {
                Ok(())
            }
        });
        price_repo.expect_get_latest().returning(|_| Ok(None));
        let bus = Arc::new(SideEffectEventBus::new());
        let mut events = bus.subscribe();
        let dispatcher = Arc::new(Dispatcher::new(
            Arc::new(provider),
            Arc::new(price_repo),
            Arc::clone(&bus),
            Arc::new(|| NaiveDate::from_ymd_opt(2026, 6, 10).expect("date")),
        ));
        let lease = Arc::new(FetchGuard::new()).try_acquire().expect("lease");

        let started = tokio::time::Instant::now();
        dispatcher.spawn(
            vec![asset("PRICED"), asset("WRITEFAIL"), asset("NODATA")],
            // #1201 — an asset with no symbol is counted in the total and ticked too.
            vec![asset("NOSYMBOL").0],
            lease,
            None,
        );
        let mut progress = Vec::new();
        let (ok, skipped, unpriced) = loop {
            let event = events.next().await.expect("bus open");
            match event {
                Event::AssetPriceFetchProgress { done, total } => progress.push((done, total)),
                Event::AssetPriceFetchCompleted {
                    ok,
                    skipped,
                    unpriced,
                    ..
                } => break (ok, skipped, unpriced),
                _ => {}
            }
        };

        assert_eq!((ok, skipped), (1, 3));
        let unpriced: Vec<String> = unpriced.into_iter().map(|asset| asset.asset_id).collect();
        assert_eq!(
            unpriced,
            vec!["asset-nosymbol", "asset-writefail", "asset-nodata"]
        );
        assert_eq!(
            progress,
            vec![(0, 4), (1, 4), (2, 4), (3, 4), (4, 4)],
            "MKT-180 — one tick per asset handled, the one with no symbol included"
        );
        assert_eq!(started.elapsed(), INTER_FETCH_DELAY * 2);
    }

    // MKT-220 — the task records why each asset it could not price was left, and clears
    // the failure of each asset it priced, before it announces its completion.
    #[tokio::test(start_paused = true)]
    async fn mkt_220_a_task_records_why_each_asset_was_not_priced() {
        use crate::use_cases::market_data::shared::price_fetch_failures::{
            MockPriceFetchFailureRepository, PriceFetchFailureReason,
        };
        use std::sync::Mutex;

        let mut provider = MockPriceProvider::new();
        provider
            .expect_fetch_price()
            .returning(|symbol| match symbol {
                "NODATA" => Ok(None),
                "DOWN" => Err(anyhow::anyhow!("unreachable")),
                // MKT-021 — past the largest amount: the factory refuses it.
                "HUGE" => Ok(Some(Quote {
                    price: crate::shared::domain::amount::LARGEST_AMOUNT + 1,
                    date: None,
                })),
                _ => Ok(Some(Quote {
                    price: 100_000_000,
                    date: None,
                })),
            });
        let mut price_repo = MockAssetPriceRepository::new();
        price_repo.expect_upsert().returning(|record| {
            if record.asset_id == "asset-writefail" {
                Err(anyhow::anyhow!("write failed"))
            } else {
                Ok(())
            }
        });
        price_repo.expect_get_latest().returning(|_| Ok(None));
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let cleared = Arc::new(Mutex::new(Vec::new()));
        let mut failures = MockPriceFetchFailureRepository::new();
        let into = Arc::clone(&recorded);
        failures
            .expect_record()
            .returning(move |asset_id, reason, _| {
                into.lock().unwrap().push((asset_id.to_string(), reason));
                Ok(())
            });
        let into = Arc::clone(&cleared);
        failures.expect_clear().returning(move |asset_id| {
            into.lock().unwrap().push(asset_id.to_string());
            Ok(())
        });
        let bus = Arc::new(SideEffectEventBus::new());
        let mut events = bus.subscribe();
        let dispatcher = Arc::new(
            Dispatcher::new(
                Arc::new(provider),
                Arc::new(price_repo),
                Arc::clone(&bus),
                Arc::new(|| NaiveDate::from_ymd_opt(2026, 6, 10).expect("date")),
            )
            .with_fetch_failures(
                Arc::new(failures),
                Arc::new(|| {
                    NaiveDate::from_ymd_opt(2026, 6, 10)
                        .and_then(|date| date.and_hms_opt(8, 0, 0))
                        .expect("moment")
                }),
            ),
        );
        let lease = Arc::new(FetchGuard::new()).try_acquire().expect("lease");

        dispatcher.spawn(
            vec![
                asset("PRICED"),
                asset("WRITEFAIL"),
                asset("NODATA"),
                asset("DOWN"),
                asset("HUGE"),
            ],
            // #1201 / MKT-114 — skipped unasked, and no reason is recorded or cleared for it.
            vec![asset("NOSYMBOL").0],
            lease,
            None,
        );
        loop {
            if let Event::AssetPriceFetchCompleted { .. } = events.next().await.expect("bus open") {
                break;
            }
        }

        assert_eq!(*cleared.lock().unwrap(), vec!["asset-priced".to_string()]);
        assert_eq!(
            *recorded.lock().unwrap(),
            vec![
                (
                    "asset-writefail".to_string(),
                    PriceFetchFailureReason::NotSaved
                ),
                ("asset-nodata".to_string(), PriceFetchFailureReason::NoData),
                (
                    "asset-down".to_string(),
                    PriceFetchFailureReason::ProviderUnreachable
                ),
                ("asset-huge".to_string(), PriceFetchFailureReason::NotSaved),
            ]
        );
    }
}
