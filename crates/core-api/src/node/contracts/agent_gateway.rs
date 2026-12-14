//! Internal Agent Gateway ingress. Authentication supplies tenant, scope and Node identity.
use serde::{Deserialize, Serialize};

pub const SUBMIT_TARGET: &str = "/agent/submit";

/// `NodeDescription.details` boolean flag indicating the node accepts ordered
/// multi-segment `ReplyRequest` deliveries carrying `sequence` and `isFinal`.
///
/// Older nodes that omit this flag use `deny_unknown_fields` without `sequence`
/// or `isFinal`, so Core must keep them on the legacy single-shot reply path.
pub const SEGMENTED_AGENT_REPLY_V1_DETAIL: &str = "segmentedAgentReplyV1";

pub fn supports_segmented_agent_reply(
    details: &serde_json::Map<String, serde_json::Value>,
) -> bool {
    details
        .get(SEGMENTED_AGENT_REPLY_V1_DETAIL)
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AudioReference {
    pub uri: String,
    pub mime_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum SessionSelection {
    New { operation_id: String },
    Existing { thread_id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Input {
    Text { text: String },
    Audio { audio: AudioReference },
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum OutputFormat {
    #[default]
    Text,
    Audio,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum EventSelection {
    #[default]
    Final,
    Conversation,
}

/// Optional live conversation events, in addition to the terminal reply. These are
/// best-effort; the canonical event's versions support duplicate/stale detection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConversationEventRequest {
    pub request_id: String,
    pub endpoint_id: String,
    pub event: serde_json::Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutputOptions {
    #[serde(default)]
    pub format: OutputFormat,
    #[serde(default)]
    pub events: EventSelection,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmitRequest {
    pub request_id: String,
    pub endpoint_id: String,
    pub session: SessionSelection,
    pub input: Input,
    #[serde(default)]
    pub output: OutputOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmitResponse {
    pub request_id: String,
    pub accepted: bool,
    pub expires_at_unix_ms: i64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ResultStatus {
    Completed,
    Failed,
    Cancelled,
    RequiresAction,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReplyRequest {
    pub delivery_id: String,
    pub request_id: String,
    pub thread_id: String,
    pub endpoint_id: String,
    pub status: ResultStatus,
    pub expires_at_unix_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioReference>,
    /// Zero-based ordered segment index within `request_id`. Omitted by
    /// single-shot callers, where it defaults to `0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u32>,
    /// Whether this delivery finishes the reply stream for `request_id`.
    /// Omitted by single-shot callers, where it defaults to `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_final: Option<bool>,
}

impl ReplyRequest {
    pub fn effective_sequence(&self) -> u32 {
        self.sequence.unwrap_or(0)
    }

    pub fn effective_is_final(&self) -> bool {
        self.is_final.unwrap_or(true)
    }

    pub fn validate_segment(&self) -> Result<(), &'static str> {
        if !self.effective_is_final() {
            if self.status != ResultStatus::Completed {
                return Err("non-final Agent reply segments must have completed status");
            }
            if self.audio.is_none() {
                return Err("non-final Agent reply segments require an audio artifact");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_event_envelope_preserves_canonical_event_and_rejects_extra_identity() {
        let value = serde_json::json!({
            "requestId": "request", "endpointId": "endpoint",
            "event": {"type": "messageDelta", "threadId": "thread", "version": 4}
        });
        let event: ConversationEventRequest = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(event).unwrap(), value);
        let mut forged = value;
        forged["nodeId"] = serde_json::json!("other-node");
        assert!(serde_json::from_value::<ConversationEventRequest>(forged).is_err());
    }

    #[test]
    fn generic_input_defaults_to_final_text_and_has_no_spoofable_caller_identity() {
        let value = serde_json::json!({"requestId":"r","endpointId":"speaker", "session":{"type":"new","operationId":"wake"},"input":{"type":"text","text":"hello"}});
        let request: SubmitRequest = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(
            request.output,
            OutputOptions {
                format: OutputFormat::Text,
                events: EventSelection::Final
            }
        );
        let mut forged = value;
        forged["nodeId"] = serde_json::json!("other");
        assert!(serde_json::from_value::<SubmitRequest>(forged).is_err());
    }

    #[test]
    fn audio_follow_up_and_failure_without_audio_round_trip() {
        let request = SubmitRequest {
            request_id: "r".into(),
            endpoint_id: "speaker".into(),
            session: SessionSelection::Existing {
                thread_id: "thread".into(),
            },
            input: Input::Audio {
                audio: AudioReference {
                    uri: "meow-artifact://recording".into(),
                    mime_type: "audio/ogg".into(),
                    duration_ms: Some(1000),
                },
            },
            output: OutputOptions {
                format: OutputFormat::Audio,
                events: EventSelection::Final,
            },
        };
        let value = serde_json::to_value(&request).unwrap();
        assert_eq!(value["session"]["threadId"], "thread");
        assert_eq!(
            serde_json::from_value::<SubmitRequest>(value).unwrap(),
            request
        );
        let reply = ReplyRequest {
            delivery_id: "d".into(),
            request_id: "r".into(),
            thread_id: "thread".into(),
            endpoint_id: "speaker".into(),
            status: ResultStatus::Failed,
            expires_at_unix_ms: 1,
            text: None,
            audio: None,
            sequence: None,
            is_final: None,
        };
        let encoded = serde_json::to_value(&reply).unwrap();
        assert!(encoded.get("sequence").is_none());
        assert!(encoded.get("isFinal").is_none());
        assert_eq!(reply.effective_sequence(), 0);
        assert!(reply.effective_is_final());
        reply.validate_segment().unwrap();
        assert_eq!(
            serde_json::from_value::<ReplyRequest>(encoded).unwrap(),
            reply
        );
    }

    #[test]
    fn ordered_multi_segment_replies_validate_non_final_audio_invariants() {
        let seg0 = ReplyRequest {
            delivery_id: "d-0".into(),
            request_id: "r".into(),
            thread_id: "thread".into(),
            endpoint_id: "speaker".into(),
            status: ResultStatus::Completed,
            expires_at_unix_ms: 1000,
            text: Some("好的，已调至二十六度，".into()),
            audio: Some(AudioReference {
                uri: "meow-artifact://seg-0".into(),
                mime_type: "audio/wav".into(),
                duration_ms: Some(1200),
            }),
            sequence: Some(0),
            is_final: Some(false),
        };
        seg0.validate_segment()
            .expect("valid non-final audio segment");
        assert_eq!(seg0.effective_sequence(), 0);
        assert!(!seg0.effective_is_final());

        let mut missing_audio = seg0.clone();
        missing_audio.audio = None;
        assert!(missing_audio.validate_segment().is_err());

        let mut non_final_failure = seg0;
        non_final_failure.status = ResultStatus::Failed;
        assert!(non_final_failure.validate_segment().is_err());
    }

    #[test]
    fn segmented_reply_capability_flag_defaults_to_legacy_single_shot() {
        let empty = serde_json::Map::new();
        assert!(!supports_segmented_agent_reply(&empty));

        let mut wrong_type = serde_json::Map::new();
        wrong_type.insert(
            SEGMENTED_AGENT_REPLY_V1_DETAIL.into(),
            serde_json::json!("true"),
        );
        assert!(!supports_segmented_agent_reply(&wrong_type));

        let mut disabled = serde_json::Map::new();
        disabled.insert(
            SEGMENTED_AGENT_REPLY_V1_DETAIL.into(),
            serde_json::json!(false),
        );
        assert!(!supports_segmented_agent_reply(&disabled));

        let mut enabled = serde_json::Map::new();
        enabled.insert(
            SEGMENTED_AGENT_REPLY_V1_DETAIL.into(),
            serde_json::json!(true),
        );
        assert!(supports_segmented_agent_reply(&enabled));
    }
}
