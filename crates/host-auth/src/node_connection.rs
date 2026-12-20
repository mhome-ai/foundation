//! One challenge per physical connection. No global cache, wire-selected connection
//! keys, token authorization or session replacement in this layer.
use crate::signatures::{key_id, random_id, verifying_key};
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use core_api::{
    host::auth::PublicKey,
    node::connection::{Challenge, Hello, HelloResponse, Role, Signer, Version},
    NodeAuthRequest, RuntimeEnv,
};
use mhome_crypto::custody::P256Signer;
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

/// Hub side. Retain in the transport owner until auth, disconnect or deadline.
/// Take it out of the connection slot before awaiting token and binding lookup.
pub struct Pending {
    connection_key: String,
    challenge: Challenge,
    deadline: Instant,
}

/// Values from the persisted, trusted binding. The peer may supply its public
/// point to match the fingerprint, but can never choose the trusted Host key.
pub struct Enrollment<'a> {
    pub env: RuntimeEnv,
    pub hub_id: &'a str,
    pub tenant_id: &'a str,
    pub space_id: &'a str,
    pub node_id: &'a str,
    pub node_type: &'a str,
    pub host_id: &'a str,
    pub fingerprint: &'a str,
    pub host_key: &'a PublicKey,
}

pub fn plugin_fingerprint(key: &VerifyingKey) -> String {
    format!("{:x}", Sha256::digest(key.to_sec1_point(false).as_bytes()))
}

fn sign(challenge: &Challenge, kind: Signer, key: &dyn P256Signer) -> Result<String> {
    let bytes = challenge
        .signing_payload(kind)
        .map_err(anyhow::Error::msg)?;
    Ok(URL_SAFE_NO_PAD.encode(key.sign_es256(&bytes)?))
}

fn verify(challenge: &Challenge, kind: Signer, key: &VerifyingKey, proof: &str) -> Result<()> {
    ensure!(proof.len() == 86, "invalid Node proof length");
    let signature = Signature::from_slice(&URL_SAFE_NO_PAD.decode(proof)?)?;
    let bytes = challenge
        .signing_payload(kind)
        .map_err(anyhow::Error::msg)?;
    key.verify(&bytes, &signature)?;
    Ok(())
}

impl Pending {
    /// The caller resolves the exact local Hub/tenant/Space before invoking this
    /// on a blocking worker. The deadline includes time spent signing.
    pub fn begin(
        connection_key: String,
        env: RuntimeEnv,
        hello: Hello,
        hub: &dyn P256Signer,
    ) -> Result<(Self, HelloResponse)> {
        ensure!(
            !connection_key.trim().is_empty() && hello.env == env,
            "invalid Node ingress"
        );
        hello.validate().map_err(anyhow::Error::msg)?;
        let deadline = Instant::now() + Duration::from_secs(10);
        let challenge = Challenge {
            hello,
            server_nonce: random_id(),
            hub_key_id: key_id(&VerifyingKey::from_sec1_bytes(&hub.public_key_sec1())?),
        };
        let reply = HelloResponse {
            protocol_version: Version,
            role: Role::Node,
            server_nonce: challenge.server_nonce.clone(),
            hub_key_id: challenge.hub_key_id.clone(),
            signature: sign(&challenge, Signer::Hub, hub)?,
        };
        ensure!(Instant::now() < deadline, "Node challenge timed out");
        Ok((
            Self {
                connection_key,
                challenge,
                deadline,
            },
            reply,
        ))
    }

    /// Consuming self also consumes failed attempts. A successful proof still
    /// requires live token, release, permissions and generation checks by Core.
    pub fn verify(
        self,
        connection_key: &str,
        auth: &NodeAuthRequest,
        enrolled: &Enrollment<'_>,
    ) -> Result<()> {
        ensure!(
            self.connection_key == connection_key && Instant::now() < self.deadline,
            "stale Node challenge"
        );
        let h = &self.challenge.hello;
        ensure!(
            h.env == enrolled.env
                && h.hub_id == enrolled.hub_id
                && h.tenant_id == enrolled.tenant_id
                && h.space_id == enrolled.space_id
                && h.node_id == enrolled.node_id
                && h.node_type == enrolled.node_type
                && h.host_id == enrolled.host_id
                && h.fingerprint == enrolled.fingerprint,
            "Node enrollment mismatch"
        );
        self.challenge
            .check_request(auth)
            .map_err(anyhow::Error::msg)?;
        ensure!(
            auth.plugin_public_key.len() == 87,
            "invalid Node public key size"
        );
        let point = URL_SAFE_NO_PAD.decode(&auth.plugin_public_key)?;
        ensure!(
            point.len() == 65 && point[0] == 4,
            "expected uncompressed Node public key"
        );
        let plugin = VerifyingKey::from_sec1_bytes(&point)?;
        ensure!(
            plugin_fingerprint(&plugin) == enrolled.fingerprint,
            "wrong Node key"
        );
        verify(&self.challenge, Signer::Plugin, &plugin, &auth.plugin_proof)?;
        verify(
            &self.challenge,
            Signer::Host,
            &verifying_key(enrolled.host_key)?,
            &auth.host_proof,
        )?;
        ensure!(Instant::now() < self.deadline, "expired Node challenge");
        Ok(())
    }
}

