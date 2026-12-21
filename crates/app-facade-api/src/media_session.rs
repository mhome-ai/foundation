//! Public live-media session Facade contracts (standard Twin and Playground adapter).
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DESCRIBE_TARGET: &str = "/app/media/session/describe";
pub const PREPARE_TARGET: &str = "/app/media/session/prepare";
pub const OPEN_TARGET: &str = "/app/media/session/open";
pub const CANDIDATES_ADD_TARGET: &str = "/app/media/session/candidates/add";
pub const CANDIDATES_GET_TARGET: &str = "/app/media/session/candidates/get";
pub const CLOSE_TARGET: &str = "/app/media/session/close";

pub const TARGETS: &[&str] = &[
    DESCRIBE_TARGET,
    PREPARE_TARGET,
    OPEN_TARGET,
    CANDIDATES_ADD_TARGET,
    CANDIDATES_GET_TARGET,
    CLOSE_TARGET,
];

pub const PLAYGROUND_DESCRIBE_TARGET: &str = "/app/playground/media/session/describe";
pub const PLAYGROUND_PREPARE_TARGET: &str = "/app/playground/media/session/prepare";
pub const PLAYGROUND_OPEN_TARGET: &str = "/app/playground/media/session/open";
pub const PLAYGROUND_CANDIDATES_ADD_TARGET: &str = "/app/playground/media/session/candidates/add";
pub const PLAYGROUND_CANDIDATES_GET_TARGET: &str = "/app/playground/media/session/candidates/get";
pub const PLAYGROUND_CLOSE_TARGET: &str = "/app/playground/media/session/close";

pub const PLAYGROUND_TARGETS: &[&str] = &[
    PLAYGROUND_DESCRIBE_TARGET,
    PLAYGROUND_PREPARE_TARGET,
    PLAYGROUND_OPEN_TARGET,
    PLAYGROUND_CANDIDATES_ADD_TARGET,
    PLAYGROUND_CANDIDATES_GET_TARGET,
    PLAYGROUND_CLOSE_TARGET,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    Audio,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioDuplexMode {
    HalfDuplex,
    FullDuplex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IceCandidateMode {
    Trickle,
    CompleteSdp,
}

/// Structural live-media entry-point availability derived from internal support without probing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaEligibility {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_video: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_audio: Option<bool>,
}

impl MediaEligibility {
    pub fn is_empty(&self) -> bool {
        self.live_video.is_none() && self.listen_audio.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DescribeMediaInput {
    pub device_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DescribeMediaOutput {
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supported_receive_media: Option<Vec<MediaKind>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supported_send_media: Option<Vec<MediaKind>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_duplex_mode: Option<AudioDuplexMode>,
    pub supports_video_transcode: bool,
    pub candidate_mode: IceCandidateMode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrepareMediaSessionInput {
    pub device_id: String,
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_video_transcode: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_max_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_max_height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_max_frame_rate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_target_bitrate_bps: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_max_bitrate_bps: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrepareMediaSessionOutput {
    pub session_handle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_channel: Option<String>,
    pub candidate_mode: IceCandidateMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supported_receive_media: Option<Vec<MediaKind>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supported_send_media: Option<Vec<MediaKind>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_duplex_mode: Option<AudioDuplexMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenMediaSessionInput {
    pub session_handle: String,
    pub offer_sdp: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenMediaSessionOutput {
    pub answer_sdp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_video: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddMediaCandidatesInput {
    pub session_handle: String,
    pub candidate: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdp_mid: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddMediaCandidatesOutput {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetMediaCandidatesInput {
    pub session_handle: String,
    pub index: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaIceCandidate {
    pub candidate: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdp_mid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetMediaCandidatesOutput {
    pub candidates: Vec<MediaIceCandidate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CloseMediaSessionInput {
    pub session_handle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CloseMediaSessionOutput {
    pub closed: bool,
}
