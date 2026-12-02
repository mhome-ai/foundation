use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use mhome_crypto::*;
use p256::ecdsa::{signature::Signer, Signature};
use serde_json::{json, Value};

const PURPOSE: &str = "meow-crypto-conformance+jwt";
fn key() -> SigningKey {
    SigningKey::from_slice(&[7; 32]).unwrap()
}
fn header(key: &SigningKey) -> String {
    json!({"alg":"ES256","typ":PURPOSE,"kid":key_id(key.verifying_key())}).to_string()
}
fn raw(key: &SigningKey, header: &[u8], payload: &[u8]) -> String {
    let input = format!("{}.{}", B64.encode(header), B64.encode(payload));
    let sig: Signature = key.sign(input.as_bytes());
    format!("{input}.{}", B64.encode(sig.to_bytes()))
}
fn rejected(token: &str) {
    assert!(verify_jws::<Value>(key().verifying_key(), PURPOSE, token).is_err());
}

#[test]
fn node_openssl_vector_is_accepted_without_reserializing_payload() {
    let f: Value = serde_json::from_str(include_str!("../fixtures/es256.json")).unwrap();
    let k = verifying_key(
        f["jwk"]["x"].as_str().unwrap(),
        f["jwk"]["y"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(key_id(&k), f["kid"]);
    assert_eq!(k, *key().verifying_key());
    let payload: Value = verify_jws(&k, PURPOSE, f["jws"].as_str().unwrap()).unwrap();
    assert_eq!(
        payload,
        json!({"nonce":"fictional","nested":{"spaceId":"test-space"},"sequence":9007199254740991u64})
    );
    let der = B64.decode(f["der"].as_str().unwrap()).unwrap();
    assert_eq!(
        signature_from_der(&der).unwrap().as_slice(),
        B64.decode(f["jws"].as_str().unwrap().rsplit('.').next().unwrap())
            .unwrap()
    );
}

#[test]
fn rejects_signed_duplicate_header_members_even_if_final_value_is_valid() {
    let k = key();
    let h = header(&k);
    for prefix in [
        "\"alg\":\"none\",",
        "\"typ\":\"wrong\",",
        "\"kid\":\"wrong\",",
        "\"a\\u006cg\":\"ES256\",",
    ] {
        let h = format!("{{{prefix}{}", &h[1..]);
        let token = raw(&k, h.as_bytes(), b"{}");
        rejected(&token);
        assert!(inspect_unverified_payload(&token).is_err());
    }
}

#[test]
fn rejects_signed_duplicate_payload_members_at_every_depth() {
    let k = key();
    for p in [
        r#"{"spaceId":"a","spaceId":"b"}"#,
        r#"{"a":[{"nonce":1,"n\u006fnce":2}]}"#,
        r#"{"a":{"b":{"exp":1,"exp":2}}}"#,
    ] {
        let token = raw(&k, header(&k).as_bytes(), p.as_bytes());
        rejected(&token);
        assert!(inspect_unverified_payload(&token).is_err());
    }
}

#[test]
fn rejects_ambiguous_algorithms_keys_purposes_and_embedded_key_selection() {
    let k = key();
    let correct: Value = serde_json::from_str(&header(&k)).unwrap();
    for (field, value) in [
        ("alg", json!("RS256")),
        ("alg", json!("none")),
        ("typ", json!("another-purpose")),
        ("kid", json!("p256:old-id")),
        (
            "kid",
            json!(key_id(
                SigningKey::from_slice(&[8; 32]).unwrap().verifying_key()
            )),
        ),
        ("jwk", json!({})),
        ("jku", json!("https://example.invalid")),
        ("crit", json!(["b64"])),
        ("b64", json!(false)),
        ("x5c", json!([])),
    ] {
        let mut h = correct.clone();
        h[field] = value;
        rejected(&raw(&k, h.to_string().as_bytes(), b"{}"));
    }
    let proof = sign_jws(&k, PURPOSE, &json!({})).unwrap();
    assert!(verify_jws::<Value>(
        SigningKey::from_slice(&[8; 32]).unwrap().verifying_key(),
        PURPOSE,
        &proof
    )
    .is_err());
}

#[test]
fn rejects_noncanonical_base64_der_and_invalid_scalars() {
    let k = key();
    let token = sign_jws(&k, PURPOSE, &json!({})).unwrap();
    let parts: Vec<_> = token.split('.').collect();
    for i in 0..3 {
        let mut p = parts.clone();
        let padded = format!("{}=", p[i]);
        p[i] = &padded;
        rejected(&p.join("."));
    }
    let sig = B64.decode(parts[2]).unwrap();
    for wrong in [
        vec![0; 64],
        vec![255; 64],
        sig[..63].to_vec(),
        [sig.clone(), vec![0]].concat(),
        signature_to_der(&sig).unwrap(),
    ] {
        rejected(&format!("{}.{}.{}", parts[0], parts[1], B64.encode(wrong)));
    }
    // Change unused trailing bits: same decoded signature in a permissive decoder.
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut altered = parts[2].as_bytes().to_vec();
    let last = altered.len() - 1;
    let index = alphabet.iter().position(|v| *v == altered[last]).unwrap();
    altered[last] = alphabet[index + 1];
    rejected(&format!(
        "{}.{}.{}",
        parts[0],
        parts[1],
        String::from_utf8(altered).unwrap()
    ));
}

#[test]
fn rejects_malformed_oversized_and_deep_inputs_before_business_use() {
    let k = key();
    let good = sign_jws(&k, PURPOSE, &json!({})).unwrap();
    for token in [
        String::new(),
        "a.b".into(),
        format!("{good}.extra"),
        "x".repeat(MAX_COMPACT_BYTES + 1),
    ] {
        rejected(&token);
        assert!(inspect_unverified_payload(&token).is_err());
    }
    let mut h = header(&k);
    h.push_str(&" ".repeat(MAX_HEADER_BYTES));
    rejected(&raw(&k, h.as_bytes(), b"{}"));
    let deep = format!("{}0{}", "[".repeat(130), "]".repeat(130));
    for p in [b"{} {}".as_slice(), b"\xff", b"{", deep.as_bytes()] {
        rejected(&raw(&k, header(&k).as_bytes(), p));
    }
    assert!(sign_jws(&k, PURPOSE, &"x".repeat(MAX_COMPACT_BYTES)).is_err());
    for p in ["", "has space", "bad\n", &"a".repeat(MAX_PURPOSE_BYTES + 1)] {
        assert!(sign_jws(&k, p, &json!({})).is_err());
    }
}

#[test]
fn validated_points_pkcs8_and_der_have_one_explicit_encoding_each() {
    let k = key();
    let (x, y) = public_coordinates(k.verifying_key());
    assert_eq!(decode_key(&encode_key(&k).unwrap()).unwrap(), k);
    assert_eq!(verifying_key(&x, &y).unwrap(), *k.verifying_key());
    for (x, y) in [
        (B64.encode([0; 32]), B64.encode([0; 32])),
        (x.clone() + "=", y.clone()),
        ("A".repeat(44), y),
    ] {
        assert!(verifying_key(&x, &y).is_err());
    }
    for p in [String::new(), B64.encode([0; 32]), "a".repeat(2049)] {
        assert!(decode_key(&p).is_err());
    }
    let signature: Signature = k.sign(b"fixture");
    let der = signature.to_der();
    assert_eq!(
        signature_from_der(der.as_bytes()).unwrap().as_slice(),
        signature.to_bytes().as_slice()
    );
    assert!(signature_from_der(&[der.as_bytes(), &[0]].concat()).is_err());
    assert!(signature_from_der(&[0; 73]).is_err());
    assert!(signature_from_der(&[0x30, 6, 2, 1, 0, 2, 1, 0]).is_err());
}

#[test]
fn signature_malleability_is_not_an_operation_identity() {
    let k = key();
    let token = sign_jws(&k, PURPOSE, &json!({"operationId":"same-operation"})).unwrap();
    let parts: Vec<_> = token.split('.').collect();
    let signature = Signature::from_slice(&B64.decode(parts[2]).unwrap()).unwrap();
    let opposite =
        Signature::from_scalars(signature.r().to_bytes(), (-*signature.s()).to_bytes()).unwrap();
    let token2 = format!(
        "{}.{}.{}",
        parts[0],
        parts[1],
        B64.encode(opposite.to_bytes())
    );
    assert_ne!(token, token2);
    assert_eq!(
        verify_jws::<Value>(k.verifying_key(), PURPOSE, &token).unwrap(),
        verify_jws::<Value>(k.verifying_key(), PURPOSE, &token2).unwrap()
    );
}

#[test]
fn unverified_key_selection_enforces_the_profile_but_grants_no_trust() {
    let k = key();
    let good = sign_jws(&k, PURPOSE, &json!({})).unwrap();
    assert_eq!(
        inspect_unverified_key_id(&good, PURPOSE).unwrap(),
        key_id(k.verifying_key())
    );
    assert!(inspect_unverified_key_id(&good, "wrong-purpose").is_err());
    let h = header(&k);
    for header in [
        h.replace("ES256", "RS256"),
        h.replace("ES256", "none"),
        format!("{{\"jku\":\"https://example.invalid\",{}", &h[1..]),
        format!("{{\"kid\":\"duplicate\",{}", &h[1..]),
    ] {
        assert!(inspect_unverified_key_id(&raw(&k, header.as_bytes(), b"{}"), PURPOSE).is_err());
    }
    // A structurally valid forged signature can still supply a hint. It never
    // passes verification against the selected trusted key.
    let other = SigningKey::from_slice(&[8; 32]).unwrap();
    let forged = raw(&other, h.as_bytes(), b"{}");
    assert_eq!(
        inspect_unverified_key_id(&forged, PURPOSE).unwrap(),
        key_id(k.verifying_key())
    );
    assert!(verify_jws::<Value>(k.verifying_key(), PURPOSE, &forged).is_err());
}
