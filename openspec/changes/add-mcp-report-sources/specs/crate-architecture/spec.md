## ADDED Requirements

### Requirement: Share typed gateway inspection
The pgwire client package SHALL offer a bounded client for report inspection using fixed statements and bound text parameters while the HTTP application owns the environment and tool policy.

#### Scenario: Agent opens a link
- **WHEN** an agent requests a report source by link
- **THEN** its arguments are bound as text and the gateway applies normal inspection permissions
