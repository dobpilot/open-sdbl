//! Typed gateway requests. Servers can use the request types without a client runtime.
#[cfg(feature = "client")]
mod connection;
#[cfg(feature = "client")]
mod reports;
pub mod request;
#[cfg(feature = "client")]
pub use connection::{GatewayClient, GatewayConfig};
#[cfg(feature = "client")]
pub use reports::{Dataset, GatewayReport, InspectionError};
