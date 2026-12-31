//! Privileged in-process Host driver. The C operation journal is the single
//! binding owner. A registration is a role receipt, never another claim.
use super::{HostRegistrar, RECEIPT_FILE};
use crate::authority::{
    Authority, AuthorityState, AuthorizationSource, DependentSource, StateAccess,
};
use crate::secure_file::read_snapshot;
use anyhow::{ensure, Context, Result};
use core_api::{
    device_binding::{DeviceBinding, DeviceComponentIdentity, DEVICE_BINDING_VERSION},
    host::access::HostMode,
    runtime_space::SpaceIdentity,
    RuntimeEnv,
};
use mhome_crypto::custody::P256Signer;
use onboard_api::{host::HostRegistration, Environment, Identity, Plan, Product, Role};
use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

/// Read-only projection held by the serialized owner. Losing that owner
/// invalidates all outstanding Authority handles. Never serialized.
pub(crate) struct LiveBinding {
    path: PathBuf,
    current: RwLock<Option<(DeviceBinding, Option<HostRegistration>)>>,
}

impl LiveBinding {
    pub(crate) fn read(&self) -> Result<DeviceBinding> {
        let view = self
            .current
            .read()
            .map_err(|_| anyhow::anyhow!("appliance unavailable"))?;
        let (binding, receipt) = view.as_ref().context("appliance not reconciled")?;
        if let Some(expected) = receipt {
            ensure!(
                &read_snapshot::<HostRegistration>(&self.path)? == expected,
                "appliance Host receipt changed"
            );
        }
        Ok(binding.clone())
    }
}

pub struct ApplianceHost {
    authority: Arc<Authority>,
    live: Arc<LiveBinding>,
    env: RuntimeEnv,
    base: String,
    screen: Box<dyn Fn() -> Result<Identity> + Send>,
    registrar: Option<HostRegistrar>,
}

impl ApplianceHost {
    /// The installation owner supplies an authenticated local screen read.
    /// It must fail on unavailable role storage, a pending reset or an
    /// inconsistent screen installation. Never use discovery or a controller.
    pub async fn open(
        root: PathBuf,
        host_id: String,
        env: RuntimeEnv,
        base: &str,
        signer: Arc<dyn P256Signer>,
        access: StateAccess,
        screen: impl Fn() -> Result<Identity> + Send + 'static,
    ) -> Result<Self> {
        let live = Arc::new(LiveBinding {
            path: root.join(RECEIPT_FILE),
            current: RwLock::new(None),
        });
        let authority = Authority::open_source(
            root,
            host_id,
            HostMode::SpaceDep,
            env,
            base,
            Some(DependentSource::Appliance(Arc::downgrade(&live))),
            signer,
            access,
        )
        .await?;
        Ok(Self {
            authority,
            live,
            env,
            base: base.to_owned(),
            screen: Box::new(screen),
            registrar: None,
        })
    }

    pub fn authority(&self) -> Arc<Authority> {
        self.authority.clone()
    }

    /// Withdraw runtime permission before reset, loss of a role store or
    /// uncertain engine state. Drop of the sole driver has the same effect.
    pub(super) fn suspend(&mut self) -> Result<()> {
        *self
            .live
            .current
            .write()
            .map_err(|_| anyhow::anyhow!("appliance unavailable"))? = None;
        Ok(())
    }

