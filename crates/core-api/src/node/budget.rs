//! Transport-owned Plugin budgets stay outside the business payload.
use crate::node::{
    control::{HubOperationControl, HubRequestControl},
    plugin::MAX_TIMEOUT_MS,
};
use crate::{MwsMessage, MwsMessageType};
use std::time::Duration;

impl MwsMessage {
    /// Called at a delivery boundary with the local request's remaining budget.
    /// Other framework controls and malformed Plugin controls remain unchanged.
    pub fn cap_node_request_timeout(
        &mut self,
        remaining: Duration,
    ) -> std::result::Result<(), serde_json::Error> {
        if self.r#type.as_deref() != Some(MwsMessageType::HUB_REQ) {
            return Ok(());
        }
        let Some(raw) = &self.control else {
            return Ok(());
        };
        let Ok(mut control) = serde_json::from_str::<HubRequestControl>(raw) else {
            return Ok(());
        };
        let timeout = match &mut control.operation {
            Some(HubOperationControl::PluginCall(caller)) => {
                let Some(timeout) = caller
                    .timeout_ms
                    .as_mut()
                    .filter(|v| (1..=MAX_TIMEOUT_MS).contains(*v))
                else {
                    return Ok(());
                };
                timeout
            }
            Some(HubOperationControl::Composite(command)) => &mut command.timeout_ms,
            _ => return Ok(()),
        };
        *timeout = (*timeout).min(remaining.as_millis().min(u64::MAX as u128) as u64);
        self.control = Some(serde_json::to_string(&control)?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::plugin::{PluginAddress, PluginCallContext};

    #[test]
    fn composite_queue_budget_can_only_shrink_and_zero_stays_expired() {
        let mut msg = message(Some(2000));
        msg.control = Some(r#"{"extension":{"entityUid":"a","bindingId":"b"},"operation":{"kind":"composite","timeoutMs":1000}}"#.into());
        let payload = msg.payload.clone();
        for (remaining, expected) in [(800, 800), (900, 800), (0, 0), (900, 0)] {
            msg.cap_node_request_timeout(Duration::from_millis(remaining))
                .unwrap();
            let parsed: HubRequestControl =
                serde_json::from_str(msg.control.as_ref().unwrap()).unwrap();
            assert_eq!(parsed.composite().unwrap().timeout_ms, expected);
            assert_eq!(msg.payload, payload);
        }
    }

    fn message(timeout: Option<u64>) -> MwsMessage {
        MwsMessage {
            r#type: Some(MwsMessageType::HUB_REQ.into()),
            payload: Some(r#"{"timeoutMs":999,"nested":[0,false,null]}"#.into()),
            control: Some(
                serde_json::to_string(&HubRequestControl::for_plugin_call(PluginCallContext {
                    space_id: "home".into(),
                    from: PluginAddress {
                        node_type: "camera".into(),
                        node_id: "camera-1".into(),
                    },
                    timeout_ms: timeout,
                }))
                .unwrap(),
            ),
            ..Default::default()
        }
    }

    #[test]
    fn forwarding_only_shortens_a_valid_transport_budget() {
        for timeout in [5, 1000, MAX_TIMEOUT_MS] {
            let mut wire = message(Some(timeout));
            let original_payload = wire.payload.clone();
            wire.cap_node_request_timeout(Duration::from_millis(10))
                .unwrap();
            let control: HubRequestControl =
                serde_json::from_str(wire.control.as_ref().unwrap()).unwrap();
            let context = control.plugin_call().unwrap();
            assert_eq!(context.timeout_ms, Some(timeout.min(10)));
            assert_eq!(context.space_id, "home");
            assert_eq!(context.from.node_id, "camera-1");
            assert_eq!(wire.payload, original_payload);
        }
    }

    #[test]
    fn transport_budget_adjustment_does_not_repair_invalid_controls_or_rewrite_events() {
        let mut cases = vec![
            message(None),
            message(Some(0)),
            message(Some(MAX_TIMEOUT_MS + 1)),
        ];
        let mut event = message(Some(1000));
        event.r#type = Some(MwsMessageType::HUB_DATA.into());
        cases.push(event);
        let mut unrelated = message(Some(1000));
        unrelated.control = Some(r#"{"kind":"subscription","duration":5000}"#.into());
        cases.push(unrelated);
        let mut malformed = message(Some(1000));
        malformed.control = Some("not json".into());
        cases.push(malformed);
        for mut wire in cases {
            let original = serde_json::to_value(&wire).unwrap();
            wire.cap_node_request_timeout(Duration::from_millis(10))
                .unwrap();
            assert_eq!(serde_json::to_value(&wire).unwrap(), original);
        }
    }
}
