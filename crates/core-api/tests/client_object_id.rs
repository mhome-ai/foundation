use core_api::{client_identity::ClientIdentityError, client_object_id::*, RecipientId};
use serde_json::Value;

fn vectors() -> Value {
    serde_json::from_str(include_str!(
        "../fixtures/client-object-id.conformance.json"
    ))
    .unwrap()
}

#[test]
fn derives_canonical_ids_across_languages_and_preserves_the_delivery_lane() {
    for case in vectors()["valid"].as_array().unwrap() {
        let tenant = case["tenant"].as_str().unwrap();
        let subject = case["subject"].as_str().unwrap();
        let target = case["target"].as_str().unwrap();
        let app = case["kind"] == "app" || case["kind"] == "space-app";
        let id = match case["kind"].as_str().unwrap() {
            "app" => app_client_id(tenant, subject, target),
            "space-app" => space_app_client_id(tenant, subject, target),
            kind => {
                let recipient: RecipientId = target.parse().unwrap();
                let (derive, wrong) = match kind {
                    "personal" => (
                        personal_messaging_client_id as Derive,
                        shared_messaging_client_id as Derive,
                    ),
                    "shared" => (
                        shared_messaging_client_id as Derive,
                        personal_messaging_client_id as Derive,
                    ),
                    _ => panic!("unexpected kind"),
                };
                assert_eq!(
                    wrong(tenant, subject, &recipient),
                    Err(ClientIdentityError::InvalidIdentifier)
                );
                let result = derive(tenant, subject, &recipient);
                assert_eq!(recipient.as_str(), target);
                result
            }
        }
        .unwrap();
        assert_eq!(id, case["id"]);
        assert_eq!(is_app_client_id(&id), app);
        assert_eq!(is_messaging_client_id(&id), !app);
    }
}

type Derive = fn(&str, &str, &RecipientId) -> Result<String, ClientIdentityError>;

#[test]
fn rejects_invalid_parts_addresses_and_noncanonical_ids() {
    let data = vectors();
    let invalid = Err(ClientIdentityError::InvalidIdentifier);
    let installation = data["valid"][0]["target"].as_str().unwrap();
    for part in data["invalidParts"].as_array().unwrap() {
        let part = part.as_str().unwrap();
        assert_eq!(app_client_id(part, "U", installation), invalid);
        assert_eq!(app_client_id("T", part, installation), invalid);
        assert_eq!(space_app_client_id(part, "S", "key"), invalid);
        assert_eq!(space_app_client_id("T", part, "key"), invalid);
        assert_eq!(space_app_client_id("T", "S", part), invalid);
        for (derive, address) in [
            (
                personal_messaging_client_id as Derive,
                "m:p:telegram:Ym90:Y2hhdA",
            ),
            (
                shared_messaging_client_id as Derive,
                "m:g:telegram:Ym90:Y2hhdA",
            ),
        ] {
            let recipient = address.parse().unwrap();
            assert_eq!(derive(part, "ref", &recipient), invalid);
            assert_eq!(derive("T", part, &recipient), invalid);
        }
    }
    for input in data["invalidInstallations"].as_array().unwrap() {
        assert_eq!(app_client_id("T", "U", input.as_str().unwrap()), invalid);
    }
    for input in data["invalidRecipients"].as_array().unwrap() {
        if let Ok(recipient) = input.as_str().unwrap().parse() {
            assert_eq!(
                personal_messaging_client_id("T", "link", &recipient),
                invalid
            );
            assert_eq!(
                shared_messaging_client_id("T", "binding", &recipient),
                invalid
            );
        }
    }
    for input in data["invalidIds"].as_array().unwrap() {
        assert!(!is_app_client_id(input.as_str().unwrap()), "{input}");
        assert!(!is_messaging_client_id(input.as_str().unwrap()), "{input}");
    }
}
