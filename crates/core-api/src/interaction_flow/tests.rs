use super::*;
use serde_json::json;

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../fixtures/interaction-flow-node.conformance.json"
    ))
    .unwrap()
}

fn definition() -> Value {
    fixture()["definitionResponse"]["definition"].take()
}

fn validate(value: &Value) -> Result<(), FlowValidationError> {
    serde_json::from_value::<InteractionFlowDefinition>(value.clone())
        .unwrap()
        .validate()
}

fn schema() -> &'static jsonschema::Validator {
    static SCHEMA: std::sync::OnceLock<jsonschema::Validator> = std::sync::OnceLock::new();
    SCHEMA.get_or_init(|| {
        jsonschema::validator_for(&serde_json::from_str(NODE_PROTOCOL_SCHEMA).unwrap()).unwrap()
    })
}

fn check_wire(def: &Value, valid: bool) {
    let mut flow = fixture();
    flow["definitionResponse"]["definition"] = def.clone();
    let errors = schema()
        .iter_errors(&flow)
        .map(|e| e.to_string())
        .collect::<Vec<_>>();
    assert_eq!(errors.is_empty(), valid, "{errors:?} for {def}");
    let parsed = serde_json::from_value::<InteractionFlowDefinition>(def.clone());
    if valid {
        let parsed = parsed.unwrap();
        parsed.validate().unwrap();
        flow["definitionResponse"]["definition"] = serde_json::to_value(&parsed).unwrap();
        assert!(schema().is_valid(&flow));
        assert_eq!(
            serde_json::from_value::<InteractionFlowDefinition>(
                flow["definitionResponse"]["definition"].clone()
            )
            .unwrap(),
            parsed
        );
    } else if let Ok(parsed) = parsed {
        assert!(parsed.validate().is_err(), "accepted invalid {def}");
    }
}

fn reference(root: &str) -> Value {
    json!({"type":"ref","valueRef":{"root":root}})
}

fn resolver(name: &str, dep: &str) -> Value {
    json!({"outputVar":name,"handler":{"operation":"lookup","args":[reference(dep)]},
           "public":["name"],"ephemeralMedia":["qr"]})
}

fn field(def: &mut Value) -> &mut Value {
    &mut def["steps"]["credentials"]["content"]["form"]["fields"][0]
}

#[test]
fn node_routes_and_requests_do_not_accept_routing_identity() {
    assert_eq!(
        definition_target("camera"),
        "/camera/interaction-flow/definition"
    );
    assert_eq!(execute_target("camera"), "/camera/interaction-flow/execute");
    assert_eq!(close_target("camera"), "/camera/interaction-flow/close");
    let request = serde_json::from_value::<FlowExecuteRequest>(json!({
        "flowId": "provider.connect",
        "sourceSessionId": "source-1",
        "definitionRevision": "sha256:abc",
        "operation": "provider.discover",
        "operationId": "operation-1",
        "args": [],
        "nodeId": "untrusted"
    }));
    assert!(request.is_err());
}

#[test]
fn durable_submission_contract_is_typed_and_closed() {
    assert_eq!(
        complete_target("camera"),
        "/camera/interaction-flow/complete"
    );
    assert_eq!(
        submission_target("camera", false),
        "/camera/interaction-flow/submission/status"
    );
    assert_eq!(
        submission_target("camera", true),
        "/camera/interaction-flow/submission/retry"
    );
    let mut fixture = fixture();
    let complete: FlowCompleteRequest =
        serde_json::from_value(fixture["completeRequest"].clone()).unwrap();
    assert_eq!(
        serde_json::to_value(&complete.submission).unwrap(),
        fixture["submissionRequest"]
    );
    let schema: Value = serde_json::from_str(NODE_PROTOCOL_SCHEMA).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for response in [
        json!({"status":"notFound"}),
        json!({"status":"accepted"}),
        json!({"status":"completed","result":{"id":"saved"}}),
    ] {
        let typed: FlowSubmissionResponse = serde_json::from_value(response.clone()).unwrap();
        assert_eq!(serde_json::to_value(typed).unwrap(), response);
        fixture["submissionResponse"] = response;
        assert!(validator.is_valid(&fixture));
    }
    for response in [
        json!({"status":"accepted","material":{"password":"secret"}}),
        json!({"status":"running"}),
    ] {
        assert!(serde_json::from_value::<FlowSubmissionResponse>(response.clone()).is_err());
        fixture["submissionResponse"] = response;
        assert!(!validator.is_valid(&fixture));
    }
    fixture["submissionResponse"] = json!({"status":"accepted"});
    fixture["completeRequest"]["target"] = json!("/arbitrary");
    assert!(
        serde_json::from_value::<FlowCompleteRequest>(fixture["completeRequest"].clone()).is_err()
    );
    assert!(!validator.is_valid(&fixture));
}

