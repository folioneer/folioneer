use super::*;
use crate::context::account::domain::entered;
use crate::context::account::domain::RecordingOp;

const READY: RecordingJudgment = RecordingJudgment::Ready { funding: None };

/// A day of deposits told apart by their amount, their place in the day.
fn day_of(steps: i64) -> Vec<RecordingStep> {
    (0..steps)
        .map(|place| RecordingStep {
            op: RecordingOp::Deposit {
                date: entered("2024-03-01"),
                amount: place,
                note: None,
            },
            needs_held: false,
        })
        .collect()
}

fn places(trial: &[RecordingStep]) -> Vec<i64> {
    trial
        .iter()
        .filter_map(|step| match step.op {
            RecordingOp::Deposit { amount, .. } => Some(amount),
            _ => None,
        })
        .collect()
}

/// Plays a day of three steps: any of `funders` makes the others ready, and the account refuses
/// any trial in which one of `culprits` is ready. Answers the places left out for the account.
fn left_out(funders: &[i64], culprits: &[i64]) -> Vec<usize> {
    let steps = day_of(3);
    let mut trials = DayTrials::new(&steps);
    while let Some(trial) = trials.next_trial() {
        let tried = places(&trial);
        let funded = tried.iter().any(|place| funders.contains(place));
        let judged: Vec<RecordingJudgment> = tried
            .iter()
            .map(|_| match funded {
                true => READY,
                false => RecordingJudgment::NotHeld,
            })
            .collect();
        if funded && tried.iter().any(|place| culprits.contains(place)) {
            trials.refused(&judged, AccountError::AmountOutOfRange);
        } else {
            trials.accepted(judged);
        }
    }
    trials
        .into_judgments()
        .iter()
        .enumerate()
        .filter(|(_, judgment)| matches!(judgment, RecordingJudgment::Refused(_)))
        .map(|(place, _)| place)
        .collect()
}

// IMP-035A — of the steps the last one makes ready, only those the account refuses are left out.
#[test]
fn imp_035a_the_step_made_ready_is_left_out_not_the_one_that_makes_it() {
    assert_eq!(left_out(&[2], &[0]), [0]);
    assert_eq!(left_out(&[2], &[1]), [1]);
    assert_eq!(left_out(&[2], &[0, 1]), [0, 1]);
}

// IMP-035 — a step the account refuses for itself is left out, whatever was tried before.
#[test]
fn imp_035_a_step_refused_for_itself_is_left_out() {
    assert_eq!(left_out(&[0], &[1]), [1]);
    assert_eq!(left_out(&[2], &[2]), [2]);
    assert!(left_out(&[1], &[]).is_empty());
}

// IMP-035A — a step tried again after a first one that funds it, itself refused, is still the
// one left out when a second one funds it.
#[test]
fn imp_035a_a_second_step_that_funds_it_is_kept_too() {
    assert_eq!(left_out(&[1, 2], &[0, 1]), [0, 1]);
}
