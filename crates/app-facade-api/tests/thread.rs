use app_facade_api::{
    authorization::{self, OperationPolicy},
    routing::{self, ExecutionSelector},
    thread::{self, *},
};
use serde_json::{json, Value};

#[test]
fn thread_targets_are_hub_routed_strictly_authorized_and_registered() {
    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    let targets = manifest["domains"]["thread"]["requestTargets"]
        .as_array()
        .unwrap();
    assert_eq!(targets.len(), REQUEST_TARGETS.len());
    for target in REQUEST_TARGETS {
        assert!(targets.contains(&json!(target)), "missing target {target}");
        assert_eq!(
            routing::route_policy_for_target(target).unwrap().execution,
            ExecutionSelector::Hub,
            "{target} must route to Hub"
        );
        assert!(
            !authorization::allows_service(target),
            "{target} must never allow service ingress"
        );
    }

    for read_target in [STATUS, DIAGNOSTICS] {
        assert_eq!(
            authorization::required(read_target),
            Some(OperationPolicy::SpaceRead)
        );
        assert!(!is_delegated_restricted(read_target));
        assert!(!requires_personal_user(read_target));
    }

    for manage_target in [INIT, IMPORT, RECONCILE, EXPORT] {
        assert_eq!(
            authorization::required(manage_target),
            Some(OperationPolicy::SpaceManage)
        );
        assert!(is_delegated_restricted(manage_target));
        assert!(requires_personal_user(manage_target));
    }

    // Unregistered Thread targets must not be implicitly authorized.
    assert_eq!(authorization::required("/app/thread/delete"), None);
    assert_eq!(authorization::required("/app/thread/dataset/apply"), None);
}

#[test]
fn conformance_fixture_validates_against_schema_and_roundtrips() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/thread.v1.schema.json")).unwrap();
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/thread.conformance.json")).unwrap();

    let validator = jsonschema::validator_for(&schema).unwrap();
    if let Err(err) = validator.validate(&fixture) {
        panic!("thread conformance fixture failed schema validation: {err}");
    }

    let status_in: ThreadStatusInput =
        serde_json::from_value(fixture["statusInput"].clone()).unwrap();
    assert_eq!(
        serde_json::to_value(status_in).unwrap(),
        fixture["statusInput"]
    );

    let status_out: ThreadStatusResponse =
        serde_json::from_value(fixture["statusResult"].clone()).unwrap();
    status_out.validate().unwrap();
    assert_eq!(
        serde_json::to_value(&status_out).unwrap(),
        fixture["statusResult"]
    );

    let diag_in: ThreadDiagnosticsInput =
        serde_json::from_value(fixture["diagnosticsInput"].clone()).unwrap();
    diag_in.validate().unwrap();
    assert_eq!(
        serde_json::to_value(&diag_in).unwrap(),
        fixture["diagnosticsInput"]
    );

    let diag_out: ThreadSpaceDiagnosticsResult =
        serde_json::from_value(fixture["diagnosticsResult"].clone()).unwrap();
    assert_eq!(
        serde_json::to_value(&diag_out).unwrap(),
        fixture["diagnosticsResult"]
    );

    let init_in: ThreadInitInput = serde_json::from_value(fixture["initInput"].clone()).unwrap();
    init_in.validate().unwrap();
    assert_eq!(
        serde_json::to_value(&init_in).unwrap(),
        fixture["initInput"]
    );

    let import_in: ThreadImportInput =
        serde_json::from_value(fixture["importInput"].clone()).unwrap();
    import_in.validate().unwrap();
    assert!(!format!("{import_in:?}").contains(&import_in.operational_dataset_hex));
    assert_eq!(
        serde_json::to_value(&import_in).unwrap(),
        fixture["importInput"]
    );

    let reconcile_in: ThreadReconcileInput =
        serde_json::from_value(fixture["reconcileInput"].clone()).unwrap();
    reconcile_in.validate().unwrap();
    assert_eq!(
        serde_json::to_value(&reconcile_in).unwrap(),
        fixture["reconcileInput"]
    );

    let export_in: ThreadExportInput =
        serde_json::from_value(fixture["exportInput"].clone()).unwrap();
    assert_eq!(
        serde_json::to_value(export_in).unwrap(),
        fixture["exportInput"]
    );

    let export_out: ThreadExportResult =
        serde_json::from_value(fixture["exportResult"].clone()).unwrap();
    export_out.validate().unwrap();
    assert!(!format!("{export_out:?}").contains(&export_out.operational_dataset_hex));
    assert_eq!(
        serde_json::to_value(&export_out).unwrap(),
        fixture["exportResult"]
    );

    let mutation_out: ThreadMutationResult =
        serde_json::from_value(fixture["mutationResult"].clone()).unwrap();
    mutation_out.validate().unwrap();
    assert_eq!(
        serde_json::to_value(&mutation_out).unwrap(),
        fixture["mutationResult"]
    );
}

#[test]
fn rejects_invalid_inputs_and_credential_leakage_in_status() {
    // Unknown or secret fields must fail deserialization on status/diagnostics/inputs.
    assert!(serde_json::from_value::<ThreadStatusInput>(json!({"spaceId": "s1"})).is_err());
    assert!(serde_json::from_value::<ThreadExportInput>(json!({"spaceId": "s1"})).is_err());
    assert!(ThreadInitInput {
        network_name: Some("a".repeat(17)),
        channel: Some(15),
    }
    .validate()
    .is_err());
    assert!(ThreadInitInput {
        network_name: Some("ValidName".into()),
        channel: Some(10),
    }
    .validate()
    .is_err());
    assert!(ThreadInitInput {
        network_name: Some("ValidName".into()),
        channel: Some(27),
    }
    .validate()
    .is_err());
    assert!(ThreadDiagnosticsInput {
        router_node_id: Some("   ".into()),
    }
    .validate()
    .is_err());
    assert!(ThreadReconcileInput {
        router_node_id: Some("   ".into()),
        action: ThreadReconcileAction::ApplySpaceDataset,
    }
    .validate()
    .is_err());
    assert!(ThreadImportInput {
        operational_dataset_hex: "not-hex".into(),
        replace_existing: false,
        apply_to_mismatched_routers: false,
    }
    .validate()
    .is_err());

    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/thread.conformance.json")).unwrap();
    let mut leaked_status = fixture["statusResult"].clone();
    leaked_status["operationalDatasetHex"] = json!("000300000f");
    assert!(serde_json::from_value::<ThreadStatusResponse>(leaked_status).is_err());

    let mut leaked_network = fixture["statusResult"].clone();
    leaked_network["network"]["networkKey"] = json!("00112233445566778899aabbccddeeff");
    assert!(serde_json::from_value::<ThreadStatusResponse>(leaked_network).is_err());

    // Contract document references all canonical targets.
    let contract_doc = include_str!("../contract/thread-v1.md");
    for target in REQUEST_TARGETS {
        assert!(
            contract_doc.contains(target),
            "contract doc missing {target}"
        );
    }
    assert_eq!(thread::STATUS, "/app/thread/status");
}