#[test]
fn published_definition_preserves_actions_and_retry_navigation() {
    let mut d = definition();
    check_wire(&d, true);
    let parsed: InteractionFlowDefinition = serde_json::from_value(d.clone()).unwrap();
    let FlowTransition::Submit { action } = &parsed.steps["pair"].transition else {
        panic!()
    };
    let FlowSubmitRouting::Outcomes { outcomes } = &action.routing else {
        panic!()
    };
    assert_eq!(outcomes["pending"], FlowOutcomeTarget::Stay);
    assert_eq!(
        outcomes["paired"],
        FlowOutcomeTarget::Finish { irreversible: true }
    );
    assert!(matches!(
        &outcomes["restart"],
        FlowOutcomeTarget::Step {
            irreversible: false,
            ..
        }
    ));
    d["steps"]["credentials"]["transition"]["action"]["routing"]["target"]["irreversible"] =
        json!(true);
    d["steps"]["pair"]["transition"]["action"]["routing"] =
        json!({"type":"then","target":{"type":"finish"}});
    d["resolvers"]["$discovery"]
        .as_object_mut()
        .unwrap()
        .remove("refreshable");
    check_wire(&d, true);
    let parsed: InteractionFlowDefinition = serde_json::from_value(d).unwrap();
    assert!(!parsed.resolvers["$discovery"].refreshable);
}

#[test]
fn editable_suggestions_allow_manual_defaults_and_selects_require_membership() {
    let mut d = definition();
    field(&mut d)["defaultValue"] = json!("manual");
    check_wire(&d, true);
    field(&mut d)["options"] = json!([{"label":"First","value":"one"},"two"]);
    check_wire(&d, false);
    field(&mut d).as_object_mut().unwrap().remove("optionsRef");
    check_wire(&d, true);
    field(&mut d)["control"] = json!("select");
    assert!(validate(&d).is_err());
    field(&mut d)["defaultValue"] = json!("one");
    check_wire(&d, true);
    field(&mut d).as_object_mut().unwrap().remove("options");
    check_wire(&d, false);
    field(&mut d)["control"] = json!("text");
    for key in ["emptyText", "errorText"] {
        let mut bad = d.clone();
        field(&mut bad).as_object_mut().unwrap().remove(key);
        check_wire(&bad, false);
    }
    for key in ["emptyText", "errorText"] {
        field(&mut d).as_object_mut().unwrap().remove(key);
    }
    check_wire(&d, true);
    for control in ["longText", "password", "boolean"] {
        let mut bad = definition();
        field(&mut bad)["control"] = json!(control);
        if control == "boolean" {
            field(&mut bad)["valueType"] = json!("boolean");
        }
        check_wire(&bad, false);
    }
}

