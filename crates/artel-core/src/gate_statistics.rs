mod agent_in_role;
mod gate_tally;
mod step_visit_tally;

use std::collections::BTreeMap;

use artel_proto::{AttentionReason, Event, EventKind};

pub use agent_in_role::AgentInRole;
pub use gate_tally::GateTally;
use step_visit_tally::StepVisitTally;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GateStatistics {
    tallies: BTreeMap<AgentInRole, GateTally>,
    current_visit_by_task: BTreeMap<u64, StepVisitTally>,
}

impl GateStatistics {
    pub fn fold<'events>(events: impl IntoIterator<Item = &'events Event>) -> Self {
        let mut statistics = Self::default();
        for event in events {
            statistics.apply(event);
        }
        statistics
    }

    pub fn apply(&mut self, event: &Event) {
        let occurrence = &event.occurrence;
        let (Some(task), Some(_step)) = (occurrence.task, &occurrence.step) else {
            return;
        };
        match &occurrence.kind {
            EventKind::StepEntered => {
                self.current_visit_by_task
                    .insert(task, StepVisitTally::default());
            }
            EventKind::TurnStarted => {
                let (Some(agent), Some(role)) = (&occurrence.agent, &occurrence.role) else {
                    return;
                };
                let agent_in_role = AgentInRole {
                    agent: agent.clone(),
                    role: role.clone(),
                };
                self.tallies.entry(agent_in_role.clone()).or_default().turns += 1;
                self.current_visit_by_task
                    .entry(task)
                    .or_default()
                    .worked_by
                    .get_or_insert(agent_in_role);
            }
            EventKind::GateFinished { passed } => {
                let visit = self.current_visit_by_task.entry(task).or_default();
                let Some(agent_in_role) = visit.worked_by.clone() else {
                    return;
                };
                let is_first_gate_run_of_the_visit = visit.finished_gate_runs == 0;
                visit.finished_gate_runs += 1;
                let tally = self.tallies.entry(agent_in_role).or_default();
                tally.attempts += 1;
                if is_first_gate_run_of_the_visit {
                    tally.visits += 1;
                    if *passed {
                        tally.passed_first_attempt += 1;
                    }
                }
            }
            EventKind::AttentionRaised {
                reason: AttentionReason::AttemptCeiling,
            } => {
                let Some(agent_in_role) = self
                    .current_visit_by_task
                    .get(&task)
                    .and_then(|visit| visit.worked_by.clone())
                else {
                    return;
                };
                self.tallies.entry(agent_in_role).or_default().ceiling_stops += 1;
            }
            _ => {}
        }
    }

    pub fn tally(&self, agent: &str, role: &str) -> GateTally {
        self.tallies
            .get(&AgentInRole {
                agent: agent.to_owned(),
                role: role.to_owned(),
            })
            .copied()
            .unwrap_or_default()
    }

    pub fn tallies(&self) -> impl Iterator<Item = (&AgentInRole, &GateTally)> {
        self.tallies.iter()
    }
}
