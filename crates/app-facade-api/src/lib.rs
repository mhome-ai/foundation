//! Canonical public protocol exposed by the MeowLink App Facade.
//!
//! This crate deliberately contains no Core-to-Node runtime contracts. Public
//! callers use [`FacadeCall`] for every `/app/*` request; domain payloads live
//! under `input`, while invocation and presentation controls live under
//! `control`.

pub mod artifact;
pub mod attention;
pub mod automation;
pub mod automation_presentation;
pub mod call;
pub mod client;
pub mod client_space;
pub mod collection_blueprint;
pub mod entity_presentation;
pub mod group;
pub mod history;
pub mod home_graph;
pub mod host;
pub mod host_provision;
pub mod hub;
pub mod integration;
pub mod integration_presentation;
pub mod interaction_flow;
pub mod messaging;
pub mod model;
pub mod nfc;
pub mod onboard;
pub mod plugin;
pub mod pod;
pub mod pod_call;
pub mod recording;
pub mod routing;
pub use plugin::runtime;
pub mod thread;
pub mod topology;
pub mod trace;
pub mod work_package;

pub use call::{ActionMode, FacadeCall, FacadeControl, FacadeSource, ResponseDetail, SourceKind};

pub const PROTOCOL_VERSION: &str = "app-facade.v1";

pub mod system;

pub mod person;

pub mod user;

pub mod authorization;
pub mod delegation;
pub mod developer_contracts;
pub mod forwarding;

pub use conversation_api::execution::{FacadeProblem, FacadeResponse, FacadeStatus};

pub mod reference_json;
pub mod reference_presentation;
pub mod reference_resolution;
pub mod resource_read;
pub mod response;

pub mod storage;
pub mod suggestion;

pub mod profile;

pub mod widget_presentation;

pub mod billing;

pub mod wave;

pub mod playground;

pub mod object_reference;
