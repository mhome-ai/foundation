use onboard_api::{carrier::LanAttachment, control::PublicDescription, Plan, Product};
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
    let mut input = LanAttachment {
        description,
        plan,
        address: "127.0.0.1:5555".parse().unwrap(),
    };
    assert!(input.validate().is_ok());
    input.address = "203.0.113.10:5555".parse().unwrap();
    assert!(input.validate().is_err());
    input.address = "127.0.0.1:5555".parse().unwrap();
    input.plan.generation = "22".repeat(16);
    assert!(input.validate().is_err());
    let mut value = serde_json::to_value(&input).unwrap();
    value["verified"] = true.into();
    assert!(serde_json::from_value::<LanAttachment>(value).is_err());
}
