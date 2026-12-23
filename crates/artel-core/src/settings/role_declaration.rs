use std::collections::BTreeMap;

use super::declared_field::DeclaredField;
use super::{AgentDescription, FieldLocation, Role, Roles, SettingsError};

pub(super) struct RoleDeclaration {
    name: String,
    candidates: Vec<String>,
    candidates_location: FieldLocation,
    not_same_as: Option<String>,
    not_same_as_location: FieldLocation,
}

impl RoleDeclaration {
    pub(super) fn read(
        name: String,
        declared_role: DeclaredField<'_>,
    ) -> Result<Self, SettingsError> {
        if !declared_role.is_table() {
            let location = declared_role.location();
            return Ok(Self {
                name,
                candidates: declared_role.into_texts()?,
                candidates_location: location.clone(),
                not_same_as: None,
                not_same_as_location: location,
            });
        }
        let mut section = declared_role.into_section(None)?;
        let declared_candidates = section.take_required("candidates")?;
        let candidates_location = declared_candidates.location();
        let candidates = declared_candidates.into_texts()?;
        let not_same_as_location = section.location_of("not_same_as");
        let not_same_as = section.take_text("not_same_as")?;
        section.finish()?;
        Ok(Self {
            name,
            candidates,
            candidates_location,
            not_same_as,
            not_same_as_location,
        })
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn role_of(
        &self,
        agents: &BTreeMap<String, AgentDescription>,
    ) -> Result<Role, SettingsError> {
        if self.candidates.is_empty() {
            return Err(SettingsError::RoleWithoutCandidates {
                location: self.candidates_location.clone(),
            });
        }
        let candidates = self
            .candidates
            .iter()
            .map(|candidate| {
                agents
                    .get(candidate)
                    .cloned()
                    .ok_or_else(|| SettingsError::UnknownAgent {
                        location: self.candidates_location.clone(),
                        agent: candidate.clone(),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Role::new(
            self.name.clone(),
            candidates,
            self.not_same_as.clone(),
        ))
    }

    pub(super) fn refuse_unknown_role(&self, roles: &Roles) -> Result<(), SettingsError> {
        match &self.not_same_as {
            Some(role) if roles.role(role).is_none() => Err(SettingsError::UnknownRole {
                location: self.not_same_as_location.clone(),
                role: role.clone(),
            }),
            _ => Ok(()),
        }
    }
}