#[test]
fn sensitive_inputs_have_no_default_or_read_only_mode_and_reuse_has_stable_shape() {
    for control in ["password", "text", "longText"] {
        let mut d = definition();
        let f = &mut d["steps"]["credentials"]["content"]["form"]["fields"][1];
        f["control"] = json!(control);
        f["sensitive"] = json!(control != "password");
        assert!(serde_json::from_value::<FlowFormField>(f.clone())
            .unwrap()
            .is_sensitive());
        check_wire(&d, true);
        for (name, value) in [
            ("readOnly", json!(true)),
            ("defaultValue", json!("secret")),
            ("defaultValueRef", json!({"root":"$host"})),
        ] {
            let mut bad = d.clone();
            bad["steps"]["credentials"]["content"]["form"]["fields"][1][name] = value;
            check_wire(&bad, false);
        }
    }
    let mut d = definition();
    let path = "/steps/pair/content/form/fields";
    *d.pointer_mut(path).unwrap() = json!([{"var":"$host","control":"select","valueType":"string","required":true,"options":["one"]},
        {"var":"$password","control":"text","valueType":"string","required":true,"sensitive":true}]);
    check_wire(&d, true);
    for extra in [
        json!({"sensitive":true}),
        json!({"repeat":true}),
        json!({"control":"boolean","valueType":"boolean"}),
    ] {
        let mut bad = d.clone();
        let f = &mut bad.pointer_mut(path).unwrap()[0];
        *f = json!({"var":"$host","control":"text","valueType":"string","required":false});
        f.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(validate(&bad).is_err());
    }
}

#[test]
fn public_refs_require_exact_paths_and_never_include_sensitive_inputs_or_context() {
    let mut d = definition();
    d["steps"]["auth"] = json!({"id":"auth","content":{"type":"externalAuth","presentation":{},
        "completionMode":"callback","authorizationUrlRef":{"root":"$challenge","path":["camera","address"]}},
        "transition":{"type":"finish","irreversible":true}});
    d["steps"]["pair"]["content"]["form"]["fields"] = json!([{"var":"$url","control":"text","valueType":"string","required":false,"defaultValueRef":{"root":"$host"}}]);
    check_wire(&d, true);
    for path in [
        "/steps/pair/content/presentation/displays/0/valueRef",
        "/steps/pair/content/form/fields/0/defaultValueRef",
        "/steps/auth/content/authorizationUrlRef",
        "/confirm/summary/items/0/valueRef",
    ] {
        for r in [
            json!({"root":"$host"}),
            json!({"root":"$challenge","path":["camera","address"]}),
        ] {
            let mut good = d.clone();
            *good.pointer_mut(path).unwrap() = r;
            check_wire(&good, true);
        }
        for r in [
            json!({"root":"$context"}),
            json!({"root":"$env"}),
            json!({"root":"$password"}),
            json!({"root":"$host","path":["name"]}),
            json!({"root":"$challenge"}),
            json!({"root":"$challenge","path":["camera"]}),
            json!({"root":"$challenge","path":["qr"]}),
            json!({"root":"$discovery","path":["token"]}),
        ] {
            let mut bad = d.clone();
            *bad.pointer_mut(path).unwrap() = r;
            assert!(validate(&bad).is_err(), "{path}");
        }
        let mut bad = d.clone();
        field(&mut bad)["sensitive"] = json!(true);
        *bad.pointer_mut(path).unwrap() = json!({"root":"$host"});
        assert!(validate(&bad).is_err());
    }
    let mut d = definition();
    d["lifecycle"]["complete"]["args"] = json!([reference("$context")]);
    check_wire(&d, true);
    d["lifecycle"]["complete"]["args"] = json!([reference("$env")]);
    check_wire(&d, false);
}

#[test]
fn producer_names_and_allowlists_are_bounded_and_unique() {
    let d = definition();
    let action = "/steps/pair/transition/action";
    for name in [
        "$context",
        "$env",
        "$host",
        "$discovery",
        "$challenge",
        "bad",
        "$1",
    ] {
        let mut bad = d.clone();
        bad.pointer_mut(action).unwrap()["saveAs"] = json!(name);
        assert!(validate(&bad).is_err());
    }
    let mut anonymous = d.clone();
    anonymous.as_object_mut().unwrap().remove("confirm");
    anonymous.as_object_mut().unwrap().remove("lifecycle");
    anonymous
        .pointer_mut(action)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("saveAs");
    check_wire(&anonymous, false);
    anonymous
        .pointer_mut(action)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("public");
    check_wire(&anonymous, true);
    for producer in ["/resolvers/$discovery", action] {
        for (key, max) in [
            ("public", MAX_PUBLIC_PATHS),
            ("ephemeralMedia", MAX_EPHEMERAL_MEDIA_PATHS),
        ] {
            for paths in [
                json!([""]),
                json!(["name", "name"]),
                json!(["name..child"]),
                json!(["name.1"]),
                json!([vec!["a"; MAX_VALUE_REF_PATH + 1].join(".")]),
                json!((0..=max).map(|i| format!("field{i}")).collect::<Vec<_>>()),
            ] {
                let mut bad = d.clone();
                bad.pointer_mut(producer).unwrap()[key] = paths;
                check_wire(&bad, false);
            }
        }
    }
}

