use artel_core::settings::{AcpAgent, AgentDescription, Roles};
use jiff::Timestamp;

use super::{AgentRejection, Casting, Engagement, LaunchFailure, RouterError};

const MODEL_AGENTS_RUN_NO_STEP: &str = "an agent of kind `model` does not run a step";

pub struct AgentRouter<'settings> {
    roles: &'settings Roles,
}

impl<'settings> AgentRouter<'settings> {
    pub fn new(roles: &'settings Roles) -> Self {
        Self { roles }
    }

    pub fn candidates(
        &self,
        role: &str,
        casting: &Casting,
    ) -> Result<Vec<&'settings AgentDescription>, RouterError> {
        let Some(declared_role) = self.roles.role(role) else {
            return Err(RouterError::UnknownRole {
                role: role.to_owned(),
            });
        };
        let agent_of_the_other_role = declared_role
            .not_same_as()
            .and_then(|other_role| casting.agents_of_roles.get(other_role))
            .map(String::as_str);
        Ok(declared_role
            .candidates()
            .iter()
            .filter(|candidate| Some(candidate.name()) != agent_of_the_other_role)
            .filter(|candidate| {
                casting
                    .agent_of_the_step
                    .as_deref()
                    .is_none_or(|agent_of_the_step| candidate.name() == agent_of_the_step)
            })
            .collect())
    }

    pub async fn engage<Engaged>(
        &self,
        role: &str,
        casting: &Casting,
        mut launch: impl AsyncFnMut(&AcpAgent) -> Result<Engaged, LaunchFailure>,
    ) -> Result<Engagement<Engaged>, RouterError> {
        let mut rejections = Vec::new();
        for candidate in self.candidates(role, casting)? {
            let LaunchFailure { reason, printed } = match candidate {
                AgentDescription::Acp(agent) => match launch(agent).await {
                    Ok(engaged) => {
                        return Ok(Engagement {
                            agent: agent.clone(),
                            engaged,
                            rejections,
                        });
                    }
                    Err(failure) => failure,
                },
                AgentDescription::Model(_) => LaunchFailure {
                    reason: MODEL_AGENTS_RUN_NO_STEP.to_owned(),
                    printed: String::new(),
                },
            };
            rejections.push(AgentRejection {
                agent: candidate.name().to_owned(),
                reason,
                printed,
                rejected_at: Timestamp::now(),
            });
        }
        Err(RouterError::NoAgentEngaged {
            role: role.to_owned(),
            rejections,
        })
    }
}
