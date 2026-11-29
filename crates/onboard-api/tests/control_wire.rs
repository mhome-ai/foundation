//! Golden encoding corpus. This does not execute SRP/TLS or claim authentication.
use onboard_api::control::{CONTROL_CLIENT_HELLO_BYTES, CONTROL_SERVER_HELLO_BYTES};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn bytes(value: &str) -> Vec<u8> {
    assert_eq!(value.len() % 2, 0);
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn control_transcript_vectors_fix_field_order_lengths_and_domain_separation() {
    let corpus: Value =
        serde_json::from_str(include_str!("../fixtures/control.wire.json")).unwrap();
    let input = &corpus["inputs"];
    assert_eq!(CONTROL_CLIENT_HELLO_BYTES, 135);
    assert_eq!(CONTROL_SERVER_HELLO_BYTES, 284);
    for v in corpus["transcripts"].as_array().unwrap() {
        let mode = v["mode"].as_u64().unwrap() as u8;
        let proof = v["proof"].as_u64().unwrap() as u8;
        let client = bytes(v["clientHello"].as_str().unwrap());
        let server = bytes(v["serverHello"].as_str().unwrap());
        assert_eq!(client.len(), CONTROL_CLIENT_HELLO_BYTES);
        assert_eq!(server.len(), CONTROL_SERVER_HELLO_BYTES);
        assert_eq!(&client[..6], &[b'M', b'O', b'C', 1, mode, proof]);
        assert_eq!(
            &client[6..22],
            bytes(input["clientRandom"].as_str().unwrap())
        );
        assert_eq!(
            &client[22..87],
            bytes(input["callerPoint"].as_str().unwrap())
        );
        assert_eq!(&server[..4], b"MOS\x01");
        assert_eq!(&server[4..139], &client);
        assert_eq!(
            &server[139..155],
            bytes(input["serverRandom"].as_str().unwrap())
        );
        assert_eq!(
            &server[155..220],
            bytes(input["rootPoint"].as_str().unwrap())
        );
        assert_eq!(
            &server[220..252],
            bytes(input["descriptorDigest"].as_str().unwrap())
        );
        assert_eq!(
            &server[252..268],
            bytes(input["generation"].as_str().unwrap())
        );
        if mode == 1 {
            assert_eq!(&client[87..], &[0; 48]);
            assert_eq!(&server[268..], bytes(input["windowId"].as_str().unwrap()));
        } else {
            assert_eq!(
                &client[87..119],
                bytes(input["rootFingerprint"].as_str().unwrap())
            );
            assert_eq!(&client[119..], bytes(input["generation"].as_str().unwrap()));
            assert_eq!(&server[268..], &[0; 16]);
        }
        let mut salt = Sha256::new();
        salt.update(b"meow.onboard.control.hello.v1\0");
        salt.update(&client);
        salt.update(&server);
        assert_eq!(
            &salt.finalize()[..],
            bytes(v["pairingSalt"].as_str().unwrap())
        );
        let mut channel = Sha256::new();
        channel.update(b"meow.onboard.control.channel.v1\0");
        channel.update(&client);
        channel.update(&server);
        let frames = v["srpFrames"].as_array().unwrap();
        assert_eq!(frames.len(), if proof == 1 { 4 } else { 0 });
        for (index, frame) in frames.iter().enumerate() {
            let b = bytes(frame.as_str().unwrap());
            assert_eq!(b[0], (index % 2) as u8);
            assert_eq!(b[1], (index / 2 + 1) as u8);
            assert_eq!(u16::from_be_bytes([b[2], b[3]]) as usize, b.len() - 4);
            channel.update(b);
        }
        assert_eq!(
            &channel.finalize()[..],
            bytes(v["channelDigest"].as_str().unwrap())
        );
    }
}
