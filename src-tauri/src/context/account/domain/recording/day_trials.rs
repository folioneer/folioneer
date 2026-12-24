//! Which steps of a day the account refuses, found by trying them one more at a time (IMP-035).

use std::collections::{HashSet, VecDeque};

use super::{RecordingJudgment, RecordingStep};
use crate::context::account::error::AccountError;

/// The steps of one date, tried with the ones already taken: a trial the account refuses leaves
/// out the step that caused it. The day is judged anew at each trial, its cash being judged
/// together (IMP-035A), so a step added may make ready one refused before it: that one is tried
/// again after it, and it is the one left out if the account still refuses.
pub(crate) struct DayTrials<'a> {
    day: &'a [RecordingStep],
    /// The places still to try, the next first.
    left: VecDeque<usize>,
    /// The places the last trial took, in the day's order.
    kept: Vec<usize>,
    /// Each place's judgment so far.
    judgments: Vec<Option<RecordingJudgment>>,
    /// The places tried again already, each with the one that made it ready: once a pair, so
    /// the trials end.
    again: HashSet<(usize, usize)>,
}

impl<'a> DayTrials<'a> {
    pub(crate) fn new(day: &'a [RecordingStep]) -> Self {
        Self {
            day,
            left: (0..day.len()).collect(),
            kept: Vec::with_capacity(day.len()),
            judgments: vec![None; day.len()],
            again: HashSet::new(),
        }
    }

    /// The steps to try next, in the day's order; `None` once every step is settled.
    pub(crate) fn next_trial(&self) -> Option<Vec<RecordingStep>> {
        let places = self.places()?;
        Some(
            places
                .into_iter()
                .filter_map(|place| self.day.get(place).cloned())
                .collect(),
        )
    }

    /// The account took the trial, its steps judged so.
    pub(crate) fn accepted(&mut self, judged: Vec<RecordingJudgment>) {
        let Some(places) = self.places() else { return };
        for (place, judgment) in places.iter().zip(judged) {
            self.settle(*place, judgment);
        }
        self.kept = places;
        self.left.pop_front();
    }

    /// The account refused the trial, its steps judged so before.
    pub(crate) fn refused(&mut self, judged: &[RecordingJudgment], refusal: AccountError) {
        let (Some(places), Some(added)) = (self.places(), self.left.front().copied()) else {
            return;
        };
        let made_ready: Vec<usize> = places
            .into_iter()
            .zip(judged)
            .filter(|(place, judgment)| {
                *place != added
                    && is_ready(judgment)
                    && !self.was_ready(*place)
                    && !self.again.contains(&(added, *place))
            })
            .map(|(place, _)| place)
            .collect();
        if made_ready.is_empty() {
            self.settle(added, RecordingJudgment::Refused(refusal));
            self.left.pop_front();
            return;
        }
        self.kept.retain(|place| !made_ready.contains(place));
        for (offset, place) in made_ready.into_iter().enumerate() {
            self.again.insert((added, place));
            self.left.insert(1 + offset, place);
        }
    }

    /// Each step's judgment, in the day's order.
    pub(crate) fn into_judgments(self) -> Vec<RecordingJudgment> {
        self.judgments.into_iter().flatten().collect()
    }

    /// The places of the next trial: those kept and the next one left.
    fn places(&self) -> Option<Vec<usize>> {
        let added = self.left.front()?;
        let mut places = self.kept.clone();
        places.push(*added);
        places.sort_unstable();
        Some(places)
    }

    fn was_ready(&self, place: usize) -> bool {
        matches!(self.judgments.get(place), Some(Some(judgment)) if is_ready(judgment))
    }

    fn settle(&mut self, place: usize, judgment: RecordingJudgment) {
        if let Some(slot) = self.judgments.get_mut(place) {
            *slot = Some(judgment);
        }
    }
}

fn is_ready(judgment: &RecordingJudgment) -> bool {
    matches!(judgment, RecordingJudgment::Ready { .. })
}

#[cfg(test)]
#[path = "day_trials_tests.rs"]
mod tests;