#[test]
fn data_cycles_and_own_outputs_are_rejected_even_through_multiple_resolvers() {
    let mut d = definition();
    d["resolvers"]["$a"] = resolver("$a", "$pairing");
    d["resolvers"]["$b"] = resolver("$b", "$a");
    check_wire(&d, true);
    for dep in ["$pairing", "$b"] {
        for content in [
            json!({"type":"form","presentation":{"displays":[{"label":"Name","valueRef":{"root":dep,"path":["name"]}}]},"form":{}}),
            json!({"type":"form","presentation":{},"form":{"fields":[{"var":"$other","control":"text","required":false,"valueType":"string","defaultValueRef":{"root":dep,"path":["name"]}}]}}),
            json!({"type":"form","presentation":{},"form":{"fields":[{"var":"$other","control":"select","required":true,"valueType":"string","optionsRef":{"root":dep}}]}}),
            json!({"type":"externalAuth","presentation":{},"completionMode":"callback","authorizationUrlRef":{"root":dep,"path":["name"]}}),
        ] {
            let mut bad = d.clone();
            bad["steps"]["pair"]["content"] = content;
            assert!(validate(&bad)
                .unwrap_err()
                .to_string()
                .contains("own submit"));
        }
        let mut bad = d.clone();
        bad["steps"]["pair"]["transition"]["action"]["ephemeralMedia"] = json!(["qr"]);
        bad["steps"]["pair"]["content"]["presentation"]["media"][1]["valueRef"]["root"] =
            json!(dep);
        assert!(validate(&bad)
            .unwrap_err()
            .to_string()
            .contains("own submit"));
        let mut bad = d.clone();
        bad["steps"]["pair"]["transition"]["action"]["handler"]["args"] = json!([reference(dep)]);
        assert!(validate(&bad).unwrap_err().to_string().contains("cycle"));
    }
    for (producer, dep) in [
        ("/resolvers/$a", "$b"),
        ("/steps/credentials/transition/action", "$pairing"),
    ] {
        let mut bad = d.clone();
        bad.pointer_mut(producer).unwrap()["handler"]["args"] = json!([reference(dep)]);
        assert!(validate(&bad).unwrap_err().to_string().contains("cycle"));
    }
}

#[test]
fn projections_distinguish_media_options_and_public_properties() {
    let mut d = definition();
    d["resolvers"]["$info"] = resolver("$info", "$challenge");
    let pres = &mut d["steps"]["pair"]["content"]["presentation"];
    pres["media"][1]["valueRef"]["root"] = json!("$info");
    pres["displays"][0]["valueRef"] = json!({"root":"$info","path":["name"]});
    check_wire(&d, true);
    for r in [
        json!({"root":"$info"}),
        json!({"root":"$info","path":["name"]}),
        json!({"root":"$host"}),
    ] {
        let mut bad = d.clone();
        bad["steps"]["pair"]["content"]["presentation"]["media"][1]["valueRef"] = r;
        assert!(validate(&bad).is_err());
    }
    for root in ["$host", "$password", "$context", "$env", "$missing"] {
        let mut bad = d.clone();
        field(&mut bad)["optionsRef"] = json!({"root":root});
        assert!(validate(&bad).is_err());
    }
    d["steps"]["pair"]["content"]["form"]["fields"] = json!([{"var":"$choices","valueType":"string","control":"select","required":true,"optionsRef":{"root":"$challenge","path":["choices"]}}]);
    check_wire(&d, true);
}

