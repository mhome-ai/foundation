use app_facade_api::model::*;
use core_api::model::{operation, sources, RetirementOverride};
use serde_json::{json, Value};

#[test]
fn shared_settings_corpus_matches_types_and_schema() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/model.v1.schema.json")).unwrap();
    let corpus: Value =
        serde_json::from_str(include_str!("../fixtures/model.conformance.json")).unwrap();
    for (group, valid) in [("valid", true), ("invalid", false)] {
        for case in corpus[group].as_array().unwrap() {
            let name = case["type"].as_str().unwrap();
            let entry = json!({"$defs": schema["$defs"], "$ref": format!("#/$defs/{name}")});
            let validator = jsonschema::validator_for(&entry).unwrap();
            assert_eq!(validator.is_valid(&case["value"]), valid, "{case}");
            if valid {
                let value = case["value"].clone();
                match name {
                    "ListSourcesInput" => {
                        serde_json::from_value::<ListSourcesInput>(value).unwrap();
                    }
                    "GetSourceInput" => {
                        serde_json::from_value::<GetSourceInput>(value).unwrap();
                    }
                    "Summary" => {
                        serde_json::from_value::<Summary>(value).unwrap();
                    }
                    "SourceList" => {
                        serde_json::from_value::<SourceList>(value).unwrap();
                    }
                    "SourceDetail" => {
                        serde_json::from_value::<SourceDetail>(value).unwrap();
                    }
                    _ => panic!("unhandled fixture {name}"),
                }
            }
        }
    }
}

#[test]
fn provider_detail_preserves_full_and_projects_safe_essential_configuration() {
    let corpus: Value =
        serde_json::from_str(include_str!("../fixtures/model.conformance.json")).unwrap();
    let data = corpus["valid"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["type"] == "SourceDetail")
        .unwrap()["value"]
        .clone();
    let full = app_facade_api::response::present(
        "/app/model/source/get",
        data.clone(),
        app_facade_api::ResponseDetail::Full,
    )
    .unwrap();
    assert_eq!(serde_json::to_value(full).unwrap()["data"], data);
    let essential = app_facade_api::response::present(
        "/app/model/source/get",
        data,
        app_facade_api::ResponseDetail::Essential,
    )
    .unwrap();
    let essential = serde_json::to_value(essential).unwrap();
    let data: Value = serde_yaml::from_str(essential["data"].as_str().unwrap()).unwrap();
    assert_eq!(data["source"]["configuration"]["hasCredential"], true);
    assert_eq!(data["source"]["configuration"]["ready"], false);
    assert!(data["source"]["configuration"].get("metadata").is_none());
    assert!(data["source"]["configuration"].get("nodeType").is_none());
}

#[test]
fn strict_model_and_voice_writes_require_an_explicit_choice() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/model.v1.schema.json")).unwrap();
    let valid = |name: &str, value: Value| {
        let entry = json!({"$defs":schema["$defs"], "$ref":format!("#/$defs/{name}")});
        jsonschema::validator_for(&entry).unwrap().is_valid(&value)
    };
    let mut input =
        json!({"useCase":"asr","sourceId":"hub-engine","modelId":"m","expectedRevision":0});
    assert!(valid("SaveSelectionInput", input.clone()));
    input["modelId"] = json!("auto");
    assert!(!valid("SaveSelectionInput", input));
    assert!(!valid(
        "SaveSelectionInput",
        json!({"useCase":"suggestion","inheritChat":true})
    ));
    assert!(valid(
        "UseCaseReadiness",
        json!({"ready":false,"reason":"catalog_unavailable"})
    ));
    let mut enroll = json!({"personId":"p","expectedSelectionRevision":1,"expectedVoiceRevision":"1","requestId":"r"});
    assert!(!valid("VoiceEnrollInput", enroll.clone()));
    enroll["expectedBindingRevision"] = json!("  ");
    assert!(!valid("VoiceEnrollInput", enroll.clone()));
    enroll["expectedBindingRevision"] = json!("node-a");
    assert!(valid("VoiceEnrollInput", enroll));
    let mut voice = json!({"expectedDefaultRevision":0,"expectedSelectionRevision":2});
    assert!(!valid("VoiceDefaultSaveInput", voice.clone()));
    voice["personId"] = Value::Null;
    assert!(valid("VoiceDefaultSaveInput", voice.clone()));
    voice["personId"] = json!("p");
    assert!(!valid("VoiceDefaultSaveInput", voice.clone()));
    voice["expectedVoiceRevision"] = json!("1");
    assert!(!valid("VoiceDefaultSaveInput", voice.clone()));
    voice["enrollmentId"] = json!("receipt");
    assert!(valid("VoiceDefaultSaveInput", voice));
    assert!(serde_json::from_value::<ListSourcesInput>(json!({"llmMode":"local"})).is_err());
}

