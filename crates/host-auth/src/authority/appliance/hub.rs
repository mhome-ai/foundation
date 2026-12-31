//! One explicit device-owned Hub step. Only the supervisor supplies the local
//! service port. Never probe a discovered address or replace a pending setup.
use super::*;
use crate::{commission::verify_core_challenge, signatures::public_key, tls::PeerPin};
use core_api::{
    host::auth::PublicKey,
    runtime_space::{RuntimeSpacePolicy, SpaceIdentity},
    RuntimeEnv,
};
use serde::Deserialize;
use serde_json::{json, Value};
use zeroize::Zeroize;

const LOCAL_PROOF: &str = "meow-onboard-local-hub+jws";
const READ: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "camelCase", deny_unknown_fields)]
enum Observation {
    Empty,
    Pending,
    Ready {
        #[serde(rename = "hubId")]
        id: String,
    },
    Active {
        #[serde(rename = "hubId")]
        id: String,
    },
}

pub(super) enum Progress {
    Pending,
    Local(String),
    Active(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Pairing {
    pairing_session_id: String,
    pairing_code: String,
    expires_in: u64,
}
impl Drop for Pairing {
    fn drop(&mut self) {
        self.pairing_code.zeroize();
    }
}

struct Core<'a> {
    issuer: &'a HostRegistrar,
    port: u16,
    client: reqwest::Client,
    peer: PublicKey,
    env: RuntimeEnv,
}

fn local_client(peer: &PublicKey) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .use_preconfigured_tls(PeerPin::trusted(peer.clone())?.config())
        .build()?)
}

impl Core<'_> {
    async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        request: &impl Serialize,
        timeout: Duration,
    ) -> Result<T> {
        let mut reply = self
            .client
            .post(format!("https://127.0.0.1:{}{path}", self.port))
            .timeout(timeout)
            .json(request)
            .send()
            .await?;
        ensure!(
            reply.status() == reqwest::StatusCode::OK,
            "Local Core request failed"
        );
        let mut body = zeroize::Zeroizing::new(Vec::new());
        while let Some(chunk) = reply.chunk().await? {
            ensure!(
                chunk.len() <= 16384usize.saturating_sub(body.len()),
                "Oversized Core reply"
            );
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body).map_err(|_| anyhow::anyhow!("Invalid Core reply"))
    }

    async fn observe(
        &self,
        plan: &Plan,
        confirmation: Option<(&str, &str)>,
        now: u64,
    ) -> Result<(Observation, Value)> {
        let product = &self.issuer.product;
        let host = product.appliance_host().map_err(anyhow::Error::msg)?;
        let nonce = uuid::Uuid::new_v4().to_string();
        // A public challenge never carries a binding. A private read is signed
        // by the installation, and only a second read can ask for activation.
        let signer = self.issuer.signer.clone();
        let claims = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "issuedAtMs": now,
            "nonce": nonce,
            "product": product,
            "plan": plan,
            "confirm": confirmation.map(|(id, grant)| json!({"hubId": id, "authorizationProof": grant})),
        });
        let proof = tokio::task::spawn_blocking(move || {
            sign_jws_with(signer.as_ref(), LOCAL_PROOF, &claims)
        })
        .await??;
        let reply: Value = self
            .post(
                "/commission/challenge",
                &json!({"env":self.env,"nonce":nonce,"firstHubProof":proof}),
                READ,
            )
            .await?;
        let single = RuntimeSpacePolicy::Single {
            space: SpaceIdentity {
                tenant_id: plan.space.tenant_id.clone(),
                space_id: plan.space.space_id.clone(),
            },
        };
        verify_core_challenge(&reply, &self.peer, &host.id, self.env, &single, &nonce)
            .map_err(anyhow::Error::msg)?;
        let observation = serde_json::from_value(reply["firstHub"].clone())
            .map_err(|_| anyhow::anyhow!("Missing or invalid first-Hub observation"))?;
        Ok((observation, reply))
    }

    async fn start(&self, challenge: &Value, permit: &HubPermit, pair: &Pairing) -> Result<()> {
        let request = json!({
            "env": self.env,
            "setupToken": permit.setup_token,
            "commissionSessionId": permit.commission_session_id,
            "commissionSessionSecret": permit.commission_session_secret,
            "candidateFingerprint": challenge["fingerprint"],
            "clientNonce": challenge["nonce"],
            "challengeSignature": challenge["signature"],
            "pairingSessionId": pair.pairing_session_id,
            "pairingCode": pair.pairing_code,
        });
        let result: Value = self
            .post("/setup/start", &request, Duration::from_secs(600))
            .await?;
        ensure!(
            result["ok"] == true && result["state"] == "completion_pending",
            "Unconfirmed Core setup"
        );
        Ok(())
    }
}

