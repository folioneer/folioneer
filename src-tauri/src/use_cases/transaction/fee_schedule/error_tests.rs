use super::*;

/// error-model.md — every variant serializes to a flat object carrying a string `code`.
#[test]
fn each_variant_emits_a_code() {
    let cases: [(FeeScheduleCommandError, &str); 2] = [
        (
            AccountError::ManagementFeesDisabled.into(),
            "ManagementFeesDisabled",
        ),
        (
            FeeScheduleError::ScheduleAlreadyExists.into(),
            "ScheduleAlreadyExists",
        ),
    ];
    for (error, code) in cases {
        let value = serde_json::to_value(&error).expect("serialized");
        assert_eq!(value.get("code").and_then(|code| code.as_str()), Some(code));
    }
}
