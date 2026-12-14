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
