//! LAN first-Hub preparation for a paired Host with a built-in screen.
//! Only a native carrier may call this API after authenticating the product.
use super::*;
use crate::{first_hub, Cloud};
use onboard_api::{control::PublicDescription, Hub, Plan, Product, Space, PROTOCOL_VERSION};
use uuid::Uuid;

/// The user starts a fresh creation, or explicitly reopens an approved
/// installation. A second phone does not need the original name or address.
pub enum ApplianceRequest<'a> {
    Create {
        request_id: &'a str,
        name: &'a str,
        address_id: &'a str,
    },
    Resume,
}

/// Non-serializable handle bound to the account which prepared this operation.
/// The proposed target grants neither execution authority nor role credentials.
pub struct AppliancePlan {
    context: String,
    authority: Arc<dyn Cloud>,
    account: String,
    request_id: String,
    host_id: String,
    plan: Plan,
    product: Product,
}

impl AppliancePlan {
    pub fn plan(&self) -> &Plan {
        &self.plan
    }
}

impl Client<'_> {
    async fn approval(
        &self,
        authority: &Arc<dyn Cloud>,
        account: &str,
        product: &Product,
    ) -> Result<Option<Plan>, String> {
        self.current().await?;
        let value: Value = crate::cloud::post(
            authority,
            account,
            "/onboard/authority/approval",
            None,
            &json!({"product":product}),
        )
        .await
        .map_err(|e| e.to_string())?;
        self.current().await?;
        // Only an explicit null means unapproved. Do not mint new intent on a read failure.
        let plan: Option<Plan> = serde_json::from_value(value.get("plan").ok_or(UNKNOWN)?.clone())
            .map_err(|_| UNKNOWN)?;
        if let Some(saved) = &plan {
            saved.validate(product).map_err(|_| WRONG)?;
            if saved.hub != Hub::First || saved.space.tenant_id != self.tenant {
                return Err(WRONG.into());
            }
        }
        Ok(plan)
    }
}

impl Commissioning {
    /// Only pass the description read inside the paired or authenticated
    /// saved control channel, matched to the selected root and generation.
    /// Never accept this object from the App payload or a public scan.
    pub async fn prepare_appliance(
        self: &Arc<Self>,
        context: &str,
        authority: Arc<dyn Cloud>,
        paired: &PublicDescription,
        request: ApplianceRequest<'_>,
    ) -> Result<AppliancePlan, String> {
        let _guard = self.creation.lock().await;
        let client = self.creation_client(context.into()).await?;
        let product = &paired.product;
        let point = paired.root_point().map_err(|_| WRONG)?;
        if json!(product.environment) != json!(core_api::RuntimeEnv::current()) {
            return Err(WRONG.into());
        }
        let host = product.appliance_host().map_err(|_| WRONG)?;
        // The account HTTP adapter and the Hub session have independent
        // context formats. Capture both, and never send an empty SpaceId.
        let account = authority
            .account()
            .await
            .filter(|a| a.user_id == client.user && !a.context.is_empty())
            .ok_or(WRONG)?
            .context;
        let (request_id, plan) = match request {
            ApplianceRequest::Resume => {
                let plan = client
                    .approval(&authority, &account, product)
                    .await?
                    .ok_or("This product has no approved installation.")?;
                let id = Uuid::parse_str(&plan.operation_id)
                    .map_err(|_| WRONG)?
                    .to_string();
                let state = client.status(&id).await?;
                if !matches!(state["action"].as_str(), Some("SetupRequired" | "Created"))
                    || state["hostId"] != host.id
                    || state["spaceId"] != plan.space.space_id
                {
                    return Err(WRONG.into());
                }
                (id, plan)
            }
            ApplianceRequest::Create {
                request_id,
                name,
                address_id,
            } => {
                let id = Uuid::parse_str(request_id).map_err(|_| WRONG)?;
                if request_id != id.to_string() {
                    return Err(WRONG.into());
                }
                if client
                    .approval(&authority, &account, product)
                    .await?
                    .is_some()
                {
                    return Err("Resume the approved installation on this device.".into());
                }
                let digest = product.digest().map_err(|_| WRONG)?;
                let input = Input {
                    request_id: request_id.into(),
                    host_id: host.id.clone(),
                    name: name.into(),
                    address_id: address_id.into(),
                };
                let (r, state) = client
                    .allocate(
                        input,
                        Route::Appliance {
                            digest: digest.clone(),
                        },
                        None,
                        false,
                    )
                    .await?;
                if state["action"] == "InputRejected" {
                    return Err(text(&state, "message")?.into());
                }
                if state["action"] != "SetupRequired" || r.hub_id.is_some() {
                    return Err(WRONG.into());
                }
                let plan = Plan {
                    protocol_version: PROTOCOL_VERSION,
                    operation_id: id.simple().to_string(),
                    generation: product.generation.clone(),
                    descriptor_digest: digest,
                    space: Space {
                        tenant_id: client.tenant.clone(),
                        space_id: r.space_id.ok_or(WRONG)?,
                    },
                    hub: Hub::First,
                };
                plan.validate(product).map_err(|_| WRONG)?;
                let key = p256::ecdsa::VerifyingKey::from_sec1_bytes(&point).map_err(|_| WRONG)?;
                let key = host_protocol::signatures::public_key(&key);
                client.current().await?;
                let intent =
                    first_hub::begin(&authority, &account, &plan.space.space_id, &host.id, &key)
                        .await?;
                if intent.space.tenant_id != client.tenant {
                    return Err(WRONG.into());
                }
                (request_id.into(), plan)
            }
        };
        client.current().await?;
        Ok(AppliancePlan {
            authority,
            account,
            context: context.into(),
            request_id,
            host_id: host.id.clone(),
            plan,
            product: product.clone(),
        })
    }

