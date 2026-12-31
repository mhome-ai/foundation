use app_facade_api::{
    authorization::{required, OperationPolicy},
    work_package::*,
};
use serde_json::json;

#[test]
fn project_checks_have_closed_inputs_and_no_receipt() {
    for mut value in [
        json!({"operation":"skinCard","target":"skin:default:card:id","patternId":"light"}),
        json!({"operation":"validate","projectId":"p","revision":1,"params":{}}),
        json!({"operation":"validate","projectId":"p","revision":1,"target":"skin:default:card:id","params":{}}),
    ] {
        let check: Request = serde_json::from_value(value.clone()).unwrap();
        assert!(check.receipt().is_none());
        value["userId"] = json!("other");
        assert!(serde_json::from_value::<Request>(value).is_err());
    }
}

#[test]
fn portable_files_and_one_entry() {
    let file = Item {
        path: "src/view.js".into(),
        media_type: "text/javascript".into(),
        size_bytes: 12,
        sha256: "e".repeat(64),
    };
    let mut m = Manifest {
        format: 1,
        package_id: "local-123".into(),
        kind: "panel".into(),
        kind_version: 1,
        entry: file.path.clone(),
        requires: vec!["panel.v1".into()],
        permissions: vec![],
        files: vec![file.clone()],
    };
    assert!(m.valid());
    for bad in [
        "../x",
        "C:/x",
        "Lpt9.png",
        "manifest.json/a",
        "src/.env",
        "a//b",
        "a.",
        "/x",
    ] {
        assert!(!valid_inventory(&[Item {
            path: bad.into(),
            ..file.clone()
        }]));
    }
    for other in [
        "SRC/other.js",
        "SRC/view.js",
        "src",
        "src/view.js",
        "src/view.js/file",
    ] {
        let mut pair = [
            file.clone(),
            Item {
                path: other.into(),
                ..file.clone()
            },
        ];
        pair.sort_by_key(|x| x.path.clone());
        assert!(!valid_inventory(&pair));
    }
    for (size, digest) in [
        (0, "a".repeat(64)),
        (8388609, "a".repeat(64)),
        (1, "A".repeat(64)),
        (1, "a".repeat(63)),
    ] {
        assert!(!valid_inventory(&[Item {
            size_bytes: size,
            sha256: digest,
            ..file.clone()
        }]));
    }
    m.kind_version = 0;
    assert!(!m.valid());
    m.kind_version = 1;
    m.format = 2;
    assert!(!m.valid());
    m.format = 1;
    m.entry = "absent".into();
    assert!(!m.valid());
    assert!(serde_json::from_value::<Request>(
        json!({"operation":"status","target":"x","userId":"spoof"})
    )
    .is_err());
}
#[test]
fn only_runtime_views_allow_read() {
    use app_facade_api::routing::{route_policy_for_target, ExecutionSelector};
    let spec: serde_json::Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    let dom = &spec["domains"]["workPackages"];
    assert_eq!(dom["eventTargets"], json!(["/ui/workPackage/reportUpdate"]));
    assert_eq!(dom["requestTargets"].as_array().unwrap().len(), 17);
    for op in [
        "environment",
        "skinCard",
        "validate",
        "list",
        "snapshot",
        "source",
        "upload",
        "save",
        "preview",
        "job",
        "stop",
        "enable",
        "unbind",
        "usages",
        "delete",
        "status",
        "resource",
    ] {
        let path = format!("/app/work/package/{op}");
        assert!(dom["requestTargets"]
            .as_array()
            .unwrap()
            .contains(&json!(path)));
        assert_eq!(
            route_policy_for_target(&path).unwrap().execution,
            ExecutionSelector::Hub
        );
        let policy = if matches!(op, "status" | "resource") {
            OperationPolicy::SpaceRead
        } else {
            OperationPolicy::SpaceWrite
        };
        assert_eq!(required(&format!("/app/work/package/{op}")), Some(policy));
    }
}

