use artel_proto::{CheckStage, CheckedCopy, MeasuredCommand, TimingPoint};

const STAGES_OF_THE_SETUP: [CheckStage; 2] = [CheckStage::Setup, CheckStage::SetupAlone];
const STAGES_OF_THE_QUICK_CHECK: [CheckStage; 2] = [CheckStage::Gate, CheckStage::QuickCheck];
const MILLISECONDS_IN_A_MINUTE: u64 = 60 * 1_000;

#[derive(Debug, Clone, Copy)]
pub struct RunsOfTheCheck<'runs> {
    pub timing: &'runs TimingPoint,
    pub quick_check_limit_milliseconds: u64,
    pub copies_got_the_files_of_the_draft: bool,
}

pub(super) struct LongerLimit {
    pub(super) minutes: u64,
    pub(super) doubt: Option<String>,
}

impl RunsOfTheCheck<'_> {
    pub(super) fn doubt_about_the_setup(&self, commands: &[String]) -> Option<String> {
        self.doubt_about_one_of(commands, &STAGES_OF_THE_SETUP)
    }

    pub(super) fn doubt_about_the_gate(&self, command: &str) -> Option<String> {
        self.doubt_about(command, &[CheckStage::Gate])
    }

    pub(super) fn doubt_about_the_quick_check(&self, commands: &[String]) -> Option<String> {
        self.doubt_about_one_of(commands, &STAGES_OF_THE_QUICK_CHECK)
            .or_else(|| {
                let milliseconds: u64 = commands
                    .iter()
                    .map(|command| self.milliseconds_of_the_longest_quick_check(command))
                    .sum();
                (milliseconds > self.quick_check_limit_milliseconds).then(|| {
                    "it took longer than the limit of the quick check, `quick_timeout`".to_owned()
                })
            })
    }

    pub(super) fn doubt_about_the_test_count(&self, command: &str) -> Option<String> {
        self.doubt_about(command, &[CheckStage::TestCount])
            .or_else(|| {
                let prints_a_number = self
                    .last_runs_of(command, &[CheckStage::TestCount])
                    .iter()
                    .all(|measured| measured.tests.is_some());
                (!prints_a_number).then(|| format!("`{command}` printed no number"))
            })
    }

    pub(super) fn doubt_about_the_files_to_copy(&self) -> Option<String> {
        (!self.copies_got_the_files_of_the_draft)
            .then(|| "the check did not copy these files".to_owned())
    }

    pub(super) fn longer_limit_of_a_copy_script(&self) -> Option<LongerLimit> {
        let limit = self.timing.limits?.copy_script_milliseconds;
        let longest = self.timing.milliseconds_of_the_longest_copy_script();
        self.longer_limit(longest, limit, CheckStage::is_a_copy_script)
    }

    pub(super) fn longer_limit_of_a_gate_command(&self) -> Option<LongerLimit> {
        let limit = self.timing.limits?.gate_command_milliseconds;
        let longest = self.timing.milliseconds_of_the_longest_gate_command();
        self.longer_limit(
            longest,
            limit,
            CheckStage::has_the_limit_of_the_gate_in_a_task,
        )
    }

    fn longer_limit(
        &self,
        longest_milliseconds: u64,
        limit_milliseconds: u64,
        has_the_limit: fn(CheckStage) -> bool,
    ) -> Option<LongerLimit> {
        let stopped_command = self
            .timing
            .commands
            .iter()
            .find(|measured| has_the_limit(measured.stage) && measured.timed_out);
        (longest_milliseconds > limit_milliseconds / 2).then(|| LongerLimit {
            minutes: longest_milliseconds
                .saturating_mul(2)
                .div_ceil(MILLISECONDS_IN_A_MINUTE),
            doubt: stopped_command.map(|measured| {
                format!(
                    "`{}` was stopped at its time limit and may need even more",
                    measured.command
                )
            }),
        })
    }

    fn doubt_about_one_of(&self, commands: &[String], stages: &[CheckStage]) -> Option<String> {
        commands
            .iter()
            .find_map(|command| self.doubt_about(command, stages))
    }

    fn doubt_about(&self, command: &str, stages: &[CheckStage]) -> Option<String> {
        let last_runs = self.last_runs_of(command, stages);
        if last_runs.is_empty() {
            return Some(format!("the check did not run `{command}`"));
        }
        let red_runs: Vec<&MeasuredCommand> = last_runs
            .into_iter()
            .filter(|measured| !measured.is_green())
            .collect();
        let first_red_run = red_runs.first()?;
        let outcome = if first_red_run.timed_out {
            "was stopped at its time limit"
        } else {
            "failed"
        };
        let copies = match (red_runs.len(), first_red_run.copy) {
            (1, CheckedCopy::First) => "the first copy",
            (1, CheckedCopy::Second) => "the second copy",
            _ => "both copies",
        };
        Some(format!("`{command}` {outcome} in {copies}"))
    }

    fn milliseconds_of_the_longest_quick_check(&self, command: &str) -> u64 {
        self.last_runs_of(command, &STAGES_OF_THE_QUICK_CHECK)
            .iter()
            .map(|measured| measured.duration_milliseconds)
            .max()
            .unwrap_or(0)
    }

    fn last_runs_of(&self, command: &str, stages: &[CheckStage]) -> Vec<&MeasuredCommand> {
        [CheckedCopy::First, CheckedCopy::Second]
            .into_iter()
            .filter_map(|copy| {
                self.timing.commands.iter().rfind(|measured| {
                    measured.copy == copy
                        && measured.command == command
                        && stages.contains(&measured.stage)
                })
            })
            .collect()
    }
}