impl HostRegistrar {
    pub(super) async fn drive_hub(
        &mut self,
        plan: &Plan,
        proof: &str,
        keys: &[VerifyingKey],
        now: impl Fn() -> Result<u64>,
        port: u16,
        known: Option<&str>,
    ) -> Result<Progress> {
        ensure!(port != 0 && self.confirmed(plan).await?, "Host not ready");
        let grant: OperationGrant = verified(keys, OPERATION_PROOF_TYPE, proof)?;
        let valid = || -> Result<u64> {
            let time = now()?;
            grant
                .validate(&self.product, plan, time)
                .map_err(anyhow::Error::msg)?;
            Ok(time)
        };
        let env = match self.product.environment {
            Environment::Prod => RuntimeEnv::Prod,
            Environment::Dev => RuntimeEnv::Dev,
            Environment::E2e => RuntimeEnv::E2e,
        };
        let peer = public_key(&VerifyingKey::from_sec1_bytes(
            &self.signer.public_key_sec1(),
        )?);
        let client = local_client(&peer)?;
        let core = Core {
            issuer: self,
            port,
            client,
            peer,
            env,
        };
        let (state, challenge) = core
            .observe(plan, known.map(|id| (id, proof)), valid()?)
            .await?;
        valid()?;
        match (known, state) {
            (Some(id), Observation::Active { id: confirmed }) if id == confirmed => {
                return Ok(Progress::Active(confirmed))
            }
            (None, Observation::Ready { id }) => return Ok(Progress::Local(id)),
            (None, Observation::Pending) => return Ok(Progress::Pending),
            (None, Observation::Empty) => {}
            _ => anyhow::bail!("Hub identity or activation changed"),
        }
        let candidate = HubCandidate {
            candidate_fingerprint: challenge["fingerprint"]
                .as_str()
                .context("Missing fingerprint")?
                .into(),
            client_nonce: challenge["nonce"].as_str().context("Missing nonce")?.into(),
            hub_type: "local".into(),
        };
        let pair: Pairing = core
            .post(
                "/commission/pairing/start",
                &json!({"env":env,"candidateFingerprint":candidate.candidate_fingerprint}),
                READ,
            )
            .await?;
        ensure!(
            !pair.pairing_session_id.is_empty()
                && pair.expires_in > 0
                && pair.pairing_code.len() == 6
                && pair.pairing_code.bytes().all(|b| b.is_ascii_digit()),
            "Invalid local pairing"
        );
        // Only the existing create-only manager can establish remote absence.
        // It rejects pending, committed and replacement targets before issuance.
        let permit = self
            .authorize_first_hub(plan, proof, keys, &now, candidate)
            .await?;
        valid()?;
        core.start(&challenge, &permit, &pair).await?;
        let id = permit.hub_id.clone();
        drop(permit);
        drop(pair);
        // The start has already committed. A slow install can outlive its
        // grant. Read the local result without sending any grant or new write.
        let time = now()?;
        ensure!(time != 0, "Missing local clock");
        let (observed, _) = core.observe(plan, None, time).await?;
        match observed {
            Observation::Ready { id: local } if local == id => Ok(Progress::Local(local)),
            Observation::Pending => Ok(Progress::Pending),
            _ => anyhow::bail!("Unconfirmed installed Hub"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        signatures::new_key,
        tls::{certificate, server_config},
    };
    use std::sync::Arc;

    #[tokio::test]
    async fn local_client_rejects_another_installation_before_sending_requests() {
        let (cert, key) = certificate(&new_key()).unwrap();
        let config = server_config(cert.as_bytes(), key.as_bytes()).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let tls = tokio_rustls::TlsAcceptor::from(Arc::new(config));
            assert!(tls.accept(stream).await.is_err());
        });
        let error = local_client(&public_key(new_key().verifying_key()))
            .unwrap()
            .post(format!("https://{address}/commission/challenge"))
            .timeout(Duration::from_secs(3))
            .send()
            .await
            .unwrap_err();
        assert!(error.is_connect());
        tokio::time::timeout(Duration::from_secs(3), server)
            .await
            .unwrap()
            .unwrap();
    }
}
