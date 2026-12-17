//! Analysis uses the same filtered catalog as PostgreSQL clients.
use super::*;
use inspection::Action;
use open_sdbl::query::{ColumnKind, find_metadata_object, queryable_fields};
use open_sdbl_db::relation_stats::{ByteSize, DatabaseSize};
use open_sdbl_pgwire_client::request::*;
use serde_json::{Value, json};

pub(super) struct Failure(pub(super) Value);
impl Failure {
    pub(super) fn new(code: &str) -> Self {
        Self(json!({"error":code}))
    }
}
pub(super) type Answer = Result<Value, Failure>;
fn decode<T: serde::de::DeserializeOwned>(data: &str) -> Result<T, Failure> {
    serde_json::from_str(data).map_err(|_| Failure::new("invalid_input"))
}
impl<E: Engine, S: AsyncRead + AsyncWrite + Unpin + Send + 'static> Client<E, S> {
    pub(super) async fn analysis_service(
        &mut self,
        state: &GatewayState,
        action: Action,
        args: &[Arc<String>],
    ) -> Result<Value, ErrorFields> {
        let result: Answer = async {
            match action {
                Action::Overview => {
                    let enabled = self.shared.allow_compare;
                    let size = if self
                        .access
                        .current_user()
                        .is_some_and(|user| user.administrative)
                    {
                        self.session()
                            .await
                            .map_err(|_| Failure::new("database_unavailable"))?;
                        self.db.as_mut().expect("open session").current_size().await
                    } else {
                        None
                    };
                    Ok(overview(self.catalog(), state.dialect(), enabled, size))
                }
                Action::List => list(self.catalog(), decode(&args[0])?),
                Action::EnumValues => enum_values(self.catalog(), state, decode(&args[0])?),
                Action::Describe => {
                    describe(self.catalog(), state.snapshot(), decode(&args[0])?, true)
                }
                Action::Fields | Action::Indexes | Action::Dependencies => {
                    let key = match action {
                        Action::Fields => "attributes",
                        Action::Indexes => "indexes",
                        _ => "dependencies",
                    };
                    let mut data = describe(
                        self.catalog(),
                        state.snapshot(),
                        Describe {
                            compact: false,
                            name: args[0].to_string(),
                            offset: 0,
                            limit: None,
                        },
                        false,
                    )?;
                    Ok(data[key].take())
                }
                Action::Statistics => self.statistics(state.dialect(), decode(&args[0])?).await,
                Action::Explain => self.explain_analysis(decode(&args[0])?).await,
                Action::Compare => {
                    self.validate_analysis(&args[0], &args[1], decode(&args[2])?)
                        .await
                }
            }
        }
        .await;
        Ok(result.unwrap_or_else(|e| e.0))
    }
}
fn name(c: &catalog::Candidate) -> String {
    format!("{}.{}", c.schema, c.name)
}
pub(super) fn names(cat: &Catalog) -> BTreeSet<String> {
    cat.candidates.iter().map(name).collect()
}
fn overview(
    cat: &Catalog,
    dialect: DatabaseDialect,
    enabled: bool,
    size: Option<DatabaseSize>,
) -> Value {
    let mut value = match dialect {
        DatabaseDialect::Postgres => json!({"provider":"postgres","basis":"pg_database_size"}),
        DatabaseDialect::MsSql { .. } => {
            json!({"provider":"mssql","basis":"allocated_rows_and_log_files","data_bytes":null,"log_bytes":null})
        }
    };
    if let Some(DatabaseSize::MsSql { data, log }) = size {
        value["data_bytes"] = json!(data.bytes());
        value["log_bytes"] = json!(log.bytes());
    }
    value["total_bytes"] = json!(size.and_then(DatabaseSize::total).map(ByteSize::bytes));
    value["compare_enabled"] = json!(enabled);
    value["metadata_objects"] = json!(
        cat.candidates
            .iter()
            .filter(|c| !c.name.contains('.'))
            .count()
    );
    value
}
fn limit(size: Option<usize>) -> Result<usize, Failure> {
    match size.unwrap_or(50) {
        n @ 1..=100 => Ok(n),
        _ => Err(Failure::new("invalid_limit")),
    }
}

