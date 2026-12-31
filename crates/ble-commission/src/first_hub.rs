//! Cloud-owned first-Hub intent and short-lived network recovery permit.
use crate::{cloud, platform::Cloud};
use core_api::{host::auth::PublicKey, runtime_space::SpaceIdentity};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Intent {
    pub intent_id: String,
    pub space: SpaceIdentity,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Permit {
    intent_id: Option<String>,
    host_key_id: Option<String>,
    remote_hub_key_id: Option<String>,
    space: SpaceIdentity,
    authorization_id: String,
    hub_id: Option<String>,
}
impl Intent {
    pub fn from_target(target: &Value) -> Result<Self, String> {
        let intent = Self {
            intent_id: target["intentId"].as_str().unwrap_or_default().into(),
            space: SpaceIdentity {
                space_id: target["spaceId"].as_str().unwrap_or_default().into(),
                tenant_id: target["tenantId"].as_str().unwrap_or_default().into(),
            },
        };
        intent.validate()?;
        Ok(intent)
    }
    fn validate(&self) -> Result<(), String> {
        self.space.validate().map_err(str::to_owned)?;
        if !host_protocol::access::valid_secret(&self.intent_id) {
            return Err("Invalid first-Hub setup intent".into());
        }
        Ok(())
    }
}
pub(crate) const BEGIN: &str = "/host/first-hub/begin";

pub(crate) async fn begin(
    cloud: &Arc<dyn Cloud>,
    context: &str,
    space_id: &str,
    host_id: &str,
    host_key: &PublicKey,
) -> Result<Intent, String> {
    let intent: Intent = cloud::post(
        cloud,
        context,
        BEGIN,
        None,
        &json!({"spaceId":space_id,"hostId":host_id,"env":core_api::RuntimeEnv::current().as_str(),
            "hostPublicKey":host_key}),
    )
    .await
    .map_err(|e| e.to_string())?;
    intent.validate()?;
    if intent.space.space_id != space_id {
        return Err("First-Hub setup belongs to another Space".into());
    }
    Ok(intent)
}

pub(crate) async fn prepare(
    cloud: &Arc<dyn Cloud>,
    context: &str,
    space_id: &str,
    host_id: &str,
    host_key: &PublicKey,
    recovery: Option<&Intent>,
) -> Result<Value, String> {
    if let Some(intent) = recovery {
        let authorization = permit(cloud, context, space_id, intent, None).await?;
        Ok(
            json!({"op":"prepareWifi","mode":"bootstrapRecovery","firstHub":intent,"authorizationId":authorization}),
        )
    } else {
        let intent = begin(cloud, context, space_id, host_id, host_key).await?;
        Ok(json!({"op":"prepareWifi","mode":"bootstrap","firstHub":intent}))
    }
}

pub(crate) async fn permit(
    cloud: &Arc<dyn Cloud>,
    context: &str,
    space_id: &str,
    intent: &Intent,
    hub_id: Option<&str>,
) -> Result<String, String> {
    let mut request = json!({"spaceId":space_id,"intentId":intent.intent_id});
    if let Some(id) = hub_id {
        request["hubId"] = json!(id);
    }
    let permit = request_permit(cloud, context, space_id, request).await?;
    if permit.intent_id.as_ref() != Some(&intent.intent_id)
        || permit.host_key_id.is_some()
        || permit.hub_id.as_deref() != hub_id
        || permit.remote_hub_key_id.is_some()
        || permit.space != intent.space
    {
        return Err("First-Hub authorization does not match this installation".into());
    }
    Ok(permit.authorization_id)
}

/// The paired Host supplies its identity. The Space's published Hub may run
/// here or on a different machine. Neither case creates a first-Hub intent.
pub(crate) async fn bound_permit(
    cloud: &Arc<dyn Cloud>,
    context: &str,
    host_id: &str,
    key: &PublicKey,
    space: &SpaceIdentity,
    hub_id: &str,
    remote_key_id: Option<&str>,
) -> Result<String, String> {
    space.validate().map_err(str::to_owned)?;
    let key = host_protocol::signatures::verifying_key(key)
        .map_err(|_| "Invalid paired Host identity")?;
    let host_key_id = host_protocol::signatures::key_id(&key);
    let request = json!({"spaceId":space.space_id,"host":{
        "hostId":host_id,"hostKeyId":host_key_id,"env":core_api::RuntimeEnv::current().as_str(),
        "hubId":hub_id,"remoteHubKeyId":remote_key_id}});
    let permit = request_permit(cloud, context, &space.space_id, request).await?;
    if permit.space != *space
        || permit.intent_id.is_some()
        || permit.host_key_id.as_ref() != Some(&host_key_id)
        || permit.hub_id.as_deref() != Some(hub_id)
        || permit.remote_hub_key_id.as_deref() != remote_key_id
    {
        return Err("Network authorization does not match the paired Host and Hub".into());
    }
    Ok(permit.authorization_id)
}

async fn request_permit(
    cloud: &Arc<dyn Cloud>,
    context: &str,
    space_id: &str,
    request: Value,
) -> Result<Permit, String> {
    let permit: Permit = cloud::post(
        cloud,
        context,
        "/host/first-hub/recovery/prepare",
        None,
        &request,
    )
    .await
    .map_err(|e| e.to_string())?;
    if permit.space.space_id != space_id
        || !host_protocol::access::valid_secret(&permit.authorization_id)
    {
        return Err("Invalid network recovery authorization".into());
    }
    Ok(permit)
}
