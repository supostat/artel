use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use toml::{Table, Value};

use super::declared_field::DeclaredField;
use super::{CopyTerm, FieldLocation, FieldPlace, LaterStageField, SettingsError};

pub(crate) struct TableReader<'file> {
    file: &'file Path,
    name: String,
    place: Option<FieldPlace>,
    unread_fields: Table,
}

impl<'file> TableReader<'file> {
    pub(super) fn new(
        file: &'file Path,
        name: String,
        place: Option<FieldPlace>,
        unread_fields: Table,
    ) -> Self {
        Self {
            file,
            name,
            place,
            unread_fields,
        }
    }

    pub(crate) fn of_file(
        file: &'file Path,
        place: Option<FieldPlace>,
    ) -> Result<Self, SettingsError> {
        let text = fs::read_to_string(file).map_err(SettingsError::io(file))?;
        Self::of_text(file, &text, place)
    }

    pub(crate) fn of_optional_file(
        file: &'file Path,
        place: Option<FieldPlace>,
    ) -> Result<Self, SettingsError> {
        match fs::read_to_string(file) {
            Ok(text) => Self::of_text(file, &text, place),
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                Ok(Self::new(file, String::new(), place, Table::new()))
            }
            Err(source) => Err(SettingsError::io(file)(source)),
        }
    }

    pub(crate) fn of_text(
        file: &'file Path,
        text: &str,
        place: Option<FieldPlace>,
    ) -> Result<Self, SettingsError> {
        let fields = text
            .parse::<Table>()
            .map_err(|source| SettingsError::Syntax {
                file: file.to_owned(),
                source: Box::new(source),
            })?;
        Ok(Self::new(file, String::new(), place, fields))
    }

    pub(crate) fn location_of(&self, field: &str) -> FieldLocation {
        FieldLocation::new(self.file, self.qualified(field))
    }

    pub(crate) fn invalid(&self, field: &str, expected: &'static str) -> SettingsError {
        SettingsError::InvalidValue {
            location: self.location_of(field),
            expected,
        }
    }

    pub(crate) fn declares(&self, field: &str) -> bool {
        self.unread_fields.contains_key(field)
    }

    pub(crate) fn take(&mut self, field: &str) -> Option<DeclaredField<'file>> {
        let value = self.unread_fields.remove(field)?;
        Some(DeclaredField::new(self.file, self.qualified(field), value))
    }

    pub(crate) fn take_required(
        &mut self,
        field: &str,
    ) -> Result<DeclaredField<'file>, SettingsError> {
        self.take(field).ok_or_else(|| SettingsError::MissingField {
            location: self.location_of(field),
        })
    }

    pub(crate) fn take_text(&mut self, field: &str) -> Result<Option<String>, SettingsError> {
        self.take(field).map(DeclaredField::into_text).transpose()
    }

    pub(crate) fn take_texts(&mut self, field: &str) -> Result<Option<Vec<String>>, SettingsError> {
        self.take(field).map(DeclaredField::into_texts).transpose()
    }

    pub(crate) fn take_count(&mut self, field: &str) -> Result<Option<u32>, SettingsError> {
        self.take(field).map(DeclaredField::into_count).transpose()
    }

    pub(crate) fn take_milliseconds(&mut self, field: &str) -> Result<Option<u64>, SettingsError> {
        self.take(field)
            .map(DeclaredField::into_milliseconds)
            .transpose()
    }

    pub(crate) fn take_time_limit(
        &mut self,
        field: &str,
    ) -> Result<Option<Duration>, SettingsError> {
        Ok(self.take_milliseconds(field)?.map(Duration::from_millis))
    }

    pub(crate) fn take_copy_term(
        &mut self,
        field: &str,
    ) -> Result<Option<CopyTerm>, SettingsError> {
        self.take(field)
            .map(DeclaredField::into_copy_term)
            .transpose()
    }

    pub(crate) fn take_absolute_path(
        &mut self,
        field: &str,
    ) -> Result<Option<PathBuf>, SettingsError> {
        self.take(field)
            .map(DeclaredField::into_absolute_path)
            .transpose()
    }

    pub(crate) fn take_section(
        &mut self,
        field: &str,
        place: Option<FieldPlace>,
    ) -> Result<Option<TableReader<'file>>, SettingsError> {
        self.take(field)
            .map(|declared_field| declared_field.into_section(place))
            .transpose()
    }

    pub(crate) fn take_named_sections(
        &mut self,
        field: &str,
        place: Option<FieldPlace>,
    ) -> Result<Vec<(String, TableReader<'file>)>, SettingsError> {
        let Some(named_sections) = self.take_section(field, None)? else {
            return Ok(Vec::new());
        };
        named_sections
            .take_every()
            .into_iter()
            .map(|(name, declared_field)| Ok((name, declared_field.into_section(place)?)))
            .collect()
    }

    pub(crate) fn take_every(self) -> Vec<(String, DeclaredField<'file>)> {
        self.unread_fields
            .into_iter()
            .map(|(field, value)| {
                let qualified_name = qualified(&self.name, &field);
                (field, DeclaredField::new(self.file, qualified_name, value))
            })
            .collect()
    }

    pub(crate) fn later_stage_refusal(&self, field: &str, value: &Value) -> Option<SettingsError> {
        let later_stage_field = LaterStageField::declared_as(self.place?, field, value)?;
        Some(SettingsError::of_later_stage(
            self.location_of(field),
            later_stage_field,
        ))
    }

    pub(crate) fn into_fields_of_this_stage(self) -> Result<Table, SettingsError> {
        let later_stage_refusal = self
            .unread_fields
            .iter()
            .find_map(|(field, value)| self.later_stage_refusal(field, value));
        match later_stage_refusal {
            Some(refusal) => Err(refusal),
            None => Ok(self.unread_fields),
        }
    }

    pub(crate) fn finish(self) -> Result<(), SettingsError> {
        match self.unread_fields.iter().next() {
            None => Ok(()),
            Some((field, value)) => {
                Err(self.later_stage_refusal(field, value).unwrap_or_else(|| {
                    SettingsError::UnknownField {
                        location: self.location_of(field),
                    }
                }))
            }
        }
    }

    fn qualified(&self, field: &str) -> String {
        qualified(&self.name, field)
    }
}

fn qualified(section: &str, field: &str) -> String {
    if section.is_empty() {
        field.to_owned()
    } else {
        format!("{section}.{field}")
    }
}