fn list(cat: &Catalog, args: Search) -> Answer {
    let size = limit(args.limit)?;
    let pattern = args.search.to_lowercase();
    let objects = cat
        .candidates
        .iter()
        .filter(|c| !c.name.contains('.'))
        .map(name)
        .filter(|n| n.to_lowercase().contains(&pattern))
        .collect::<Vec<_>>();
    Ok(
        json!({"total":objects.len(),"offset":args.offset,"objects":objects.iter().skip(args.offset).take(size).collect::<Vec<_>>()}),
    )
}
fn enum_values(cat: &Catalog, state: &GatewayState, args: EnumValues) -> Answer {
    let size = limit(args.limit)?;
    let key = args.name.to_lowercase();
    let source = cat
        .candidates
        .iter()
        .find(|c| name(c).to_lowercase() == key)
        .ok_or_else(|| Failure::new("unknown_object"))?;
    let snapshot = state.snapshot();
    let object = find_metadata_object(snapshot, &name(source))
        .map_err(|_| Failure::new("unknown_object"))?;
    if object.kind != Some(open_sdbl::metadata::MetadataKind::Enumeration) {
        return Err(Failure::new("not_enumeration"));
    }
    let header = state
        .inspection()
        .and_then(|index| index.enum_members.get(&object.guid));
    let members = if let Some(items) = header {
        items.iter().map(String::as_str).collect::<Vec<_>>()
    } else {
        let owner = ObjectId::from(&object.guid);
        snapshot
            .values()
            .iter()
            .filter(|v| v.owner == owner)
            .map(|v| v.name.as_str())
            .collect()
    };
    if members.is_empty() && header.is_none() {
        return Ok(
            json!({"available":false,"values":null,"total":null,"offset":args.offset,"next_offset":null}),
        );
    }
    let end = args.offset.saturating_add(size).min(members.len());
    Ok(
        json!({"available":true,"values":members.iter().skip(args.offset).take(size).collect::<Vec<_>>(),"total":members.len(),"offset":args.offset,"next_offset":(end<members.len()).then_some(end)}),
    )
}
fn describe(cat: &Catalog, snapshot: &MetadataSnapshot, args: Describe, paginate: bool) -> Answer {
    let key = args.name.to_lowercase();
    let source = cat
        .candidates
        .iter()
        .find(|c| name(c).to_lowercase() == key)
        .ok_or_else(|| Failure::new("unknown_object"))?;
    let visible = names(cat);
    let object = find_metadata_object(snapshot, &name(source))
        .map_err(|_| Failure::new("unknown_object"))?;
    let mut fields =
        queryable_fields(snapshot, object).map_err(|_| Failure::new("unresolved_fields"))?;
    fields.retain(|field| {
        source
            .columns
            .iter()
            .any(|(_, col, _)| col.name == field.name || field.aliases.contains(&col.name))
    });
    let size = if paginate {
        limit(args.limit)?
    } else {
        fields.len()
    };
    // SchemaStorage uses physical names. Resolve to canonical SDBL names
    // before comparing them to the session's logical catalog.
    let mut dependencies = BTreeSet::new();
    let mut attributes = Vec::new();
    for (index, field) in fields.iter().enumerate() {
        let ids = field
            .reference_targets
            .iter()
            .filter_map(|table| snapshot.object_id_by_physical_table(table).ok())
            .chain(
                field
                    .columns
                    .iter()
                    .flat_map(|column| match &column.kind {
                        ColumnKind::Reference { targets, .. } => targets.as_slice(),
                        _ => &[],
                    })
                    .copied(),
            );
        let targets = ids
            .filter_map(|id| object_query_name(snapshot, snapshot.object_by_id(id)?))
            .filter(|target| visible.contains(target))
            .collect::<BTreeSet<_>>();
        dependencies.extend(targets.iter().cloned());
        if index < args.offset || attributes.len() >= size {
            continue;
        }
        if args.compact {
            let mut types = Vec::new();
            for column in &field.columns {
                let mut kind = column_kind(snapshot, &column.kind, &visible);
                if let Some(fields) = kind.as_object_mut() {
                    fields.remove("objects");
                }
                if !types.contains(&kind) {
                    types.push(kind)
                }
            }
            attributes.push(json!({"name":field.name,"types":types,"reference_targets":targets}));
            continue;
        }
        let columns = field
            .columns
            .iter()
            .map(|column| {
                json!({
                    "name": column.physical_name,
                    "type": column.data_type,
                    "kind": column_kind(snapshot, &column.kind,&visible)
                })
            })
            .collect::<Vec<_>>();
        attributes.push(json!({
            "name": field.name,
            "aliases": field.aliases,
            "schema_name": field.schema_name,
            "reference_targets": targets,
            "columns": columns
        }));
    }
    if args.compact {
        return Ok(
            json!({"name":object_query_name(snapshot,object),"total":fields.len(),"offset":args.offset,"attributes":attributes}),
        );
    }
    let columns = fields
        .iter()
        .flat_map(|field| {
            field
                .columns
                .iter()
                .map(|column| (column.physical_name.to_ascii_lowercase(), &field.name))
        })
        .collect::<BTreeMap<_, _>>();
    let indexes = object
        .physical_table
        .as_deref()
        .and_then(|n| snapshot.live_table(n))
        .map(|table| {
            table
                .indexes
                .iter()
                .filter_map(|idx| {
                    // Never reveal part of a key containing an inaccessible field.
                    let keys = idx
                        .columns
                        .iter()
                        .map(|name| {
                            let attribute = columns.get(&name.to_ascii_lowercase())?;
                            Some(json!({"column":name,"attribute":attribute}))
                        })
                        .collect::<Option<Vec<_>>>()?;
                    Some(json!({"name":idx.name,"unique":idx.unique,"keys":keys}))
                })
                .collect::<Vec<_>>()
        });
    Ok(json!({
        "name":object_query_name(snapshot,object), "table":object.physical_table,
        "dependencies":dependencies, "total":fields.len(),"offset":args.offset,
        "attributes":attributes,"indexes":indexes
    }))
}

