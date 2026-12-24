use super::*;
use crate::plugin_move::{Challenge, Checkpoint::*, Endpoint, Plan, MAX_DURATION_SECONDS};

struct Pair {
    a: Fixture,
    b: Fixture,
    plan: Plan,
}

fn endpoint(f: &Fixture) -> Endpoint {
    let status = f.host.status().unwrap();
    Endpoint {
        service_instance_id: format!("install-{}", status.host_id),
        host_id: status.host_id,
        host_key: f.host.public_key(),
        generation: status.generation,
        revision: random_id(),
    }
}
fn local(plan: &Plan, end: &Endpoint) -> LocalInstallation {
    LocalInstallation {
        service_id: plan.service_id.clone(),
        node_type: plan.node_type.clone(),
        service_instance_id: end.service_instance_id.clone(),
        revision: end.revision.clone(),
        hub_id: plan.hub_id.clone(),
        hub_key: plan.hub_key.clone(),
    }
}

impl Pair {
    async fn new() -> Self {
        let a = Fixture::named(HostMode::Admin, "A").await;
        let b = Fixture::named(HostMode::SpaceSelf, "B").await;
        let space = SpaceIdentity {
            tenant_id: "tenant".into(),
            space_id: "home".into(),
        };
        a.host
            .complete_claim(a.claim("alice", None).await)
            .await
            .unwrap();
        b.host
            .complete_claim(b.claim("alice", Some(space.clone())).await)
            .await
            .unwrap();
        let now = unix_seconds();
        let plan = Plan {
            attempt_id: random_id(),
            env: RuntimeEnv::Prod,
            user_id: "alice".into(),
            space,
            space_epoch: random_id(),
            hub_id: "hub".into(),
            hub_key: public_key(new_key().verifying_key()),
            node_type: "pilot".into(),
            node_id: "one".into(),
            service_id: "pilot".into(),
            source: endpoint(&a),
            target: endpoint(&b),
            issued_at: now,
            expires_at: now + MAX_DURATION_SECONDS,
        };
        Self { a, b, plan }
    }

    fn token(&self) -> String {
        self.a.sign(ACCESS_TYPE, &self.a.access("alice", None))
    }

    fn source(&self) -> LocalInstallation {
        local(&self.plan, &self.plan.source)
    }

    fn target(&self) -> LocalInstallation {
        local(&self.plan, &self.plan.target)
    }

    async fn accept(&self) {
        self.a
            .host
            .accept_plugin_move(&self.token(), &self.plan, &self.source())
            .await
            .unwrap();
        let b_token = self.b.sign(
            ACCESS_TYPE,
            &self.b.access("alice", Some(self.plan.space.clone())),
        );
        self.b
            .host
            .accept_plugin_move(&b_token, &self.plan, &self.target())
            .await
            .unwrap();
    }

    async fn restart(&mut self) {
        for (f, mode) in [
            (&mut self.a, HostMode::Admin),
            (&mut self.b, HostMode::SpaceSelf),
        ] {
            f.host = Authority::open(
                f.root.path().into(),
                f.host.host_id.clone(),
                mode,
                RuntimeEnv::Prod,
                "https://127.0.0.1:1/api/v1",
                f.host.tls_signer(),
                StateAccess::Open,
            )
            .await
            .unwrap();
        }
    }

    async fn replies(&self, round: &Challenge) -> (String, String) {
        let origin = self
            .a
            .host
            .prove_plugin_move(&self.plan, &self.source(), BeforeCommit, round.nonce())
            .await
            .unwrap();
        let destination = self
            .b
            .host
            .prove_plugin_move(&self.plan, &self.target(), BeforeCommit, round.nonce())
            .await
            .unwrap();
        (origin, destination)
    }
}

