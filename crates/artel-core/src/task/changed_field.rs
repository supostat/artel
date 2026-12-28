use artel_proto::TaskStep;

const FIELDS_OF_THE_CURRENT_STEP_THAT_CAN_CHANGE: [&str; 4] =
    ["gate", "quick", "max_attempts", "timeout"];

pub(super) fn first_changed_field(before: &TaskStep, after: &TaskStep) -> Option<&'static str> {
    changed_fields(before, after).next()
}

pub(super) fn first_changed_field_the_current_step_keeps(
    before: &TaskStep,
    after: &TaskStep,
) -> Option<&'static str> {
    changed_fields(before, after)
        .find(|field| !FIELDS_OF_THE_CURRENT_STEP_THAT_CAN_CHANGE.contains(field))
}

fn changed_fields(
    before: &TaskStep,
    after: &TaskStep,
) -> impl Iterator<Item = &'static str> + use<> {
    let TaskStep {
        id,
        instruction,
        mode,
        role,
        when,
        gate,
        quick,
        approval,
        return_step,
        max_returns,
        max_attempts,
        gate_timeout_milliseconds,
    } = before;
    [
        ("id", *id != after.id),
        ("instruction", *instruction != after.instruction),
        ("mode", *mode != after.mode),
        ("role", *role != after.role),
        ("when", *when != after.when),
        ("gate", *gate != after.gate),
        ("quick", *quick != after.quick),
        ("approve", *approval != after.approval),
        ("on_fail", *return_step != after.return_step),
        ("max_returns", *max_returns != after.max_returns),
        ("max_attempts", *max_attempts != after.max_attempts),
        (
            "timeout",
            *gate_timeout_milliseconds != after.gate_timeout_milliseconds,
        ),
    ]
    .into_iter()
    .filter_map(|(field, is_changed)| is_changed.then_some(field))
}
