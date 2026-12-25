use serde_json::{json, Value};

fn schema() -> jsonschema::Validator {
    let schema =
        serde_json::from_str(include_str!("../schema/entity-read.v1.schema.json")).unwrap();
    jsonschema::validator_for(&schema).unwrap()
}

fn cases() -> Vec<Value> {
    serde_json::from_str(include_str!("../fixtures/entity-read.conformance.json")).unwrap()
}

#[test]
fn selected_results_reuse_the_exact_list_object_by_its_system_identity() {
    let validator = schema();
    for case in cases() {
        for key in ["list", "detail"] {
            let data = &case[key];
            validator
                .validate(data)
                .unwrap_or_else(|e| panic!("{e} in {data}"));
        }
        let rows = case["list"]["entities"].as_array().unwrap();
        for item in case["detail"]["items"].as_array().unwrap() {
            let id = &item["requestedId"];
            let matching = rows.iter().find(|r| {
                let key = match r["metadata"]["kind"].as_str() {
                    Some("twin") => &r["entity"]["uid"],
                    Some("entity") => &r["entity"]["id"],
                    _ => &r["requestedId"],
                };
                key == id
            });
            if item["reason"] == "not_found" {
                assert!(matching.is_none());
                continue;
            }
            let mut row = matching.unwrap().clone();
            assert_eq!(row["problem"], item["problem"]);
            row.as_object_mut().unwrap().remove("problem");
            if item["found"] == true {
                assert_eq!(&row, &item["resource"]);
            } else {
                assert_eq!(row["reason"], "unavailable");
            }
        }
    }
}

#[test]
fn invalid_identities_and_mixed_result_shapes_are_rejected() {
    let validator = schema();
    let cases = cases();
    let mut row = cases[0]["list"]["entities"][0].clone();
    for path in ["uid", "name", "id"] {
        let mut broken = row.clone();
        broken["entity"].as_object_mut().unwrap().remove(path);
        assert!(!validator.is_valid(&json!({"entities":[broken]})));
    }
    for (key, value) in [
        ("id", json!("t:x")),
        ("name", json!("Alias")),
        ("capabilities", json!([])),
        ("entityIds", json!([])),
    ] {
        let mut duplicate = row.clone();
        duplicate["metadata"][key] = value;
        assert!(!validator.is_valid(&json!({"entities":[duplicate]})));
    }
    for bad in [
        json!({"entities":[{"id":"old","data":{}}]}),
        json!({"entities":[{"reason":"unavailable","requestedId":"x"}]}),
        json!({"items":[{"requestedId":"x","found":true,"entity":row}]}),
        json!({"items":[{"requestedId":"x","found":false,"reason":"unavailable"}]}),
        json!({"items":[{"requestedId":"x","found":false,"reason":"not_found","resource":row}]}),
        json!({"items":[{"requestedId":"x","found":true,"resource":row,"reason":"not_found"}]}),
        json!({"items":[{"requestedId":"x","found":true,"resource":{"metadata":row["metadata"],"entity":row["entity"],"problem":{"code":"x","message":"x"}}}]}),
    ] {
        assert!(!validator.is_valid(&bad), "{bad}");
    }
    for field in ["integration", "connectId"] {
        let mut duplicate = row.clone();
        duplicate["entity"][field] = duplicate["metadata"][field].clone();
        assert!(!validator.is_valid(&json!({"entities":[duplicate]})));
    }
    let location = cases
        .iter()
        .find(|case| case["entityType"] == "Location")
        .unwrap();
    for invalid in ["home", "l:", "l:l:home"] {
        let mut list = location["list"].clone();
        list["entities"][0]["entity"]["id"] = json!(invalid);
        assert!(!validator.is_valid(&list));
    }
    let mut list = location["list"].clone();
    list["entities"][0]["entity"]["uid"] = json!("t:home");
    assert!(!validator.is_valid(&list));
    row["entity"]["capabilities"] = json!("[]");
    assert!(!validator.is_valid(&json!({"entities":[row]})));
}

#[test]
fn group_definitions_and_read_failures_keep_distinct_owners() {
    let validator = schema();
    let examples = cases();
    let find = |name: &str| {
        examples.iter().find(|c| c["name"] == name).unwrap()["list"]["entities"][0].clone()
    };
    let row = find("readable-group");
    for (owner, key) in [
        ("entity", "capabilities"),
        ("metadata", "integration"),
        ("metadata", "connectId"),
    ] {
        let mut invalid = row.clone();
        invalid[owner][key] = if key == "capabilities" {
            json!([])
        } else {
            json!("wrong")
        };
        assert!(!validator.is_valid(&json!({"entities":[invalid]})));
    }
    for (owner, key) in [
        ("metadata", "entityIds"),
        ("entity", "memberType"),
        ("entity", "revision"),
        ("entity", "applyState"),
    ] {
        let mut invalid = row.clone();
        invalid[owner].as_object_mut().unwrap().remove(key);
        assert!(!validator.is_valid(&json!({"entities":[invalid]})));
    }
    let mut orphan = find("outgoing-navigation");
    orphan["metadata"]
        .as_object_mut()
        .unwrap()
        .remove("integration");
    let mut malformed = find("outgoing-navigation");
    malformed["entity"]["relations"] = json!([false]);
    let mut no_source = find("readable-group");
    no_source["metadata"] = json!({"kind":"entity","entityType":"Test","connectId":"orphan"});
    for value in [
        json!({"entities":[orphan]}),
        json!({"entities":[malformed]}),
        json!({"entities":[no_source]}),
        json!({"items":[]}),
        json!({"items":[{"requestedId":"x","found":false,"reason":"not_found","problem":{"code":"missing","message":"x"}}]}),
    ] {
        assert!(!validator.is_valid(&value), "{value}");
    }
}
