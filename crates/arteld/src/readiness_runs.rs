use artel_proto::{CheckStage, CheckedCopy, CopyProblem, ReasonNotChecked};

use crate::copies_under_check::CopiesUnderCheck;
use crate::run_results::RunResults;

pub struct ReadinessRuns<'check> {
    pub copies: CopiesUnderCheck<'check>,
    pub commit: &'check str,
    pub setup: &'check [String],
    pub gate: &'check [String],
    pub test_count: &'check [String],
}

impl ReadinessRuns<'_> {
    pub fn run(&self) -> RunResults {
        let mut results = RunResults {
            has_a_gate: !self.gate.is_empty(),
            obstacle: None,
            commands: Vec::new(),
            copy_problems: Vec::new(),
        };
        results.obstacle = self.run_in_both_copies(&mut results).err();
        results
    }

    fn run_in_both_copies(&self, results: &mut RunResults) -> Result<(), ReasonNotChecked> {
        self.prepare(CheckedCopy::First, results)?;
        self.run_stage(CheckedCopy::First, CheckStage::Gate, self.gate, results);
        self.run_stage(
            CheckedCopy::First,
            CheckStage::TestCount,
            self.test_count,
            results,
        );
        let second_copy = self.prepare(CheckedCopy::Second, results);
        self.take_down(CheckedCopy::First, results);
        second_copy?;
        self.run_stage(CheckedCopy::Second, CheckStage::Gate, self.gate, results);
        self.take_down(CheckedCopy::Second, results);
        Ok(())
    }

    fn prepare(&self, copy: CheckedCopy, results: &mut RunResults) -> Result<(), ReasonNotChecked> {
        if self.copies.stop.runs_are_stopped() {
            return Err(ReasonNotChecked::NoWorkingCopies);
        }
        if let Err(problems) = self.copies.create(copy, self.commit) {
            results.copy_problems.extend(problems);
            return Err(ReasonNotChecked::NoWorkingCopies);
        }
        let setup = self.copies.run(copy, CheckStage::Setup, self.setup);
        let failed_command = setup
            .iter()
            .find(|command| !command.is_green())
            .map(|failed| failed.command.clone());
        results.commands.extend(setup);
        let Some(command) = failed_command else {
            return Ok(());
        };
        results
            .copy_problems
            .push(CopyProblem::SetupFailed { copy, command });
        self.take_down(copy, results);
        Err(ReasonNotChecked::SetupFailed)
    }

    fn run_stage(
        &self,
        copy: CheckedCopy,
        stage: CheckStage,
        commands: &[String],
        results: &mut RunResults,
    ) {
        results
            .commands
            .extend(self.copies.run(copy, stage, commands));
    }

    fn take_down(&self, copy: CheckedCopy, results: &mut RunResults) {
        let taken_down = self.copies.take_down(copy);
        results.commands.extend(taken_down.commands);
        results.copy_problems.extend(taken_down.problems);
    }
}
