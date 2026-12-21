use app_facade_api::collection_blueprint::{CollectionCommandInput, COLLECTION_CONFORMANCE_JSON};
use serde_json::Value;

#[test]
fn published_collection_corpus_exercises_the_command_contract() {
    let corpus: Value = serde_json::from_str(COLLECTION_CONFORMANCE_JSON).unwrap();
    let commands = corpus["commands"].as_array().unwrap();
    assert!(!commands.is_empty());
    for command in commands {
        serde_json::from_value::<CollectionCommandInput>(command.clone()).unwrap();
    }
    assert!(
        serde_json::from_value::<CollectionCommandInput>(corpus["invalidCommand"].clone()).is_err()
    );
}

#[test]
fn dynamic_views_count_once_per_entity_and_role() {
    use app_facade_api::collection_blueprint::*;
    let corpus: Value = serde_json::from_str(COLLECTION_CONFORMANCE_JSON).unwrap();
    let device: AvailableCollectionDevice =
        serde_json::from_value(corpus["multiViewDevice"].clone()).unwrap();
    let template: CollectionBlueprint = serde_json::from_value(serde_json::json!({
        "blueprintId":"basic.device.collection.lightOccupancy",
        "inputs":{"lights":{"cardinality":{"min":1},"blueprintIds":["basic.device.light"]},
        "sensors":{"cardinality":{"min":1,"max":1},"blueprintIds":["basic.device.presenceDetection","basic.device.motionDetection"]}}
    })).unwrap();
    let mut roles = std::collections::BTreeMap::<String, Vec<MemberBinding>>::new();
    for m in device.device.matches {
        roles.entry(m.role).or_default().push(MemberBinding {
            card_id: "a".into(),
            view_id: m.blueprint_id,
        });
    }
    assert!(!template.ready(&roles));
    roles.get_mut("lights").unwrap().push(MemberBinding {
        card_id: "b".into(),
        view_id: "basic.device.light".into(),
    });
    assert!(template.ready(&roles));
    let mut singleton = template;
    singleton.inputs.remove("lights");
    assert!(singleton.validate().is_err());
}
