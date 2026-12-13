//! Task-local inspection of database requests in the opt-in CLI test harness.
use std::future::Future;

/// Distinguish application reads from the estimate-only transport.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Request {
    /// An ordinary read, including catalog queries.
    Read,
    /// An estimated plan for the supplied statement.
    Estimate,
    /// A statistics maintenance command.
    Maintenance,
}

tokio::task_local! { static OBSERVE: fn(Request, &str); }

/// Inspect requests made by this future without observing unrelated sessions.
pub async fn scope<T>(observe: fn(Request, &str), command: impl Future<Output = T>) -> T {
    OBSERVE.scope(observe, command).await
}

/// Deliver the borrowed text before dispatch, without retaining any SQL.
pub(crate) fn record(kind: Request, sql: &str) {
    let _ = OBSERVE.try_with(|observe| observe(kind, sql));
}
