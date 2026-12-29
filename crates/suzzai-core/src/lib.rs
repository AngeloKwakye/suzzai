//! Domain rules for suzzai, independent of storage and HTTP.

pub mod incident;
pub mod input;
pub mod investigation;
pub mod password;
pub mod redact;
mod role;
pub mod secret;
pub mod telemetry;

pub use role::Role;
pub mod vault;
