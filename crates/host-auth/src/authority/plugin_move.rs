//! Host-local consent, serialized with administrator changes. No User token,
//! refresh credential or delegated management permission survives acceptance.
use super::*;
use crate::plugin_move::{Checkpoint, Plan, Proof, PURPOSE};
use core_api::host::access::HostStatus;

const MAX_RECORDS: usize = 32;

/// Supplied by the trusted local launcher and authenticated Hub transport.
/// Never construct this from the remote plan, request body or discovery alone.
#[derive(Clone)]
pub struct LocalInstallation {
    pub service_id: String,
    pub node_type: String,
    pub service_instance_id: String,
    pub revision: String,
    pub hub_id: String,
    pub hub_key: PublicKey,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Acceptance {
    plan: Plan,
    closed: bool,
}

impl Acceptance {
    pub(super) fn withdraw(&mut self, user: &str) {
        if self.plan.user_id == user {
            self.closed = true;
        }
    }

    pub(super) fn valid_until(&self) -> u64 {
        self.plan.expires_at
    }

    fn reserves(&self, plan: &Plan, host: &str) -> bool {
        if self.closed || self.plan.space != plan.space {
            return false;
        }
        let same_installation = endpoint(&self.plan, host)
            .zip(endpoint(plan, host))
            .is_some_and(|(current, next)| current.service_instance_id == next.service_instance_id);
        self.plan.node_id == plan.node_id
            || (self.plan.node_type == plan.node_type && same_installation)
    }
}

fn endpoint<'a>(plan: &'a Plan, host: &str) -> Option<&'a crate::plugin_move::Endpoint> {
    [&plan.source, &plan.target]
        .into_iter()
        .find(|end| end.host_id == host)
}

fn insert(state: &mut AuthorityState, plan: Plan, closed: bool) -> Result<()> {
    ensure!(
        state.plugin_moves.len() < MAX_RECORDS,
        "Too many outstanding Plugin move receipts"
    );
    state
        .plugin_moves
        .insert(plan.attempt_id.clone(), Acceptance { plan, closed });
    // The existing private identity file has a 1 MiB read ceiling.
    ensure!(
        serde_json::to_vec(state)?.len() <= 1024 * 1024,
        "Host security state too large"
    );
    Ok(())
}

impl Authority {
    fn check_installation(
        &self,
        plan: &Plan,
        local: &LocalInstallation,
        policy: &HostPolicy,
        now: u64,
    ) -> Result<HostStatus> {
        plan.validate(now)?;
        let status = policy.status(key_id(self.key.verifying_key()));
        let end = endpoint(plan, &self.host_id)
            .context("Host is not participating in this Plugin move")?;
        ensure!(
            plan.env == status.env
                && end.host_id == status.host_id
                && end.host_key == self.public_key()
                && end.generation == status.generation
                && local.service_id == plan.service_id
                && local.node_type == plan.node_type
                && local.service_instance_id == end.service_instance_id
                && local.revision == end.revision
                && local.hub_id == plan.hub_id
                && local.hub_key == plan.hub_key,
            "Plugin move no longer matches the Host, installation or Hub"
        );
        match &status.claim {
            Some(Claim::Admin { user_ids }) => ensure!(
                user_ids.contains(&plan.user_id),
                "Plugin move administrator was removed"
            ),
            Some(Claim::Space { space }) => {
                ensure!(*space == plan.space, "Plugin move targets another Space")
            }
            None => anyhow::bail!("Unclaimed Host cannot move Plugins"),
        }
        Ok(status)
    }

