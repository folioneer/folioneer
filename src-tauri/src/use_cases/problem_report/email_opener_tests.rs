use super::*;
use std::process::Command;

// REP-034 — an opener that fails, or is not there, opened nothing; one still running did.
#[test]
fn rep_034_only_an_opener_that_did_not_fail_opened_the_link() {
    assert!(opened(Command::new("true"), ANSWER_DELAY));
    assert!(!opened(Command::new("false"), ANSWER_DELAY));
    assert!(!opened(
        Command::new("folioneer-no-such-opener"),
        ANSWER_DELAY
    ));
    let mut email_program = Command::new("sleep");
    email_program.arg("2");
    assert!(opened(email_program, std::time::Duration::from_millis(100)));
}

// REP-034 — the next opener is asked when one fails, and all failing is told.
#[test]
fn rep_034_the_next_opener_is_asked_until_one_opens() {
    let openers = |names: [&str; 2]| names.map(Command::new).into();
    assert!(open_with(openers(["false", "true"])).is_ok());
    assert!(open_with(openers(["false", "folioneer-no-such-opener"])).is_err());
}
