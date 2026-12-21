use onboard_api::{
    carrier::{Attachment, ResultQuery, Transport},
    control::PublicDescription,
    NetworkOwner, Plan, Product,
};
use serde_json::Value;

#[test]
fn public_hints_and_attachment_do_not_supply_role_authority() {
    let corpus: Value =
        serde_json::from_str(include_str!("../fixtures/control.conformance.json")).unwrap();
    let public = corpus["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "public-description-hint")
        .unwrap();
    let description: PublicDescription = serde_json::from_value(public["value"].clone()).unwrap();
    let product: Product = description.product.clone();
    let mut plan: Plan = serde_json::from_value(corpus["cases"][0]["plan"].clone()).unwrap();
    plan.descriptor_digest = product.digest().unwrap();
    let mut input = Attachment {
        description,
        plan,
        transport: Transport::Lan {
            address: "127.0.0.1:5555".parse().unwrap(),
        },
    };
    assert!(input.validate().is_ok());
    input.transport = Transport::Lan {
        address: "203.0.113.10:5555".parse().unwrap(),
    };
    assert!(input.validate().is_err());
    input.transport = Transport::BleRelay {
        session_id: "01".repeat(16),
    };
    assert!(input.validate().is_err());
    let p = &mut input.description.product;
    p.can_host_hub = false;
    p.components.retain(|c| c.role == onboard_api::Role::Wave);
    p.network.owner = NetworkOwner::None;
    p.network.ble = true;
    p.network.lan = false;
    input.plan.descriptor_digest = p.digest().unwrap();
    assert!(input.validate().is_ok());
    let wire = serde_json::to_value(&input).unwrap();
    assert_eq!(wire["transport"]["type"], "bleRelay");
    assert_eq!(wire["transport"]["sessionId"], "01".repeat(16));
    let mut mixed = wire.clone();
    mixed["transport"]["address"] = "127.0.0.1:5555".into();
    assert!(serde_json::from_value::<Attachment>(mixed).is_err());
    assert!(
        serde_json::from_value::<ResultQuery>(serde_json::json!({"operationId":"alone"})).is_err()
    );
    for id in [
        "".to_owned(),
        "0".repeat(32),
        "a".repeat(16),
        "f".repeat(33),
    ] {
        input.transport = Transport::BleRelay { session_id: id };
        assert!(input.validate().is_err());
    }
    input.transport = Transport::Lan {
        address: "127.0.0.1:5555".parse().unwrap(),
    };
    assert!(input.validate().is_err());
    input.transport = Transport::BleRelay {
        session_id: "01".repeat(16),
    };
    input.plan.generation = "22".repeat(16);
    assert!(input.validate().is_err());
    let mut value = serde_json::to_value(&input).unwrap();
    value["verified"] = true.into();
    assert!(serde_json::from_value::<Attachment>(value).is_err());
}

#[test]
fn protected_wifi_input_requires_the_exact_trial_and_bounded_utf8() {
    use onboard_api::{control::WifiInput, Hub};
    let corpus: Value =
        serde_json::from_str(include_str!("../fixtures/control.conformance.json")).unwrap();
    let case = corpus["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "public-description-hint")
        .unwrap();
    let public: PublicDescription = serde_json::from_value(case["value"].clone()).unwrap();
    let mut product = public.product;
    product.components.truncate(1);
    product.components[0].role = onboard_api::Role::Wave;
    product.can_host_hub = false;
    product.network.owner = NetworkOwner::Product;
    product.network.ble = true;
    product.network.lan = true;
    let mut plan: Plan = serde_json::from_value(corpus["cases"][0]["plan"].clone()).unwrap();
    plan.descriptor_digest = product.digest().unwrap();
    plan.hub = Hub::Join {
        hub_id: "hub".into(),
        key_id: product.identity.key_id.clone(),
    };
    let value = serde_json::json!({
        "operationId":plan.operation_id,
        "hubPublicPoint":public.root_public_point,
        "hostPublicPoint":concat!("047cf27b188d034f7e8a52380304b51ac3c08969e277f21b35a60b48fc47669978",
                                  "07775510db8ed040293d9ac69f7430dbba7dade63ce982299e04b79d227873d1"),
        "ssid":"灯".repeat(10) + "  ", "password":"x".repeat(63)
    });
    let mut schema: Value =
        serde_json::from_str(include_str!("../schema/onboard.v1.schema.json")).unwrap();
    let schema = jsonschema::validator_for(&schema["$defs"]["wifiInput"].take()).unwrap();
    assert!(schema.is_valid(&value));
    let input: WifiInput = serde_json::from_value(value.clone()).unwrap();
    input.validate(&product, &plan).unwrap();
    for (field, bad) in [
        ("operationId", "e".repeat(32)),
        ("ssid", "灯".repeat(11)),
        ("ssid", String::new()),
        ("password", "x".repeat(64)),
        ("password", "x\0y".into()),
        ("hostPublicPoint", format!("04{}", "0".repeat(128))),
        (
            "hubPublicPoint",
            value["hostPublicPoint"].as_str().unwrap().to_owned(),
        ),
    ] {
        let mut candidate = value.clone();
        candidate[field] = bad.into();
        let other: WifiInput = serde_json::from_value(candidate).unwrap();
        assert!(other.validate(&product, &plan).is_err(), "{field}");
    }
    let mut unknown = value.clone();
    unknown["authority"] = true.into();
    assert!(!schema.is_valid(&unknown));
    assert!(serde_json::from_value::<WifiInput>(unknown).is_err());
    let duplicate = format!("{{\"ssid\":\"a\",{}", &value.to_string()[1..]);
    assert!(serde_json::from_str::<WifiInput>(&duplicate).is_err());
    for (lan, ble, owner) in [
        (true, false, NetworkOwner::Product),
        (true, true, NetworkOwner::External),
        (false, true, NetworkOwner::None),
    ] {
        product.network.lan = lan;
        product.network.ble = ble;
        product.network.owner = owner;
        plan.descriptor_digest = product.digest().unwrap();
        assert!(input.validate(&product, &plan).is_err());
    }
}
