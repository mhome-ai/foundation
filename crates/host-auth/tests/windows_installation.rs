#![cfg(all(windows, feature = "installation"))]

// Compile the consumer's entry points even when a platform cfg accidentally
// excludes all of the corresponding in-module tests.
use core_api::RuntimeEnv;
use host_auth::{installation::HostIdentity, tls::broker::SigningBroker};

#[tokio::test]
async fn rejects_unknown_host_and_duplicate_broker_owner() {
    let dir = tempfile::tempdir().unwrap();
    assert!(HostIdentity::acquire_windows(dir.path(), "unknown-host", RuntimeEnv::Dev).is_err());
    assert!(!dir.path().join("security").exists());

    let path = dir.path().join("tls.sock");
    let key = std::sync::Arc::new(host_auth::signatures::new_key());
    let broker = SigningBroker::bind(&path, key.clone()).unwrap();
    assert!(SigningBroker::bind(&path, key.clone()).is_err());
    broker.shutdown().await.unwrap();
    SigningBroker::bind(&path, key)
        .unwrap()
        .shutdown()
        .await
        .unwrap();
}