    /// Called when the device reports its local Hub is ready. A successful
    /// confirmation says nothing about subsequent screen admission.
    pub async fn confirm_appliance_hub(
        self: &Arc<Self>,
        setup: &AppliancePlan,
        status: &onboard_api::Status,
    ) -> Result<bool, String> {
        let _guard = self.creation.lock().await;
        status.validate(&setup.product).map_err(|_| WRONG)?;
        if status.plan != setup.plan {
            return Err(WRONG.into());
        }
        // A retry may reach Core before the phone activates the Space.
        // Neither status bypasses the Hub, live connection or owner checks.
        if status.phase != onboard_api::Phase::Hub
            || !matches!(
                (status.state, status.reason.as_deref()),
                (
                    onboard_api::State::NeedsInput,
                    Some("space_activation_required")
                ) | (
                    onboard_api::State::RecoveryRequired,
                    Some("space_activation_unconfirmed")
                )
            )
        {
            return Ok(false);
        }
        let device_hub_id = status.first_hub_id.as_deref().ok_or(WRONG)?;
        let client = self.creation_client(setup.context.clone()).await?;
        let space = &setup.plan.space.space_id;
        let view = self.view(space).await?;
        client.current().await?;
        if view.space_id != *space
            || view.revocation.is_some()
            || view.pairing.is_some()
            || view.preparation.is_some()
            || view.configured != view.hub.is_some()
            || view.operation.as_ref().is_some_and(|op| {
                op.kind != api::HubOperationKind::Setup
                    || op.host_id.as_ref().is_some_and(|id| id != &setup.host_id)
                    || op.hub_id.as_ref().is_some_and(|id| id != device_hub_id)
            })
        {
            return Err(WRONG.into());
        }
        if view
            .operation
            .as_ref()
            .is_some_and(|op| op.state == api::HubOperationState::Failed)
        {
            return Err("Hub setup failed. Retry setup.".into());
        }
        let Some(hub) = view.hub else {
            return Ok(false);
        };
        if hub.cloud.host_id != setup.host_id || hub.cloud.id != device_hub_id {
            return Err(WRONG.into());
        }
        if view.operation.is_some()
            || !hub.cloud.status.eq_ignore_ascii_case("ready")
            || !hub.local.connected
            || !hub.local.ready
        {
            return Ok(false);
        }
        if client
            .approval(&setup.authority, &setup.account, &setup.product)
            .await?
            .as_ref()
            != Some(&setup.plan)
        {
            return Err(WRONG.into());
        }
        client
            .confirm_space(&setup.request_id, space, &setup.host_id, device_hub_id)
            .await?;
        Ok(true)
    }
}
