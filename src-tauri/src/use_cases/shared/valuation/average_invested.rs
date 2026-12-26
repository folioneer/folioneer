//! PRF-083A to PRF-083E — what was invested in one position on average over a span, the days
//! it was dust left out.

use super::*;

/// PRF-083B — a position is dust under one hundredth of the largest value it had in the span.
const DUST_DIVISOR: i128 = 100;

/// How a position counts the transfers of its asset.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transfers {
    /// In one account: units that come in and units that leave (TRF-027).
    MoveUnits,
    /// Across the accounts of a portfolio: what leaves one reaches another (TRF-028).
    StayInside,
}

/// One day with transactions of a position, all the accounts read together.
struct PositionDay {
    date: NaiveDate,
    /// The units held at the end of the day.
    quantity: i128,
    /// The units the day's inflows brought in; none on a day without an inflow (PRF-083).
    brought_in: Option<i128>,
    /// Whether units left the position that day.
    units_left: bool,
    /// The price of the latest trade up to the day, in the asset's currency; an opening
    /// balance is no trade, its price a cost in the account's.
    trade_price: Option<i64>,
}

/// One asset's position day by day, from its transactions, and what its units are worth.
pub(crate) struct PositionDays<'a> {
    days: Vec<PositionDay>,
    priced: Option<&'a PricedAsset>,
}

/// What a sum of invested money covers: divided by its days, the average invested (PRF-083A).
pub(crate) struct Invested {
    /// The money invested each day that counts, added up.
    pub(crate) total: i128,
    /// The number of days that count.
    pub(crate) days: i128,
}

/// The value read of a position: `None` while no price gives one (PRF-083C).
type Reading = Option<i128>;

impl<'a> PositionDays<'a> {
    /// The position the transactions of one asset make, of one account or of several.
    pub(crate) fn read(
        asset_transactions: &[&Transaction],
        priced: Option<&'a PricedAsset>,
        transfers: Transfers,
    ) -> Self {
        let mut ordered = asset_transactions.to_vec();
        ordered.sort_by(|a, b| a.replay_order(b));

        // A split rescales what its own account holds.
        let mut held: HashMap<&str, i128> = HashMap::new();
        let mut latest_trade: Option<(&str, i64)> = None;
        let mut days: Vec<PositionDay> = Vec::new();
        for on_day in ordered.chunk_by(|a, b| a.date == b.date) {
            let Some(date) = on_day.first().map(|transaction| transaction.date) else {
                continue;
            };
            let mut brought_in: HashMap<&str, i128> = HashMap::new();
            let mut units_left = false;
            let mut transferred: i128 = 0;
            for transaction in on_day {
                let account = transaction.account_id.as_str();
                let units = transaction.quantity as i128;
                let quantity = held.entry(account).or_insert(0);
                let inside = transfers == Transfers::StayInside
                    && transaction.transaction_type.is_transfer();
                match transaction.transaction_type.unit_move() {
                    UnitMove::BroughtIn => {
                        *quantity += units;
                        if inside {
                            transferred += units;
                        } else {
                            *brought_in.entry(account).or_insert(0) += units;
                        }
                    }
                    UnitMove::Credited => *quantity += units,
                    UnitMove::TakenOut => {
                        *quantity -= units;
                        if inside {
                            transferred -= units;
                        } else {
                            // A spin-off gives none (SHX-020A).
                            units_left |= units > 0;
                        }
                    }
                    // SPL-020 — the units and the price of a trade before it are rescaled.
                    UnitMove::Rescaled => {
                        let factor = transaction.factor() as i128;
                        *quantity = *quantity * factor / MICRO;
                        if let Some(units) = brought_in.get_mut(account) {
                            *units = *units * factor / MICRO;
                        }
                        latest_trade = latest_trade.map(|(traded_in, price)| {
                            // An account sold out before the split records none: another's
                            // rescales its price, once.
                            let sold_out = held.get(traded_in).is_none_or(|held| *held <= 0);
                            if factor > 0 && (traded_in == account || sold_out) {
                                (account, (price as i128 * MICRO / factor) as i64)
                            } else {
                                (traded_in, price)
                            }
                        });
                    }
                    UnitMove::Unmoved => {}
                }
                if transaction.transaction_type.is_trade() && transaction.unit_price > 0 {
                    latest_trade = Some((account, transaction.unit_price));
                }
            }
            days.push(PositionDay {
                date: to_chrono(date),
                quantity: held.values().sum(),
                brought_in: (!brought_in.is_empty()).then(|| brought_in.values().sum()),
                units_left: units_left || transferred < 0,
                trade_price: latest_trade.map(|(_, price)| price),
            });
        }
        Self { days, priced }
    }