#[test]
fn all_model_targets_are_declared_and_voice_is_hub_only() {
    let auth: Value =
        serde_json::from_str(include_str!("../manifest/authorization.v1.json")).unwrap();
    let routing: Value = serde_json::from_str(include_str!("../manifest/routing.v1.json")).unwrap();
    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    let targets = auth["operations"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| k.starts_with("/app/model/"))
        .collect::<Vec<_>>();
    assert_eq!(targets.len(), 19);
    for k in targets {
        assert!(manifest.to_string().contains(k));
        if k.contains("/tts/voice/") {
            assert!(routing["rules"]["hubTargets"]
                .as_array()
                .unwrap()
                .contains(&json!(k)));
            assert_eq!(
                auth["operations"][k],
                if k.ends_with("/list") {
                    "spaceRead"
                } else {
                    "spaceWrite"
                }
            );
        }
    }
    assert!(!auth.to_string().contains("/app/agent/mode/"));
}

#[test]
fn cloud_catalog_outage_preserves_local_models_and_eligibility() {
    let corpus: Value =
        serde_json::from_str(include_str!("../fixtures/model.conformance.json")).unwrap();
    let mut data = corpus["valid"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| {
            c["type"] == "SourceList" && c["value"]["sourceModels"][0]["models"][0].is_object()
        })
        .unwrap()["value"]
        .clone();
    let target = "/app/model/source/list";
    data["catalogProblem"] = json!({"code":"MODEL_CATALOG_UNAVAILABLE","message":"Catalog unavailable","details":{"source":"cloud"}});
    let result =
        serde_json::to_value(app_facade_api::response::outcome(target, data.clone())).unwrap();
    assert_eq!(result["status"], "partial");
    assert_eq!(result["warnings"][0], data["catalogProblem"]);
    let projected = app_facade_api::response::essential(target, &data);
    assert_eq!(
        projected["sourceModels"][0]["models"][0]["selectableUseCases"],
        json!(["chat", "suggestion"])
    );
    assert_eq!(projected["catalogProblem"], data["catalogProblem"]);
}

#[test]
fn selections_require_identity_and_one_revision_without_legacy_fields() {
    let valid = json!({"useCase":"chat","sourceId":"router-key","modelId":"id","expectedRevision":0,"preferences":{"thinking":false,"temperature":0}});
    let saved: SaveSelectionInput = serde_json::from_value(valid.clone()).unwrap();
    assert_eq!(saved.preferences.thinking, Some(false));
    assert_eq!(saved.preferences.temperature, Some(0.0));
    for key in ["sourceId", "modelId", "useCase", "expectedRevision"] {
        let mut v = valid.clone();
        v.as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<SaveSelectionInput>(v).is_err());
    }
    for key in [
        "provider",
        "model",
        "mode",
        "mapping",
        "temperature",
        "ready",
    ] {
        let mut v = valid.clone();
        v[key] = json!("deprecated");
        assert!(serde_json::from_value::<SaveSelectionInput>(v).is_err());
    }
    assert_eq!(sources().len(), 14);
    for (use_case, expected) in [
        ("chat", "complete"),
        ("suggestion", "complete"),
        ("decision", "decide"),
        ("asr", "transcribe"),
        ("tts", "synthesize"),
    ] {
        assert_eq!(operation(use_case), Some(expected));
    }
    assert_eq!(operation("agent"), None);
}

