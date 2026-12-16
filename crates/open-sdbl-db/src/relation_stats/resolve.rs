use super::RelationKey;
use crate::DatabaseDialect;
use open_sdbl::metadata::{MetadataSnapshot, ObjectId};
use std::collections::{HashMap, HashSet};

/// Resolves only single, unseparated physical bindings in one snapshot.
/// Callers still need to enforce the user's owner and section permissions.
pub struct RelationResolver<'a> {
    snapshot: &'a MetadataSnapshot,
    schema: &'static str,
    sections: HashMap<(ObjectId, String), Option<u32>>,
    ambiguous: HashSet<String>,
}

impl DatabaseDialect {
    pub(super) fn relation_schema(self) -> &'static str {
        match self {
            Self::Postgres => "public",
            Self::MsSql { .. } => "dbo",
        }
    }
}

impl<'a> RelationResolver<'a> {
    /// Index exact VT mappings once for an inventory of 1C objects.
    pub fn new(snapshot: &'a MetadataSnapshot, dialect: DatabaseDialect) -> Self {
        let mut vt = HashMap::new();
        for entry in snapshot
            .db_names()
            .entries()
            .iter()
            .filter(|e| e.alias == "VT")
        {
            let number = vt.entry(&entry.guid).or_insert(Some(entry.number));
            if *number != Some(entry.number) {
                *number = None;
            }
        }
        let mut sections = HashMap::new();
        let mut seen = HashSet::new();
        let mut ambiguous = HashSet::new();
        for d in snapshot.descriptors() {
            if let Some(&number) = vt.get(&d.object_guid) {
                let owner = ObjectId::from(&d.resource_guid);
                sections
                    .entry((owner, d.name.to_lowercase()))
                    .and_modify(|n| *n = None)
                    .or_insert(number);
                if let Some(number) = number
                    && !seen.insert((owner, number))
                    && let Some(base) = snapshot
                        .object_by_id(owner)
                        .and_then(|o| o.physical_table.as_ref())
                {
                    ambiguous.insert(format!("{}_vt{number}", base.to_ascii_lowercase()));
                }
            }
        }
        let mut names = HashSet::new();
        for table in snapshot.live_tables() {
            let name = table.name.to_ascii_lowercase();
            if !names.insert(name.clone()) {
                ambiguous.insert(name);
            }
        }
        Self {
            snapshot,
            schema: dialect.relation_schema(),
            sections,
            ambiguous,
        }
    }

    /// Resolve an owner or named section. Multiple live branches, missing
    /// ownership and any physical separator preclude a global measurement.
    pub fn resolve(&self, owner: ObjectId, section: Option<&str>) -> Option<RelationKey> {
        let s = self.snapshot;
        let object = s.object_by_id(owner)?;
        let base = object.physical_table.as_deref()?;
        if s.object_id_by_physical_table(base).ok()? != owner {
            return None;
        }
        let name = match section {
            None => base.to_ascii_lowercase(),
            Some(part) => {
                // A separated or ambiguous owner also rules out its sections.
                self.resolve(owner, None)?;
                let n = self
                    .sections
                    .get(&(owner, part.to_lowercase()))
                    .copied()
                    .flatten()?;
                format!("{}_vt{n}", base.to_ascii_lowercase())
            }
        };
        let mut branches = s
            .live_table(&name)
            .into_iter()
            .chain(s.extension_live_tables(&name));
        let table = branches.next()?;
        let physical = table.name.to_ascii_lowercase();
        if branches.next().is_some()
            || self.ambiguous.contains(&name)
            || self.ambiguous.contains(&physical)
            || (section.is_some()
                && s.schema_table(&name).is_none()
                && s.schema_table(&physical).is_none())
            || s.separators().any(|f| {
                table
                    .columns
                    .iter()
                    .any(|c| c.name.eq_ignore_ascii_case(&f.physical_name))
            })
        {
            return None;
        }
        Some(RelationKey {
            schema: self.schema,
            table: physical,
        })
    }
}
