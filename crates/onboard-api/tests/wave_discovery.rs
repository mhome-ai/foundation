use onboard_api::wave_discovery::RelayDiscovery;
use onboard_api::{
    wave_discovery::{Advertisement, Candidate, Radio, BLE_ONBOARD, OPERATING, WIFI_SETUP},
    Network, NetworkOwner, Product, Role,
};
use serde_json::{json, Value};

const DATA: &[u8] = &[1, 2, 3, 4, 5, 6, 7, 8, 9];
const ID: [u8; 8] = [2, 3, 4, 5, 6, 7, 8, 9];

fn bytes(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn wire_vectors_fit_separate_legacy_packets_and_decode_to_the_same_hints() {
    let vectors: Value =
        serde_json::from_str(include_str!("../fixtures/wave-discovery.json")).unwrap();
    let cases = vectors["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 3);
    for v in cases {
        let (service, expected) = match v["purpose"].as_str().unwrap() {
            "wifiSetup" => (WIFI_SETUP, Advertisement::Add(Candidate::WifiSetup(ID))),
            "bleOnboard" => (BLE_ONBOARD, Advertisement::Add(Candidate::BleOnboard(ID))),
            "operating" => (OPERATING, Advertisement::Operating),
            _ => panic!(),
        };
        let adv = bytes(v["advertising"].as_str().unwrap());
        let response = bytes(v["scanResponse"].as_str().unwrap());
        let mut uuid = bytes(&service.replace('-', ""));
        uuid.reverse();
        assert!(adv.len() <= 31 && response.len() <= 31);
        assert_eq!(&adv[..3], &[2, 1, 6]);
        assert_eq!(adv[3] as usize, adv.len() - 4);
        assert_eq!(adv[4], 0x21);
        assert_eq!(&adv[5..21], uuid);
        assert_eq!(&response[..2], &[17, 7]);
        assert_eq!(&response[2..], uuid);
        let payload = &adv[21..];
        assert_eq!(payload[0], 1);
        if expected == Advertisement::Operating {
            assert_eq!(adv.len(), 22);
            assert!(v.get("discoveryId").is_none());
        } else {
            assert_eq!(adv.len(), 30);
            assert_eq!(&payload[1..], bytes(v["discoveryId"].as_str().unwrap()));
        }
        assert_eq!(Advertisement::parse(&[(service, payload)]), Some(expected));
        if let Advertisement::Add(candidate) = expected {
            let hint = json!({"purpose":v["purpose"], "discoveryId":v["discoveryId"]});
            assert_eq!(serde_json::to_value(candidate).unwrap(), hint);
            assert_eq!(
                serde_json::from_value::<Candidate>(hint).unwrap(),
                candidate
            );
        }
    }
}

#[test]
fn only_one_current_service_data_field_can_select_a_purpose() {
    let parse = Advertisement::parse;
    assert_eq!(parse(&[]), None);
    assert_eq!(
        parse(&[("5aa10000-1c4e-4a9a-9d19-7fc69305c87e", DATA)]),
        None
    );
    assert_eq!(parse(&[(OPERATING, &[1])]), Some(Advertisement::Operating));
    for data in [&[][..], &[0], &[2], &[1, 0], DATA] {
        assert_eq!(parse(&[(OPERATING, data)]), None);
    }
    assert_eq!(parse(&[(OPERATING, &[1]), (OPERATING, &[1])]), None);
    for service in [WIFI_SETUP, BLE_ONBOARD] {
        for data in [
            &[][..],
            &[1],
            &DATA[..8],
            &[1; 10],
            &[2; 9],
            &[1, 0, 0, 0, 0, 0, 0, 0, 0],
        ] {
            assert_eq!(parse(&[(service, data)]), None);
        }
        assert_eq!(parse(&[(service, DATA), (service, DATA)]), None);
        assert_eq!(parse(&[(service, DATA), (OPERATING, &[1])]), None);
        assert_eq!(parse(&[(OPERATING, &[1]), (service, &[])]), None);
    }
    assert_eq!(parse(&[(WIFI_SETUP, DATA), (BLE_ONBOARD, DATA)]), None);
    assert_eq!(
        parse(&[("1234", &[]), (&WIFI_SETUP.to_uppercase(), DATA)]),
        Some(Advertisement::Add(Candidate::WifiSetup(ID)))
    );
}

#[test]
fn same_nonce_different_purposes_never_merge_or_select_client_for_pure_ble() {
    let wifi = Candidate::WifiSetup(ID);
    let pure = Candidate::BleOnboard(ID);
    assert_ne!(wifi, pure);
    for (client, relay, wifi_route, ble_route) in [
        (false, false, None, None),
        (true, false, Some(Radio::Client), None),
        (false, true, Some(Radio::HubRelay), Some(Radio::HubRelay)),
        (true, true, Some(Radio::Client), Some(Radio::HubRelay)),
    ] {
        assert_eq!(wifi.select_radio(client, relay), wifi_route);
        assert_eq!(pure.select_radio(client, relay), ble_route);
    }
}

#[test]
fn authenticated_descriptor_must_match_the_selected_purpose() {
    let corpus: Value =
        serde_json::from_str(include_str!("../fixtures/control.conformance.json")).unwrap();
    let mut product: Product = serde_json::from_value(
        corpus["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == "public-description-hint")
            .unwrap()["value"]["product"]
            .clone(),
    )
    .unwrap();
    let wifi = Candidate::WifiSetup(ID);
    let pure = Candidate::BleOnboard(ID);
    product.components.truncate(1);
    product.components[0].role = Role::Wave;
    product.can_host_hub = false;
    for (owner, lan, ble, accept_wifi, accept_pure) in [
        (NetworkOwner::None, false, true, false, true),
        (NetworkOwner::Product, true, true, true, false),
        (NetworkOwner::Product, true, false, false, false),
        (NetworkOwner::External, true, true, false, false),
        (NetworkOwner::None, true, true, false, false),
    ] {
        product.network = Network { owner, lan, ble };
        assert_eq!(wifi.validate_product(&product).is_ok(), accept_wifi);
        assert_eq!(pure.validate_product(&product).is_ok(), accept_pure);
    }
    product.network = Network {
        owner: NetworkOwner::Product,
        lan: true,
        ble: true,
    };
    product.components[0].role = Role::Host;
    assert!(wifi.validate_product(&product).is_err());
}

#[test]
fn relay_results_merge_only_the_same_purpose_and_window_without_exposing_locators() {
    let id = [0, 0, 1, 2, 3, 0xab, 0xcd, 0xef];
    let seen = [
        Candidate::WifiSetup(id),
        Candidate::BleOnboard(id),
        Candidate::WifiSetup(id),
    ];
    let result = RelayDiscovery {
        candidates: seen.into_iter().collect(),
    };
    let wire = json!({"candidates":[
        {"purpose":"wifiSetup","discoveryId":"0000010203abcdef"},
        {"purpose":"bleOnboard","discoveryId":"0000010203abcdef"}
    ]});
    assert_eq!(serde_json::to_value(&result).unwrap(), wire);
    assert_eq!(
        serde_json::from_value::<RelayDiscovery>(wire).unwrap(),
        result
    );
    assert!(serde_json::to_value(Candidate::WifiSetup([0; 8])).is_err());
    for hint in [
        json!({"purpose":"operating","discoveryId":"0000010203abcdef"}),
        json!({"purpose":"bleOnboard","discoveryId":"0000010203abcdef","peerRef":"ref"}),
        json!({"purpose":"wifiSetup","discoveryId":"0000000000000000"}),
        json!({"purpose":"wifiSetup","discoveryId":"0000010203ABCDEF"}),
        json!({"purpose":"wifiSetup","discoveryId":"0000010203abcde"}),
        json!({"purpose":"wifiSetup","discoveryId":"0000010203abcdeg"}),
        json!({"purpose":"wifiSetup","discoveryId":1}),
    ] {
        assert!(
            serde_json::from_value::<Candidate>(hint.clone()).is_err(),
            "{hint}"
        );
    }
}
