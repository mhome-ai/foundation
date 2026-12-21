//! Node connection protocol. The App proof and private Node RPC revisions are independent.
use crate::{plugin_preview::is_sha256, NodeAuthRequest, RuntimeEnv};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};

pub const HELLO_TARGET: &str = "/node/v2/hello";
pub const AUTH_TARGET: &str = "/node/v2/auth";
pub const VERSION: u32 = 2;

/// A missing, unknown or non-integer revision fails before any authentication work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct Version;

impl TryFrom<u32> for Version {
    type Error = &'static str;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            VERSION => Ok(Self),
            _ => Err("unsupported Node handshake version"),
        }
    }
}

impl From<Version> for u32 {
    fn from(_: Version) -> Self {
        VERSION
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Role {
    Node,
}

impl TryFrom<String> for Role {
    type Error = &'static str;

    fn try_from(role: String) -> Result<Self, Self::Error> {
        match role.as_str() {
            "node" => Ok(Self::Node),
            _ => Err("unsupported Node handshake role"),
        }
    }
}

impl From<Role> for String {
    fn from(_: Role) -> Self {
        "node".into()
    }
}

/// First flight. Contains neither a credential nor a client-selected connection handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hello {
    pub protocol_version: Version,
    pub role: Role,
    pub env: RuntimeEnv,
    pub tenant_id: String,
    pub space_id: String,
    pub hub_id: String,
    pub node_id: String,
    pub node_type: String,
    pub host_id: String,
    pub fingerprint: String,
    pub manifest_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub core_protocol_version: Option<u32>,
    pub client_nonce: String,
}

/// The verifier reconstructs this from its own Hello and the Hub reply.
/// No JSON canonicalization, OS handle, bearer token or TLS secret crosses local IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Challenge {
    pub hello: Hello,
    pub server_nonce: String,
    pub hub_key_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HelloResponse {
    pub protocol_version: Version,
    pub role: Role,
    pub server_nonce: String,
    pub hub_key_id: String,
    pub signature: String,
}

#[derive(Debug, Clone, Copy)]
pub enum Signer {
    Hub,
    Plugin,
    Host,
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

pub fn valid_nonce(value: &str) -> bool {
    value.len() == 43 && URL_SAFE_NO_PAD.decode(value).is_ok_and(|v| v.len() == 32)
}

impl Hello {
    pub fn validate(&self) -> Result<(), &'static str> {
        if ![
            &self.hub_id,
            &self.tenant_id,
            &self.space_id,
            &self.node_id,
            &self.host_id,
            &self.node_type,
        ]
        .iter()
        .all(|v| valid_id(v))
            || !is_sha256(&self.fingerprint)
            || !is_sha256(&self.manifest_sha256)
            || !valid_nonce(&self.client_nonce)
            || self.core_protocol_version == Some(0)
        {
            return Err("invalid Node hello");
        }
        Ok(())
    }
}

impl Challenge {
    pub fn validate(&self) -> Result<(), &'static str> {
        self.hello.validate()?;
        if !valid_id(&self.hub_key_id)
            || !valid_nonce(&self.server_nonce)
            || self.hello.client_nonce == self.server_nonce
        {
            return Err("invalid Node challenge");
        }
        Ok(())
    }

