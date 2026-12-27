use artel_proto::{CheckKind, CheckStage, CheckedCopy, EventKind, Occurrence};

use crate::duration_text::duration_text;

pub fn check_progress_line(occurrence: &Occurrence) -> Option<String> {
    match &occurrence.kind {
        EventKind::ReadinessStageStarted { copy, stage } => {
            Some(format!("{}\t{}", copy_text(*copy), stage_text(*stage)))
        }
        EventKind::CheckCommandStarted {
            check: CheckKind::Readiness,
            command,
            ..
        } => Some(format!("\trunning\t{command}")),
        EventKind::CheckCommandFinished {
            check: CheckKind::Readiness,
            command,
            exit_code,
            timed_out,
            tests,
        } => {
            let outcome = outcome_text(*exit_code, *timed_out, *tests);
            let duration = duration_text(occurrence.duration_milliseconds?);
            Some(format!("\t{outcome}\t{command}\t{duration}"))
        }
        _ => None,
    }
}

pub fn copy_text(copy: CheckedCopy) -> &'static str {
    match copy {
        CheckedCopy::First => "first copy",
        CheckedCopy::Second => "second copy",
    }
}

pub fn stage_text(stage: CheckStage) -> &'static str {
    match stage {
        CheckStage::Setup => "setup",
        CheckStage::SetupAlone => "setup without the first copy",
        CheckStage::Gate => "gate",
        CheckStage::QuickCheck => "quick check",
        CheckStage::TestCount => "test count",
        CheckStage::Teardown => "teardown",
    }
}

pub fn outcome_text(exit_code: Option<i32>, timed_out: bool, tests: Option<u64>) -> String {
    match (exit_code, tests) {
        _ if timed_out => "stopped at its time limit".to_owned(),
        (Some(0), Some(tests)) => format!("passed, {tests} tests"),
        (Some(0), None) => "passed".to_owned(),
        (Some(exit_code), _) => format!("failed, exit code {exit_code}"),
        (None, _) => "failed without an exit code".to_owned(),
    }
}
