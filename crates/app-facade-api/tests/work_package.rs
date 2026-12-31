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
