mod client;
pub use client::*;

pub mod commands;
pub mod model;

pub use commands::*;
pub use model::*;

mod relationships;
pub use relationships::*;

pub const GATEWAY_BEHAVIOR_CONFORMANCE_JSON: &str =
    include_str!("../../fixtures/messaging-gateway-behavior.conformance.json");
