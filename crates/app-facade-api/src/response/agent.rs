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
        "/app/agent/llm/summary" | "/app/agent/llm/provider/list" => {
            // Keep the actionable model catalog and controls; catalog metadata stays in Full.
            retain(
                &mut result,
                &[
                    "catalogProblem",
                    "providers",
                    "providerModels",
                    "effectiveMappings",
                    "llmUseCases",
                ],
            );
            each(&mut result, "providers", provider);
            each(&mut result, "providerModels", |group| {
                each(group, "models", model)
            });
            mappings(&mut result);
        }
        "/app/agent/llm/provider/get" => {
            if let Some(value) = result.get_mut("provider") {
                provider(value);
            }
            each(&mut result, "models", model);
        }
        "/app/agent/llm/mapping/list" => {
            retain(&mut result, &["effectiveMappings", "llmUseCases"]);
            mappings(&mut result);
        }
        _ => return None,
    }
    Some(result)
}

fn mappings(value: &mut Value) {
    each(value, "llmUseCases", |use_case| {
        retain(
            use_case,
            &[
                "useCase",
                "displayName",
                "description",
                "executionUseCase",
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
            "provider",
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
            "id",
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
