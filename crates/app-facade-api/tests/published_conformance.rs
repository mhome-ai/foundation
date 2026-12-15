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
        serde_json::from_value::<CollectionCommandInput>(corpus["invalidCommand"].clone())
            .is_err()
    );
}
