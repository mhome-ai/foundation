use onboard_api::admission::*;
use onboard_api::authority::*;
use onboard_api::control::*;
use onboard_api::result::*;
use onboard_api::trust::*;
use onboard_api::*;
use serde_json::Value;

#[test]
fn rust_and_schema_accept_the_same_canonical_corpus() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/onboard.v1.schema.json")).unwrap();
    let cases: Vec<Value> = [
        include_str!("../fixtures/conformance.json"),
        include_str!("../fixtures/authority.conformance.json"),
        include_str!("../fixtures/control.conformance.json"),
        include_str!("../fixtures/trust.conformance.json"),
        include_str!("../fixtures/admission.conformance.json"),
        include_str!("../fixtures/operation-results.json"),
    ]
    .into_iter()
    .flat_map(|text| {
        let corpus: Value = serde_json::from_str(text).unwrap();
        corpus["cases"].as_array().unwrap().clone()
    })
    .collect();
    for case in &cases {
        let kind = case["kind"].as_str().unwrap();
        let value = case["value"].clone();
        let expected = case["valid"].as_bool().unwrap();
        let mut selected = schema.clone();
        selected["$ref"] = format!("#/$defs/{kind}").into();
        let validator = jsonschema::validator_for(&selected).unwrap();
        assert_eq!(
            validator.is_valid(&value),
            case["schemaValid"].as_bool().unwrap_or(expected),
            "schema: {}",
            case["name"]
        );
        let accepted = match kind {
            "publicDescription" => serde_json::from_value::<PublicDescription>(value)
                .is_ok_and(|s| s.root_point().is_ok()),
            "product" => serde_json::from_value::<Product>(value).is_ok_and(|p| {
                if p.validate().is_err() {
                    return false;
                }
                if let Some(digest) = case["expectedDigest"].as_str() {
                    assert_eq!(p.digest().unwrap(), digest);
                }
                true
            }),
            "plan" => serde_json::from_value::<Plan>(value).is_ok_and(|p| {
                p.validate(&serde_json::from_value(case["product"].clone()).unwrap())
                    .is_ok()
            }),
            "start" => serde_json::from_value::<Start>(value).is_ok_and(|s| {
                s.validate(&serde_json::from_value(case["product"].clone()).unwrap())
                    .is_ok()
            }),
            "status" => serde_json::from_value::<Status>(value).is_ok_and(|s| {
                s.validate(&serde_json::from_value(case["product"].clone()).unwrap())
                    .is_ok()
            }),
            "operationResult" => {
                serde_json::from_value::<OperationResult>(value).is_ok_and(|result| {
                    let (product, plan) = product_and_plan();
                    result.validate(&product, &plan).is_ok()
                })
            }
            "waveBinding" => serde_json::from_value::<WaveBinding>(value).is_ok_and(|binding| {
                let (product, plan) = product_and_plan();
                binding.validate(&product, &plan, &grant()).is_ok()
            }),
            "operationGrant" => serde_json::from_value::<OperationGrant>(value).is_ok_and(|s| {
                s.validate(
                    &serde_json::from_value(case["product"].clone()).unwrap(),
                    &serde_json::from_value(case["plan"].clone()).unwrap(),
                    case["nowMs"].as_u64().unwrap(),
                )
                .is_ok()
            }),
            "authorityChallenge" => {
                serde_json::from_value::<AuthorityChallenge>(value).is_ok_and(|s| {
                    s.validate(
                        &serde_json::from_value(case["product"].clone()).unwrap(),
                        &serde_json::from_value(case["plan"].clone()).unwrap(),
                        case["deviceNonce"].as_str().unwrap(),
                        case["nowMs"].as_u64().unwrap(),
                    )
                    .is_ok()
                })
            }
            "possessionProof" => serde_json::from_value::<PossessionProof>(value).is_ok_and(|s| {
                s.validate(case["challengeDigest"].as_str().unwrap())
                    .is_ok()
            }),
            "controlGrant" => serde_json::from_value::<ControlGrant>(value).is_ok_and(|s| {
                s.validate(
                    &serde_json::from_value(case["product"].clone()).unwrap(),
                    &serde_json::from_value(case["plan"].clone()).unwrap(),
                    &serde_json::from_value(case["binding"].clone()).unwrap(),
                    serde_json::from_value(case["requiredAccess"].clone()).unwrap(),
                    case["nowMs"].as_u64().unwrap(),
                )
                .is_ok()
            }),
            "hubControlProof" => serde_json::from_value::<HubControlProof>(value).is_ok_and(|s| {
                s.validate(
                    &serde_json::from_value(case["product"].clone()).unwrap(),
                    &serde_json::from_value(case["plan"].clone()).unwrap(),
                    &serde_json::from_value(case["binding"].clone()).unwrap(),
                )
                .is_ok()
            }),
            "rootTransition" => serde_json::from_value::<RootTransition>(value).is_ok_and(|s| {
                s.validate(
                    serde_json::from_value(case["environment"].clone()).unwrap(),
                    case["currentRootVersion"].as_u64().unwrap(),
                    case["currentRootKid"].as_str().unwrap(),
                )
                .is_ok()
            }),
            "signerManifest" => serde_json::from_value::<SignerManifest>(value)
                .is_ok_and(|s| with_trust_context(case, |context| s.validate(context).is_ok())),
            "trustSnapshot" => serde_json::from_value::<TrustSnapshot>(value).is_ok_and(|s| {
                with_trust_context(case, |context| {
                    s.validate(context, case["deviceNonce"].as_str().unwrap())
                        .is_ok()
                })
            }),
            "wavePossession" => serde_json::from_value::<WavePossession>(value)
                .is_ok_and(|s| with_admission_context(case, |context| s.validate(context).is_ok())),
            "admissionFact" => serde_json::from_value::<AdmissionFact>(value)
                .is_ok_and(|s| with_admission_context(case, |context| s.validate(context).is_ok())),
            "waveCandidateProof" => serde_json::from_value::<WaveCandidateProof>(value)
                .is_ok_and(|s| with_admission_context(case, |context| s.validate(context).is_ok())),
            "waveBegin" => serde_json::from_value::<WaveBegin>(value).is_ok_and(|s| {
                s.validate(&serde_json::from_value(case["product"].clone()).unwrap())
                    .is_ok()
            }),
            "waveCommit" => {
                serde_json::from_value::<WaveCommit>(value).is_ok_and(|s| s.validate().is_ok())
            }
            _ => panic!("unhandled fixture kind: {kind}"),
        };
        assert_eq!(accepted, expected, "Rust: {}", case["name"]);
    }
}

