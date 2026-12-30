use app_facade_api::{client::*, host::*, system::*};
use core_api::host::{Capacity, Cpu, HostInfo};
use serde_json::Value;
fn conforms(value: Value, schema: &str) {
    let schema: Value = serde_json::from_str(schema).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert!(
        validator.is_valid(&value),
        "{value}: {:?}",
        validator
            .iter_errors(&value)
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
    );
}
#[test]
fn client_sessions_distinguish_web_tabs_from_registered_endpoints() {
    let web = ClientSession {
        app_client_id: None,
        session_id: "tab".into(),
        source: "web".into(),
        device_type: "desktop".into(),
        is_current: true,
        route_kind: Some("cloudBridgeShadow".into()),
    };
    let mut data = serde_json::to_value(Clients {
        contract: CLIENTS_CONTRACT.into(),
        space_id: "s".into(),
        observed_at_ms: 10,
        sessions: vec![web],
    })
    .unwrap();
    let schema: Value =
        serde_json::from_str(include_str!("../schema/client-sessions.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert!(data["sessions"][0].get("appClientId").is_none());
    assert!(validator.is_valid(&data));
    for invalid in ["a:web".into(), Value::Null, "".into()] {
        data["sessions"][0]["appClientId"] = invalid;
        assert!(!validator.is_valid(&data));
    }
    data["sessions"][0]["source"] = "ios".into();
    assert!(!validator.is_valid(&data));
    data["sessions"][0]
        .as_object_mut()
        .unwrap()
        .remove("appClientId");
    assert!(!validator.is_valid(&data));
    let native = "ac:cfOg8uuJesXVgPuMG1deZLmd_5edf5U5yXtHNAe6S5I";
    for invalid in [
        "a:phone",
        "a",
        "C:peer:session",
        "ac:bad",
        "mc:cfOg8uuJesXVgPuMG1deZLmd_5edf5U5yXtHNAe6S5I",
        "ac:cfOg8uuJesXVgPuMG1deZLmd_5edf5U5yXtHNAe6S5J",
    ] {
        data["sessions"][0]["appClientId"] = invalid.into();
        assert!(!validator.is_valid(&data), "{invalid}");
    }
    data["sessions"][0]["appClientId"] = native.into();
    for source in ["android", "ios", "macos", "windows", "linux", "pod"] {
        data["sessions"][0]["source"] = source.into();
        assert!(validator.is_valid(&data), "{source}");
    }
    for source in ["other", "pwa", "native", "app"] {
        data["sessions"][0]["source"] = source.into();
        assert!(!validator.is_valid(&data), "{source}");
    }
    data["sessions"][0]["source"] = "ios".into();
    for device in ["pwa", "messaging"] {
        data["sessions"][0]["deviceType"] = device.into();
        assert!(!validator.is_valid(&data), "{device}");
    }
    data["sessions"][0]["deviceType"] = "phone".into();
    assert!(validator.is_valid(&data));
    data["sessions"][0]["source"] = "messaging".into();
    assert!(!validator.is_valid(&data));
    data["sessions"][0]["source"] = "ios".into();
    data["sessions"][0]["deviceType"] = "web".into();
    assert!(!validator.is_valid(&data));
    data["sessions"][0]["deviceType"] = "phone".into();
    data["sessions"][0]["sessionId"] = "".into();
    assert!(!validator.is_valid(&data));
}

#[test]
fn typed_system_responses_match_the_public_schemas() {
    let inventory = Instances {
        contract: INSTANCES_CONTRACT.into(),
        space_id: "s".into(),
        observed_at_ms: 10,
        instances: vec![Instance {
            id: "n".into(),
            kind: "node".into(),
            host_id: "h".into(),
            service_id: "camera".into(),
            display_name: "Camera".into(),
            node_type: Some("camera".into()),
            hub_id: "hub".into(),
            commissioned: true,
            lifecycle: None,
            hub_connection: Some("disconnected".into()),
            cloud_connection: None,
            health: Observation::default(),
        }],
    };
    conforms(
        serde_json::to_value(inventory).unwrap(),
        include_str!("../schema/host-instances.v1.schema.json"),
    );
    conforms(
        serde_json::to_value(Clients {
            contract: CLIENTS_CONTRACT.into(),
            space_id: "s".into(),
            observed_at_ms: 10,
            sessions: vec![ClientSession {
                app_client_id: Some("ac:cfOg8uuJesXVgPuMG1deZLmd_5edf5U5yXtHNAe6S5I".into()),
                session_id: "c".into(),
                source: "ios".into(),
                device_type: "phone".into(),
                is_current: true,
                route_kind: None,
            }],
        })
        .unwrap(),
        include_str!("../schema/client-sessions.v1.schema.json"),
    );
    let mut info = Observation::default();
    info.success(
        HostInfo {
            host_id: "h".into(),
            host_name: "Home".into(),
            host_type: "host".into(),
            os: "macos".into(),
            os_version: Some("15".into()),
            cpu: Cpu {
                arch: "arm64".into(),
                logical_cores: 8,
                model: "M".into(),
            },
            memory: Capacity { total_bytes: 8 },
            disk: None,
            gpus: vec![],
        },
        10,
        10,
    );
    conforms(
        serde_json::to_value(Hosts {
            contract: HOSTS_CONTRACT.into(),
            space_id: "s".into(),
            observed_at_ms: 10,
            hosts: vec![Host {
                host_id: "h".into(),
                env: core_api::RuntimeEnv::Prod,
                host_name: "Home".into(),
                host_type: "host".into(),
                source: "local".into(),
                reachable: true,
                claimable: false,
                authorization: None,
                challenge: None,
                info,
            }],
        })
        .unwrap(),
        include_str!("../schema/system-hosts.v1.schema.json"),
    );
    conforms(
        serde_json::to_value(HostsRuntime {
            contract: HOSTS_RUNTIME_CONTRACT.into(),
            space_id: "s".into(),
            host_id: "h".into(),
            result: serde_json::json!({"hostId":"h"}),
        })
        .unwrap(),
        include_str!("../schema/system-hosts-runtime.v1.schema.json"),
    );
}
#[test]
fn host_management_uses_the_hosts_runtime_facade() {
    let routing = include_str!("../manifest/routing.v1.json");
    assert!(!routing.contains("/app/system/host/"));
    assert!(!routing.contains("/app/system/inventory/"));
    assert!(routing.contains(INSTANCES_TARGET));
    for target in [HOSTS_TARGET, HOSTS_RUNTIME_TARGET] {
        assert_eq!(
            app_facade_api::routing::route_policy_for_target(target)
                .unwrap()
                .execution,
            app_facade_api::routing::ExecutionSelector::Hub
        );
    }
    assert!(!routing.contains("/app/system/hosts/claim"));
}

#[test]
fn space_read_contracts_have_exact_policies_and_localized_observation_times() {
    use app_facade_api::{authorization, plugin::runtime::STATUS_LIST_TARGET, response::time};
    for (target, nested) in [
        (CLIENTS_TARGET, &[][..]),
        (
            INSTANCES_TARGET,
            &[
                "/instances/0/health/observedAtMs",
                "/instances/0/health/lastAttemptAtMs",
            ][..],
        ),
        (STATUS_LIST_TARGET, &["/resources/0/observedAtMs"][..]),
    ] {
        assert_eq!(
            authorization::required(target),
            Some(authorization::OperationPolicy::SpaceRead)
        );
        let mut data = serde_json::json!({
            "observedAtMs": 1000,
            "instances": [{"health":{"observedAtMs":1000,"lastAttemptAtMs":1000}}],
            "resources": [{"observedAtMs":1000,"hubRevision":1000}]
        });
        time::localize(target, &mut data, "UTC");
        let expected = Value::String(time::format_millis(1000, "UTC").unwrap());
        assert_eq!(data["observedAtMs"], expected);
        for pointer in nested {
            assert_eq!(
                data.pointer(pointer),
                Some(&expected),
                "{target}: {pointer}"
            );
        }
        assert_eq!(data["resources"][0]["hubRevision"], 1000);
    }
    for retired in [
        "/app/system/clients/get",
        "/app/system/instances/get",
        "/app/runtime/status/list",
    ] {
        assert_eq!(authorization::required(retired), None, "{retired}");
    }
}
