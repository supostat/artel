use std::collections::BTreeMap;

use super::role_declaration::RoleDeclaration;
use super::{AgentDescription, Role, SettingsError, TableReader};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roles {
    roles: BTreeMap<String, Role>,
}

impl Roles {
    pub(super) fn with_declared(
        mut self,
        roles_section: Option<TableReader<'_>>,
        agents: &BTreeMap<String, AgentDescription>,
    ) -> Result<Self, SettingsError> {
        let Some(roles_section) = roles_section else {
            return Ok(self);
        };
        let declarations = roles_section
            .take_every()
            .into_iter()
            .map(|(name, declared_role)| RoleDeclaration::read(name, declared_role))
            .collect::<Result<Vec<_>, _>>()?;
        for declaration in &declarations {
            self.roles
                .insert(declaration.name().to_owned(), declaration.role_of(agents)?);
        }
        for declaration in &declarations {
            declaration.refuse_unknown_role(&self)?;
        }
        Ok(self)
    }

    pub fn role(&self, name: &str) -> Option<&Role> {
        self.roles.get(name)
    }
}
