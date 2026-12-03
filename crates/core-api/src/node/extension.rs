//! Authenticated Plugin instance access to its entity associations and dependencies.
use super::control::ExtensionSubject;
use serde::{Deserialize, Serialize};

pub const SNAPSHOT_TARGET: &str = "/plugin/extension/snapshot";
pub const CHANGED_TARGET: &str = "/plugin/extension/changed";
pub const DETACH_TARGET: &str = "/plugin/extension/detach";
pub const INVOKE_TARGET: &str = "/plugin/capability/invoke";
pub const DISCOVER_TARGET: &str = "/plugin/capability/discover";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub if_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionEntity {
    pub uid: String,
    pub integration: String,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AssignmentState {
    Enabled,
    Disabled,
    Removing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionAssignment {
    pub binding_id: String,
    pub state: AssignmentState,
    pub entity: ExtensionEntity,
    pub provided_capabilities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotPage {
    pub revision: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub unchanged: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignments: Option<Vec<ExtensionAssignment>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl SnapshotPage {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.revision.trim().is_empty()
            || self.cursor.as_ref().is_some_and(|s| s.trim().is_empty())
        {
            return Err("Missing snapshot revision or cursor");
        }
        if self.unchanged {
            if self.assignments.is_some() || self.cursor.is_some() {
                return Err("An unchanged snapshot cannot contain assignments or a cursor");
            }
        } else {
            for assignment in self
                .assignments
                .as_ref()
                .ok_or("Missing snapshot assignments")?
            {
                ExtensionSubject {
                    entity_uid: assignment.entity.uid.clone(),
                    binding_id: assignment.binding_id.clone(),
                }
                .validate()?;
                if !qualified(&assignment.entity.integration, 2)
                    || assignment
                        .entity
                        .capabilities
                        .iter()
                        .any(|s| !qualified(s, 2))
                    || assignment
                        .provided_capabilities
                        .iter()
                        .any(|s| !qualified(s, 4))
                {
                    return Err("Invalid snapshot capability or Integration identity");
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Changed {
    pub revision: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DetachAcknowledgement {
    pub entity_uid: String,
    pub binding_id: String,
    pub removed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilityCallRequest {
    pub subject: ExtensionSubject,
    pub capability: String,
    pub request: serde_json::Value,
}
impl CapabilityCallRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        self.subject.validate()?;
        if !qualified(&self.capability, 4) {
            return Err("A full public capability ID is required");
        }
        if !self.request.is_object() {
            return Err("Capability request must be an object");
        }
        Ok(())
    }
}

/// A named schema discovery query. Missing final-action fields are permitted;
/// the query's declared dependency graph validates the inputs it actually needs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilityDiscoveryRequest {
    pub subject: ExtensionSubject,
    pub capability: String,
    pub request: serde_json::Value,
    pub discovery: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
}
impl CapabilityDiscoveryRequest {
    pub fn call(&self) -> CapabilityCallRequest {
        CapabilityCallRequest {
            subject: self.subject.clone(),
            capability: self.capability.clone(),
            request: self.request.clone(),
        }
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        self.call().validate()?;
        if self.discovery.trim().is_empty() {
            return Err("A discovery query name is required");
        }
        Ok(())
    }
}

/// Listener leases belong to the calling Plugin, independently of the provider's lease.
pub const SUBSCRIBE_TARGET: &str = "/plugin/capability/subscribe";
pub const RENEW_TARGET: &str = "/plugin/capability/renew";
pub const UNSUBSCRIBE_TARGET: &str = "/plugin/capability/unsubscribe";
pub const REPORT_TARGET: &str = "/plugin/capability/report";
pub const LISTENER_LEASE_SECONDS: u64 = 120;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilitySubscribeRequest {
    pub subject: ExtensionSubject,
    pub capability: String,
    pub request: serde_json::Value,
    pub listener_id: String,
}
impl CapabilitySubscribeRequest {
    pub fn call(&self) -> CapabilityCallRequest {
        CapabilityCallRequest {
            subject: self.subject.clone(),
            capability: self.capability.clone(),
            request: self.request.clone(),
        }
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        self.call().validate()?;
        if !matches!(self.capability.split('.').nth(2), Some("state" | "event")) {
            return Err("Only state and event capabilities can be subscribed");
        }
        listener_identity(&self.listener_id)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilitySubscription {
    pub subscription_id: String,
    pub listener_id: String,
    pub lease_seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<serde_json::Value>,
}
impl CapabilitySubscription {
    pub fn validate(&self) -> Result<(), &'static str> {
        listener_identity(&self.subscription_id)?;
        listener_identity(&self.listener_id)?;
        CapabilitySubscriptionLease {
            lease_seconds: self.lease_seconds,
        }
        .validate()
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilitySubscriptionRequest {
    pub subscription_id: String,
}
impl CapabilitySubscriptionRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        listener_identity(&self.subscription_id)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilitySubscriptionLease {
    pub lease_seconds: u64,
}
impl CapabilitySubscriptionLease {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1..=300).contains(&self.lease_seconds) {
            return Err("Listener lease must be between 1 and 300 seconds");
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilityReport {
    pub subscription_id: String,
    pub listener_id: String,
    pub subject: ExtensionSubject,
    pub result: super::OperationResult,
}
impl CapabilityReport {
    pub fn validate(&self) -> Result<(), &'static str> {
        listener_identity(&self.subscription_id)?;
        listener_identity(&self.listener_id)?;
        self.subject.validate()?;
        super::validate_operation_result(&self.result)
    }
}
fn listener_identity(id: &str) -> Result<(), &'static str> {
    if id.trim().is_empty() || id.len() > 256 {
        return Err("Missing or oversized listener identity");
    }
    Ok(())
}

fn is_false(value: &bool) -> bool {
    !value
}
fn qualified(value: &str, components: usize) -> bool {
    value.split('.').count() == components
        && value
            .split('.')
            .all(|part| !part.is_empty() && !part.chars().any(char::is_whitespace))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn snapshot_requires_a_complete_explicit_result_shape() {
        for valid in [
            json!({"revision":"r1","unchanged":true}),
            json!({"revision":"r1","assignments":[]}),
            json!({"revision":"r1","assignments":[],"cursor":"next"}),
        ] {
            let page: SnapshotPage = serde_json::from_value(valid.clone()).unwrap();
            page.validate().unwrap();
            assert_eq!(serde_json::to_value(page).unwrap(), valid);
        }
        for invalid in [
            json!({"revision":"r1"}),
            json!({"revision":"r1","unchanged":true,"assignments":[]}),
            json!({"revision":"r1","unchanged":true,"cursor":"next"}),
            json!({"revision":"","assignments":[]}),
            json!({"revision":"r1","assignments":[],"cursor":" "}),
        ] {
            assert!(serde_json::from_value::<SnapshotPage>(invalid)
                .unwrap()
                .validate()
                .is_err());
        }
    }

    #[test]
    fn callback_has_no_caller_selected_owner_or_transport() {
        let valid = json!({"subject":{"entityUid":"opaque:device","bindingId":"b1"},
            "capability":"basic.device.data.rtspSource","request":{"device":{"uid":"opaque:device"}}});
        serde_json::from_value::<CapabilityCallRequest>(valid.clone())
            .unwrap()
            .validate()
            .unwrap();
        for key in ["nodeId", "serviceId", "spaceId", "provider", "connect"] {
            let mut invalid = valid.clone();
            invalid[key] = json!("forged");
            assert!(serde_json::from_value::<CapabilityCallRequest>(invalid).is_err());
        }
        for id in [
            "data.rtspSource",
            "basic.device..rtspSource",
            "basic.device.data.",
            " basic.device.data.source",
        ] {
            let mut invalid = valid.clone();
            invalid["capability"] = json!(id);
            assert!(serde_json::from_value::<CapabilityCallRequest>(invalid)
                .unwrap()
                .validate()
                .is_err());
        }
        for req in [json!(null), json!([]), json!("device")] {
            let mut invalid = valid.clone();
            invalid["request"] = req;
            assert!(serde_json::from_value::<CapabilityCallRequest>(invalid)
                .unwrap()
                .validate()
                .is_err());
        }
    }
}

#[cfg(test)]
mod subscription_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn listener_contracts_keep_identity_lease_and_authority_separate() {
        let request = json!({"subject":{"entityUid":"d","bindingId":"b"},"capability":"basic.device.event.motion","request":{"device":{"uid":"d"}},"listenerId":"local"});
        let valid: CapabilitySubscribeRequest = serde_json::from_value(request.clone()).unwrap();
        valid.validate().unwrap();
        for capability in [
            "event.motion",
            "basic.device.command.capture",
            "basic.device.data.attributes",
        ] {
            let mut invalid = request.clone();
            invalid["capability"] = json!(capability);
            assert!(
                serde_json::from_value::<CapabilitySubscribeRequest>(invalid)
                    .unwrap()
                    .validate()
                    .is_err()
            );
        }
        for id in ["".to_string(), " ".to_string(), "a".repeat(257)] {
            let mut invalid = request.clone();
            invalid["listenerId"] = json!(id);
            assert!(
                serde_json::from_value::<CapabilitySubscribeRequest>(invalid)
                    .unwrap()
                    .validate()
                    .is_err()
            );
        }
        for field in ["nodeId", "spaceId", "provider", "connect", "subscriptionId"] {
            let mut invalid = request.clone();
            invalid[field] = json!("forged");
            assert!(serde_json::from_value::<CapabilitySubscribeRequest>(invalid).is_err());
        }
        for seconds in [1, 120, 300] {
            CapabilitySubscriptionLease {
                lease_seconds: seconds,
            }
            .validate()
            .unwrap();
        }
        for seconds in [0, 301, u64::MAX] {
            assert!(CapabilitySubscriptionLease {
                lease_seconds: seconds
            }
            .validate()
            .is_err());
        }
    }
    #[test]
    fn reports_preserve_error_details_and_reject_invalid_identity() {
        let wire = json!({"subscriptionId":"core-handle","listenerId":"local","subject":{"entityUid":"d","bindingId":"b"},"result":{"status":"error","error":{"code":"OFFLINE","message":"source offline","details":{"retry":5}}}});
        let report: CapabilityReport = serde_json::from_value(wire.clone()).unwrap();
        report.validate().unwrap();
        assert_eq!(serde_json::to_value(&report).unwrap(), wire);
        let mut invalid = report.clone();
        invalid.subject.binding_id.clear();
        assert!(invalid.validate().is_err());
        let mut invalid = report;
        invalid.subscription_id.clear();
        assert!(invalid.validate().is_err());
    }
    #[test]
    fn manifest_routes_match_typed_protocol() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../manifest/core.v1.json")).unwrap();
        let extension = &manifest["protocols"]["entityExtensions"];
        for (key, value) in [
            ("snapshotTarget", SNAPSHOT_TARGET),
            ("changedTarget", CHANGED_TARGET),
            ("detachTarget", DETACH_TARGET),
            ("invokeTarget", INVOKE_TARGET),
            ("discoverTarget", DISCOVER_TARGET),
            ("subscribeTarget", SUBSCRIBE_TARGET),
            ("renewTarget", RENEW_TARGET),
            ("unsubscribeTarget", UNSUBSCRIBE_TARGET),
            ("reportTarget", REPORT_TARGET),
        ] {
            assert_eq!(extension[key], value);
        }
    }
}