#[test]
fn routes_are_closed_and_all_targets_exist() {
    let mut d = definition();
    d["steps"]["auth"] = json!({"id":"auth","content":{"type":"form","presentation":{},"form":{}},"transition":{"type":"step","stepId":"pair","irreversible":true}});
    check_wire(&d, true);
    for path in [
        "/steps/auth/transition/stepId",
        "/steps/credentials/transition/action/routing/target/stepId",
        "/steps/pair/transition/action/routing/outcomes/restart/stepId",
    ] {
        let mut bad = d.clone();
        *bad.pointer_mut(path).unwrap() = json!("missing");
        assert!(validate(&bad).is_err());
    }
    for outcomes in [
        json!({}),
        json!({"bad key":{"type":"stay"}}),
        json!((0..33)
            .map(|i| (format!("key{i}"), json!({"type":"stay"})))
            .collect::<HashMap<_, _>>()),
    ] {
        let mut bad = d.clone();
        bad["steps"]["pair"]["transition"]["action"]["routing"]["outcomes"] = outcomes;
        check_wire(&bad, false);
    }
}

#[test]
fn asset_sources_and_plain_markdown_are_checked_on_both_boundaries() {
    let mut d = definition();
    let src = "/steps/pair/content/presentation/media/0/src";
    for good in [
        "asset:icons/qr-code.svg",
        "asset:pair.png",
        "https://example.com/images/icon.png?rev=3",
    ] {
        *d.pointer_mut(src).unwrap() = json!(good);
        check_wire(&d, true);
    }
    for bad in [
        "http://host/p.png",
        "https://",
        "https:///path",
        "https://bad host/x",
        "javascript:alert(1)",
        "file:/x",
        "data:image/png,abc",
        "asset:../x.png",
        "asset:a/./b.png",
        "asset:a/.private/b.png",
        "asset:.hidden.svg",
        "asset:a//b.png",
        "asset:a\\b.svg",
        "asset:/x.png",
        "asset:a.jpeg",
        "asset: x.png",
        "asset:x.png#no",
        "asset:a%2fb.svg",
        "asset:a.png?x",
    ] {
        *d.pointer_mut(src).unwrap() = json!(bad);
        check_wire(&d, false);
    }
    let mut d = definition();
    for body in [
        "<TextInput />",
        "{{$secret}}",
        "<script>x</script>",
        "{{ $var.path }}",
    ] {
        d["steps"]["pair"]["content"]["presentation"]["body"] = json!(body);
        check_wire(&d, false);
    }
    d["steps"]["pair"]["content"]["presentation"]["body"] = json!("界".repeat(MAX_BODY_CHARS));
    check_wire(&d, true);
}

#[test]
fn obsolete_fields_and_missing_required_are_rejected_by_schema_and_serde() {
    for (path, key, value) in [
        (
            "/steps/pair/content/presentation",
            "renderer",
            json!("typedForm"),
        ),
        (
            "/steps/pair/content/presentation",
            "content",
            json!("obsolete"),
        ),
        ("/steps/pair/content", "renderRefs", json!([])),
        (
            "/steps/credentials/content/form/fields/0",
            "optionUnavailableText",
            json!("none"),
        ),
        (
            "/steps/pair",
            "transition",
            json!({"type":"dynamic","valueRef":{"root":"$discovery"}}),
        ),
        ("/confirm", "allowBack", json!(false)),
    ] {
        let mut d = definition();
        d.pointer_mut(path).unwrap()[key] = value;
        check_wire(&d, false);
    }
    let mut d = definition();
    field(&mut d).as_object_mut().unwrap().remove("required");
    check_wire(&d, false);
}

#[test]
fn only_successful_outcomes_can_be_irreversible() {
    let mut d = definition();
    d["steps"]["pair"]["transition"]["action"]["routing"]["outcomes"]["pending"]["irreversible"] =
        json!(true);
    check_wire(&d, false);
}