#[tokio::test]
async fn both_acceptances_survive_restart_and_outlive_only_the_initial_access_token() {
    let mut p = Pair::new().await;
    let original = p.a.access("alice", None);
    let token = p.a.sign(ACCESS_TYPE, &original);
    p.a.host
        .accept_plugin_move(&token, &p.plan, &p.source())
        .await
        .unwrap();
    p.accept().await;
    let file = std::fs::read_to_string(p.a.root.path().join("identity.json")).unwrap();
    assert!(!file.contains(&token) && !file.contains(&original.jti));
    p.restart().await;
    let eight_minutes = p.plan.issued_at + 480;
    assert!(eight_minutes > original.exp);
    for (host, observed) in [(&p.a.host, p.source()), (&p.b.host, p.target())] {
        assert_eq!(host.pending_plugin_moves().unwrap(), vec![p.plan.clone()]);
        assert!(host
            .move_proof(
                &p.plan,
                &observed,
                BeforeTransfer,
                &random_id(),
                eight_minutes
            )
            .is_ok());
        assert!(host
            .move_proof(
                &p.plan,
                &observed,
                BeforeTransfer,
                &random_id(),
                p.plan.expires_at
            )
            .is_err());
    }
    let mut accepted = None;
    for checkpoint in [BeforePause, BeforeTransfer, BeforeCommit] {
        let round = Challenge::begin(&p.plan, checkpoint).unwrap();
        let source =
            p.a.host
                .prove_plugin_move(&p.plan, &p.source(), checkpoint, round.nonce())
                .await
                .unwrap();
        let target =
            p.b.host
                .prove_plugin_move(&p.plan, &p.target(), checkpoint, round.nonce())
                .await
                .unwrap();
        let digest = round.verify(&source, &target).unwrap();
        assert_eq!(digest, *accepted.get_or_insert(digest));
    }
}

#[tokio::test]
async fn stale_replies_do_not_count_even_for_the_right_nonce_and_installation() {
    let mut p = Pair::new().await;
    p.plan.issued_at -= 120;
    p.plan.expires_at -= 120;
    p.accept().await;
    let round = Challenge::begin(&p.plan, BeforeCommit).unwrap();
    let old =
        p.a.host
            .move_proof(
                &p.plan,
                &p.source(),
                BeforeCommit,
                round.nonce(),
                unix_seconds() - 60,
            )
            .unwrap();
    let stale =
        p.a.host
            .sign(crate::plugin_move::PURPOSE, old)
            .await
            .unwrap();
    let (_, b) = p.replies(&round).await;
    assert!(round.verify(&stale, &b).is_err());
}

#[tokio::test]
async fn restarting_both_hosts_never_makes_an_earlier_answer_current() {
    let mut p = Pair::new().await;
    p.accept().await;
    let original = Challenge::begin(&p.plan, BeforePause).unwrap();
    let a =
        p.a.host
            .prove_plugin_move(&p.plan, &p.source(), BeforePause, original.nonce())
            .await
            .unwrap();
    let b =
        p.b.host
            .prove_plugin_move(&p.plan, &p.target(), BeforePause, original.nonce())
            .await
            .unwrap();
    let digest = original.verify(&a, &b).unwrap();
    p.restart().await;
    let retry = Challenge::begin(&p.plan, BeforePause).unwrap();
    assert!(retry.verify(&a, &b).is_err());
    let commit = Challenge::begin(&p.plan, BeforeCommit).unwrap();
    let (a, b) = p.replies(&commit).await;
    assert_eq!(commit.verify(&a, &b).unwrap(), digest);
}

#[tokio::test]
async fn neither_host_can_approve_for_the_other_or_grant_management_access() {
    let p = Pair::new().await;
    let round = Challenge::begin(&p.plan, BeforeCommit).unwrap();
    p.a.host
        .accept_plugin_move(&p.token(), &p.plan, &p.source())
        .await
        .unwrap();
    assert!(p
        .b
        .host
        .prove_plugin_move(&p.plan, &p.target(), BeforeCommit, round.nonce())
        .await
        .is_err());
    let one =
        p.a.host
            .prove_plugin_move(&p.plan, &p.source(), BeforeCommit, round.nonce())
            .await
            .unwrap();
    assert!(round.verify(&one, &one).is_err());
    assert!(p
        .a
        .host
        .authenticate(&one, Permission::ManageRuntime)
        .await
        .is_err());
    p.accept().await;
    let round = Challenge::begin(&p.plan, BeforeCommit).unwrap();
    let (a, b) = p.replies(&round).await;
    assert!(round.verify(&b, &a).is_err());
}

