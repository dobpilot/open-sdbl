#!/usr/bin/env bash
# Run only on an isolated runner configured for the four approved databases.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ ${PLAN_LIVE_ENABLED:-} != true ]]; then
    echo 'SKIPPED. Set PLAN_LIVE_ENABLED=true on an authorized runner.'
    exit 77
fi

# Fail closed before any database connection or statistics maintenance.
targets=(PG_DEMO PG_BUH PG_UNF MS_DEMO)
for target in "${targets[@]}"; do
    for field in HOST PORT DATABASE USER PASSWORD; do
        key="${target}_${field}"
        if [[ $target == PG_* && $field == PASSWORD && ${PLAN_PGPASS:-} == 1 && -r ${PGPASSFILE:-$HOME/.pgpass} ]]; then
            continue
        fi
        if [[ -z ${!key:-} ]]; then
            echo "SKIPPED. Missing $key on the isolated runner."
            exit 77
        fi
    done
done
# Select a fresh ledger pair and leave existing captures untouched.
first=${PLAN_RUN:-$(date +%s)}
[[ $first =~ ^[1-9][0-9]{0,9}$ ]] && (( first < 4294967295 )) || exit 2
second=$((first+1))
export CARGO_TERM_COLOR=never
runner=(cargo test --release --locked -p open-sdbl-cli --bin open-sdbl)
"${runner[@]}" plan_corpus -- --include-ignored

# Give each child one target. Keep the credentials out of argv and logs.
run_target() (
    local target=$1 run=$2 field key
    export PLAN_ENGINE=postgres
    if [[ $target == MS_DEMO ]]; then export PLAN_ENGINE=mssql; fi
    export PLAN_RUN=$run
    field=${target#*_}
    export PLAN_CORPUS="${field,,}"
    for field in HOST PORT DATABASE USER; do
        key="${target}_${field}"
        export "PLAN_${field}=${!key}"
    done
    unset PLAN_LIMIT PLAN_LINE PLAN_REVERSE PLAN_MSSQL_RUN PLAN_TRACE_STATS PGPASSWORD MSSQL_PASSWORD
    key="${target}_PASSWORD"
    if [[ $PLAN_ENGINE == postgres ]]; then
        if [[ -n ${!key:-} ]]; then export PGPASSWORD="${!key}"; fi
    else
        export MSSQL_PASSWORD="${!key}"
    fi
    for key in "${targets[@]}"; do unset "${key}_PASSWORD"; done
    if [[ $run == "$first" && $PLAN_CORPUS == demo ]]; then
        "${runner[@]}" reference_contract -- --ignored
    fi
    "${runner[@]}" paired_roots -- --ignored
)

# Avoid interleaving two readers on any deployment.
for run in "$first" "$second"; do
    jobs=()
    for target in "${targets[@]}"; do
        run_target "$target" "$run" &
        jobs+=("$!")
    done
    result=0
    for job in "${jobs[@]}"; do wait "$job" || result=1; done
    if (( result )); then exit 1; fi
done
PLAN_RUN=$second PLAN_BASELINE=$first PLAN_GATE=1 cargo test --locked -p open-sdbl-plan --test quality report -- --ignored --nocapture
