use onboard_api::{
    wave_discovery::{Advertisement, Candidate, Radio, BLE_ONBOARD, OPERATING, WIFI_SETUP},
    Network, NetworkOwner, Product, Role,
};
use serde_json::Value;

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
        assert_eq!(&adv[..5], &[2, 1, 6, 17, 7]);
        assert_eq!(&adv[5..], uuid);
        let mut data = vec![];
        if expected != Advertisement::Operating {
            assert_eq!(&response[..2], &[26, 0x21]);
            assert_eq!(&response[2..18], uuid);
            assert_eq!(response.len(), 27);
            assert_eq!(&response[19..], bytes(v["discoveryId"].as_str().unwrap()));
            data.push((service, &response[18..]));
        } else {
            assert!(response.is_empty() && v.get("discoveryId").is_none());
        }
        assert_eq!(Advertisement::parse(&[service], &data), Some(expected));
    }
}

#[test]
fn unrelated_advertisements_coexist_but_partial_or_conflicting_wave_facts_do_not_connect() {
    let common_gatt = "5aa10000-1c4e-4a9a-9d19-7fc69305c87e";
    let parse = Advertisement::parse;
    for service in [WIFI_SETUP, BLE_ONBOARD] {
        for data in [
            &[][..],
            &DATA[..8],
            &[1; 10],
            &[2; 9],
            &[1, 0, 0, 0, 0, 0, 0, 0, 0],
        ] {
            assert_eq!(parse(&[service], &[(service, data)]), None);
        }
        assert_eq!(parse(&[service], &[]), None);
        assert_eq!(parse(&[], &[(service, DATA)]), None);
        assert_eq!(parse(&[common_gatt], &[(service, DATA)]), None);
        assert_eq!(parse(&[service, OPERATING], &[(service, DATA)]), None);
        assert_eq!(parse(&[service], &[(service, DATA), (service, DATA)]), None);
        assert_eq!(parse(&[OPERATING], &[(service, DATA)]), None);
    }
    assert_eq!(parse(&[OPERATING], &[(OPERATING, DATA)]), None);
    assert_eq!(
        parse(&[BLE_ONBOARD, WIFI_SETUP], &[(WIFI_SETUP, DATA)]),
        None
    );
    assert_eq!(parse(&[WIFI_SETUP], &[(BLE_ONBOARD, DATA)]), None);
    assert_eq!(parse(&[BLE_ONBOARD], &[(WIFI_SETUP, DATA)]), None);
    assert_eq!(
        parse(
            &["1234", &WIFI_SETUP.to_uppercase()],
            &[("1234", &[]), (WIFI_SETUP, DATA)]
        ),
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