#[test]
fn reserved_bindings_and_unavailable_targets_are_rejected() {
    for reserved in ["$env", "$context"] {
        let mut d = definition();
        field(&mut d)["var"] = json!(reserved);
        check_wire(&d, false);
        let mut d = definition();
        d["resolvers"][reserved] = resolver(reserved, "$host");
        check_wire(&d, false);
    }
    let mut d = definition();
    d["steps"]["credentials"]["transition"]["action"]["routing"]["target"] = json!({"type":"stay"});
    check_wire(&d, false);
}

#[test]
fn presentation_and_guidance_limits_are_shared_with_the_schema() {
    for (path, length) in [
        ("/steps/pair/content/presentation/title", MAX_TITLE_CHARS),
        ("/steps/pair/content/presentation/body", MAX_BODY_CHARS),
        ("/steps/pair/content/presentation/media/0/alt", 1024),
        (
            "/steps/pair/content/presentation/displays/0/label",
            MAX_LABEL_CHARS,
        ),
        ("/steps/pair/transition/action/label", 128),
        (
            "/steps/credentials/content/form/fields/0/help",
            MAX_FIELD_TEXT_CHARS,
        ),
        (
            "/steps/credentials/content/form/fields/0/emptyText",
            MAX_FIELD_TEXT_CHARS,
        ),
        (
            "/steps/credentials/content/form/fields/0/errorText",
            MAX_FIELD_TEXT_CHARS,
        ),
        ("/confirm/summary/title", MAX_TITLE_CHARS),
    ] {
        let mut d = definition();
        *d.pointer_mut(path).unwrap() = json!("x".repeat(length + 1));
        check_wire(&d, false);
    }
    for (path, count) in [
        ("/steps/pair/content/presentation/media", MAX_MEDIA_PER_STEP),
        (
            "/steps/pair/content/presentation/displays",
            MAX_DISPLAYS_PER_STEP,
        ),
        ("/confirm/summary/items", MAX_DISPLAYS_PER_STEP),
    ] {
        let mut d = definition();
        let items = d.pointer_mut(path).unwrap();
        *items = json!(vec![items[0].clone(); count + 1]);
        check_wire(&d, false);
    }
}

#[test]
fn same_step_resolvers_cannot_depend_on_sensitive_inputs_directly_or_transitively() {
    for (control, sensitive) in [("password", false), ("text", true)] {
        let mut base = definition();
        base["steps"]["credentials"]["content"]["form"]["fields"][1]["control"] = json!(control);
        base["steps"]["credentials"]["content"]["form"]["fields"][1]["sensitive"] =
            json!(sensitive);
        base["resolvers"]["$direct"] = resolver("$direct", "$password");
        base["resolvers"]["$chained"] = resolver("$chained", "$direct");

        // Two-step separation is legal: pair step renders resolvers that read $password collected earlier.
        let mut two_step = base.clone();
        two_step["steps"]["pair"]["content"]["presentation"]["displays"][0]["valueRef"] =
            json!({"root":"$chained","path":["name"]});
        two_step["steps"]["pair"]["content"]["form"]["fields"] = json!([
            {"var":"$model","control":"select","valueType":"string","required":true,"optionsRef":{"root":"$direct"}}
        ]);
        check_wire(&two_step, true);

        // A submit action output saved on an earlier step is a leaf even if the next step also has a sensitive field.
        let mut submit_leaf = base.clone();
        submit_leaf["resolvers"]["$fromSubmit"] = resolver("$fromSubmit", "$challenge");
        submit_leaf["steps"]["pair"]["content"]["form"]["fields"] = json!([
            {"var":"$password","control":control,"valueType":"string","required":true,"sensitive":sensitive},
            {"var":"$choice","control":"select","valueType":"string","required":true,"optionsRef":{"root":"$fromSubmit"}}
        ]);
        check_wire(&submit_leaf, true);

        // Same-step render/hydration references through either direct or transitive resolvers are rejected.
        for dep in ["$direct", "$chained"] {
            let mut bad_options = base.clone();
            bad_options["steps"]["credentials"]["content"]["form"]["fields"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "var":"$model","control":"select","valueType":"string","required":true,
                    "optionsRef":{"root":dep}
                }));
            assert!(validate(&bad_options)
                .unwrap_err()
                .to_string()
                .contains("sensitive input from the same step"));

            let mut bad_default = base.clone();
            bad_default["steps"]["credentials"]["content"]["form"]["fields"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "var":"$endpoint","control":"text","valueType":"string","required":false,
                    "defaultValueRef":{"root":dep,"path":["name"]}
                }));
            assert!(validate(&bad_default)
                .unwrap_err()
                .to_string()
                .contains("sensitive input from the same step"));

            let mut bad_display = base.clone();
            bad_display["steps"]["credentials"]["content"]["presentation"]["displays"] = json!([
                {"label":"Account","valueRef":{"root":dep,"path":["name"]}}
            ]);
            assert!(validate(&bad_display)
                .unwrap_err()
                .to_string()
                .contains("sensitive input from the same step"));

            let mut bad_media = base.clone();
            bad_media["steps"]["credentials"]["content"]["presentation"]["media"] = json!([
                {"type":"ephemeral","kind":"qr","valueRef":{"root":dep,"path":["qr"]},"alt":"Code"}
            ]);
            assert!(validate(&bad_media)
                .unwrap_err()
                .to_string()
                .contains("sensitive input from the same step"));
        }

        // Same-step submit action and lifecycle handlers may still consume sensitive inputs or resolvers over them.
        let mut submit_uses_resolver = base.clone();
        submit_uses_resolver["steps"]["credentials"]["transition"]["action"]["handler"]["args"] =
            json!([reference("$host"), reference("$chained")]);
        check_wire(&submit_uses_resolver, true);
    }
}

