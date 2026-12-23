use super::*;
use serde_json::{json, to_value};

// Every variant serializes to a flat object carrying its name as `code`.
#[test]
fn each_variant_emits_a_code() {
    assert_eq!(
        to_value(FeeScheduleError::RateNotPositive).unwrap(),
        json!({ "code": "RateNotPositive" })
    );
    assert_eq!(
        to_value(FeeScheduleError::RateAboveHundred).unwrap(),
        json!({ "code": "RateAboveHundred" })
    );
    assert_eq!(
        to_value(FeeScheduleError::EndBeforeStart).unwrap(),
        json!({ "code": "EndBeforeStart" })
    );
    assert_eq!(
        to_value(FeeScheduleError::ScheduleAlreadyExists).unwrap(),
        json!({ "code": "ScheduleAlreadyExists" })
    );
    assert_eq!(
        to_value(FeeScheduleError::ScheduleNotFound).unwrap(),
        json!({ "code": "ScheduleNotFound" })
    );
    assert_eq!(
        to_value(FeeScheduleError::DatabaseError).unwrap(),
        json!({ "code": "DatabaseError" })
    );
}
