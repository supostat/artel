use artel_core::readiness::GateRun;
use artel_proto::{CheckStage, CheckedCopy, CopyProblem, ReasonNotChecked};

use crate::copies_under_check::CopiesUnderCheck;
use crate::run_results::RunResults;

pub struct ReadinessRuns<'check> {
    pub copies: CopiesUnderCheck<'check>,
    pub commit: &'check str,
    pub setup: &'check [String],
    pub gate: &'check [String],
    pub quick_check: &'check [String],
    pub test_count: &'check [String],
    pub output_tail_lines: u32,
}

enum Preparation {
    Ready,
    BrokenBy(String),
}

impl ReadinessRuns<'_> {
    pub fn run(&self) -> RunResults {
        let mut results = RunResults {
            has_a_gate: !self.gate.is_empty(),
            ..RunResults::default()
        };
        results.obstacle = self.run_in_both_copies(&mut results).err();
        results
    }

    fn run_in_both_copies(&self, results: &mut RunResults) -> Result<(), ReasonNotChecked> {
        let first_preparation = self.prepare(CheckedCopy::First, CheckStage::Setup, results)?;
        if let Preparation::BrokenBy(command) = first_preparation {
            results.copy_problems.push(CopyProblem::SetupFailed {
                copy: CheckedCopy::First,
                command,
            });
            return Err(ReasonNotChecked::SetupFailed);
        }
        results.gate_of_the_first_copy = self.run_the_gate(CheckedCopy::First, results);
        for (stage, commands) in [
            (CheckStage::QuickCheck, self.quick_check),
            (CheckStage::TestCount, self.test_count),
        ] {
            let runs = self.copies.run(CheckedCopy::First, stage, commands);
            results
                .commands
                .extend(runs.into_iter().map(|run| run.command));
        }
        let second_preparation = self.prepare(CheckedCopy::Second, CheckStage::Setup, results);
        self.take_down(CheckedCopy::First, results);
        if let Preparation::BrokenBy(command) = second_preparation? {
            self.prepare_the_second_copy_alone(results)?;
            results.setup_that_passes_only_alone = Some(command);
        }
        results.gate_of_the_second_copy = self.run_the_gate(CheckedCopy::Second, results);
        self.take_down(CheckedCopy::Second, results);
        Ok(())
    }

    fn prepare_the_second_copy_alone(
        &self,
        results: &mut RunResults,
    ) -> Result<(), ReasonNotChecked> {
        match self.prepare(CheckedCopy::Second, CheckStage::SetupAlone, results)? {
            Preparation::Ready => Ok(()),
            Preparation::BrokenBy(command) => {
                results
                    .copy_problems
                    .push(CopyProblem::SetupNotRepeatable { command });
                Err(ReasonNotChecked::SetupFailed)
            }
        }
    }

    fn prepare(
        &self,
        copy: CheckedCopy,
        stage: CheckStage,
        results: &mut RunResults,
    ) -> Result<Preparation, ReasonNotChecked> {
        if self.copies.stop.runs_are_stopped() {
            return Err(ReasonNotChecked::NoWorkingCopies);
        }
        if let Err(problems) = self.copies.create(copy, self.commit) {
            results.copy_problems.extend(problems);
            return Err(ReasonNotChecked::NoWorkingCopies);
        }
        let mut preparation = Preparation::Ready;
        for run in self.copies.run(copy, stage, self.setup) {
            if !run.command.is_green() {
                preparation = Preparation::BrokenBy(run.command.command.clone());
            }
            results.commands.push(run.command);
        }
        if matches!(preparation, Preparation::BrokenBy(_)) {
            self.take_down(copy, results);
        }
        Ok(preparation)
    }

    fn run_the_gate(&self, copy: CheckedCopy, results: &mut RunResults) -> Vec<GateRun> {
        let mut gate_runs = Vec::new();
        for run in self.copies.run(copy, CheckStage::Gate, self.gate) {
            gate_runs.push(GateRun::new(
                &run.command,
                &run.printed,
                run.hint.as_deref(),
                self.output_tail_lines,
            ));
            results.commands.push(run.command);
        }
        gate_runs
    }

    fn take_down(&self, copy: CheckedCopy, results: &mut RunResults) {
        let taken_down = self.copies.take_down(copy);
        results.commands.extend(taken_down.commands);
        results.copy_problems.extend(taken_down.problems);
    }
}