#[tokio::test]
async fn proofs_from_a_different_attempt_stage_or_round_are_useless() {
    let p = Pair::new().await;
    p.accept().await;
    let first = Challenge::begin(&p.plan, BeforeCommit).unwrap();
    let (a, b) = p.replies(&first).await;
    first.verify(&a, &b).unwrap();
    let replay = Challenge::begin(&p.plan, BeforeCommit).unwrap();
    assert!(replay.verify(&a, &b).is_err());
    let early = Challenge::begin(&p.plan, BeforePause).unwrap();
    let (a, b) = p.replies(&early).await;
    assert!(early.verify(&a, &b).is_err());
    let mut changed = p.plan.clone();
    changed.attempt_id = random_id();
    let wrong = Challenge::begin(&changed, BeforeCommit).unwrap();
    let (a, b) = p.replies(&wrong).await;
    assert!(wrong.verify(&a, &b).is_err());
}

#[tokio::test]
async fn accept_requires_current_user_runtime_permission_on_the_exact_host_and_space() {
    let p = Pair::new().await;
    let access = |claims: AccessClaims| p.a.sign(ACCESS_TYPE, &claims);
    let mut read = p.a.access("alice", None);
    read.permissions = BTreeSet::from([Permission::Read]);
    let mut expired = p.a.access("alice", None);
    expired.exp = unix_seconds() - 1;
    expired.iat = expired.exp - 60;
    for invalid in [read, expired, p.a.access("bob", None)] {
        assert!(p
            .a
            .host
            .accept_plugin_move(&access(invalid), &p.plan, &p.source())
            .await
            .is_err());
    }
    let mut other = p.plan.clone();
    other.user_id = "bob".into();
    assert!(p
        .a
        .host
        .accept_plugin_move(&p.token(), &other, &p.source())
        .await
        .is_err());
    other = p.plan.clone();
    other.space.space_id = "studio".into();
    let token = p.b.sign(
        ACCESS_TYPE,
        &p.b.access("alice", Some(p.plan.space.clone())),
    );
    assert!(p
        .b
        .host
        .accept_plugin_move(&token, &other, &p.target())
        .await
        .is_err());
    assert!(p.a.host.pending_plugin_moves().unwrap().is_empty());
    assert!(p.b.host.pending_plugin_moves().unwrap().is_empty());
}

