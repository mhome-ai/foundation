//! Agent settings needed to choose a valid next operation. Full UI DTOs stay intact.
use serde_json::Value;

pub(super) fn project(target: &str, data: &Value) -> Option<Value> {
    let mut result = data.clone();
    match target {
        "/app/agent/conversation/get" | "/app/agent/conversation/save" => {
            retain(&mut result, &["runningMessageBehavior", "version"]);
        }
        "/app/agent/session/get" | "/app/agent/session/save" => {
            retain(&mut result, &["idleTimeoutMinutes", "source"]);
        }
        "/app/model/summary" | "/app/model/source/list" => {
            // Keep the actionable model catalog and controls; catalog metadata stays in Full.
            retain(
                &mut result,
                &[
                    "catalogProblem",
                    "sources",
                    "sourceModels",
                    "selections",
                    "useCases",
                ],
            );
            each(&mut result, "sources", provider);
            each(&mut result, "sourceModels", |group| {
                each(group, "models", model)
            });
            mappings(&mut result);
        }
        "/app/model/source/get" => {
            if let Some(value) = result.get_mut("source") {
                provider(value);
            }
            each(&mut result, "models", model);
        }
        "/app/model/selection/list" => {
            retain(&mut result, &["selections", "useCases"]);
            mappings(&mut result);
        }
        _ => return None,
    }
    Some(result)
}

fn mappings(value: &mut Value) {
    each(value, "useCases", |use_case| {
        retain(
            use_case,
            &[
                "useCase",
                "displayName",
                "description",
                "operation",
                "configurable",
                "active",
                "requirements",
            ],
        );
    });
}

fn retain(value: &mut Value, keys: &[&str]) {
    if let Some(fields) = value.as_object_mut() {
        // These selected settings fields are optional metadata, never arbitrary state values.
        fields.retain(|key, value| keys.contains(&key.as_str()) && !value.is_null());
    }
}

fn each(value: &mut Value, key: &str, visit: impl Fn(&mut Value)) {
    if let Some(items) = value.get_mut(key).and_then(Value::as_array_mut) {
        for item in items {
            visit(item);
        }
    }
}

fn provider(value: &mut Value) {
    retain(
        value,
        &[
            "sourceId",
            "providerId",
            "protocols",
            "catalogId",
            "displayName",
            "runtime",
            "useCases",
            "channel",
            "billing",
            "authKind",
            "configuration",
            "problem",
        ],
    );
    if let Some(config) = value.get_mut("configuration") {
        retain(
            config,
            &[
                "revision",
                "requiresCredential",
                "hasCredential",
                "ready",
                "status",
                "reason",
                "nodeType",
                "nodeBound",
                "nodeOnline",
                "supportedUseCases",
                "readinessByUseCase",
            ],
        );
    }
}
fn model(value: &mut Value) {
    retain(
        value,
        &[
            "modelId",
            "displayName",
            "modelType",
            "available",
            "deprecated",
            "successor",
            "selectableUseCases",
            "supportsTools",
            "supportsVision",
            "contextWindowTokens",
            "inputModalities",
            "outputModalities",
            "generationControls",
        ],
    );
}