fn with_admission_context(case: &Value, run: impl FnOnce(&AdmissionContext<'_>) -> bool) -> bool {
    let product = serde_json::from_value(case["expectedProduct"].clone()).unwrap();
    let plan = serde_json::from_value(case["expectedPlan"].clone()).unwrap();
    let hub = serde_json::from_value(case["admittedHub"].clone()).unwrap();
    run(&AdmissionContext {
        product: &product,
        plan: &plan,
        admitted_hub: &hub,
        nonce: case["expectedNonce"].as_str().unwrap(),
        channel_digest: case["expectedChannel"].as_str().unwrap(),
    })
}

fn with_trust_context(case: &Value, run: impl FnOnce(&TrustContext<'_>) -> bool) -> bool {
    let signer: Option<SignerManifest> =
        serde_json::from_value(case["storedSigner"].clone()).unwrap();
    let floor = &case["keySetFloor"];
    run(&TrustContext {
        environment: serde_json::from_value(case["environment"].clone()).unwrap(),
        root_version: case["rootVersion"].as_u64().unwrap(),
        root_kid: case["rootKid"].as_str().unwrap(),
        signer: signer.as_ref(),
        key_set: floor.as_object().map(|_| KeySetFloor {
            version: floor["version"].as_u64().unwrap(),
            digest: floor["digest"].as_str().unwrap(),
        }),
    })
}

fn product_and_plan() -> (Product, Plan) {
    let corpus: Value = serde_json::from_str(include_str!("../fixtures/conformance.json")).unwrap();
    let case = corpus["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "plan-join")
        .unwrap();
    (
        serde_json::from_value(case["product"].clone()).unwrap(),
        serde_json::from_value(case["value"].clone()).unwrap(),
    )
}

#[test]
fn descriptor_order_is_irrelevant_but_identity_or_network_changes_are_not() {
    let (mut product, plan) = product_and_plan();
    product.components.reverse();
    assert!(plan.validate(&product).is_ok());
    product.network.ble = !product.network.ble;
    assert!(plan.validate(&product).is_err());
}

#[test]
fn stale_installations_and_first_hub_promotion_without_host_are_rejected() {
    let (mut product, mut plan) = product_and_plan();
    plan.generation = "0".repeat(32);
    assert!(plan.validate(&product).is_err());
    product.can_host_hub = false;
    product.components.retain(|c| c.role != Role::Host);
    plan.generation = product.generation.clone();
    plan.descriptor_digest = product.digest().unwrap();
    plan.hub = Hub::First;
    assert!(plan.validate(&product).is_err());
}

#[test]
fn status_cannot_hide_missing_components_or_convert_pending_work_to_success() {
    let (product, plan) = product_and_plan();
    let mut status = Status {
        plan,
        phase: Phase::Complete,
        state: State::Complete,
        components: product
            .components
            .iter()
            .map(|c| ComponentResult {
                role: c.role,
                state: ComponentState::Confirmed,
            })
            .collect(),
        reason: None,
        first_hub_id: None,
        updated_at_ms: 1_795_000_000_123,
    };
    assert!(status.validate(&product).is_ok());
    let mut schema: Value =
        serde_json::from_str(include_str!("../schema/onboard.v1.schema.json")).unwrap();
    schema["$ref"] = "#/$defs/status".into();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let matches_schema =
        |status: &Status| validator.is_valid(&serde_json::to_value(status).unwrap());
    assert!(matches_schema(&status));
    status.first_hub_id = Some("first-hub".into());
    assert!(!matches_schema(&status));
    assert!(status.validate(&product).is_err()); // joining
    status.plan.hub = Hub::First;
    assert!(matches_schema(&status));
    assert!(status.validate(&product).is_ok());
    let result = serde_json::to_value(status.operation_result(&product).unwrap()).unwrap();
    assert!(result.get("firstHubId").is_none());
    status.first_hub_id = None;
    assert!(!matches_schema(&status));
    assert!(status.validate(&product).is_err());
    let mut wire = serde_json::to_value(&status).unwrap();
    wire["firstHubId"] = Value::Null;
    assert!(!validator.is_valid(&wire));
    assert!(serde_json::from_value::<Status>(wire).is_err());
    status.first_hub_id = Some("first-hub".into());
    status.components[2].state = ComponentState::Pending;
    assert!(status.validate(&product).is_err());
    status.components.pop();
    assert!(status.validate(&product).is_err());
    status.components = product
        .components
        .iter()
        .map(|c| ComponentResult {
            role: c.role,
            state: ComponentState::Confirmed,
        })
        .collect();
    status.updated_at_ms = MAX_SAFE_TIMESTAMP + 1;
    assert!(status.validate(&product).is_err());
    status.updated_at_ms = 0;
    assert!(status.validate(&product).is_err());
}

#[test]
fn maximal_public_trust_projection_fits_the_separate_control_bounds() {
    let corpus: Value =
        serde_json::from_str(include_str!("../fixtures/trust.conformance.json")).unwrap();
    let snapshot = corpus["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "snapshot-eight-maximal-keys")
        .unwrap();
    let mut value: TrustSnapshot = serde_json::from_value(snapshot["value"].clone()).unwrap();
    assert_eq!(value.keys.len(), MAX_BUSINESS_KEYS);
    assert!(value
        .keys
        .iter()
        .all(|k| k.x.len() == 43 && k.y.len() == 43 && k.kid.len() == 43));
    value.environment = Environment::Prod;
    value.root_version = MAX_SAFE_TIMESTAMP;
    value.signer_version = MAX_SAFE_TIMESTAMP;
    value.key_set_version = MAX_SAFE_TIMESTAMP;
    value.issued_at_ms = MAX_SAFE_TIMESTAMP - MAX_LIVE_LIFETIME_MS;
    value.expires_at_ms = MAX_SAFE_TIMESTAMP;
    value.key_set_digest = value.digest().unwrap();
    assert!(serde_json::to_vec(&value).unwrap().len() <= MAX_SNAPSHOT_PAYLOAD_BYTES);
    for case in corpus["cases"].as_array().unwrap().iter().filter(|c| {
        c["valid"] == true && (c["kind"] == "rootTransition" || c["kind"] == "signerManifest")
    }) {
        let mut payload = case["value"].clone();
        for name in ["fromVersion", "toVersion", "rootVersion", "signerVersion"] {
            if payload.get(name).is_some() {
                payload[name] = MAX_SAFE_TIMESTAMP.into();
            }
        }
        assert!(serde_json::to_vec(&payload).unwrap().len() <= MAX_METADATA_PAYLOAD_BYTES);
    }
    // Unpadded base64url, two separators and the fixed ES256 raw R||S signature.
    // These are control-only allocations, never per 1024-byte business frame.
    let encoded = |size: usize| (size * 8).div_ceil(6);
    let live_bound =
        encoded(MAX_TRUST_HEADER_BYTES) + 2 + encoded(MAX_SNAPSHOT_PAYLOAD_BYTES) + encoded(64);
    assert_eq!(live_bound, 4078);
    assert!(live_bound <= MAX_SNAPSHOT_PROOF);
    assert_eq!(MAX_TRUST_DECODED_BYTES, 3056);
    assert!(
        encoded(MAX_TRUST_HEADER_BYTES) + 2 + encoded(MAX_METADATA_PAYLOAD_BYTES) + encoded(64)
            <= MAX_METADATA_PROOF
    );
    const {
        assert!(MAX_SNAPSHOT_PROOF < CONTROL_FRAME_LIMIT);
        assert!(2 * MAX_METADATA_PROOF + 64 < CONTROL_FRAME_LIMIT);
    }
}

#[test]
fn readback_receipt_can_refresh_nonce_and_channel_but_never_replace_the_saved_candidate() {
    let corpus: Value =
        serde_json::from_str(include_str!("../fixtures/admission.conformance.json")).unwrap();
    let case = corpus["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "core-committed-fact-valid")
        .unwrap();
    let saved: AdmissionFact = serde_json::from_value(case["value"].clone()).unwrap();
    let mut fresh = saved.clone();
    fresh.device_nonce = "f".repeat(32);
    fresh.channel_digest = "e".repeat(64);
    assert!(fresh.same_candidate(&saved));
    for path in [
        "/product/id",
        "/plan/generation",
        "/plan/operationId",
        "/plan/space/spaceId",
        "/component/id",
        "/hub/keyId",
        "/grantId",
        "/attemptId",
        "/candidateKeyId",
    ] {
        let mut value = case["value"].clone();
        *value.pointer_mut(path).unwrap() = "changed".into();
        let changed: AdmissionFact = serde_json::from_value(value).unwrap();
        assert!(!changed.same_candidate(&saved), "{path}");
    }
}

fn grant() -> WaveGrantFact {
    WaveGrantFact {
        grant_id: "aa".repeat(16),
        attempt_id: "bb".repeat(16),
        key_hash: "cc".repeat(32),
    }
}

#[test]
fn only_the_current_operation_can_report_whole_product_completion() {
    let (product, plan) = product_and_plan();
    let corpus: Value = serde_json::from_str(include_str!("../fixtures/conformance.json")).unwrap();
    let mut status: Status = serde_json::from_value(
        corpus["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == "status-complete")
            .unwrap()["value"]
            .clone(),
    )
    .unwrap();
    let result = status.operation_result(&product).unwrap();
    let mut binding = WaveBinding {
        grant: grant(),
        onboarding: result.clone(),
    };
    binding.validate(&product, &plan, &grant()).unwrap();
    let json = serde_json::to_value(&result).unwrap();
    assert!(json.get("plan").is_none() && json.get("components").is_none());
    status.components[0].state = ComponentState::Pending;
    assert!(status.operation_result(&product).is_err());
    for field in [
        "operationId",
        "generation",
        "grantId",
        "attemptId",
        "keyHash",
    ] {
        let mut value = serde_json::to_value(&binding).unwrap();
        let owner = if matches!(field, "operationId" | "generation") {
            "onboarding"
        } else {
            "grant"
        };
        value[owner][field] = "dd".repeat(if field == "keyHash" { 32 } else { 16 }).into();
        let changed: WaveBinding = serde_json::from_value(value).unwrap();
        assert!(
            changed.validate(&product, &plan, &grant()).is_err(),
            "{field}"
        );
    }
    binding.onboarding.phase = Phase::Wave;
    binding.onboarding.state = State::Running;
    binding.validate(&product, &plan, &grant()).unwrap();
    assert_ne!(binding.onboarding.state, State::Complete);
}
