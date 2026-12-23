//! Public App Facade entry points for the shared Artifact protocol.

pub use artifact_api::{
    ArtifactDelivery, ArtifactDeliveryOptions, ArtifactDeliveryRoute, ArtifactDeliveryTransport,
    ArtifactHttpsRoute, ArtifactNativeRoute, ArtifactProxyPolicy, ArtifactReference,
    ArtifactSessionAccess, ArtifactSessionSignalAction, ArtifactUri, CancelArtifactUploadRequest,
    CancelArtifactUploadResponse, CloseArtifactSessionRequest, CloseArtifactSessionResponse,
    CompleteArtifactUploadRequest, CompleteArtifactUploadResponse, DeleteArtifactRequest,
    ExternalResolveArtifactRequest, ImportArtifactRequest, ProxyArtifactMetadata,
    ProxyArtifactReference, PutArtifactRequest, PutArtifactResponse, RegisterArtifactProxyRequest,
    RegisterArtifactProxyResponse, RenewArtifactSessionRequest, RenewArtifactSessionResponse,
    ResolveArtifactRequest, ResolveArtifactResponse, SignalArtifactSessionRequest,
    SignalArtifactSessionResponse, StartArtifactUploadRequest, StartArtifactUploadResponse,
    StoredArtifactReference, StoredArtifactUri, StoredMediaReference,
    StoredResolveArtifactResponse,
};

/// Resolve an Artifact through the MeowLink-facing App Facade.
pub const RESOLVE_TARGET: &str = "/app/artifact/resolve";

/// Resolve a public HTTPS delivery URL through the cloud without replicating content.
pub const EXTERNAL_RESOLVE_TARGET: &str = "/app/artifact/external/resolve";

pub const PUT_TARGET: &str = "/app/artifact/put";
pub const IMPORT_TARGET: &str = "/app/artifact/import";

pub const DELETE_TARGET: &str = "/app/artifact/delete";

pub const UPLOAD_START_TARGET: &str = "/app/artifact/upload/start";
pub const UPLOAD_COMPLETE_TARGET: &str = "/app/artifact/upload/complete";
pub const UPLOAD_CANCEL_TARGET: &str = "/app/artifact/upload/cancel";

/// Renew a Hub-authoritative proxy playback/read session lease.
pub const SESSION_RENEW_TARGET: &str = "/app/artifact/session/renew";

/// Idempotently close a Hub-authoritative proxy playback/read session and cancel upstream reads.
pub const SESSION_CLOSE_TARGET: &str = "/app/artifact/session/close";

/// Exchange bounded direct-UDP Trickle ICE signaling with the Hub owning a proxy session.
pub const SESSION_SIGNAL_TARGET: &str = "/app/artifact/session/signal";

pub const READ_CANCEL_TARGET: &str = "/app/artifact/read/cancel";
pub const READ_PREPARE_TARGET: &str = "/app/artifact/read/prepare";

pub const REQUEST_TARGETS: &[&str] = &[
    RESOLVE_TARGET,
    EXTERNAL_RESOLVE_TARGET,
    PUT_TARGET,
    IMPORT_TARGET,
    DELETE_TARGET,
    UPLOAD_START_TARGET,
    UPLOAD_COMPLETE_TARGET,
    UPLOAD_CANCEL_TARGET,
    READ_CANCEL_TARGET,
    READ_PREPARE_TARGET,
    SESSION_RENEW_TARGET,
    SESSION_CLOSE_TARGET,
    SESSION_SIGNAL_TARGET,
];
