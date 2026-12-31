//! Host role adapter for a first local Hub. Driven only by the serialized
//! device engine, with its exact Plan, live grant and current trust snapshot.
//! No listener, background retry or inference of runtime access from binding.
mod hub;
mod owner;
mod port;
use super::cloud_api_base;
use crate::secure_file::SecureFile;
use anyhow::{ensure, Context, Result};
use mhome_crypto::{
    custody::P256Signer, inspect_unverified_key_id, key_id, sign_jws_with, verify_jws,
};
use onboard_api::{authority::*, host::*, Environment, Hub, Plan, Product, PROTOCOL_VERSION};
pub use owner::ApplianceHost;
pub(super) use owner::LiveBinding;
use p256::ecdsa::VerifyingKey;
pub use port::{HostRequest, HostWorker};
use rand::{rngs::OsRng, RngCore};
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Arc, time::Duration};

const RECEIPT_FILE: &str = "host-registration.json";

fn verified<T: DeserializeOwned>(keys: &[VerifyingKey], purpose: &str, proof: &str) -> Result<T> {
    ensure!(proof.len() <= 8192, "oversized appliance authority proof");
    let kid = inspect_unverified_key_id(proof, purpose)?;
    let key = keys
        .iter()
        .find(|key| key_id(key) == kid)
        .context("missing trusted onboarding key")?;
    verify_jws(key, purpose, proof)
}

pub struct HostRegistrar {
    product: Product,
    signer: Arc<dyn P256Signer>,
    store: SecureFile<Option<HostRegistration>>,
    base: String,
    client: reqwest::Client,
}