impl<E: Engine, S: AsyncRead + AsyncWrite + Unpin + Send + 'static> Client<E, S> {
    async fn statistics(&mut self, dialect: DatabaseDialect, args: Relations) -> Answer {
        if !(1..=64).contains(&args.names.len()) {
            return Err(Failure::new("invalid_relation_count"));
        }
        let cat = self.catalog();
        let ids = cat
            .candidates
            .iter()
            .map(|c| (name(c).to_lowercase(), c.oid))
            .collect::<BTreeMap<_, _>>();
        let keys = args
            .names
            .iter()
            .map(|name| cat.measurable_key(*ids.get(&name.to_lowercase())?).cloned())
            .collect::<Vec<_>>();
        let targets = keys.iter().flatten().cloned().collect::<BTreeSet<_>>();
        let measured = if targets.is_empty() {
            BTreeMap::new()
        } else {
            self.session()
                .await
                .map_err(|_| Failure::new("database_unavailable"))?;
            self.db
                .as_mut()
                .expect("open session")
                .measure(&targets)
                .await
        };
        let rows = args.names.iter().zip(keys).map(|(name,key)|{
            let facts=key.as_ref().and_then(|k|measured.get(k));
            let stats=facts.copied().unwrap_or_default();
            json!({"name":name,"table":key.as_ref().map(|k|k.table()),"available":facts.is_some(),
                "main_bytes":stats.main_bytes.map(ByteSize::bytes),"table_bytes":stats.table_bytes.map(ByteSize::bytes),
                "index_bytes":stats.index_bytes.map(ByteSize::bytes),"total_bytes":stats.total_bytes().map(ByteSize::bytes),
                "estimated_rows":stats.estimated_rows,"stats_updated":stats.stats_updated.map(|d|d.to_string())})
        }).collect::<Vec<Value>>();
        let (basis, time) = match dialect {
            DatabaseDialect::Postgres => ("postgres_table_including_toast", "utc"),
            DatabaseDialect::MsSql { .. } => (
                "mssql_used_rowstore_pages_including_clustered",
                "server_local",
            ),
        };
        Ok(json!({"basis":basis,"time_basis":time,"relations":rows}))
    }
}
pub(super) fn column_kind(
    snapshot: &MetadataSnapshot,
    kind: &ColumnKind,
    visible: &BTreeSet<String>,
) -> Value {
    match kind {
        ColumnKind::Reference {
            targets,
            runtime_typed,
        } => {
            let names = targets
                .iter()
                .filter_map(|id| object_query_name(snapshot, snapshot.object_by_id(*id)?))
                .filter(|n| visible.contains(n))
                .collect::<Vec<_>>();
            json!({"type":"reference","objects":names,"runtime_typed":runtime_typed})
        }
        ColumnKind::Binary { length } => json!({"type":"binary","length":length}),
        ColumnKind::String { length } => json!({"type":"string","length":length}),
        ColumnKind::Number { precision, scale } => {
            json!({"type":"number","precision":precision,"scale":scale})
        }
        ColumnKind::Boolean => json!({"type":"boolean"}),
        ColumnKind::DateTime => json!({"type":"datetime"}),
        ColumnKind::Uuid => json!({"type":"uuid"}),
        ColumnKind::Null => json!({"type":"null"}),
        ColumnKind::Undefined => json!({"type":"undefined"}),
        ColumnKind::Type => json!({"type":"type"}),
        ColumnKind::Unknown { data_type } => json!({"type":"unknown","storage":data_type}),
        _ => json!({"type":"unknown"}),
    }
}