#[test]
fn option_dependencies_are_acyclic_on_every_form_even_with_a_seed() {
    // An earlier step may have supplied a value. This must not license a cycle.
    let mut flow = json!({
        "protocolVersion":1, "flowId":"lookup", "startStepId":"initial",
        "steps":{
            "initial":{"id":"initial","content":{"type":"form","presentation":{},"form":{"fields":[
                {"var":"$country","valueType":"string","control":"text","required":true}
            ]}},"transition":{"type":"step","stepId":"pick"}},
            "pick":{"id":"pick","content":{"type":"form","presentation":{},"form":{"fields":[]}},"transition":{"type":"finish"}}
        },
        "resolvers":{
            "$countries":resolver("$countries","$country"),
            "$filtered":resolver("$filtered","$countries"),
            "$cities":resolver("$cities","$city"),
            "$byCopy":resolver("$byCopy","$copy")
        }
    });
    let select = json!({"var":"$country","control":"select","valueType":"string","required":true,"optionsRef":{"root":"$countries"}});
    let city = json!({"var":"$city","control":"select","valueType":"string","required":false,"optionsRef":{"root":"$filtered"}});
    let copy = json!({"var":"$copy","control":"text","valueType":"string","readOnly":true,"required":true,"defaultValueRef":{"root":"$country"}});
    let mut check = |changes: Value, blocked: bool| {
        let mut country = select.clone();
        country
            .as_object_mut()
            .unwrap()
            .extend(changes.as_object().unwrap().clone());
        flow["steps"]["pick"]["content"]["form"]["fields"] = json!([country, city, copy]);
        if blocked {
            assert!(validate(&flow)
                .unwrap_err()
                .to_string()
                .contains("select option dependency cycle"));
        } else {
            check_wire(&flow, true);
        }
    };
    check(json!({}), true);
    check(json!({"required":false}), true);
    check(json!({"defaultValue":"us"}), true);
    check(json!({"optionsRef":{"root":"$filtered"}}), true);
    check(json!({"optionsRef":{"root":"$cities"}}), true);
    check(
        json!({"optionsRef":{"root":"$cities"},"defaultValue":"us"}),
        true,
    );
    check(json!({"optionsRef":{"root":"$byCopy"}}), true);
    check(json!({"control":"text"}), false);
    // Also cover an unseeded start and a default from an independent input.
    flow["startStepId"] = json!("pick");
    flow["steps"].as_object_mut().unwrap().remove("initial");
    let fields = &mut flow["steps"]["pick"]["content"]["form"]["fields"];
    fields[0] = select;
    fields[2] = json!({"var":"$copy","control":"text","valueType":"string","required":false});
    assert!(validate(&flow)
        .unwrap_err()
        .to_string()
        .contains("select option dependency cycle"));
    flow["steps"]["pick"]["content"]["form"]["fields"][0]["defaultValueRef"] =
        json!({"root":"$copy"});
    assert!(validate(&flow)
        .unwrap_err()
        .to_string()
        .contains("select option dependency cycle"));
    flow["steps"]["pick"]["content"]["form"]["fields"][0]["optionsRef"] = json!({"root":"$byCopy"});
    check_wire(&flow, true);
}