impl HostRegistrar {
    /// Supply only the installed product declaration, configured issuer and
    /// installation-owned signer. Never accept these from a control request.
    pub fn open(
        root: &Path,
        api_base: &str,
        product: Product,
        signer: Arc<dyn P256Signer>,
    ) -> Result<Self> {
        let host = product.appliance_host().map_err(anyhow::Error::msg)?;
        let key = VerifyingKey::from_sec1_bytes(&signer.public_key_sec1())?;
        ensure!(key_id(&key) == host.key_id, "wrong appliance root");
        let base = cloud_api_base(api_base)?;
        ensure!(
            product.environment != Environment::Prod
                || reqwest::Url::parse(&base)?.scheme() == "https",
            "production appliance requires HTTPS"
        );
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            product,
            signer,
            base,
            client,
            store: SecureFile::new(root.join(RECEIPT_FILE))?,
        })
    }

    /// Only actual absence returns false. A damaged, substituted or unreadable
    /// record blocks this role. The engine must independently allow MO_HOST.
    pub async fn confirmed(&self, plan: &Plan) -> Result<bool> {
        self.receipt(plan, None).await
    }

    async fn receipt(&self, plan: &Plan, commit: Option<HostRegistration>) -> Result<bool> {
        plan.validate(&self.product).map_err(anyhow::Error::msg)?;
        ensure!(plan.hub == Hub::First, "expected first-Hub operation");
        let store = self.store.clone();
        let owner = self.signer.clone();
        let product = self.product.clone();
        let plan = plan.clone();
        tokio::task::spawn_blocking(move || {
            // Retain installation ownership until the private write and readback
            // finish even if the waiting network task is cancelled.
            let _lease = owner;
            if let Some(receipt) = commit {
                receipt
                    .validate(&product, &plan)
                    .map_err(anyhow::Error::msg)?;
                store.update(|saved| {
                    ensure!(
                        saved.as_ref() == Some(&receipt)
                            || (saved.is_none() && !store.path().try_exists()?),
                        "conflicting Host receipt"
                    );
                    *saved = Some(receipt);
                    Ok(())
                })?;
            }
            match store.read()? {
                Some(receipt) => {
                    receipt
                        .validate(&product, &plan)
                        .map_err(anyhow::Error::msg)?;
                    Ok(true)
                }
                None => {
                    ensure!(!store.path().try_exists()?, "invalid empty Host receipt");
                    Ok(false)
                }
            }
        })
        .await?
    }

    async fn post<T: DeserializeOwned>(&self, path: &str, request: &impl Serialize) -> Result<T> {
        let body = serde_json::to_vec(request)?;
        ensure!(body.len() <= 16384, "oversized Host request");
        let mut response = self
            .client
            .post(format!("{}{path}", self.base))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await?;
        ensure!(
            response.status() == reqwest::StatusCode::OK,
            "Appliance authorization failed ({})",
            response.status()
        );
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                bytes.len().saturating_add(chunk.len()) <= 16384,
                "oversized Host response"
            );
            bytes.extend_from_slice(&chunk);
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    async fn prove(
        &self,
        plan: &Plan,
        authorization_proof: &str,
        keys: &[VerifyingKey],
        grant: &OperationGrant,
        now_ms: &impl Fn() -> Result<u64>,
        target: Option<HubCandidate>,
    ) -> Result<(String, String)> {
        let valid_grant = || {
            grant
                .validate(&self.product, plan, now_ms()?)
                .map_err(anyhow::Error::msg)
        };
        valid_grant()?;
        let mut random = [0u8; 16];
        OsRng.try_fill_bytes(&mut random)?;
        let device_nonce = format!("{:032x}", u128::from_be_bytes(random));
        let reply: ChallengeReply = self
            .post(
                if target.is_some() {
                    HUB_CHALLENGE_PATH
                } else {
                    CHALLENGE_PATH
                },
                &HostChallenge {
                    product: &self.product,
                    authorization_proof,
                    device_nonce: &device_nonce,
                },
            )
            .await?;
        let challenge: AuthorityChallenge = verified(keys, CHALLENGE_PROOF_TYPE, &reply.challenge)?;
        let valid_challenge = || {
            challenge
                .validate(&self.product, plan, &device_nonce, now_ms()?)
                .map_err(anyhow::Error::msg)
        };
        valid_challenge()?;
        ensure!(
            challenge.expires_at_ms <= grant.expires_at_ms,
            "challenge outlives grant"
        );
        let signer = self.signer.clone();
        let proof = tokio::task::spawn_blocking(move || {
            let challenge_digest = format!("{:x}", Sha256::digest(reply.challenge.as_bytes()));
            match target {
                Some(candidate) => sign_jws_with(
                    signer.as_ref(),
                    HUB_SETUP_PROOF_TYPE,
                    &SetupProof {
                        protocol_version: PROTOCOL_VERSION,
                        challenge_digest,
                        candidate,
                    },
                ),
                None => sign_jws_with(
                    signer.as_ref(),
                    POSSESSION_PROOF_TYPE,
                    &PossessionProof {
                        protocol_version: PROTOCOL_VERSION,
                        challenge_digest,
                    },
                ),
            }
        })
        .await??;
        valid_grant()?;
        valid_challenge()?;
        Ok((challenge.nonce, proof))
    }

    /// Device owner only. Call for a fresh Hub action after the engine and
    /// role store both confirm this Host. Never retry a lost permit blindly.
    pub async fn authorize_first_hub(
        &self,
        plan: &Plan,
        authorization_proof: &str,
        keys: &[VerifyingKey],
        now_ms: impl Fn() -> Result<u64>,
        candidate: HubCandidate,
    ) -> Result<HubPermit> {
        candidate.validate().map_err(anyhow::Error::msg)?;
        let grant: OperationGrant = verified(keys, OPERATION_PROOF_TYPE, authorization_proof)?;
        ensure!(
            self.confirmed(plan).await?,
            "missing appliance registration"
        );
        let (nonce, proof) = self
            .prove(
                plan,
                authorization_proof,
                keys,
                &grant,
                &now_ms,
                Some(candidate),
            )
            .await?;
        let permit: HubPermit = self
            .post(
                HUB_INITIATE_PATH,
                &InitiateHub {
                    product: &self.product,
                    authorization_proof,
                    nonce: &nonce,
                    host_proof: &proof,
                },
            )
            .await?;
        grant
            .validate(&self.product, plan, now_ms()?)
            .map_err(anyhow::Error::msg)?;
        permit.validate().map_err(anyhow::Error::msg)?;
        Ok(permit)
    }

    /// Run once for an accepted Host action, including an explicit retry.
    /// Pass the live engine's trusted UTC clock, never controller timestamps.
    /// The caller owns the execution lease and must fence reset and stale
    /// action completions. No grant, challenge or private key is written here.
    pub async fn register(
        &mut self,
        plan: &Plan,
        authorization_proof: &str,
        keys: &[VerifyingKey],
        now_ms: impl Fn() -> Result<u64>,
    ) -> Result<()> {
        let grant: OperationGrant = verified(keys, OPERATION_PROOF_TYPE, authorization_proof)?;
        let valid_grant = || {
            grant
                .validate(&self.product, plan, now_ms()?)
                .map_err(anyhow::Error::msg)
        };
        valid_grant()?;
        if self.confirmed(plan).await? {
            return valid_grant();
        }
        valid_grant()?;
        let (nonce, proof) = self
            .prove(plan, authorization_proof, keys, &grant, &now_ms, None)
            .await?;
        let receipt: HostRegistration = self
            .post(
                REGISTER_PATH,
                &RegisterHost {
                    product: &self.product,
                    authorization_proof,
                    nonce: &nonce,
                    possession_proof: &proof,
                },
            )
            .await?;
        valid_grant()?;
        ensure!(
            self.receipt(plan, Some(receipt)).await?,
            "missing Host receipt after commit"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signatures::{new_key, sign_jws};
    use onboard_api::{Component, Identity, Network, NetworkOwner, Ownership, Role, Space};

    fn fixture(signer: &p256::ecdsa::SigningKey) -> (Product, Plan) {
        let host = Identity {
            id: "host".into(),
            key_id: key_id(signer.verifying_key()),
        };
        let pod = Identity {
            id: "display".into(),
            key_id: key_id(new_key().verifying_key()),
        };
        let product = Product {
            protocol_version: 1,
            ownership: Ownership::Space,
            environment: Environment::Dev,
            identity: host.clone(),
            generation: "ab".repeat(16),
            components: vec![
                Component {
                    role: Role::Pod,
                    identity: pod,
                },
                Component {
                    role: Role::Host,
                    identity: host.clone(),
                },
            ],
            network: Network {
                owner: NetworkOwner::External,
                lan: true,
                ble: false,
            },
            can_host_hub: true,
        };
        let plan = Plan {
            protocol_version: 1,
            operation_id: "11".repeat(16),
            generation: product.generation.clone(),
            descriptor_digest: product.digest().unwrap(),
            space: Space {
                tenant_id: "mlink".into(),
                space_id: "home".into(),
            },
            hub: Hub::First,
        };
        (product, plan)
    }

    #[tokio::test]
    async fn engine_preflight_checks_both_role_stores_and_excludes_client_claims() -> Result<()> {
        use super::super::{Authority, StateAccess};
        use core_api::{
            device_binding::DeviceComponentIdentity, host::access::ChallengeRequest,
            runtime_space::SpaceIdentity, RuntimeEnv,
        };
        use std::sync::atomic::{AtomicBool, Ordering};
        let signer = Arc::new(new_key());
        let (product, plan) = fixture(&signer);
        let screen = product.components[0].identity.clone();
        let dir = tempfile::tempdir()?;
        let base = "http://127.0.0.1:1";
        let path = dir.path().join("host");
        let available = Arc::new(AtomicBool::new(true));
        let reader = available.clone();
        let actual = screen.clone();
        let mut driver = ApplianceHost::open(
            path.clone(),
            "host".into(),
            RuntimeEnv::Dev,
            base,
            signer.clone(),
            StateAccess::Initialize,
            move || {
                ensure!(reader.load(Ordering::Relaxed), "screen unavailable");
                Ok(actual.clone())
            },
        )
        .await?;
        let authority = driver.authority();
        assert!(authority.runtime_policy().is_err());
        assert!(!driver.inspect(&product, Some(&plan))?);
        driver.publish(&product, None)?;
        assert_eq!(authority.runtime_policy()?, None);
        let mut wrong = product.clone();
        wrong.components[0].identity.id = "changed".into();
        assert!(driver.inspect(&wrong, None).is_err());
        available.store(false, Ordering::Relaxed);
        assert!(driver.inspect(&product, Some(&plan)).is_err());
        available.store(true, Ordering::Relaxed);
        // Even a real Client file with matching installed keys is not an
        // authorization source for the engine-owned Host.
        let file = dir.path().join("screen/binding.json");
        let client = crate::device_binding::Writer::new(file.clone())?;
        let binding = client.initialize(
            RuntimeEnv::Dev,
            DeviceComponentIdentity {
                id: screen.id,
                key_id: screen.key_id,
            },
            Some(authority.component_identity()),
        )?;
        client.bind_verified(
            &binding,
            SpaceIdentity {
                tenant_id: "mlink".into(),
                space_id: "home".into(),
            },
        )?;
        assert_eq!(authority.runtime_policy()?, None);
        assert!(authority.request_device_reset().await.is_err());
        let claim = core_api::host::access::ClaimRequest {
            env: RuntimeEnv::Dev,
            proof: String::new(),
            exchange_key: crate::signatures::random_id(),
            claim_token: None,
        };
        assert!(authority.verify_device_claim(&claim).await.is_err());
        assert!(authority.device_claim_receipt(&claim).await.is_err());
        assert!(authority.complete_claim(claim).await.is_err());
        let request = ChallengeRequest {
            probe_id: crate::signatures::random_id(),
            exchange_key_hash: Some(crate::signatures::random_id()),
        };
        assert!(authority.challenge("host".into(), request).await.is_err());
        assert!(Authority::open_dependent(
            path.clone(),
            "host".into(),
            RuntimeEnv::Dev,
            base,
            file,
            signer,
            StateAccess::Open
        )
        .await
        .is_err());
        assert!(driver.publish(&product, Some(&plan)).is_err());
        assert!(authority.runtime_policy().is_err());
        std::fs::remove_file(path.join("identity.json"))?;
        assert!(driver.inspect(&product, Some(&plan)).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn runtime_access_follows_ready_role_without_a_gap_on_healthy_recheck() -> Result<()> {
        use crate::authority::{
            keys::{unix_seconds, KeySnapshot},
            tests::{cloud_key, node_challenge},
            Authority, StateAccess,
        };
        use crate::signatures::random_id;
        use core_api::{
            host::{
                access::*,
                auth::{SigningKeySet, SigningKeyStatus},
            },
            runtime_space::SpaceIdentity,
            RuntimeEnv,
        };
        use std::sync::{OnceLock, Weak};
        let signer = Arc::new(new_key());
        let (product, plan) = fixture(&signer);
        let screen = product.components[0].identity.clone();
        let dir = tempfile::tempdir()?;
        let issuer = new_key();
        let now = unix_seconds();
        crate::secure_file::write_private_export(
            &dir.path().join("signing-keys.json"),
            &serde_json::to_vec(&KeySnapshot {
                key_set: Some(SigningKeySet {
                    version: 1,
                    keys: vec![cloud_key(&issuer, SigningKeyStatus::Active)],
                }),
                checked_at: now,
            })?,
        )?;
        // Query policy inside the actual display read. This deterministically
        // observes any temporary revocation during a healthy READY refresh.
        let during = Arc::new(OnceLock::<Weak<Authority>>::new());
        let monitor = during.clone();
        let mut driver = ApplianceHost::open(
            dir.path().into(),
            "host".into(),
            RuntimeEnv::Dev,
            "http://127.0.0.1:1",
            signer,
            StateAccess::Initialize,
            move || {
                if let Some(reader) = monitor.get() {
                    ensure!(
                        reader.upgrade().unwrap().runtime_policy()?.is_some(),
                        "healthy Host suspended"
                    );
                }
                Ok(screen.clone())
            },
        )
        .await?;
        let host = driver.authority();
        driver.inspect(&product, Some(&plan))?;
        driver.publish(&product, None)?;
        let access = AccessClaims {
            iss: CLOUD_ISSUER.into(),
            aud: ACCESS_AUDIENCE.into(),
            sub: "owner".into(),
            jti: random_id(),
            iat: now,
            exp: now + 300,
            binding: AccessBinding {
                host_id: "host".into(),
                host_key_id: host.component_identity().key_id,
                env: RuntimeEnv::Dev,
                generation: plan.generation.clone(),
                user_id: "owner".into(),
                space: Some(SpaceIdentity {
                    tenant_id: plan.space.tenant_id.clone(),
                    space_id: plan.space.space_id.clone(),
                }),
            },
            permissions: [Permission::ManageRuntime].into(),
        };
        let token = sign_jws(&issuer, ACCESS_TYPE, &access)?;
        let mut challenge = node_challenge();
        challenge.hello.env = RuntimeEnv::Dev;
        challenge.hello.tenant_id = plan.space.tenant_id.clone();
        challenge.hello.space_id = plan.space.space_id.clone();
        let check = || async {
            let permitted = host
                .authenticate(&token, Permission::ManageRuntime)
                .await
                .is_ok();
            let proof = host
                .node_connection_proof("mac", &challenge.hello.manifest_sha256, challenge.clone())
                .await;
            (permitted, proof.is_ok())
        };
        assert_eq!(check().await, (false, false));
        let receipt = HostRegistration {
            host: product.appliance_host().unwrap().clone(),
            plan: plan.clone(),
        };
        driver.registrar()?.receipt(&plan, Some(receipt)).await?;
        assert_eq!(check().await, (false, false));
        driver.publish(&product, Some(&plan))?;
        assert_eq!(check().await, (true, true));
        during.set(Arc::downgrade(&host)).unwrap();
        driver.publish(&product, Some(&plan))?;
        driver.suspend()?;
        assert_eq!(check().await, (false, false));
        Ok(())
    }

    #[tokio::test]
    async fn setup_rejects_invalid_authority_candidate_and_missing_receipt_before_http(
    ) -> Result<()> {
        let signer = Arc::new(new_key());
        let (product, plan) = fixture(&signer);
        let dir = tempfile::tempdir()?;
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let base = format!("http://{}/api/v1", listener.local_addr()?);
        let owner = HostRegistrar::open(dir.path(), &base, product.clone(), signer)?;
        let issuer = new_key();
        let trusted = [*issuer.verifying_key()];
        const NOW: u64 = 1_800_000_000_123;
        let grant = sign_jws(
            &issuer,
            OPERATION_PROOF_TYPE,
            &OperationGrant {
                protocol_version: 1,
                iss: OPERATION_ISSUER.into(),
                aud: OPERATION_AUDIENCE.into(),
                sub: "creator".into(),
                jti: "af".repeat(16),
                environment: product.environment,
                product: product.identity.clone(),
                plan: plan.clone(),
                issued_at_ms: NOW - 60_000,
                expires_at_ms: NOW + 60_000,
            },
        )?;
        let candidate = || HubCandidate {
            candidate_fingerprint: "ab".repeat(32),
            client_nonce: "11111111-2222-4333-8444-555555555555".into(),
            hub_type: "linux".into(),
        };
        assert!(owner
            .authorize_first_hub(&plan, &grant, &trusted, || Ok(NOW), candidate())
            .await
            .is_err());
        owner
            .receipt(
                &plan,
                Some(HostRegistration {
                    host: product.appliance_host().unwrap().clone(),
                    plan: plan.clone(),
                }),
            )
            .await?;
        for (keys, time, target) in [
            (&trusted[..], 0, candidate()),
            (&trusted[..], NOW + 60_000, candidate()),
            (&[][..], NOW, candidate()),
            (
                &trusted[..],
                NOW,
                HubCandidate {
                    client_nonce: String::new(),
                    ..candidate()
                },
            ),
        ] {
            assert!(owner
                .authorize_first_hub(&plan, &grant, keys, || Ok(time), target)
                .await
                .is_err());
        }
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        Ok(())
    }

    #[tokio::test]
    async fn readback_requires_the_exact_verified_registration_and_real_installed_key() -> Result<()>
    {
        let signer = Arc::new(new_key());
        let (mut product, plan) = fixture(&signer);
        let host = product.appliance_host().unwrap().clone();
        let root = tempfile::tempdir()?;
        let base = "http://127.0.0.1:1/api/v1";
        let open = || HostRegistrar::open(root.path(), base, product.clone(), signer.clone());
        let mut owner = open()?;
        assert!(!owner.confirmed(&plan).await?);
        let mut wrong = HostRegistration {
            host: host.clone(),
            plan: plan.clone(),
        };
        wrong.plan.space.space_id = "other".into();
        assert!(owner.receipt(&plan, Some(wrong)).await.is_err());
        assert!(!owner.confirmed(&plan).await?);
        let receipt = HostRegistration {
            host,
            plan: plan.clone(),
        };
        assert!(owner.receipt(&plan, Some(receipt)).await?);
        let mut other = plan.clone();
        other.operation_id = "22".repeat(16);
        assert!(open()?.confirmed(&other).await.is_err());
        assert!(open()?.confirmed(&plan).await?);
        // Even local reconciliation is not a new approval.
        let issuer = new_key();
        const NOW: u64 = 1_800_000_000_123;
        let mut grant = OperationGrant {
            protocol_version: 1,
            iss: OPERATION_ISSUER.into(),
            aud: OPERATION_AUDIENCE.into(),
            sub: "creator".into(),
            jti: "af".repeat(16),
            environment: product.environment,
            product: product.identity.clone(),
            plan: plan.clone(),
            issued_at_ms: NOW - 60_000,
            expires_at_ms: NOW - 1,
        };
        let trusted = [*issuer.verifying_key()];
        let expired = sign_jws(&issuer, OPERATION_PROOF_TYPE, &grant)?;
        assert!(owner
            .register(&plan, &expired, &trusted, || Ok(NOW))
            .await
            .is_err());
        grant.expires_at_ms = NOW + 60_000;
        let live = sign_jws(&issuer, OPERATION_PROOF_TYPE, &grant)?;
        assert!(owner.register(&plan, &live, &[], || Ok(NOW)).await.is_err());
        assert!(owner
            .register(&plan, &live, &trusted, || Ok(0))
            .await
            .is_err());
        owner.register(&plan, &live, &trusted, || Ok(NOW)).await?;
        std::fs::write(owner.store.path(), b"null")?;
        assert!(open()?.confirmed(&plan).await.is_err());
        assert!(owner
            .register(&plan, &live, &trusted, || Ok(NOW))
            .await
            .is_err());
        product.environment = Environment::Prod;
        assert!(HostRegistrar::open(root.path(), base, product.clone(), signer).is_err());
        product.components[0].identity.key_id = product.identity.key_id.clone();
        assert!(product.appliance_host().is_err());
        Ok(())
    }
}
