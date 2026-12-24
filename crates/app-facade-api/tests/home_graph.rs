use app_facade_api::{home_graph::*, response, ResponseDetail};
use core_api::home_graph::RelationCatalog;
use serde_json::{from_value, json, to_value, Value};

fn vectors() -> Value {
    serde_json::from_str(include_str!("../fixtures/home-graph.v1.json")).unwrap()
}

fn payloads() -> jsonschema::Validator {
    let reference: Value =
        serde_json::from_str(include_str!("../schema/object-reference.v1.schema.json")).unwrap();
    let schema: Value =
        serde_json::from_str(include_str!("../schema/home-graph.v1.schema.json")).unwrap();
    jsonschema::options()
        .with_resource(
            reference["$id"].as_str().unwrap().to_owned(),
            jsonschema::Resource::from_contents(reference).unwrap(),
        )
        .build(&schema)
        .unwrap()
}

#[test]
fn common_vectors_resolve_both_directions_and_preserve_each_outcome() {
    let fixture = vectors();
    let catalog: RelationCatalog = from_value(fixture["catalog"].clone()).unwrap();
    catalog.validate().unwrap();
    assert_eq!(to_value(&catalog).unwrap(), fixture["catalog"]);
    let schema = payloads();
    let calls = jsonschema::validator_for(
        &serde_json::from_str(include_str!("../schema/facade-call.v1.schema.json")).unwrap(),
    )
    .unwrap();
    let responses = jsonschema::validator_for(
        &serde_json::from_str(include_str!("../schema/facade-response.v1.schema.json")).unwrap(),
    )
    .unwrap();
    for (name, example) in fixture["calls"].as_object().unwrap() {
        let path = example["path"].as_str().unwrap();
        let expected = &example["response"];
        let input = &example["request"]["input"];
        calls.validate(&example["request"]).unwrap();
        responses.validate(expected).unwrap();
        schema.validate(input).unwrap();
        let data = expected
            .get("data")
            .unwrap_or(&expected["error"]["details"]);
        match path {
            DESCRIBE => {
                let request: DescribeInput = from_value(input.clone()).unwrap();
                request.validated().unwrap();
                let description: DescribeData = from_value(data.clone()).unwrap();
                assert_eq!(description.catalog_id, catalog.catalog_id);
                assert_eq!(description.object_type, request.object_type);
                let mut visible = vec![];
                for relation in &catalog.relations {
                    for direction in [Direction::Forward, Direction::Reverse] {
                        if relation
                            .endpoints(direction)
                            .is_some_and(|(parent, _, _)| parent == request.object_type)
                        {
                            visible.push(Navigation::from_relation(relation, direction).unwrap());
                        }
                    }
                }
                assert_eq!(description.navigations, visible);
                assert_eq!(to_value(description).unwrap(), *data);
            }
            EXPAND => {
                let request: ExpandInput = from_value(input.clone()).unwrap();
                assert_eq!(to_value(&request).unwrap(), *input);
                let relation = catalog
                    .relations
                    .iter()
                    .find(|r| r.relation_id == request.relation_id)
                    .unwrap();
                if let Err(code) = request.validate_for(&catalog.catalog_id, relation) {
                    assert_eq!(expected["error"]["code"], code, "{name}");
                    assert!(data.is_null());
                    continue;
                }
                let output: ExpandData = from_value(data.clone()).unwrap();
                output.validate_for(&request, relation).unwrap();
                assert_eq!(to_value(output).unwrap(), *data);
            }
            _ => panic!("unexpected target"),
        }
        schema.validate(data).unwrap();
        let full = response::present(path, data.clone(), ResponseDetail::Full).unwrap();
        assert_eq!(to_value(&full).unwrap(), *expected, "{name}");
        let essential =
            to_value(response::render(path, full, ResponseDetail::Essential).unwrap()).unwrap();
        assert_eq!(essential["status"], expected["status"]);
        assert_eq!(essential["warnings"], expected["warnings"]);
        let projected: Value = serde_yaml::from_str(essential["data"].as_str().unwrap()).unwrap();
        assert_eq!(
            &projected,
            if expected["status"] == "error" {
                expected
            } else {
                data
            },
            "{name}"
        );
    }
}

#[test]
fn structural_catalog_conflicts_are_rejected_before_use() {
    let fixture = vectors();
    let catalog: RelationCatalog = from_value(fixture["catalog"].clone()).unwrap();
    let mut duplicate = catalog.clone();
    duplicate.relations.push(catalog.relations[0].clone());
    assert!(duplicate.validate().is_err());
    let mut conflict = catalog.clone();
    conflict.relations[1].forward.name = "room".into();
    assert!(conflict.validate().is_err());
    let mut conflict = catalog.clone();
    conflict.relations[1].from_type = "Room".into();
    conflict.relations[1].forward.name = "devices".into();
    assert!(conflict.validate().is_err());
    let mut invalid = fixture["catalog"].clone();
    invalid["relations"][0]["reverse"] = Value::Null;
    assert!(from_value::<RelationCatalog>(invalid).is_err());
}