#[test]
fn retirement_notices_are_read_only_and_not_source_changes() {
    let corpus: Value =
        serde_json::from_str(include_str!("../fixtures/model.conformance.json")).unwrap();
    let summary = &corpus["valid"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["type"] == "Summary")
        .unwrap()["value"];
    let selection: Selection = serde_json::from_value(summary["selections"][0].clone()).unwrap();
    let notice = selection.override_notice.unwrap();
    assert_eq!(notice.reason, RetirementReason::ModelRetired);
    assert_eq!(Some(notice.to_model_id.clone()), selection.model_id);
    let mut input =
        json!({"useCase":"chat","sourceId":"meowlink","modelId":"new","expectedRevision":1});
    assert!(serde_json::from_value::<SaveSelectionInput>(input.clone()).is_ok());
    input["overrideNotice"] = json!(notice);
    assert!(serde_json::from_value::<SaveSelectionInput>(input).is_err());
    let mut rule = json!({"targetModelId":"new","reason":"service_discontinued"});
    assert!(serde_json::from_value::<RetirementOverride>(rule.clone()).is_ok());
    rule["sourceId"] = json!("other");
    assert!(serde_json::from_value::<RetirementOverride>(rule.clone()).is_err());
    rule.as_object_mut().unwrap().remove("sourceId");
    rule["reason"] = json!("network_failure");
    assert!(serde_json::from_value::<RetirementOverride>(rule).is_err());
}

#[test]
fn summary_includes_selection_problems_once_and_keeps_healthy_sources() {
    let target = "/app/model/summary";
    let voice = json!({"code":"TTS_VOICE_UNAVAILABLE","message":"Voice status unavailable",
        "details":{"sourceId":"hub-engine","useCase":"tts"}});
    let source = json!({"code":"MODEL_CATALOG_UNAVAILABLE","message":"Catalog unavailable",
        "details":{"sourceId":"router-key"}});
    let mut data = json!({"sources":[{"sourceId":"hub-engine"}],
        "selections":[{"useCase":"tts","problem":voice}]});
    let outcome = |value: &Value| {
        serde_json::to_value(app_facade_api::response::outcome(target, value.clone())).unwrap()
    };
    let result = outcome(&data);
    assert_eq!(result["status"], "partial");
    assert_eq!(result["warnings"], json!([voice]));
    assert_eq!(result["data"], data);
    data["sources"][0]["problem"] = source.clone();
    data["selections"][0]["problem"] = source.clone();
    assert_eq!(outcome(&data)["warnings"], json!([source]));
    data["selections"][0]["problem"] = json!({"message":"missing code"});
    assert_eq!(outcome(&data)["status"], "error");
}

#[test]
fn override_notice_time_is_localized_only_on_declared_model_paths() {
    for (target, key) in [
        ("/app/model/summary", "selections"),
        ("/app/model/selection/list", "selections"),
        ("/app/model/selection/save", "selection"),
    ] {
        let row = json!({"overrideNotice":{"switchedAtMs":123},"revision":123});
        let mut data = json!({"switchedAtMs":123});
        data[key] = if key == "selection" {
            row
        } else {
            json!([row])
        };
        app_facade_api::response::time::localize(target, &mut data, "Asia/Shanghai");
        let localized = if key == "selection" {
            &data[key]
        } else {
            &data[key][0]
        };
        assert_eq!(
            localized["overrideNotice"]["switchedAtMs"],
            "1970-01-01 08:00:00.123 +08:00 (Asia/Shanghai)"
        );
        assert_eq!(localized["revision"], 123);
        assert_eq!(data["switchedAtMs"], 123);
    }
}
