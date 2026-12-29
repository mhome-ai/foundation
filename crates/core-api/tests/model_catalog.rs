use serde_json::Value;
#[test]
fn release_contract() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/model-catalog.v1.schema.json")).unwrap();
    let catalog: Value =
        serde_json::from_str(include_str!("../fixtures/model-catalog.conformance.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for (group, expected) in [("valid", true), ("invalid", false)] {
        for row in catalog[group].as_array().unwrap() {
            use core_api::model::{Catalog, Confirmation};
            let decoded = if row.get("notModified").is_some() {
                serde_json::from_value::<Confirmation>(row.clone()).is_ok()
            } else {
                serde_json::from_value::<Catalog>(row.clone()).is_ok()
            };
            assert_eq!(decoded, expected, "{row}");
            assert_eq!(validator.is_valid(row), expected, "{row}");
        }
    }
}

#[test]
fn context_windows_match_operation_requirements() {
    use core_api::model::Catalog;
    let schema =
        serde_json::from_str(include_str!("../schema/model-catalog.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/model-catalog.conformance.json")).unwrap();
    for operation in ["complete", "decide", "transcribe", "synthesize"] {
        let text = matches!(operation, "complete" | "decide");
        for size in [
            None,
            Some(0u64),
            Some(1),
            Some(u32::MAX as u64),
            Some(1 << 32),
        ] {
            let mut row = fixture["valid"][0].clone();
            let facts = &mut row["models"][0]["operations"][operation];
            if !text {
                *facts = serde_json::json!({});
            }
            if let Some(n) = size {
                facts["contextWindowTokens"] = n.into();
            } else {
                facts.as_object_mut().unwrap().remove("contextWindowTokens");
            }
            let expected = if text {
                size.is_some_and(|n| (1..=u32::MAX as u64).contains(&n))
            } else {
                size.is_none()
            };
            assert_eq!(validator.is_valid(&row), expected, "{operation} {size:?}");
            assert_eq!(
                serde_json::from_value::<Catalog>(row).is_ok(),
                expected,
                "{operation} {size:?}"
            );
        }
    }
}

#[test]
fn source_identities_are_unique_and_protocols_are_known() {
    use core_api::model::*;
    let mut ids = std::collections::HashSet::new();
    for row in sources() {
        assert!(ids.insert(&row.source_id));
        assert_eq!(
            row.allowed_hosts.is_empty(),
            matches!(row.channel.as_str(), "system" | "node")
        );
        for name in row.protocols.keys() {
            assert!(use_cases().any(|u| operation(u) == Some(name)));
        }
    }
}