#[test]
fn input_limits_and_exact_locators_apply_before_dispatch() {
    let fixture = vectors();
    let schema = payloads();
    let mut raw = fixture["calls"]["roomForward"]["request"]["input"].clone();
    raw.as_object_mut().unwrap().remove("catalogId");
    let parent = raw["parents"][0].clone();
    for size in [0, 1, 100, 101] {
        raw["parents"] = Value::Array(vec![parent.clone(); size]);
        assert_eq!(schema.is_valid(&raw), size <= MAX_PARENTS);
        assert_eq!(
            from_value::<ExpandInput>(raw.clone())
                .unwrap()
                .validated()
                .is_ok(),
            size <= MAX_PARENTS
        );
    }
    raw["parents"] = json!([]);
    for (key, value) in [
        ("spaceId", json!("other")),
        ("catalogId", Value::Null),
        ("catalogId", json!(" ")),
        ("relationId", json!("")),
        ("direction", json!("both")),
        ("parents", json!([{"uid":"x"}])),
    ] {
        let mut bad = raw.clone();
        bad[key] = value;
        assert!(!schema.is_valid(&bad), "{key}");
        assert!(!from_value::<ExpandInput>(bad).is_ok_and(|i| i.validated().is_ok()));
    }
    let request = r#"{"relationId":"a/b","direction":"forward","parents":[{"_type":"EntityRef","type":"E","id":"x","source":{"integrationId":"a"},"context":{"id":TOKEN}}]}"#;
    for token in ["1e-400", "1.0000000000000000001", r#"1,"id":2"#] {
        assert!(serde_json::from_str::<ExpandInput>(&request.replace("TOKEN", token)).is_err());
    }
    assert!(serde_json::from_str::<ExpandInput>(&request.replace("TOKEN", "10e-1")).is_ok());
    for invalid in [
        json!({"type":" "}),
        json!({"type":"Room","spaceId":"other"}),
    ] {
        assert!(!schema.is_valid(&invalid));
        assert!(!from_value::<DescribeInput>(invalid).is_ok_and(|i| i.validated().is_ok()));
    }
}

#[test]
fn invalid_or_misbound_answers_cannot_certify_absence() {
    let schema = payloads();
    for item in [
        json!({"slot":0,"outcome":"complete"}),
        json!({"slot":0,"outcome":"complete","matches":[],"observedAtMs":9_007_199_254_740_992_u64}),
        json!({"slot":0,"outcome":"unsupported","matches":[]}),
        json!({"slot":0,"outcome":"not_found","problem":null}),
        json!({"slot":0,"outcome":"unavailable","matches":[]}),
        json!({"slot":0,"outcome":"incomplete","matches":[]}),
    ] {
        let data = json!({"items":[item]});
        assert!(!schema.is_valid(&data));
        assert_eq!(
            to_value(response::outcome(EXPAND, data)).unwrap()["error"]["code"],
            "INVALID_RESPONSE"
        );
    }
    let fixture = vectors();
    let catalog: RelationCatalog = from_value(fixture["catalog"].clone()).unwrap();
    for case in ["mixed", "roomForward", "truncated"] {
        let call = &fixture["calls"][case];
        let mut request: ExpandInput = from_value(call["request"]["input"].clone()).unwrap();
        let relation = catalog
            .relations
            .iter()
            .find(|r| r.relation_id == request.relation_id)
            .unwrap();
        let mut data = call["response"]["data"].clone();
        match case {
            "mixed" => {
                data["items"][1]["problem"]["details"]["reference"]["context"]["extra"] =
                    json!(true)
            }
            "roomForward" => {
                let one = data["items"][0]["matches"][0].clone();
                data["items"][0]["matches"] = json!([one, one]);
            }
            _ => data["items"][0]["matches"] = json!([]),
        }
        assert!(from_value::<ExpandData>(data)
            .unwrap()
            .validate_for(&request, relation)
            .is_err());
        request.parents.push(
            from_value(fixture["calls"]["roomReverse"]["request"]["input"]["parents"][0].clone())
                .unwrap(),
        );
        assert!(request.validate_for(&catalog.catalog_id, relation).is_err());
    }
    assert_eq!(
        to_value(response::outcome(EXPAND, json!({"items":[]}))).unwrap()["status"],
        "success"
    );
}

#[test]
fn both_home_graph_targets_require_space_read() {
    use app_facade_api::authorization::{required, OperationPolicy::SpaceRead};
    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    assert_eq!(
        manifest["domains"]["homeGraph"]["requestTargets"],
        json!([DESCRIBE, EXPAND])
    );
    for target in [DESCRIBE, EXPAND] {
        assert_eq!(required(target), Some(SpaceRead));
    }
}