#[test]
fn definition_subject_counts_unicode_scalars_without_changing_other_identifiers() {
    let mut flow = fixture();
    for (value, valid) in [
        (json!("a".repeat(150)), true),
        (json!("🐾".repeat(256)), true),
        (json!("喵".repeat(257)), false),
        (json!(""), false),
        (Value::Null, false),
    ] {
        flow["definitionRequest"]["subjectId"] = value;
        let parsed =
            serde_json::from_value::<FlowDefinitionRequest>(flow["definitionRequest"].clone());
        assert_eq!(schema().is_valid(&flow), valid);
        assert_eq!(parsed.is_ok(), valid);
        if valid {
            assert_eq!(
                serde_json::to_value(parsed.unwrap()).unwrap(),
                flow["definitionRequest"]
            );
        }
    }
    flow["definitionRequest"]
        .as_object_mut()
        .unwrap()
        .remove("subjectId");
    assert!(schema().is_valid(&flow));
    assert!(
        serde_json::from_value::<FlowDefinitionRequest>(flow["definitionRequest"].clone())
            .unwrap()
            .subject_id
            .is_none()
    );
    flow["definitionRequest"]["flowId"] = json!("a".repeat(129));
    assert!(!schema().is_valid(&flow));
}

#[test]
fn invalid_static_choices_defaults_and_summary_only_reads_are_rejected() {
    let mut d = json!({"protocolVersion":1,"flowId":"test.connect","startStepId":"page",
        "steps":{"page":{"id":"page","content":{"type":"form","presentation":{},"form":{"fields":[]}},
            "transition":{"type":"finish"}}}});
    for options in [
        json!([]),
        json!(["  "]),
        json!(["a",{"value":"a","label":"Other"}]),
    ] {
        d["steps"]["page"]["content"]["form"]["fields"] = json!([{
            "var":"$a","control":"select","valueType":"string","required":true,"options":options
        }]);
        assert!(validate(&d).is_err());
    }
    d["steps"]["page"]["content"]["form"]["fields"] = json!([
        {"var":"$a","control":"text","valueType":"string","required":true,"repeat":true},
        {"var":"$b","control":"text","valueType":"string","required":true,"defaultValueRef":{"root":"$a"}}
    ]);
    assert!(validate(&d).is_err());
    d["steps"]["page"]["content"]["form"]["fields"]
        .as_array_mut()
        .unwrap()
        .pop();
    d["confirm"] = json!({"summary":{"items":[{"label":"One","valueRef":{"root":"$a"}}]}});
    assert!(validate(&d).is_err());
    d["resolvers"] =
        json!({"$scan":{"outputVar":"$scan","handler":{"operation":"scan"},"public":["name"]}});
    d["confirm"]["summary"]["items"][0]["valueRef"] = json!({"root":"$scan","path":["name"]});
    assert!(validate(&d).is_err());
    d["steps"]["page"]["content"]["presentation"]["displays"] =
        d["confirm"]["summary"]["items"].clone();
    check_wire(&d, true);
    let mut page = d["steps"].as_object_mut().unwrap().remove("page").unwrap();
    page["id"] = json!("page.one");
    d["startStepId"] = json!("page.one");
    d["steps"]["page.one"] = page;
    check_wire(&d, false);
}
