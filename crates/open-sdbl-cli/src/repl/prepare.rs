//! Preparing a statement: compiling it, asking for what the compiler
//! needs, and handing it back ready to execute.

use open_sdbl::metadata::MetadataSnapshot;
use open_sdbl::query::{
    CompileOptions, CompiledQuery, MsSqlBackend, PostgresBackend, Prepared, PresentationRequest,
    RestrictionRequest, TempTablesManager,
};

pub(super) enum PreparedQuery {
    Postgres(Prepared<PostgresBackend>),
    MsSql(Prepared<MsSqlBackend>),
}

impl PreparedQuery {
    pub(super) fn presentation_request(&self) -> &PresentationRequest {
        match self {
            Self::Postgres(query) => query.presentation_request(),
            Self::MsSql(query) => query.presentation_request(),
        }
    }

    pub(super) fn restriction_request(&self) -> &RestrictionRequest {
        match self {
            Self::Postgres(query) => query.restriction_request(),
            Self::MsSql(query) => query.restriction_request(),
        }
    }

    pub(super) fn compile_batch(
        self,
        snapshot: &MetadataSnapshot,
        options: &CompileOptions<'_>,
        temporary: &mut TempTablesManager,
        explain: bool,
    ) -> Result<BatchResult, open_sdbl::query::QueryDiagnostic> {
        fn compile<B: open_sdbl::query::Backend>(
            query: Prepared<B>,
            snapshot: &MetadataSnapshot,
            options: &CompileOptions<'_>,
            temporary: &mut TempTablesManager,
            explain: bool,
        ) -> Result<BatchResult, open_sdbl::query::QueryDiagnostic> {
            if explain {
                let (compiled, stages) = query.explain_batch(snapshot, options, temporary)?;
                Ok(BatchResult::Explain(compiled, stages))
            } else {
                query
                    .compile_batch(snapshot, options, temporary)
                    .map(BatchResult::Run)
            }
        }
        match self {
            Self::Postgres(q) => compile(q, snapshot, options, temporary, explain),
            Self::MsSql(q) => compile(q, snapshot, options, temporary, explain),
        }
    }
}

pub(super) enum BatchResult {
    Run(Option<CompiledQuery>),
    Explain(
        Option<CompiledQuery>,
        open_sdbl::query::analysis::QueryStages,
    ),
}