#[test]
fn panel_work_separates_declared_slots_from_local_bindings() {
    let descriptor =
        json!({"slots":[{"name":"room","capabilityId":"basic.device.state.temperature"}]});
    let params = json!({"name":"Room","bindings":{"room":"meowlink://entity?type=basic.device.Device&id=D1"}});
    let portable: PanelDescriptor = serde_json::from_value(descriptor.clone()).unwrap();
    let local: PanelParams = serde_json::from_value(params.clone()).unwrap();
    assert_eq!(serde_json::to_value(portable).unwrap(), descriptor);
    assert_eq!(serde_json::to_value(local).unwrap(), params);
    let mut mixed = descriptor;
    mixed["slots"][0]["href"] = params["bindings"]["room"].clone();
    assert!(serde_json::from_value::<PanelDescriptor>(mixed).is_err());
    assert!(serde_json::from_value::<PanelParams>(
        json!({"name":"Room","bindings":{},"approved":true})
    )
    .is_err());
}

#[test]
fn skin_bindings_do_not_choose_code_or_grant_access() {
    let mut value = json!({"patternId":"basic.device.light","config":{"color":"red"}});
    let p: SkinParams = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(p).unwrap(), value);
    value["rendererId"] = json!("override");
    assert!(serde_json::from_value::<SkinParams>(value).is_err());
    assert!(serde_json::from_value::<SkinParams>(json!({"patternId":"abc","config":[]})).is_err());
}

#[test]
fn live_sources_are_closed_and_require_the_complete_binding() {
    let origin = json!({"target":"skin:default:card:lamp","generation":3,"buildId":"live"});
    for mut input in [
        json!({"operation":"snapshot","projectId":"p","revision":2}),
        json!({"operation":"source","projectId":"p","revision":2,"path":"skin.json","offset":0}),
        json!({"operation":"save","projectId":"p","baseRevision":4,"kind":"skin","requestId":"save","name":"Lamp","files":[]}),
        json!({"operation":"preview","projectId":"p","revision":2,"target":"skin:default:card:other","generation":0,"params":{},"requestId":"preview"}),
    ] {
        input["origin"] = origin.clone();
        let parsed: Request = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), input);
        for key in ["target", "generation", "buildId"] {
            let mut missing = input.clone();
            missing["origin"].as_object_mut().unwrap().remove(key);
            assert!(serde_json::from_value::<Request>(missing).is_err());
        }
        input["origin"]["approved"] = json!(true);
        assert!(serde_json::from_value::<Request>(input).is_err());
    }
}

#[test]
fn management_retries_bind_to_exact_build_and_reject_unknown_fields() {
    for op in ["apply", "rollback", "uninstall", "installations"] {
        let mut req = json!({"operation":op});
        if op != "installations" {
            req["requestId"] = json!("operation");
            if op != "uninstall" {
                req["target"] = json!("panel:one");
                req["generation"] = json!(2);
            }
            if op != "rollback" {
                req["buildId"] = json!("confirmed");
            }
        }
        assert!(serde_json::from_value::<Request>(req).is_err());
    }
    for op in ["enable", "unbind"] {
        let mut req =
            json!({"operation":op,"requestId":"operation","target":"panel:one","generation":2});
        if op == "enable" {
            req["digest"] = json!("a".repeat(64));
            assert!(serde_json::from_value::<Request>(req.clone()).is_err());
            req["buildId"] = json!("confirmed");
        }
        let decoded: Request = serde_json::from_value(req.clone()).unwrap();
        assert_eq!(decoded.receipt(), Some("operation"));
        req["selectionRevision"] = json!(1);
        assert!(serde_json::from_value::<Request>(req).is_err());
    }
}

#[test]
fn environment_accepts_only_the_work_kind() {
    let request: Request =
        serde_json::from_value(json!({"operation":"environment","kind":"panel"})).unwrap();
    assert_eq!(request.receipt(), None);
    for field in ["spaceId", "path", "install", "userId"] {
        assert!(serde_json::from_value::<Request>(
            json!({"operation":"environment","kind":"skin",(field):"x"})
        )
        .is_err());
    }
}
