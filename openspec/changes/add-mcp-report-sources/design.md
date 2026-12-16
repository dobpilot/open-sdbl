# Design

## Context

The HTTP app uses a fixed database principal for SDBL analysis. pgwire already authenticates a 1C identity and applies separation, field checks and RLS on inspection reads. Direct blob access would duplicate that security policy.

## Decisions

Use the shared gateway identity for source operations as specified by route-mcp-through-pgwire. The pgwire client package owns a narrow typed inspection client over parameterized, fixed SQL expressions using the existing PostgreSQL driver. Never expose a SQL tool, a generic object reader, a filesystem path or a caller-selected endpoint. Verify TLS by default and allow explicitly configured plaintext only on numeric loopback. Keep the 1C credential separate from the provider account. Fail closed without gateway configuration and do not cache source data.

Accept only 1C report variants, registered report/processor links or exact report/processor configuration roots. Follow the variant's report reference according to its declared type. Bind resource reads to the selected root. Discover the configured DCS template or require an explicit template when ambiguous. Support bounded Unicode chunks, ordered query datasets and actionable diagnostics. Treat source as untrusted text. The model maps requested columns and chooses stable time/key windows using existing plan and validation tools.

Extend the bounded core decoder only for the measured EPF class and children. Preserve ERF and the existing gateway wire contract.

## Risks

One MCP token represents one trust group. Source can contain sensitive text. Operators must align the base and permissions of both identities. Variant-specific saved user settings, dynamic BSL execution and physical ETL are outside this change. A changed package between requests requires renewed discovery.