    /// PRF-083C — what `quantity` units are worth on `date`, in the asset's currency: at the
    /// recorded price of the day (PRF-022), else at the latest trade's.
    fn worth(&self, quantity: i128, date: NaiveDate, trade_price: Option<i64>) -> Reading {
        if quantity <= 0 {
            return Some(0);
        }
        self.priced
            .and_then(|priced| priced.price_as_of(date))
            .or(trade_price)
            .map(|price| quantity * price as i128)
    }

    /// PRF-083A — what was invested over the days that count of the span, from the position's
    /// value at its start and its dated inflows and outflows (`trades`); none when it is not
    /// positive.
    pub(crate) fn invested(
        &self,
        trades: &[DatedFlow],
        start_value: i64,
        period_start: NaiveDate,
        period_end: NaiveDate,
    ) -> Option<Invested> {
        let mut invested = start_value as i128;
        // A span of one day: the value at its start, else what came in and out that day
        // (PRF-083E), read below.
        if period_end <= period_start && invested > 0 {
            return positive(invested, 1);
        }
        let at_start = self.days.iter().rfind(|day| day.date < period_start);
        let in_span: Vec<&PositionDay> = self
            .days
            .iter()
            .filter(|day| day.date >= period_start && day.date <= period_end)
            .collect();
        let start_reading = match (at_start, period_start.pred_opt()) {
            (Some(day), Some(baseline)) => self.worth(day.quantity, baseline, day.trade_price),
            _ => Some(0),
        };
        let ends = |day: &PositionDay| self.worth(day.quantity, day.date, day.trade_price);
        let came_in = |day: &PositionDay| {
            day.brought_in
                .and_then(|units| self.worth(units, day.date, day.trade_price))
        };
        let largest = in_span
            .iter()
            .flat_map(|day| [ends(day), came_in(day)])
            .chain([start_reading])
            .flatten()
            .max()
            .unwrap_or(0);
        // PRF-083B — nothing held counts as dust; PRF-083C — what cannot be read does not.
        let is_dust =
            |reading: Reading| reading.is_some_and(|v| v <= 0 || v * DUST_DIVISOR < largest);

        let mut dust = is_dust(start_reading);
        let (mut total, mut counted): (i128, i128) = (0, 0);
        // The days up to `reached` are counted; the span's first is not (PRF-083A).
        let mut reached = period_start;
        for day in in_span {
            let flows = || trades.iter().filter(|flow| flow.date == day.date);
            let net: i128 = flows().map(|flow| flow.amount as i128).sum();
            let reading = ends(day);
            if !dust {
                let opened = (day.date - reached).num_days() as i128;
                total += invested * opened;
                counted += opened;
                invested += net;
                dust = day.units_left && is_dust(reading);
            } else if !is_dust(reading) && (day.brought_in.is_some() || reading.is_none()) {
                // PRF-083D — a new start: the dust and what came before count for nothing.
                dust = false;
                invested = net;
            } else if came_in(day).is_some_and(|value| !is_dust(Some(value))) {
                // PRF-083E — in and out on the same day: one day, for its inflows.
                total += flows().map(|flow| flow.amount.max(0) as i128).sum::<i128>();
                counted += 1;
            }
            reached = day.date;
        }
        if !dust {
            let left = (period_end - reached).num_days() as i128;
            total += invested * left;
            counted += left;
        }
        positive(total, counted)
    }
}

fn positive(total: i128, days: i128) -> Option<Invested> {
    (total > 0 && days > 0).then_some(Invested { total, days })
}

#[cfg(test)]
#[path = "average_invested_tests.rs"]
mod tests;