    /// Same framing as Hub connection proofs. Separate domains prevent substituting
    /// one participant's signature for another, even on single-key hardware.
    pub fn signing_payload(&self, signer: Signer) -> Result<Vec<u8>, &'static str> {
        self.validate()?;
        let h = &self.hello;
        let purpose = match signer {
            Signer::Hub => "meow.node.connection.v2.hub",
            Signer::Plugin => "meow.node.connection.v2.plugin",
            Signer::Host => "meow.node.connection.v2.host",
        };
        let revision = h
            .core_protocol_version
            .map(|v| v.to_string())
            .unwrap_or_default();
        let mut bytes = Vec::with_capacity(640);
        for field in [
            purpose,
            "node",
            h.env.as_str(),
            &h.tenant_id,
            &h.space_id,
            &h.hub_id,
            &self.hub_key_id,
            &h.node_id,
            &h.node_type,
            &h.host_id,
            &h.fingerprint,
            &h.manifest_sha256,
            &revision,
            &h.client_nonce,
            &self.server_nonce,
        ] {
            bytes.extend_from_slice(&(field.len() as u64).to_be_bytes());
            bytes.extend_from_slice(field.as_bytes());
        }
        Ok(bytes)
    }

    pub fn check_request(&self, request: &NodeAuthRequest) -> Result<(), &'static str> {
        self.validate()?;
        let h = &self.hello;
        if self.server_nonce != request.server_nonce
            || h.tenant_id != request.tenant_id
            || h.space_id != request.space_id
            || h.hub_id != request.hub_id
            || h.node_id != request.node_id
            || h.node_type != request.node_type
            || h.host_id != request.host_id
            || h.fingerprint != request.fingerprint
            || h.core_protocol_version != request.core_protocol_version
            || h.node_type != request.metadata.node_type
            || h.node_type != request.metadata.service_id
            || h.manifest_sha256 != request.metadata.source.manifest_sha256()
            || request.token.trim().is_empty()
        {
            return Err("Node authentication disagrees with the challenge");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};

    fn vectors() -> Vec<Value> {
        serde_json::from_str(include_str!("../../fixtures/node-connection-v2.json")).unwrap()
    }

    #[test]
    fn manifest_and_cross_language_signing_bytes_are_stable() {
        let manifest: Value =
            serde_json::from_str(include_str!("../../manifest/core.v1.json")).unwrap();
        let entry = &manifest["protocols"]["nodeConnection"];
        assert_eq!(entry["version"], VERSION);
        assert_eq!(entry["helloTarget"], HELLO_TARGET);
        assert_eq!(entry["authTarget"], AUTH_TARGET);
        for vector in vectors() {
            let c: Challenge = serde_json::from_value(vector["challenge"].clone()).unwrap();
            assert_eq!(serde_json::to_value(&c).unwrap(), vector["challenge"]);
            for (name, role) in [
                ("hub", Signer::Hub),
                ("plugin", Signer::Plugin),
                ("host", Signer::Host),
            ] {
                let bytes = c.signing_payload(role).unwrap();
                assert_eq!(
                    format!("{:x}", Sha256::digest(bytes)),
                    vector["signingPayloadSha256"][name]
                );
            }
        }
    }

    #[test]
    fn only_the_exact_node_version_and_role_are_accepted() {
        let hello = &vectors()[0]["challenge"]["hello"];
        let mut bogus = hello.clone();
        bogus["role"] = json!({"node":null});
        assert!(serde_json::from_value::<Hello>(bogus).is_err());
        for bad in [json!(1), json!(3), json!(2.0), json!("2"), Value::Null] {
            let mut wire = hello.clone();
            wire["protocolVersion"] = bad;
            assert!(serde_json::from_value::<Hello>(wire).is_err());
        }
        for field in [
            "role",
            "protocolVersion",
            "env",
            "clientNonce",
            "fingerprint",
            "manifestSha256",
        ] {
            let mut bad = hello.clone();
            bad.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<Hello>(bad).is_err());
        }
        for field in [
            "role",
            "token",
            "connectionKey",
            "tlsExporter",
            "client_nonce",
        ] {
            let mut bad = hello.clone();
            bad[field] = json!("app");
            assert!(serde_json::from_value::<Hello>(bad).is_err());
        }
        let bad = serde_json::to_string(hello)
            .unwrap()
            .replacen('{', "{\"role\":\"node\",", 1);
        assert!(serde_json::from_str::<Hello>(&bad).is_err());
    }

    #[test]
    fn invalid_or_reflected_nonces_and_ambiguous_ids_fail_before_signing() {
        let v = &vectors()[0]["challenge"];
        for field in [
            "hostId",
            "spaceId",
            "hubId",
            "nodeId",
            "nodeType",
            "clientNonce",
            "tenantId",
            "fingerprint",
            "manifestSha256",
        ] {
            let mut bad = v.clone();
            bad["hello"][field] = json!(" ");
            let c: Challenge = serde_json::from_value(bad).unwrap();
            assert!(c.signing_payload(Signer::Hub).is_err());
        }
        let mut c: Challenge = serde_json::from_value(v.clone()).unwrap();
        c.server_nonce = c.hello.client_nonce.clone();
        assert!(c.validate().is_err());
        c.server_nonce = ".".repeat(43);
        assert!(c.validate().is_err());
    }
}