/// SDK side. Use the Hub key from onboarding, never one sent by the peer.
pub fn verify_hub(hello: Hello, reply: &HelloResponse, hub: &VerifyingKey) -> Result<Challenge> {
    ensure!(reply.hub_key_id == key_id(hub), "wrong Hub key");
    let challenge = Challenge {
        hello,
        server_nonce: reply.server_nonce.clone(),
        hub_key_id: reply.hub_key_id.clone(),
    };
    verify(&challenge, Signer::Hub, hub, &reply.signature)?;
    Ok(challenge)
}

pub fn plugin_proof(challenge: &Challenge, key: &dyn P256Signer) -> Result<String> {
    let verifier = VerifyingKey::from_sec1_bytes(&key.public_key_sec1())?;
    ensure!(
        plugin_fingerprint(&verifier) == challenge.hello.fingerprint,
        "wrong Plugin identity"
    );
    sign(challenge, Signer::Plugin, key)
}

#[cfg(feature = "authority")]
pub(crate) fn host_proof(challenge: &Challenge, key: &dyn P256Signer) -> Result<String> {
    sign(challenge, Signer::Host, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signatures::{new_key, public_key};
    use core_api::{NodeDelivery, NodeMetadata, NodeSource};
    use p256::ecdsa::SigningKey;
    use serde_json::json;

    struct Exchange {
        hub: SigningKey,
        plugin: SigningKey,
        host: SigningKey,
        hello: Hello,
        release: NodeMetadata,
    }

    impl Exchange {
        fn new(shared_key: bool) -> Self {
            let plugin = new_key();
            let host = if shared_key {
                plugin.clone()
            } else {
                new_key()
            };
            let release = NodeMetadata {
                schema_version: core_api::NODE_METADATA_SCHEMA_VERSION.into(),
                delivery: NodeDelivery::Host,
                node_type: "example-extension".into(),
                service_id: "example-extension".into(),
                service_version: "1.0.0".into(),
                source: NodeSource::Preview {
                    manifest: "fixture".into(),
                    host_proof: "not evaluated by this layer".into(),
                },
            };
            let hello = Hello {
                protocol_version: Version,
                role: Role::Node,
                env: RuntimeEnv::Prod,
                hub_id: "hub".into(),
                tenant_id: "tenant".into(),
                space_id: "space".into(),
                host_id: "host".into(),
                node_id: "node".into(),
                node_type: release.node_type.clone(),
                fingerprint: plugin_fingerprint(plugin.verifying_key()),
                client_nonce: random_id(),
                manifest_sha256: release.source.manifest_sha256(),
                core_protocol_version: None,
            };
            Self {
                plugin,
                host,
                hub: new_key(),
                hello,
                release,
            }
        }

        fn start(&self, key: &str) -> (Pending, HelloResponse) {
            Pending::begin(key.into(), RuntimeEnv::Prod, self.hello.clone(), &self.hub).unwrap()
        }

        fn answer(&self, reply: &HelloResponse) -> NodeAuthRequest {
            let c = verify_hub(self.hello.clone(), reply, self.hub.verifying_key()).unwrap();
            let h = &self.hello;
            NodeAuthRequest {
                protocol_version: Version,
                role: Role::Node,
                server_nonce: reply.server_nonce.clone(),
                tenant_id: h.tenant_id.clone(),
                space_id: h.space_id.clone(),
                hub_id: h.hub_id.clone(),
                host_id: h.host_id.clone(),
                node_id: h.node_id.clone(),
                node_type: h.node_type.clone(),
                host_name: None,
                fingerprint: h.fingerprint.clone(),
                core_protocol_version: h.core_protocol_version,
                metadata: self.release.clone(),
                token: "redact-me".into(),
                plugin_public_key: URL_SAFE_NO_PAD.encode(self.plugin.public_key_sec1()),
                plugin_proof: plugin_proof(&c, &self.plugin).unwrap(),
                host_proof: sign(&c, Signer::Host, &self.host).unwrap(),
            }
        }

        fn enrollment<'a>(&'a self, key: &'a PublicKey) -> Enrollment<'a> {
            let h = &self.hello;
            Enrollment {
                env: h.env,
                hub_id: &h.hub_id,
                tenant_id: &h.tenant_id,
                space_id: &h.space_id,
                host_id: &h.host_id,
                node_id: &h.node_id,
                node_type: &h.node_type,
                fingerprint: &h.fingerprint,
                host_key: key,
            }
        }
    }

    #[test]
    fn round_trip_requires_each_role_even_if_both_keys_are_the_same() {
        for shared in [false, true] {
            let e = Exchange::new(shared);
            let host = public_key(e.host.verifying_key());
            let (pending, reply) = e.start("first");
            let auth = e.answer(&reply);
            assert!(!format!("{auth:?}").contains(&auth.token));
            let wire = serde_json::to_string(&auth).unwrap();
            let decoded = serde_json::from_str(&wire).unwrap();
            pending
                .verify("first", &decoded, &e.enrollment(&host))
                .unwrap();
            let (pending, reply) = e.start("second");
            let mut auth = e.answer(&reply);
            auth.host_proof = auth.plugin_proof.clone();
            assert!(pending
                .verify("second", &auth, &e.enrollment(&host))
                .is_err());
        }
    }

    #[test]
    fn stale_cross_socket_and_expired_responses_cannot_admit() {
        let e = Exchange::new(false);
        let host = public_key(e.host.verifying_key());
        let enrolled = e.enrollment(&host);
        let (first, reply) = e.start("a");
        let (other, new_reply) = e.start("b");
        let auth = e.answer(&reply);
        assert!(first.verify("b", &auth, &enrolled).is_err());
        assert!(other.verify("b", &auth, &enrolled).is_err());
        let (mut expired, reply) = e.start("c");
        expired.deadline = Instant::now();
        assert!(expired.verify("c", &e.answer(&reply), &enrolled).is_err());
        let (pending, reply) = e.start("d");
        let mut auth = e.answer(&new_reply);
        auth.server_nonce = reply.server_nonce;
        assert!(pending.verify("d", &auth, &enrolled).is_err());
    }

    #[test]
    fn trusted_keys_and_installation_must_match() {
        let e = Exchange::new(false);
        let key = public_key(e.host.verifying_key());
        let (pending, reply) = e.start("a");
        assert!(verify_hub(e.hello.clone(), &reply, new_key().verifying_key()).is_err());
        let mut other_space = e.hello.clone();
        other_space.space_id = "other".into();
        assert!(verify_hub(other_space, &reply, e.hub.verifying_key()).is_err());
        assert!(pending
            .verify(
                "a",
                &e.answer(&reply),
                &e.enrollment(&public_key(new_key().verifying_key()))
            )
            .is_err());
        let (pending, reply) = e.start("a");
        let mut enrollment = e.enrollment(&key);
        enrollment.tenant_id = "other";
        assert!(pending.verify("a", &e.answer(&reply), &enrollment).is_err());
        for field in [
            "hostId",
            "hubId",
            "nodeType",
            "tenantId",
            "spaceId",
            "nodeId",
            "fingerprint",
            "serverNonce",
            "pluginPublicKey",
            "pluginProof",
            "hostProof",
            "token",
            "coreProtocolVersion",
            "manifest",
        ] {
            let (pending, reply) = e.start("a");
            let mut value = serde_json::to_value(e.answer(&reply)).unwrap();
            match field {
                "manifest" => value["metadata"]["source"]["manifest"] = json!("wrong"),
                "coreProtocolVersion" => value[field] = json!(3),
                "token" => value[field] = json!(""),
                "pluginPublicKey" => {
                    value[field] = json!(URL_SAFE_NO_PAD.encode(e.host.public_key_sec1()))
                }
                _ => value[field] = json!(random_id()),
            }
            let bad = serde_json::from_value(value).unwrap();
            assert!(
                pending.verify("a", &bad, &e.enrollment(&key)).is_err(),
                "{field}"
            );
        }
    }
}
