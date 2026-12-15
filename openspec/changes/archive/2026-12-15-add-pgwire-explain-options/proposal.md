## Why

Gateway clients need to inspect generated reads and explicitly collect missing optimizer statistics without running the report.

## What Changes

Allow SQL and COLLECT_STATS independently of DB_PLAN. Keep plain estimates read-only, scoped data private and statistics maintenance limited to administrative users outside explicit transactions.

## Impact

Changes pgwire EXPLAIN syntax and output. Collection may persist provider statistics under the gateway database login. SQL output may include supplied values.