#[tokio::test]
async fn delayed_acceptance_or_restart_cannot_undo_a_withdrawal() {
    for delayed in [false, true] {
        let mut p = Pair::new().await;
        if !delayed {
            p.accept().await;
        }
        p.a.host.close_plugin_move(&p.plan).await.unwrap();
        p.a.host.close_plugin_move(&p.plan).await.unwrap();
        p.restart().await;
        assert!(p.a.host.pending_plugin_moves().unwrap().is_empty());
        assert!(p
            .a
            .host
            .accept_plugin_move(&p.token(), &p.plan, &p.source())
            .await
            .is_err());
        assert!(p
            .a
            .host
            .prove_plugin_move(&p.plan, &p.source(), BeforePause, &random_id())
            .await
            .is_err());
        let mut fresh = p.plan.clone();
        fresh.attempt_id = random_id();
        p.a.host
            .accept_plugin_move(&p.token(), &fresh, &p.source())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn removing_and_readding_an_admin_does_not_resurrect_their_move() {
    let p = Pair::new().await;
    p.accept().await;
    p.a.host
        .mutate(|state| {
            state
                .policy_mut()?
                .add_verified_administrator("bob".into())?;
            Ok(())
        })
        .await
        .unwrap();
    p.a.host
        .remove_administrator(&ManagementActor::CloudUser("bob".into()), "alice")
        .await
        .unwrap();
    assert!(p.a.host.pending_plugin_moves().unwrap().is_empty());
    p.a.host
        .mutate(|state| {
            state
                .policy_mut()?
                .add_verified_administrator("alice".into())?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(p
        .a
        .host
        .accept_plugin_move(&p.token(), &p.plan, &p.source())
        .await
        .is_err());
    assert!(p
        .a
        .host
        .prove_plugin_move(&p.plan, &p.source(), BeforeCommit, &random_id())
        .await
        .is_err());
}

#[tokio::test]
async fn no_time_extension_peer_substitution_or_changed_installation() {
    let p = Pair::new().await;
    p.accept().await;
    for field in [
        "attemptId",
        "nodeId",
        "nodeType",
        "spaceEpoch",
        "serviceId",
        "hubId",
    ] {
        let mut value = serde_json::to_value(&p.plan).unwrap();
        value[field] = random_id().into();
        let changed: Plan = serde_json::from_value(value).unwrap();
        assert!(p
            .a
            .host
            .prove_plugin_move(&changed, &p.source(), BeforeTransfer, &random_id())
            .await
            .is_err());
    }
    let mut peer = p.plan.clone();
    peer.target.host_key = public_key(new_key().verifying_key());
    let mut longer = p.plan.clone();
    longer.issued_at += 1;
    longer.expires_at += 1;
    for changed in [peer, longer] {
        assert!(p
            .a
            .host
            .accept_plugin_move(&p.token(), &changed, &p.source())
            .await
            .is_err());
        assert!(p.a.host.close_plugin_move(&changed).await.is_err());
    }
    let mut local = p.source();
    local.revision = random_id();
    assert!(p
        .a
        .host
        .prove_plugin_move(&p.plan, &local, BeforeCommit, &random_id())
        .await
        .is_err());
    local = p.source();
    local.hub_key = public_key(new_key().verifying_key());
    assert!(p
        .a
        .host
        .prove_plugin_move(&p.plan, &local, BeforeCommit, &random_id())
        .await
        .is_err());
    assert_eq!(p.a.host.pending_plugin_moves().unwrap(), vec![p.plan]);
}

#[tokio::test]
async fn competing_jobs_for_one_installation_are_exclusive_but_other_spaces_are_independent() {
    let p = Pair::new().await;
    let token = p.token();
    let observed = p.source();
    let mut competing = p.plan.clone();
    competing.attempt_id = random_id();
    let (first, second) = tokio::join!(
        p.a.host.accept_plugin_move(&token, &p.plan, &observed),
        p.a.host.accept_plugin_move(&token, &competing, &observed),
    );
    assert_ne!(first.is_ok(), second.is_ok());
    let mut other = p.plan.clone();
    other.attempt_id = random_id();
    other.node_id = "another".into();
    assert!(p
        .a
        .host
        .accept_plugin_move(&token, &other, &observed)
        .await
        .is_err());
    other.space.space_id = "studio".into();
    other.hub_id = "studio-hub".into();
    p.a.host
        .accept_plugin_move(&token, &other, &local(&other, &other.source))
        .await
        .unwrap();
    assert_eq!(p.a.host.pending_plugin_moves().unwrap().len(), 2);
}

#[tokio::test]
async fn invalid_windows_same_host_and_stale_proposals_never_acquire_a_reservation() {
    let p = Pair::new().await;
    let mut same = p.plan.clone();
    same.target = same.source.clone();
    let mut too_long = p.plan.clone();
    too_long.expires_at += 1;
    let mut past = p.plan.clone();
    past.issued_at -= 600;
    past.expires_at -= 600;
    let mut wrong = p.plan.clone();
    wrong.source.generation = random_id();
    let mut other_env = p.plan.clone();
    other_env.env = RuntimeEnv::E2e;
    for invalid in [same, too_long, past, wrong, other_env] {
        assert!(p
            .a
            .host
            .accept_plugin_move(&p.token(), &invalid, &p.source())
            .await
            .is_err());
    }
    assert!(p.a.host.pending_plugin_moves().unwrap().is_empty());
}
