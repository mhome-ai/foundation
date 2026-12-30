use serde_json::{Value, json};

#[test]
fn only_catalog_cards_are_pinnable_and_all_required_entries_survive() {
    let mut schema: Value =
        serde_json::from_str(include_str!("../schema/client-navigation.v1.schema.json")).unwrap();
    schema["$ref"] = json!("#/definitions/updateRequest");
    let validator = jsonschema::validator_for(&schema).unwrap();
    let catalog: Value =
        serde_json::from_str(include_str!("../manifest/navigation-cards.v1.json")).unwrap();
    let menu = &catalog["cardIds"].as_array().unwrap()[3..];
    for layout in ["compact", "wide"] {
        assert!(validator.is_valid(
            &json!({"layout":layout,"cardIds":["dashboard","now","menu"],"menuCardIds":menu})
        ));
    }
    for invalid in [
        json!({"layout":"phone","cardIds":["dashboard","now","menu"]}),
        json!({"layout":"compact","cardIds":["dashboard","now"]}),
        json!({"layout":"compact","cardIds":["dashboard","now","menu","menu"]}),
        json!({"layout":"compact","cardIds":["dashboard","now","menu","/entity/secret"]}),
        json!({"layout":"compact","cardIds":["dashboard","now","menu"],"userId":"another-user"}),
    ] {
        let mut invalid = invalid;
        invalid["menuCardIds"] = json!(menu);
        assert!(!validator.is_valid(&invalid), "{invalid}");
    }
    assert_eq!(
        catalog["cardIds"],
        schema["definitions"]["cardIds"]["items"]["enum"]
    );
    assert_eq!(
        catalog["requiredCardIds"],
        json!(["dashboard", "now", "menu"])
    );
}

#[test]
fn both_lists_are_required_on_requests_and_saved_profiles() {
    let catalog: Value =
        serde_json::from_str(include_str!("../manifest/navigation-cards.v1.json")).unwrap();
    for kind in ["updateRequest", "profile"] {
        let mut schema: Value =
            serde_json::from_str(include_str!("../schema/client-navigation.v1.schema.json"))
                .unwrap();
        schema["$ref"] = json!(format!("#/definitions/{kind}"));
        let validator = jsonschema::validator_for(&schema).unwrap();
        let mut nav = catalog["cardIds"].as_array().unwrap().clone();
        let menu = nav.remove(nav.iter().position(|id| id == "menu").unwrap());
        nav.push(menu);
        let mut input = json!({"layout":"wide","cardIds":nav});
        if kind == "profile" {
            input["revision"] = json!("rev");
        }
        assert!(!validator.is_valid(&input));
        input["menuCardIds"] = json!([]);
        assert!(validator.is_valid(&input));
        for invalid in [
            json!(["dashboard"]),
            json!(["menu"]),
            json!(["widgets", "widgets"]),
            json!(["/arbitrary"]),
            Value::Null,
        ] {
            input["menuCardIds"] = invalid;
            assert!(!validator.is_valid(&input));
        }
    }
}

#[test]
fn navigation_is_a_user_cloud_contract() {
    use app_facade_api::client::*;
    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    let auth: Value =
        serde_json::from_str(include_str!("../manifest/authorization.v1.json")).unwrap();
    let domain = &manifest["domains"]["clientNavigation"];
    assert!(manifest["domains"].get("userNavigation").is_none());
    assert_eq!(domain["owner"], "cloudAccount");
    assert_eq!(
        domain["requestTargets"],
        json!([NAVIGATION_CATALOG, NAVIGATION_GET, NAVIGATION_UPDATE])
    );
    assert_eq!(domain["eventTargets"], json!([NAVIGATION_CHANGED]));
    assert_eq!(domain["contract"], NAVIGATION_CONTRACT);
    let catalog: Value =
        serde_json::from_str(include_str!("../manifest/navigation-cards.v1.json")).unwrap();
    assert_eq!(catalog["contract"], NAVIGATION_CONTRACT);
    let mut defaults = catalog["requiredCardIds"].as_array().unwrap().clone();
    defaults.extend(
        catalog["defaultMenuCardIds"]
            .as_array()
            .unwrap()
            .iter()
            .cloned(),
    );
    let mut all = catalog["cardIds"].as_array().unwrap().clone();
    for list in [&mut all, &mut defaults] {
        list.sort_by_key(|v| v.as_str().unwrap().to_owned());
    }
    assert_eq!(all, defaults);
    for target in domain["requestTargets"].as_array().unwrap() {
        let expected = if target.as_str().unwrap().ends_with("update") {
            "userWrite"
        } else {
            "userRead"
        };
        assert_eq!(auth["operations"][target.as_str().unwrap()], expected);
    }
}

#[test]
fn only_an_authenticated_user_can_read_or_write_personal_navigation() {
    use app_facade_api::{
        authorization,
        routing::{ExecutionSelector, route_policy_for_target},
    };
    use core_api::{client_identity::ClientPrincipal, space_access::SpaceAccessFacts};
    let user = ClientPrincipal::User {
        user_id: "alice".into(),
    };
    let space = ClientPrincipal::Space {
        tenant_id: "tenant".into(),
        space_id: "home".into(),
    };
    for target in [
        "/app/client/navigation/catalog",
        "/app/client/navigation/get",
        "/app/client/navigation/update",
    ] {
        assert_eq!(
            route_policy_for_target(target).unwrap().execution,
            ExecutionSelector::Cloud
        );
        let policy = authorization::required(target).unwrap();
        assert!(policy.allows(&SpaceAccessFacts {
            principal: &user,
            tenant_id: "",
            space_id: "",
            member_role: None
        }));
        assert!(!policy.allows(&SpaceAccessFacts {
            principal: &space,
            tenant_id: "tenant",
            space_id: "home",
            member_role: None
        }));
    }
}

#[test]
fn no_old_request_or_event_is_callable() {
    use app_facade_api::authorization;
    for target in [
        "/app/user/navigation/catalog",
        "/app/user/navigation/get",
        "/app/user/navigation/update",
        "/user/navigation/changed",
        "/client/navigation/changed",
        "/app/client/navigation/changed",
    ] {
        assert!(authorization::required(target).is_none(), "{target}");
    }
}
