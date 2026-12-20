//! Core-owned invocation metadata, kept separate from a Plugin's business request.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionSubject {
    pub entity_uid: String,
    pub binding_id: String,
}

impl ExtensionSubject {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.entity_uid.trim().is_empty() || self.binding_id.trim().is_empty() {
            return Err("Incomplete extension subject");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubscriptionControl {
    pub phase: SubscriptionPhase,
    pub subscription_id: String,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SubscriptionPhase {
    Subscribe,
    Renew,
    Cancel,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HubOperationControl {
    /// Remaining time for this command. The transport may only shorten it.
    Composite(CompositeControl),
    Subscription(SubscriptionControl),
    PublicOperation(crate::plugin_operations::PublicOperationControl),
    PluginCall(super::plugin::PluginCallContext),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompositeControl {
    pub timeout_ms: u64,
}

/// An extension subject can accompany a Composite command or subscription. Public operations
/// and peer Plugin calls have their own authority and cannot claim an association.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "ControlWire", into = "ControlWire")]
pub struct HubRequestControl {
    pub extension: Option<ExtensionSubject>,
    pub operation: Option<HubOperationControl>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ControlWire {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extension: Option<ExtensionSubject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    operation: Option<HubOperationControl>,
}

impl TryFrom<ControlWire> for HubRequestControl {
    type Error = &'static str;
    fn try_from(wire: ControlWire) -> Result<Self, Self::Error> {
        let value = Self {
            extension: wire.extension,
            operation: wire.operation,
        };
        value.validate()?;
        Ok(value)
    }
}
impl From<HubRequestControl> for ControlWire {
    fn from(value: HubRequestControl) -> Self {
        Self {
            extension: value.extension,
            operation: value.operation,
        }
    }
}
impl HubRequestControl {
    pub fn operation(operation: HubOperationControl) -> Self {
        Self {
            extension: None,
            operation: Some(operation),
        }
    }
    pub fn for_subscription(control: SubscriptionControl) -> Self {
        Self::operation(HubOperationControl::Subscription(control))
    }
    pub fn for_public_operation(control: crate::plugin_operations::PublicOperationControl) -> Self {
        Self::operation(HubOperationControl::PublicOperation(control))
    }
    pub fn for_plugin_call(control: super::plugin::PluginCallContext) -> Self {
        Self::operation(HubOperationControl::PluginCall(control))
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.extension.is_none() && self.operation.is_none() {
            return Err("Empty invocation control");
        }
        if let Some(subject) = &self.extension {
            subject.validate()?;
            if matches!(
                self.operation,
                Some(HubOperationControl::PublicOperation(_) | HubOperationControl::PluginCall(_))
            ) {
                return Err("Extension subject cannot accompany a public operation or peer call");
            }
        }
        if self.composite().is_some() && self.extension.is_none() {
            return Err("Composite command requires an extension association");
        }
        if let Some(HubOperationControl::Subscription(subscription)) = &self.operation {
            if subscription.subscription_id.trim().is_empty()
                || subscription.idempotency_key.trim().is_empty()
            {
                return Err("Incomplete subscription control");
            }
        }
        Ok(())
    }
    pub fn composite(&self) -> Option<&CompositeControl> {
        match &self.operation {
            Some(HubOperationControl::Composite(value)) => Some(value),
            _ => None,
        }
    }
    pub fn subscription(&self) -> Option<&SubscriptionControl> {
        match &self.operation {
            Some(HubOperationControl::Subscription(value)) => Some(value),
            _ => None,
        }
    }
    pub fn public_operation(&self) -> Option<&crate::plugin_operations::PublicOperationControl> {
        match &self.operation {
            Some(HubOperationControl::PublicOperation(value)) => Some(value),
            _ => None,
        }
    }
    pub fn plugin_call(&self) -> Option<&super::plugin::PluginCallContext> {
        match &self.operation {
            Some(HubOperationControl::PluginCall(value)) => Some(value),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extension_and_subscription_share_one_control_without_polluting_business_data() {
        for phase in ["subscribe", "renew", "cancel"] {
            for extension in [
                None,
                Some(json!({"entityUid":"device-a","bindingId":"attachment-a"})),
            ] {
                let mut wire = json!({"operation":{"kind":"subscription","phase":phase,"subscriptionId":"s1","idempotencyKey":"i1"}});
                if let Some(subject) = extension {
                    wire["extension"] = subject;
                }
                let parsed: HubRequestControl = serde_json::from_value(wire.clone()).unwrap();
                assert!(parsed.subscription().is_some());
                assert!(parsed.public_operation().is_none());
                assert!(parsed.plugin_call().is_none());
                assert_eq!(serde_json::to_value(parsed).unwrap(), wire);
            }
        }
        let ordinary = json!({"extension":{"entityUid":"device-a","bindingId":"attachment-a"}});
        let parsed: HubRequestControl = serde_json::from_value(ordinary.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), ordinary);
    }

    #[test]
    fn composite_budget_is_separate_and_requires_a_bound_invocation() {
        let mut wire = json!({"operation":{"kind":"composite","timeoutMs":123}});
        assert!(serde_json::from_value::<HubRequestControl>(wire.clone()).is_err());
        wire["extension"] = json!({"entityUid":"a","bindingId":"b"});
        let control = serde_json::from_value::<HubRequestControl>(wire.clone()).unwrap();
        assert_eq!(control.composite().unwrap().timeout_ms, 123);
        assert_eq!(serde_json::to_value(control).unwrap(), wire);
        wire["operation"]["parentSig"] = json!("untrusted");
        assert!(serde_json::from_value::<HubRequestControl>(wire).is_err());
    }

    #[test]
    fn association_cannot_change_peer_call_authority() {
        let peer = json!({"operation":{"kind":"pluginCall","spaceId":"home",
          "from":{"nodeType":"camera","nodeId":"instance-a"},"timeoutMs":1000}});
        let decoded: HubRequestControl = serde_json::from_value(peer.clone()).unwrap();
        assert_eq!(decoded.plugin_call().unwrap().timeout_ms, Some(1000));
        assert_eq!(serde_json::to_value(decoded).unwrap(), peer);
        let mut confused = peer;
        confused["extension"] = json!({"entityUid":"device","bindingId":"association"});
        assert!(serde_json::from_value::<HubRequestControl>(confused).is_err());
    }

    #[test]
    fn malformed_and_retired_control_shapes_are_rejected() {
        for wire in [
            json!({}),
            json!({"kind":"subscription","phase":"subscribe","subscriptionId":"s","idempotencyKey":"i"}),
            json!({"extension":{"entityUid":"a"}}),
            json!({"extension":{"entityUid":"a","bindingId":" "}}),
            json!({"extension":{"entityUid":"a","bindingId":"b","nodeId":"chosen"}}),
            json!({"operation":{"kind":"subscription","phase":"subscribe","subscriptionId":"","idempotencyKey":"i"}}),
            json!({"operation":{"kind":"subscription","phase":"subscribe","subscriptionId":"s","idempotencyKey":"i","entityUid":"a"}}),
            json!({"extension":{"entityUid":"a","bindingId":"b"},"trusted":true}),
        ] {
            assert!(
                serde_json::from_value::<HubRequestControl>(wire.clone()).is_err(),
                "accepted {wire}"
            );
        }
    }
}
