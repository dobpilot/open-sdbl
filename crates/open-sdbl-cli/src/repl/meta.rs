//! The meta commands of the console — everything typed with a leading
//! backslash.

use std::io::Write;

use open_sdbl::metadata::{MetadataSnapshot, ObjectId};
use open_sdbl::query::TempTablesManager;
use open_sdbl::query::{AccessDecision, RestrictionRequest, RestrictionTarget};
use open_sdbl_db::DatabaseSession;
use open_sdbl_db::relation_stats::{RelationKey, RelationResolver};
use open_sdbl_db::user_decisions;

use crate::error::CliError;
use crate::output::print_resolution_report;
use crate::params::ParameterStore;
use crate::progress::{MetadataProgress, observe};

use super::*;

pub(super) enum MetaOutcome {
    Continue,
    Refreshed,
    Quit,
}

pub(super) async fn execute_meta_command(
    session: &mut DatabaseSession,
    snapshot: &mut MetadataSnapshot,
    temporary: &TempTablesManager,
    policy: TableAccess<'_>,
    command: &str,
    output: &mut impl Write,
) -> Result<MetaOutcome, CliError> {
    match command {
        "\\q" => Ok(MetaOutcome::Quit),
        "\\help" | "\\?" => {
            output
                .write_all(CONSOLE_HELP.as_bytes())
                .map_err(CliError::standard_output)?;
            Ok(MetaOutcome::Continue)
        }
        "\\dt" => {
            print_tables(output, snapshot, None).map_err(CliError::standard_output)?;
            Ok(MetaOutcome::Continue)
        }
        "\\dt+" => {
            let bindings = policy.bindings(snapshot, session.dialect());
            let targets = bindings.values().cloned().collect();
            let report = session.relation_statistics(&targets).await?;
            if !report.issues().is_empty() {
                eprintln!("warning: some table measurements are unavailable");
            }
            let facts = bindings
                .into_iter()
                .filter_map(|(id, key)| Some((id, *report.get(&key)?)))
                .collect();
            print_tables(output, snapshot, Some(&facts)).map_err(CliError::standard_output)?;
            Ok(MetaOutcome::Continue)
        }
        "\\di" => {
            print_indexes(output, snapshot).map_err(CliError::standard_output)?;
            Ok(MetaOutcome::Continue)
        }
        "\\tables" => {
            print_temporary_tables(output, temporary).map_err(CliError::standard_output)?;
            Ok(MetaOutcome::Continue)
        }
        "\\refresh" => {
            let mut progress = MetadataProgress::new();
            let result = observe(session.metadata(&mut progress)).await;
            progress.outcome(&result);
            let (refreshed, report) = result?;
            print_resolution_report(&report);
            *snapshot = refreshed;
            writeln!(output, "Metadata refreshed.").map_err(CliError::standard_output)?;
            Ok(MetaOutcome::Refreshed)
        }
        _ if command == "\\d" => Err(CliError::Data(
            "usage: \\d <qualified-or-unique-metadata-name>".to_owned(),
        )),
        _ if command.starts_with("\\d ") || command.starts_with("\\d\t") => {
            let name = command[2..].trim();
            print_description(output, snapshot, name)?;
            Ok(MetaOutcome::Continue)
        }
        _ => Err(CliError::Data(format!(
            "unknown console command {command:?}; type \\help"
        ))),
    }
}

/// Query and session parameter names offered after `&`, without
/// duplicates.
pub(super) fn parameter_names(
    parameters: &ParameterStore,
    session: &ParameterStore,
) -> Vec<String> {
    let mut names = parameters.names();
    for name in session.names() {
        if !names
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&name))
        {
            names.push(name);
        }
    }
    names
}

pub(super) struct TableAccess<'a> {
    pub access: &'a AccessStore,
    pub restrictions: &'a RestrictionStore,
    pub parameters: &'a ParameterStore,
}
impl TableAccess<'_> {
    pub(super) fn bindings(
        &self,
        snapshot: &MetadataSnapshot,
        dialect: DatabaseDialect,
    ) -> HashMap<usize, RelationKey> {
        let resolver = RelationResolver::new(snapshot, dialect);
        let parameters = self.parameters.session_parameters_for_snapshot(snapshot);
        snapshot
            .objects()
            .iter()
            // A service table can reuse the owner's GUID. Bind only the verified row.
            .enumerate()
            .filter_map(|(index, o)| {
                o.kind?;
                let id = ObjectId::from(&o.guid);
                if snapshot.object_by_id(id)?.physical_table != o.physical_table {
                    return None;
                }
                let key = resolver.resolve(id, None)?;
                let request = RestrictionRequest {
                    targets: vec![RestrictionTarget {
                        object: id,
                        table_part: None,
                    }],
                };
                if !self.restrictions.for_request(&request).is_empty() {
                    return None;
                }
                if self.access.current_user().is_some()
                    && !matches!(
                        user_decisions(self.access, snapshot, &request, &[], &parameters)
                            .ok()?
                            .as_slice(),
                        [AccessDecision::Unrestricted(_)]
                    )
                {
                    return None;
                }
                Some((index, key))
            })
            .collect()
    }
}
