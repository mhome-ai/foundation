//! Test-only peer for the account-service joint registration check. One
//! ephemeral key stays in this process. No proof or private key in argv.
use anyhow::{ensure, Result};
use host_auth::{authority::appliance::HostRegistrar, signatures::*};
use onboard_api::{authority::*, Plan, Product, PROTOCOL_VERSION};
use rand::{rngs::OsRng, RngCore};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    io::{self, Write},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Offer {
    base: String,
    product: Product,
    plan: Plan,
    cloud: core_api::host::auth::PublicKey,
    challenge: String,
}

fn now_ms() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

fn read<T: serde::de::DeserializeOwned>() -> Result<T> {
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let signer = Arc::new(new_key());
    let mut random = [0u8; 16];
    OsRng.try_fill_bytes(&mut random)?;
    let nonce = format!("{:032x}", u128::from_be_bytes(random));
    println!(
        "{}",
        json!({"host":public_key(signer.verifying_key()), "nonce":nonce})
    );
    io::stdout().flush()?;
    let Offer {
        base,
        product,
        plan,
        cloud,
        challenge,
    } = read()?;
    ensure!(
        base.starts_with("http://127.0.0.1:"),
        "test loopback required"
    );
    let keys = [verifying_key(&cloud)?];
    let signed: AuthorityChallenge = verify_jws(&keys[0], CHALLENGE_PROOF_TYPE, &challenge)?;
    signed
        .validate(&product, &plan, &nonce, now_ms()?)
        .map_err(anyhow::Error::msg)?;
    let proof = sign_jws(
        &signer,
        POSSESSION_PROOF_TYPE,
        &PossessionProof {
            protocol_version: PROTOCOL_VERSION,
            challenge_digest: format!("{:x}", Sha256::digest(challenge.as_bytes())),
        },
    )?;
    println!("{}", json!({"nonce":signed.nonce,"possessionProof":proof}));
    io::stdout().flush()?;

    let grant: String = read()?;
    let dir = tempfile::tempdir()?;
    let open = || HostRegistrar::open(dir.path(), &base, product.clone(), signer.clone());
    let mut host = open()?;
    ensure!(!host.confirmed(&plan).await?);
    ensure!(
        host.register(&plan, &grant, &keys, now_ms).await.is_err(),
        "expected lost reply"
    );
    drop(host);
    let mut retry = open()?;
    ensure!(!retry.confirmed(&plan).await?);
    retry.register(&plan, &grant, &keys, now_ms).await?;
    drop(retry);
    ensure!(open()?.confirmed(&plan).await?);
    let mut different = plan.clone();
    different.operation_id = "ac".repeat(16);
    ensure!(open()?.confirmed(&different).await.is_err());
    ensure!(HostRegistrar::open(dir.path(), &base, product.clone(), Arc::new(new_key())).is_err());
    let path = dir.path().join("host-registration.json");
    ensure!(!std::fs::read_to_string(&path)?.contains(&grant));
    std::fs::write(&path, b"null")?;
    ensure!(open()?.confirmed(&plan).await.is_err());
    Ok(())
}
