//! Domain rules for suzzai, independent of storage and HTTP.

pub mod input;
pub mod password;
mod role;
pub mod secret;

pub use role::Role;
