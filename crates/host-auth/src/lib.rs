//! Shared Host authentication rules and optional pinned LAN TLS transport.
pub mod access;
pub mod commission;
pub mod node_connection;
pub mod plugin_move;
pub mod policy;
pub mod signatures;

#[cfg(feature = "storage-local")]
pub mod storage_grants;

#[cfg(all(feature = "storage-local", unix))]
pub mod storage_local;

#[cfg(feature = "tls")]
pub mod tls;

#[cfg(feature = "file-gateway")]
mod content_headers;
#[cfg(feature = "file-gateway")]
pub mod file_gateway;

#[cfg(feature = "p2p-transport")]
pub mod p2p_transport;

#[cfg(feature = "direct-content")]
pub mod direct_content;

#[cfg(feature = "authority")]
pub mod authority;
#[cfg(feature = "local-state")]
pub mod device_binding;
#[cfg(feature = "local-state")]
pub mod secure_file;
#[cfg(feature = "local-state")]
pub mod service_control;
#[cfg(all(feature = "local-state", windows))]
pub mod windows_security;

#[cfg(all(
    feature = "installation",
    any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        windows
    )
))]
pub mod installation;