    /// Each endpoint accepts the same plan independently. A retry cannot
    /// replace a reservation, change its scope or extend its deadline.
    pub async fn accept_plugin_move(
        self: &Arc<Self>,
        access_token: &str,
        plan: &Plan,
        local: &LocalInstallation,
    ) -> Result<()> {
        let claims: AccessClaims = self.cloud_claims(access_token, ACCESS_TYPE).await?;
        let host = self.clone();
        let plan = plan.clone();
        let local = local.clone();
        self.mutate(move |state| {
            let now = unix_seconds();
            let policy = host.policy_for(state)?;
            let status = host.check_installation(&plan, &local, &policy, now)?;
            access::validate_access(&claims, &status, &policy, Permission::ManageRuntime, now)?;
            ensure!(
                claims.sub == plan.user_id,
                "Plugin move requires the initiating User"
            );
            prune(state, now);
            let entries = &mut state.plugin_moves;
            if let Some(saved) = entries.get(&plan.attempt_id) {
                ensure!(
                    !saved.closed && saved.plan == plan,
                    "Plugin move closed or changed"
                );
                return Ok(());
            }
            ensure!(
                now.saturating_sub(plan.issued_at) < ACCESS_TTL_SECONDS,
                "Stale Plugin move proposal"
            );
            ensure!(
                !entries
                    .values()
                    .any(|entry| entry.reserves(&plan, &host.host_id)),
                "Plugin installation already reserved for a move"
            );
            insert(state, plan, false)
        })
        .await
    }

    /// Trusted local recovery lookup only. This supplies no permission to start
    /// a Node. The Hub's durable decision governs resume even after expiry.
    pub fn pending_plugin_moves(&self) -> Result<Vec<Plan>> {
        let state = self
            .state
            .read()
            .map_err(|_| anyhow::anyhow!("Host state unavailable"))?;
        let now = unix_seconds();
        Ok(state
            .plugin_moves
            .values()
            .filter(|a| !a.closed && a.valid_until() > now)
            .map(|a| a.plan.clone())
            .collect())
    }

    /// Take a fresh observation of an already accepted job. Only the Hub
    /// can check current Space ownership. The Host still requires the same
    /// local authority, installation, and authenticated Hub for every check.
    pub async fn prove_plugin_move(
        &self,
        plan: &Plan,
        local: &LocalInstallation,
        checkpoint: Checkpoint,
        nonce: &str,
    ) -> Result<String> {
        let _gate = self.mutation.lock().await;
        let proof = self.move_proof(plan, local, checkpoint, nonce, unix_seconds())?;
        self.sign(PURPOSE, proof).await
    }

    pub(super) fn move_proof(
        &self,
        plan: &Plan,
        local: &LocalInstallation,
        checkpoint: Checkpoint,
        nonce: &str,
        now: u64,
    ) -> Result<Proof> {
        let state = self
            .state
            .read()
            .map_err(|_| anyhow::anyhow!("Host state unavailable"))?;
        let entry = state
            .plugin_moves
            .get(&plan.attempt_id)
            .context("Plugin move not accepted")?;
        ensure!(
            !entry.closed && &entry.plan == plan,
            "Plugin move closed or changed"
        );
        self.check_installation(plan, local, &self.policy_for(&state)?, now)?;
        Proof::new(plan, checkpoint, nonce, now)
    }

    /// Local withdrawal only. The Hub records the outcome separately. Retain
    /// the closed ID until expiry so even a delayed, valid retry cannot reopen it.
    pub async fn close_plugin_move(&self, plan: &Plan) -> Result<()> {
        let plan = plan.clone();
        self.mutate(move |state| {
            let now = unix_seconds();
            prune(state, now);
            if plan.expires_at <= now {
                return Ok(());
            }
            if let Some(entry) = state.plugin_moves.get_mut(&plan.attempt_id) {
                ensure!(entry.plan == plan, "Plugin move changed");
                entry.closed = true;
                return Ok(());
            }
            // Cancellation can reach this Host before a delayed acceptance.
            plan.validate(now)?;
            ensure!(
                endpoint(&plan, &state.host_id).is_some(),
                "Host not in Plugin move"
            );
            insert(state, plan, true)
        })
        .await
    }
}