    /// Trusted serialized device thread only, never an RPC. Compare installed
    /// identities before allowing the engine to commit its binding.
    pub(super) fn inspect(&mut self, product: &Product, plan: Option<&Plan>) -> Result<bool> {
        let host = product.appliance_host().map_err(anyhow::Error::msg)?;
        let installed = self.authority.component_identity();
        let screen = (self.screen)()?;
        let saved: AuthorityState = read_snapshot(self.authority.store.path())?;
        ensure!(
            saved.host_id == installed.id
                && saved.host_key_id == installed.key_id
                && matches!(saved.authorization, AuthorizationSource::Appliance {env} if env == self.env),
            "installed Host store changed"
        );
        let env = match product.environment {
            Environment::Prod => RuntimeEnv::Prod,
            Environment::Dev => RuntimeEnv::Dev,
            Environment::E2e => RuntimeEnv::E2e,
        };
        ensure!(
            self.env == env
                && installed.id == host.id
                && installed.key_id == host.key_id
                && product
                    .components
                    .iter()
                    .any(|c| c.role == Role::Pod && c.identity == screen),
            "installed Host or display changed"
        );
        if let Some(plan) = plan {
            plan.validate(product).map_err(anyhow::Error::msg)?;
            ensure!(plan.hub == onboard_api::Hub::First, "expected first Hub");
        }
        if let Some(registrar) = &self.registrar {
            ensure!(
                &registrar.product == product,
                "reopen the installation after reset"
            );
        } else {
            self.registrar = Some(HostRegistrar::open(
                self.live.path.parent().context("missing Host directory")?,
                &self.base,
                product.clone(),
                self.authority.tls_signer(),
            )?);
        }
        match std::fs::symlink_metadata(&self.live.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
            Ok(_) => {
                let saved: HostRegistration = read_snapshot(&self.live.path)?;
                saved
                    .validate(
                        product,
                        plan.context("unexpected registration on an empty installation")?,
                    )
                    .map_err(anyhow::Error::msg)?;
                Ok(true)
            }
        }
    }

    pub(super) fn registrar(&mut self) -> Result<&mut HostRegistrar> {
        self.registrar.as_mut().context("appliance not inspected")
    }

    /// Publish only the Plan returned by mo_role_ready(MO_HOST) on the same
    /// engine. A pending binding never gives a service permission to start.
    pub(super) fn publish(&mut self, product: &Product, ready: Option<&Plan>) -> Result<()> {
        // Prepare without holding the publication lock. Keep a healthy Host
        // available across a recheck, but withdraw on any failed read.
        let result = self.replace_view(product, ready);
        if result.is_err() {
            self.suspend()?;
        }
        result
    }

    fn replace_view(&mut self, product: &Product, ready: Option<&Plan>) -> Result<()> {
        let installed = self.authority.component_identity();
        let receipt = if let Some(plan) = ready {
            ensure!(
                self.inspect(product, Some(plan))?,
                "missing committed Host receipt"
            );
            Some(HostRegistration {
                host: product
                    .appliance_host()
                    .map_err(anyhow::Error::msg)?
                    .clone(),
                plan: plan.clone(),
            })
        } else {
            ensure!(
                self.registrar
                    .as_ref()
                    .is_some_and(|r| &r.product == product),
                "appliance not inspected"
            );
            None
        };
        let screen = &product
            .components
            .iter()
            .find(|c| c.role == Role::Pod)
            .context("missing appliance display")?
            .identity;
        let binding = DeviceBinding {
            version: DEVICE_BINDING_VERSION,
            env: self.env,
            host: Some(installed),
            client: DeviceComponentIdentity {
                id: screen.id.clone(),
                key_id: screen.key_id.clone(),
            },
            generation: product.generation.clone(),
            space: ready.map(|p| SpaceIdentity {
                tenant_id: p.space.tenant_id.clone(),
                space_id: p.space.space_id.clone(),
            }),
        };
        binding.validate().map_err(anyhow::Error::msg)?;
        *self
            .live
            .current
            .write()
            .map_err(|_| anyhow::anyhow!("appliance unavailable"))? = Some((binding, receipt));
        Ok(())
    }

    /// Only after durable mo_reset_begin and worker drain, before
    /// mo_reset_finish. Idempotent if interrupted after the unlink.
    pub(super) fn clear_for_reset(&mut self) -> Result<()> {
        self.suspend()?;
        self.registrar = None;
        match std::fs::remove_file(&self.live.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            result => result?,
        }
        #[cfg(unix)]
        std::fs::File::open(self.live.path.parent().context("missing Host directory")?)?
            .sync_all()?;
        Ok(())
    }
}
