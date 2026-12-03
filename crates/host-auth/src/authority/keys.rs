use crate::secure_file::SecureFile;
use anyhow::{Context, Result};
use core_api::host::auth::{SigningKeySet, KEY_REFRESH_INTERVAL_SECONDS};
use mhome_crypto::custody::P256Signer;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct KeySnapshot {
    pub key_set: Option<SigningKeySet>,
    pub checked_at: u64,
}
struct RefreshState {
    retry_at: tokio::time::Instant,
    failures: u32,
}
/// One cloud key cache. Both the scheduler and unknown-kid path share this object.
pub struct KeyCache {
    endpoint: reqwest::Url,
    store: SecureFile<KeySnapshot>,
    client: reqwest::Client,
    refresh: Arc<Mutex<RefreshState>>,
    snapshot: Arc<RwLock<KeySnapshot>>,
    owner: Arc<dyn P256Signer>,
}
impl KeyCache {
    /// The supplied handle retains the product's installation owner lease, even
    /// when a cancelled refresh still has a durable write in progress.
    pub fn new(api_base: &str, path: PathBuf, owner: Arc<dyn P256Signer>) -> Result<Self> {
        let api_base = super::cloud_api_base(api_base)?;
        let endpoint = reqwest::Url::parse(&format!("{api_base}/host/auth/keys"))?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()?;
        let store = SecureFile::<KeySnapshot>::new(path)?;
        let saved = store.read()?;
        if let Some(set) = &saved.key_set {
            set.validate_update(None).map_err(anyhow::Error::msg)?;
        }
        let snapshot = Arc::new(RwLock::new(saved));
        Ok(Self {
            endpoint,
            store,
            snapshot,
            client,
            refresh: Arc::new(Mutex::new(RefreshState {
                retry_at: tokio::time::Instant::now(),
                failures: 0,
            })),
            owner,
        })
    }
    pub async fn snapshot(&self) -> Result<KeySnapshot> {
        self.snapshot
            .read()
            .map(|snapshot| snapshot.clone())
            .map_err(|_| anyhow::anyhow!("Host key cache unavailable"))
    }
    /// Unknown kid is a hint, not a new URL or a reason to erase current trust.
    pub async fn refresh(&self, unknown_kid: Option<&str>) -> Result<KeySnapshot> {
        // Known keys never wait for a cloud refresh or perform filesystem I/O.
        let current = self.snapshot().await?;
        if unknown_kid.is_some_and(|kid| {
            current
                .key_set
                .as_ref()
                .is_some_and(|set| set.keys.iter().any(|k| k.kid == kid))
        }) {
            return Ok(current);
        }
        let mut gate = self.refresh.clone().lock_owned().await;
        let current = self.snapshot().await?;
        let known = unknown_kid.is_some_and(|kid| {
            current
                .key_set
                .as_ref()
                .is_some_and(|set| set.keys.iter().any(|k| k.kid == kid))
        });
        let now = unix_seconds();
        let fresh = current.key_set.is_some()
            && now >= current.checked_at
            && now - current.checked_at < KEY_REFRESH_INTERVAL_SECONDS;
        if known || (unknown_kid.is_none() && fresh) || tokio::time::Instant::now() < gate.retry_at
        {
            return Ok(current);
        }
        let fetched = self.fetch().await;
        let fetched = match fetched {
            Ok(set) => set,
            Err(error) => {
                gate.failures = gate.failures.saturating_add(1);
                let backoff = (30_u64.saturating_mul(1 << gate.failures.min(6))).min(1800);
                gate.retry_at = tokio::time::Instant::now() + Duration::from_secs(backoff);
                return Err(error);
            }
        };
        let store = self.store.clone();
        let cached = self.snapshot.clone();
        let owner = self.owner.clone();
        // Re-read under the cross-process lock: another Host may have published a newer set.
        tokio::task::spawn_blocking(move || {
            let _owner = owner;
            // Cancellation cannot allow a later refresh to overtake publication
            // of this durable snapshot into memory or release installation ownership.
            let updated = (|| {
                let updated = store.update(|snapshot| {
                    fetched
                        .validate_update(snapshot.key_set.as_ref())
                        .map_err(anyhow::Error::msg)?;
                    snapshot.key_set = Some(fetched);
                    snapshot.checked_at = unix_seconds();
                    Ok(snapshot.clone())
                })?;
                *cached
                    .write()
                    .map_err(|_| anyhow::anyhow!("Host key cache unavailable"))? = updated.clone();
                Ok::<_, anyhow::Error>(updated)
            })();
            // Malformed or rolled-back responses get the same cooldown as valid unknown IDs.
            gate.retry_at = tokio::time::Instant::now() + Duration::from_secs(60);
            if updated.is_ok() {
                gate.failures = 0;
            }
            updated
        })
        .await?
    }
    async fn fetch(&self) -> Result<SigningKeySet> {
        let mut response = self
            .client
            .get(self.endpoint.clone())
            .send()
            .await?
            .error_for_status()?;
        anyhow::ensure!(
            response.status().is_success(),
            "unexpected key endpoint response"
        );
        const LIMIT: usize = 256 * 1024;
        anyhow::ensure!(
            response.content_length().unwrap_or(0) <= LIMIT as u64,
            "key set exceeds size limit"
        );
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            anyhow::ensure!(
                body.len().saturating_add(chunk.len()) <= LIMIT,
                "key set exceeds size limit"
            );
            body.extend_from_slice(&chunk);
        }
        let set: SigningKeySet =
            serde_json::from_slice(&body).context("invalid Host signing key response")?;
        set.validate_update(None).map_err(anyhow::Error::msg)?;
        Ok(set)
    }
    pub fn spawn(self: Arc<Self>, stop: CancellationToken) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _=stop.cancelled()=>break,
                    result=self.refresh(None)=>if let Err(error)=result { tracing::warn!(error=%error,"Host signing key refresh failed; retaining established offline trust"); }
                }
                // Only a local due-time check each minute. Successful cloud checks are 24h apart.
                tokio::select! { _=stop.cancelled()=>break, _=tokio::time::sleep(Duration::from_secs(60))=>{} }
            }
        })
    }
}
pub fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fs2::FileExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test(flavor = "current_thread")]
    async fn cancelled_refresh_keeps_owner_and_serialization_until_snapshot_is_published() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("signing-keys.json");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let public = crate::signatures::new_key();
        let (x, y) = mhome_crypto::public_coordinates(public.verifying_key());
        let set = SigningKeySet {
            version: 1,
            keys: vec![core_api::host::auth::SigningKey {
                kid: mhome_crypto::key_id(public.verifying_key()),
                status: core_api::host::auth::SigningKeyStatus::Active,
                x,
                y,
            }],
        };
        let body = serde_json::to_string(&set).unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            assert!(stream.read(&mut request).await.unwrap() > 0);
            let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            stream.write_all(response.as_bytes()).await.unwrap();
        });
        let owner: Arc<dyn P256Signer> = Arc::new(crate::signatures::new_key());
        let weak_owner = Arc::downgrade(&owner);
        let cache = Arc::new(KeyCache::new(&endpoint, path.clone(), owner).unwrap());
        // Pause the real persistence path after its network response, without
        // replacing either HTTP decoding or the atomic snapshot writer.
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))
            .unwrap();
        lock.lock_exclusive().unwrap();
        let started = cache.clone();
        let refresh = tokio::spawn(async move { started.refresh(None).await });
        tokio::time::timeout(Duration::from_secs(2), async {
            while weak_owner.strong_count() < 2 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        refresh.abort();
        assert!(matches!(refresh.await, Err(error) if error.is_cancelled()));
        assert!(cache.refresh.try_lock().is_err());
        assert!(cache.snapshot().await.unwrap().key_set.is_none());
        drop(cache);
        assert_eq!(weak_owner.strong_count(), 1);
        FileExt::unlock(&lock).unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while weak_owner.strong_count() != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let saved: KeySnapshot = crate::secure_file::read_snapshot(&path).unwrap();
        assert_eq!(saved.key_set, Some(set));
        server.await.unwrap();
    }
}
