use super::{AcpAgent, ModelAgent, SettingsError, TableReader};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentDescription {
    Acp(AcpAgent),
    Model(ModelAgent),
}

impl AgentDescription {
    pub(super) fn read(name: String, mut section: TableReader<'_>) -> Result<Self, SettingsError> {
        let kind = section.take_required("kind")?.into_text()?;
        if kind == AcpAgent::KIND {
            refuse_fields_of_another_kind(&section, &ModelAgent::FIELDS, AcpAgent::KIND)?;
            AcpAgent::read(name, section).map(Self::Acp)
        } else if kind == ModelAgent::KIND {
            refuse_fields_of_another_kind(&section, &AcpAgent::FIELDS, ModelAgent::KIND)?;
            ModelAgent::read(name, section).map(Self::Model)
        } else {
            Err(section.invalid("kind", "\"acp\" or \"model\""))
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Acp(acp_agent) => acp_agent.name(),
            Self::Model(model_agent) => model_agent.name(),
        }
    }
}

fn refuse_fields_of_another_kind(
    section: &TableReader<'_>,
    fields_of_another_kind: &[&str],
    kind: &'static str,
) -> Result<(), SettingsError> {
    match fields_of_another_kind
        .iter()
        .find(|field| section.declares(field))
    {
        None => Ok(()),
        Some(field) => Err(SettingsError::FieldOfAnotherAgentKind {
            location: section.location_of(field),
            kind,
        }),
    }
}
