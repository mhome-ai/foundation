//! Host role adapter for a first local Hub. Driven only by the serialized
//! device engine, with its exact Plan, live grant and current trust snapshot.
//! No listener, background retry or inference of runtime access from binding.
use super::cloud_api_base;
use crate::secure_file::SecureFile;
use anyhow::{ensure, Context, Result};
use mhome_crypto::{
    custody::P256Signer, inspect_unverified_key_id, key_id, sign_jws_with, verify_jws,
};
use onboard_api::{authority::*, host::*, Environment, Hub, Plan, Product, PROTOCOL_VERSION};
use p256::ecdsa::VerifyingKey;
use rand::{rngs::OsRng, RngCore};
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Arc, time::Duration};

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
            .timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            product,
            signer,
            base,
            client,
            store: SecureFile::new(root.join("host-registration.json"))?,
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
            "Host registration failed ({})",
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
        let mut random = [0u8; 16];
        OsRng.try_fill_bytes(&mut random)?;
        let device_nonce = format!("{:032x}", u128::from_be_bytes(random));
        let reply: ChallengeReply = self
            .post(
                CHALLENGE_PATH,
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
            sign_jws_with(
                signer.as_ref(),
                POSSESSION_PROOF_TYPE,
                &PossessionProof {
                    protocol_version: PROTOCOL_VERSION,
                    challenge_digest: format!("{:x}", Sha256::digest(reply.challenge.as_bytes())),
                },
            )
        })
        .await??;
        valid_grant()?;
        valid_challenge()?;
        let receipt: HostRegistration = self
            .post(
                REGISTER_PATH,
                &RegisterHost {
                    product: &self.product,
                    authorization_proof,
                    nonce: &challenge.nonce,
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

    #[tokio::test]
    async fn readback_requires_the_exact_verified_registration_and_real_installed_key() -> Result<()>
    {
        let signer = Arc::new(new_key());
        let host = Identity {
            id: "host".into(),
            key_id: key_id(signer.verifying_key()),
        };
        let pod = Identity {
            id: "display".into(),
            key_id: key_id(new_key().verifying_key()),
        };
        let mut product = Product {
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
