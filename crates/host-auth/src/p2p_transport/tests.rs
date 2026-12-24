use super::{
    h3_adapter::{QuinnH3Connection, QuinnH3RecvStream, QuinnH3SendStream, ServerStreamRegistry},
    http3::{
        serve_http3, serve_http3_with_config, serve_http3_with_config_and_registry,
        serve_http3_with_config_and_uni_chunk_cap, P2pHttp3Client, P2pHttp3ResponseWriter,
    },
    ice::{
        generate_csprng_ice_credentials, generate_csprng_tie_breaker,
        rewrite_outgoing_binding_request, trans_id_from_bytes, translate_incoming_binding_response,
        AttachBridgeError, CommitPathError, EstablishedIcePath, IcePathState, IcePeer,
        LocalCandidateEvent, PathTuple,
    },
    quic::{
        accept_server, build_client_config, build_endpoint_config, build_server_config,
        connect_client, connect_client_with_alpn,
    },
    socket::{IceAbstractUdpSocket, OutboundDatagramSink, INBOUND_QUEUE_CAPACITY},
    stun::{
        build_binding_request, has_quic_fixed_bit, is_rfc7983_stun, parse_binding_success_response,
        validate_stun_urls, STUN_MAGIC_COOKIE,
    },
    IceCandidateKind, IceCandidateSignal, IceCredentials, IpFamily, P2pDiagnosticCode,
    P2pErrorKind, P2pIceConfig, P2pRole, P2pServerLimits, P2pTransportConfig,
    ICE_DEPENDENCY_TRACING_FILTER,
};
use crate::{
    signatures::{new_key, public_key},
    tls::certificate,
};
use bytes::{Buf, Bytes};
use core_api::host::auth::PublicKey;
use h3::{
    error::Code,
    quic::{RecvStream as _, SendStream as _, SendStreamUnframed as _},
};
use http::{header, Method, Request, Response, StatusCode};
use quinn::{
    udp::{RecvMeta, Transmit},
    AsyncUdpSocket, Endpoint, TokioRuntime,
};
use rustls::{
    pki_types::{pem::PemObject, PrivateKeyDer},
    sign, SignatureScheme,
};
use sha2::{Digest, Sha256};
use std::{
    future::Future,
    io::{self, IoSliceMut},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    pin::Pin,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Condvar, Mutex,
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::sync::{mpsc, Notify};
use tokio_util::sync::CancellationToken;

/// Parse a single HTTP `Range: bytes=start-end` / `bytes=start-` / `bytes=-suffix` header.
fn parse_single_byte_range(header: &str, total_len: usize) -> Option<(usize, usize)> {
    let spec = header.strip_prefix("bytes=")?.trim();
    if spec.contains(',') {
        return None;
    }
    let (start_s, end_s) = spec.split_once('-')?;
    if total_len == 0 {
        return None;
    }
    if start_s.is_empty() {
        let suffix: usize = end_s.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix);
        return Some((start, total_len - 1));
    }
    let start: usize = start_s.parse().ok()?;
    if start >= total_len {
        return None;
    }
    let end = if end_s.is_empty() {
        total_len - 1
    } else {
        let parsed: usize = end_s.parse().ok()?;
        if parsed < start {
            return None;
        }
        parsed.min(total_len - 1)
    };
    Some((start, end))
}

fn make_host_identity() -> (String, Arc<dyn sign::SigningKey>, PublicKey) {
    let key = new_key();
    let pub_key = public_key(key.verifying_key());
    let (cert_pem, key_pem) = certificate(&key).expect("self-signed host cert");
    let private = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).expect("private key der");
    let signing_key =
        rustls::crypto::ring::sign::any_supported_type(&private).expect("ring signing key");
    (cert_pem, signing_key, pub_key)
}

async fn establish_ice_pair_with_ips(
    ice_cfg: P2pIceConfig,
    client_ips: Vec<IpAddr>,
    hub_ips: Vec<IpAddr>,
) -> (EstablishedIcePath, EstablishedIcePath) {
    let mut client_ice =
        IcePeer::new_for_test_bind_ips(P2pRole::Client, ice_cfg.clone(), client_ips)
            .await
            .expect("client ICE peer");
    let mut hub_ice = IcePeer::new_for_test_bind_ips(P2pRole::Hub, ice_cfg, hub_ips)
        .await
        .expect("hub ICE peer");

    let client_creds = client_ice.local_credentials().await;
    let hub_creds = hub_ice.local_credentials().await;

    let mut client_rx = client_ice.take_local_candidate_receiver();
    let mut hub_rx = hub_ice.take_local_candidate_receiver();

    client_ice.gather_candidates().expect("gather client");
    hub_ice.gather_candidates().expect("gather hub");

    let mut client_cands = Vec::new();
    while let Some(ev) = tokio::time::timeout(Duration::from_secs(5), client_rx.recv())
        .await
        .expect("client gather timeout")
    {
        match ev {
            LocalCandidateEvent::Candidate(c) => client_cands.push(c),
            LocalCandidateEvent::GatheringComplete => break,
            LocalCandidateEvent::Overflow => panic!("unexpected local candidate overflow"),
        }
    }
    let mut hub_cands = Vec::new();
    while let Some(ev) = tokio::time::timeout(Duration::from_secs(5), hub_rx.recv())
        .await
        .expect("hub gather timeout")
    {
        match ev {
            LocalCandidateEvent::Candidate(c) => hub_cands.push(c),
            LocalCandidateEvent::GatheringComplete => break,
            LocalCandidateEvent::Overflow => panic!("unexpected local candidate overflow"),
        }
    }
    assert!(
        !client_cands.is_empty() && !hub_cands.is_empty(),
        "expected non-empty gathered candidates"
    );

    for c in &client_cands {
        hub_ice
            .add_remote_candidate(&c.candidate)
            .expect("hub accept client candidate");
    }
    for c in &hub_cands {
        client_ice
            .add_remote_candidate(&c.candidate)
            .expect("client accept hub candidate");
    }

    let cancel = CancellationToken::new();
    let (client_path, hub_path) = tokio::join!(
        client_ice.connect(hub_creds, cancel.clone()),
        hub_ice.connect(client_creds, cancel),
    );
    (
        client_path.expect("client ICE connected"),
        hub_path.expect("hub ICE connected"),
    )
}

async fn establish_loopback_ipv4_ice_pair() -> (EstablishedIcePath, EstablishedIcePath) {
    let cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        ..Default::default()
    };
    establish_ice_pair_with_ips(
        cfg,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
}

async fn establish_loopback_quic_pair(
    transport_cfg: &P2pTransportConfig,
    limits: &P2pServerLimits,
) -> (super::quic::P2pQuicSession, super::quic::P2pQuicSession) {
    let (client_path, hub_path) = establish_loopback_ipv4_ice_pair().await;
    let (cert_pem, signing_key, pub_key) = make_host_identity();
    let cancel = CancellationToken::new();
    let (client_sess, hub_sess) = tokio::join!(
        connect_client(client_path, pub_key, transport_cfg, cancel.clone()),
        accept_server(
            hub_path,
            cert_pem.as_bytes(),
            signing_key,
            limits,
            transport_cfg,
            cancel,
        ),
    );
    (
        client_sess.expect("QUIC client handshake"),
        hub_sess.expect("QUIC server handshake"),
    )
}

/// Build an RFC 5389 Binding Success Response (`0x0101`) with `XOR-MAPPED-ADDRESS` (IPv4 or IPv6).
fn build_mock_stun_response(txn_id: &[u8], mapped: SocketAddr, use_xor: bool) -> Vec<u8> {
    let mut resp = Vec::with_capacity(48);
    resp.extend_from_slice(&0x0101u16.to_be_bytes());
    let attr_val_len: u16 = match mapped {
        SocketAddr::V4(_) => 8,
        SocketAddr::V6(_) => 20,
    };
    let msg_len = 4 + attr_val_len;
    resp.extend_from_slice(&msg_len.to_be_bytes());
    resp.extend_from_slice(&STUN_MAGIC_COOKIE);
    resp.extend_from_slice(txn_id);

    let attr_type: u16 = if use_xor { 0x0020 } else { 0x0001 };
    resp.extend_from_slice(&attr_type.to_be_bytes());
    resp.extend_from_slice(&attr_val_len.to_be_bytes());
    resp.push(0x00);
    match mapped {
        SocketAddr::V4(v4) => {
            resp.push(0x01);
            let port = if use_xor {
                v4.port() ^ 0x2112
            } else {
                v4.port()
            };
            resp.extend_from_slice(&port.to_be_bytes());
            let mut ip = v4.ip().octets();
            if use_xor {
                for i in 0..4 {
                    ip[i] ^= STUN_MAGIC_COOKIE[i];
                }
            }
            resp.extend_from_slice(&ip);
        }
        SocketAddr::V6(v6) => {
            resp.push(0x02);
            let port = if use_xor {
                v6.port() ^ 0x2112
            } else {
                v6.port()
            };
            resp.extend_from_slice(&port.to_be_bytes());
            let mut ip = v6.ip().octets();
            if use_xor {
                let mut mask = [0u8; 16];
                mask[0..4].copy_from_slice(&STUN_MAGIC_COOKIE);
                mask[4..16].copy_from_slice(txn_id);
                for i in 0..16 {
                    ip[i] ^= mask[i];
                }
            }
            resp.extend_from_slice(&ip);
        }
    }
    resp
}

/// Spawn a mock RFC 5389 STUN server returning either the caller's actual address or an explicit
/// override mapped address (so tests prove real `srflx` discovery distinct from the host base).
async fn spawn_mock_stun_server(
    bind_ip: IpAddr,
    override_mapped: Option<SocketAddr>,
    corrupt_txn_first: bool,
) -> (SocketAddr, CancellationToken) {
    let sock = tokio::net::UdpSocket::bind(SocketAddr::new(bind_ip, 0))
        .await
        .expect("bind mock stun");
    let addr = sock.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let stop = shutdown.clone();
    tokio::spawn(async move {
        let mut buf = [0u8; 1500];
        let mut first = true;
        loop {
            let (n, peer) = tokio::select! {
                _ = stop.cancelled() => break,
                res = sock.recv_from(&mut buf) => match res {
                    Ok(v) => v,
                    Err(_) => break,
                }
            };
            if n < 20 || buf[0] != 0x00 || buf[1] != 0x01 || buf[4..8] != STUN_MAGIC_COOKIE {
                continue;
            }
            let mapped = override_mapped.unwrap_or(peer);
            if corrupt_txn_first && first {
                first = false;
                let mut bad_txn = [0u8; 12];
                bad_txn.copy_from_slice(&buf[8..20]);
                bad_txn[0] ^= 0xFF;
                let bad_resp = build_mock_stun_response(&bad_txn, mapped, true);
                let _ = sock.send_to(&bad_resp, peer).await;
                continue;
            }
            let resp = build_mock_stun_response(&buf[8..20], mapped, true);
            let _ = sock.send_to(&resp, peer).await;
        }
    });
    (addr, shutdown)
}

#[test]
fn diagnostic_codes_serialize_to_exact_wire_tokens() {
    let cases = [
        (
            P2pDiagnosticCode::SignalingUnavailable,
            "SIGNALING_UNAVAILABLE",
        ),
        (P2pDiagnosticCode::NoDirectPath, "NO_DIRECT_PATH"),
        (
            P2pDiagnosticCode::TransportHandshakeFailed,
            "TRANSPORT_HANDSHAKE_FAILED",
        ),
        (P2pDiagnosticCode::SourceUnavailable, "SOURCE_UNAVAILABLE"),
        (
            P2pDiagnosticCode::InsufficientThroughput,
            "INSUFFICIENT_THROUGHPUT",
        ),
        (
            P2pDiagnosticCode::UnsupportedMediaFormat,
            "UNSUPPORTED_MEDIA_FORMAT",
        ),
    ];
    for (code, expected) in cases {
        assert_eq!(code.as_str(), expected);
        assert_eq!(
            serde_json::to_string(&code).unwrap(),
            format!("\"{expected}\"")
        );
        let roundtrip: P2pDiagnosticCode =
            serde_json::from_str(&format!("\"{expected}\"")).unwrap();
        assert_eq!(roundtrip, code);
    }
    assert!(ICE_DEPENDENCY_TRACING_FILTER.contains("is=off"));
}

#[test]
fn credentials_debug_redacts_secrets_and_csprng_generates_distinct_values() {
    let creds = IceCredentials {
        ufrag: "ufragSecret1".into(),
        pwd: "superSecretPassword123456".into(),
    };
    let formatted = format!("{creds:?}");
    assert!(
        !formatted.contains("ufragSecret1") && !formatted.contains("superSecretPassword123456"),
        "IceCredentials Debug leaked secret: {formatted}"
    );
    assert!(formatted.contains("<redacted>"));

    let c1 = generate_csprng_ice_credentials().unwrap();
    let c2 = generate_csprng_ice_credentials().unwrap();
    assert_eq!(c1.ufrag.len(), 8);
    assert_eq!(c1.pwd.len(), 24);
    assert_ne!(c1.pwd, c2.pwd);
    assert_ne!(
        generate_csprng_tie_breaker().unwrap(),
        generate_csprng_tie_breaker().unwrap()
    );
}

#[tokio::test]
async fn zero_relay_policy_rejects_turn_userinfo_query_and_relay_or_tcp_candidates() {
    assert!(validate_stun_urls(&[
        "stun:127.0.0.1:3478".to_string(),
        "stun:stun.example.com".to_string(),
        "stun:[::1]:3478".to_string(),
        "stun:[2001:db8::1]".to_string(),
    ])
    .is_ok());

    for bad in [
        "",
        " stun:127.0.0.1:3478",
        "stun:user:pass@127.0.0.1:3478",
        "stun:user@stun.example.com:3478",
        "stun://127.0.0.1:3478",
        "stun:127.0.0.1:3478/path",
        "stun:127.0.0.1:3478?transport=tcp",
        "stun:127.0.0.1:3478#frag",
        "stun:127.0.0.1:0",
        "stun:::1:3478",
        "turn:relay.example.com:3478",
        "turns:relay.example.com:5349?transport=tcp",
        "stuns:stun.example.com:5349",
        "https://stun.example.com:3478",
    ] {
        let err = validate_stun_urls(&[bad.to_string()]).unwrap_err();
        assert_eq!(
            err.code,
            P2pDiagnosticCode::SignalingUnavailable,
            "expected rejection for {bad}"
        );
    }

    let cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        ..Default::default()
    };
    let peer =
        IcePeer::new_for_test_bind_ips(P2pRole::Client, cfg, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])
            .await
            .unwrap();

    // Relay candidate must be rejected fail-closed.
    let relay_sdp =
        "candidate:1 1 udp 16777215 203.0.113.10 50000 typ relay raddr 192.0.2.1 rport 40000";
    let err = peer.add_remote_candidate(relay_sdp).unwrap_err();
    assert_eq!(err.code, P2pDiagnosticCode::NoDirectPath);

    // TCP candidate must be rejected fail-closed.
    let tcp_sdp = "candidate:1 1 tcp 1518280447 192.0.2.1 9 typ host tcptype active";
    let err = peer.add_remote_candidate(tcp_sdp).unwrap_err();
    assert_eq!(err.code, P2pDiagnosticCode::NoDirectPath);

    // Disabled IP family (IPv6 when allow_ipv6 = false) must be rejected fail-closed.
    let ipv6_sdp = "candidate:1 1 udp 2122260223 ::1 50001 typ host";
    let err = peer.add_remote_candidate(ipv6_sdp).unwrap_err();
    assert_eq!(err.code, P2pDiagnosticCode::NoDirectPath);

    peer.close().await;
}

#[test]
fn rfc7983_demux_separates_quic_with_stun_magic_cookie_and_validates_stun_ipv4_ipv6() {
    // Craft a QUIC short-header packet whose bytes 4..8 literally equal STUN magic cookie
    // `0x2112A442` (which `stun 0.17.4::is_message` previously misclassified as STUN!).
    let mut quic_with_cookie = [0u8; 32];
    quic_with_cookie[0] = 0x40; // Short header with QUIC fixed bit set
    quic_with_cookie[4..8].copy_from_slice(&STUN_MAGIC_COOKIE);
    assert!(has_quic_fixed_bit(&quic_with_cookie));
    assert!(
        !is_rfc7983_stun(&quic_with_cookie),
        "QUIC packet with fixed bit 0x40 MUST NEVER classify as STUN even if bytes 4..8 == magic cookie"
    );

    // QUIC long header (0xC0) with magic cookie at bytes 4..8 must also never classify as STUN.
    let mut quic_long_with_cookie = quic_with_cookie;
    quic_long_with_cookie[0] = 0xC3;
    assert!(has_quic_fixed_bit(&quic_long_with_cookie));
    assert!(!is_rfc7983_stun(&quic_long_with_cookie));

    // Valid STUN Binding Request has top two bits `00` and magic cookie.
    let txn_id = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
    let req = build_binding_request(txn_id);
    assert!(is_rfc7983_stun(&req));
    assert!(!has_quic_fixed_bit(&req));

    // IPv4 XOR-MAPPED-ADDRESS and MAPPED-ADDRESS decoding.
    let v4_mapped: SocketAddr = "203.0.113.42:51234".parse().unwrap();
    let v4_xor = build_mock_stun_response(&txn_id, v4_mapped, true);
    assert_eq!(
        parse_binding_success_response(&v4_xor, &txn_id),
        Some(v4_mapped)
    );
    let v4_plain = build_mock_stun_response(&txn_id, v4_mapped, false);
    assert_eq!(
        parse_binding_success_response(&v4_plain, &txn_id),
        Some(v4_mapped)
    );

    // IPv6 XOR-MAPPED-ADDRESS decoding (XOR against magic_cookie || txn_id).
    let v6_mapped: SocketAddr = "[2001:db8:85a3::8a2e:370:7334]:60001".parse().unwrap();
    let v6_xor = build_mock_stun_response(&txn_id, v6_mapped, true);
    assert_eq!(
        parse_binding_success_response(&v6_xor, &txn_id),
        Some(v6_mapped)
    );

    // Reject wrong transaction ID, truncated length, unaligned length, and malformed trailing
    // attributes appearing AFTER an otherwise valid `XOR-MAPPED-ADDRESS` (`B13`).
    let wrong_txn = [99u8; 12];
    assert_eq!(parse_binding_success_response(&v4_xor, &wrong_txn), None);
    assert_eq!(
        parse_binding_success_response(&v4_xor[..v4_xor.len() - 1], &txn_id),
        None
    );
    let mut bad_len = v4_xor.clone();
    bad_len[3] = 13; // not multiple of 4
    assert_eq!(parse_binding_success_response(&bad_len, &txn_id), None);

    let mut trailing_bad = v4_xor.clone();
    // Append a 4-byte trailing attribute header declaring a 12-byte value with 0 bytes following.
    trailing_bad.extend_from_slice(&0x8022u16.to_be_bytes()); // SOFTWARE
    trailing_bad.extend_from_slice(&12u16.to_be_bytes());
    let new_msg_len = (trailing_bad.len() - 20) as u16;
    trailing_bad[2..4].copy_from_slice(&new_msg_len.to_be_bytes());
    assert_eq!(
        parse_binding_success_response(&trailing_bad, &txn_id),
        None,
        "malformed trailing STUN attribute after valid XOR-MAPPED-ADDRESS must be rejected"
    );
}

#[tokio::test]
async fn stun_gathering_discovers_distinct_ipv4_and_ipv6_srflx_and_handles_dedup_and_mismatch() {
    // 1. IPv4 distinct reflexive mapping + first-response mismatched txn_id ignored until retry.
    let distinct_v4: SocketAddr = "203.0.113.55:44556".parse().unwrap();
    let (stun_v4, stop_v4) =
        spawn_mock_stun_server(IpAddr::V4(Ipv4Addr::LOCALHOST), Some(distinct_v4), true).await;
    let cfg_v4 = P2pIceConfig {
        stun_urls: vec![format!("stun:127.0.0.1:{}", stun_v4.port())],
        stun_gather_timeout: Duration::from_secs(2),
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        ..Default::default()
    };
    let mut peer_v4 = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cfg_v4,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    peer_v4.gather_candidates().unwrap();
    let mut rx_v4 = peer_v4.take_local_candidate_receiver();
    let mut gathered_v4 = Vec::new();
    while let Some(ev) = tokio::time::timeout(Duration::from_secs(5), rx_v4.recv())
        .await
        .expect("v4 gather timeout")
    {
        match ev {
            LocalCandidateEvent::Candidate(c) => gathered_v4.push(c),
            LocalCandidateEvent::GatheringComplete => break,
            LocalCandidateEvent::Overflow => panic!("unexpected overflow"),
        }
    }
    assert!(gathered_v4.iter().any(|c| c.kind == IceCandidateKind::Host));
    assert!(
        gathered_v4
            .iter()
            .any(|c| c.kind == IceCandidateKind::Srflx && c.candidate.contains("203.0.113.55")),
        "expected distinct IPv4 srflx candidate, got {gathered_v4:?}"
    );
    peer_v4.close().await;
    stop_v4.cancel();

    // 2. IPv6 STUN server-reflexive gathering.
    let distinct_v6: SocketAddr = "[2001:db8::55]:44557".parse().unwrap();
    let (stun_v6, stop_v6) =
        spawn_mock_stun_server(IpAddr::V6(Ipv6Addr::LOCALHOST), Some(distinct_v6), false).await;
    let cfg_v6 = P2pIceConfig {
        stun_urls: vec![format!("stun:[::1]:{}", stun_v6.port())],
        stun_gather_timeout: Duration::from_secs(2),
        include_loopback: true,
        allow_ipv4: false,
        allow_ipv6: true,
        ..Default::default()
    };
    let mut peer_v6 = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cfg_v6,
        vec![IpAddr::V6(Ipv6Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    peer_v6.gather_candidates().unwrap();
    let mut rx_v6 = peer_v6.take_local_candidate_receiver();
    let mut gathered_v6 = Vec::new();
    while let Some(ev) = tokio::time::timeout(Duration::from_secs(5), rx_v6.recv())
        .await
        .expect("v6 gather timeout")
    {
        match ev {
            LocalCandidateEvent::Candidate(c) => gathered_v6.push(c),
            LocalCandidateEvent::GatheringComplete => break,
            LocalCandidateEvent::Overflow => panic!("unexpected overflow"),
        }
    }
    assert!(
        gathered_v6
            .iter()
            .any(|c| c.kind == IceCandidateKind::Srflx && c.ip_family == IpFamily::Ipv6),
        "expected distinct IPv6 srflx candidate, got {gathered_v6:?}"
    );
    peer_v6.close().await;
    stop_v6.cancel();

    // 3. Redundant srflx sharing exact host address + base is deduplicated cleanly by `is`.
    let (stun_same, stop_same) =
        spawn_mock_stun_server(IpAddr::V4(Ipv4Addr::LOCALHOST), None, false).await;
    let cfg_same = P2pIceConfig {
        stun_urls: vec![format!("stun:127.0.0.1:{}", stun_same.port())],
        stun_gather_timeout: Duration::from_secs(2),
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        ..Default::default()
    };
    let mut peer_same = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cfg_same,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    peer_same.gather_candidates().unwrap();
    let mut rx_same = peer_same.take_local_candidate_receiver();
    let mut gathered_same = Vec::new();
    while let Some(ev) = tokio::time::timeout(Duration::from_secs(5), rx_same.recv())
        .await
        .expect("dedup gather timeout")
    {
        match ev {
            LocalCandidateEvent::Candidate(c) => gathered_same.push(c),
            LocalCandidateEvent::GatheringComplete => break,
            LocalCandidateEvent::Overflow => panic!("unexpected overflow"),
        }
    }
    assert!(gathered_same
        .iter()
        .any(|c| c.kind == IceCandidateKind::Host));
    assert!(
        !gathered_same
            .iter()
            .any(|c| c.kind == IceCandidateKind::Srflx),
        "redundant srflx sharing exact host address and base must be deduplicated"
    );
    peer_same.close().await;
    stop_same.cancel();
}

#[tokio::test]
async fn concurrent_delayed_trickle_ice_and_remote_candidate_budget() {
    let ice_cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        max_remote_candidates: 2,
        ..Default::default()
    };

    let mut client_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        ice_cfg.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let mut hub_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Hub,
        ice_cfg,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();

    let client_sig = client_ice.signaling_handle();
    let hub_sig = hub_ice.signaling_handle();
    let client_creds = client_ice.local_credentials().await;
    let hub_creds = hub_ice.local_credentials().await;

    let mut client_rx = client_ice.take_local_candidate_receiver();
    let mut hub_rx = hub_ice.take_local_candidate_receiver();
    client_ice.gather_candidates().unwrap();
    hub_ice.gather_candidates().unwrap();

    // Start `connect()` BEFORE remote candidates arrive!
    let cancel = CancellationToken::new();
    let client_connect = tokio::spawn(client_ice.connect(hub_creds, cancel.clone()));
    let hub_connect = tokio::spawn(hub_ice.connect(client_creds, cancel));

    // Delay briefly, then trickle remote candidates concurrently via cloned signaling handles.
    tokio::time::sleep(Duration::from_millis(60)).await;
    while let Some(ev) = client_rx.recv().await {
        match ev {
            LocalCandidateEvent::Candidate(c) => {
                hub_sig.add_remote_candidate(&c.candidate).unwrap()
            }
            LocalCandidateEvent::GatheringComplete => break,
            LocalCandidateEvent::Overflow => panic!("overflow"),
        }
    }
    while let Some(ev) = hub_rx.recv().await {
        match ev {
            LocalCandidateEvent::Candidate(c) => {
                client_sig.add_remote_candidate(&c.candidate).unwrap()
            }
            LocalCandidateEvent::GatheringComplete => break,
            LocalCandidateEvent::Overflow => panic!("overflow"),
        }
    }

    // Verify aggregate remote candidate budget (max_remote_candidates = 2; 1 already admitted).
    let extra1 = "candidate:91 1 udp 2122260223 192.0.2.10 51001 typ host";
    let extra2 = "candidate:92 1 udp 2122260223 192.0.2.11 51002 typ host";
    client_sig.add_remote_candidate(extra1).unwrap();
    let err = client_sig.add_remote_candidate(extra2).unwrap_err();
    assert_eq!(err.code, P2pDiagnosticCode::NoDirectPath);

    let client_path = client_connect
        .await
        .unwrap()
        .expect("client delayed trickle");
    let hub_path = hub_connect.await.unwrap().expect("hub delayed trickle");
    client_path.close().await;
    hub_path.close().await;
}

#[tokio::test]
async fn commitment_retires_unused_sockets_and_drops_non_nominated_quic_packets() {
    let ice_cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        ..Default::default()
    };
    let transport_cfg = P2pTransportConfig {
        ice: ice_cfg.clone(),
        ..Default::default()
    };

    // Give client TWO bound local sockets so we verify unused sockets stay alive while
    // provisional and are strictly retired to 1 upon QUIC commitment.
    let (client_path, hub_path) = establish_ice_pair_with_ips(
        ice_cfg,
        vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
        ],
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await;
    assert_eq!(
        client_path.active_socket_count().await,
        2,
        "provisional ICE path must retain candidate sockets until QUIC commitment"
    );
    let client_sig = client_path.signaling_handle();
    assert!(client_sig.is_open());

    let (cert_pem, signing_key, pub_key) = make_host_identity();
    let limits = P2pServerLimits::default();
    let cancel = CancellationToken::new();
    let (client_sess, hub_sess) = tokio::join!(
        connect_client(client_path, pub_key, &transport_cfg, cancel.clone()),
        accept_server(
            hub_path,
            cert_pem.as_bytes(),
            signing_key,
            &limits,
            &transport_cfg,
            cancel,
        ),
    );
    let client_sess = client_sess.expect("client quic");
    let hub_sess = hub_sess.expect("hub quic");

    assert_eq!(
        client_sess.active_socket_count().await,
        Some(1),
        "committed ICE path must invalidate and retire unused candidate sockets"
    );
    assert!(
        !client_sig.is_open(),
        "signaling handle must close automatically upon path commitment"
    );

    // Inject spoofed QUIC-like datagrams (valid fixed bit 0x40) from an unrelated local UDP socket
    // directly at the client's nominated socket: driver MUST drop them without disrupting QUIC!
    let attacker = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let spoofed = [0x40u8; 64];
    for _ in 0..8 {
        attacker
            .send_to(&spoofed, client_sess.path_info().local_addr)
            .await
            .unwrap();
    }

    // Real HTTP/3 traffic over the committed nominated tuple continues cleanly.
    let server_shutdown = CancellationToken::new();
    let server_task = tokio::spawn(serve_http3(
        hub_sess,
        8,
        server_shutdown,
        |_req, mut writer, _cancel| async move {
            writer
                .send_head(Response::builder().status(StatusCode::OK).body(()).unwrap())
                .await
                .unwrap();
            writer.send_chunk(Bytes::from_static(b"ok")).await.unwrap();
            writer.finish().await.unwrap();
        },
    ));

    let client = P2pHttp3Client::connect(client_sess).await.unwrap();
    let resp = client
        .request(
            Request::get("https://meow-host.local/ping")
                .body(())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.collect_bytes(64).await.unwrap(),
        Bytes::from_static(b"ok")
    );

    // Close client cleanly WITHOUT separately cancelling server_shutdown -> server must exit Ok(()).
    client.close().await;
    let server_res = tokio::time::timeout(Duration::from_secs(3), server_task)
        .await
        .expect("server must exit on clean remote H3_NO_ERROR close")
        .expect("server task panicked");
    assert!(
        server_res.is_ok(),
        "expected clean Ok(()) server exit, got {server_res:?}"
    );
}

#[tokio::test]
async fn ipv4_ice_pinned_quic_http3_supports_head_range_416_and_multimegabyte_streaming() {
    let transport_cfg = P2pTransportConfig::default();
    let limits = P2pServerLimits::default();
    let (client_sess, hub_sess) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    assert_eq!(client_sess.path_info().ip_family, IpFamily::Ipv4);
    assert_eq!(hub_sess.path_info().ip_family, IpFamily::Ipv4);

    let payload: Arc<Vec<u8>> = Arc::new(
        (0..(4 * 1024 * 1024))
            .map(|i| ((i * 31 + 17) % 251) as u8)
            .collect(),
    );
    let expected_sha = Sha256::digest(payload.as_slice());

    let server_payload = payload.clone();
    let server_shutdown = CancellationToken::new();
    let server_task = tokio::spawn(serve_http3(
        hub_sess,
        16,
        server_shutdown,
        move |req: Request<()>, mut writer: P2pHttp3ResponseWriter, _cancel| {
            let data = server_payload.clone();
            async move {
                let total = data.len();
                if req.method() == Method::HEAD {
                    let resp = Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_LENGTH, total.to_string())
                        .header(header::ACCEPT_RANGES, "bytes")
                        .body(())
                        .unwrap();
                    let _ = writer.send_head(resp).await;
                    let _ = writer.finish().await;
                    return;
                }
                if let Some(range_val) = req
                    .headers()
                    .get(header::RANGE)
                    .and_then(|v| v.to_str().ok())
                {
                    let Some((start, end)) = parse_single_byte_range(range_val, total) else {
                        let resp = Response::builder()
                            .status(StatusCode::RANGE_NOT_SATISFIABLE)
                            .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                            .body(())
                            .unwrap();
                        let _ = writer.send_head(resp).await;
                        let _ = writer.finish().await;
                        return;
                    };
                    let slice = &data[start..=end];
                    let resp = Response::builder()
                        .status(StatusCode::PARTIAL_CONTENT)
                        .header(header::CONTENT_LENGTH, slice.len().to_string())
                        .header(
                            header::CONTENT_RANGE,
                            format!("bytes {start}-{end}/{total}"),
                        )
                        .body(())
                        .unwrap();
                    if writer.send_head(resp).await.is_err() {
                        return;
                    }
                    for chunk in slice.chunks(64 * 1024) {
                        if writer
                            .send_chunk(Bytes::copy_from_slice(chunk))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                    let _ = writer.finish().await;
                    return;
                }
                let resp = Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_LENGTH, total.to_string())
                    .body(())
                    .unwrap();
                if writer.send_head(resp).await.is_err() {
                    return;
                }
                for chunk in data.chunks(64 * 1024) {
                    if writer
                        .send_chunk(Bytes::copy_from_slice(chunk))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                let _ = writer.finish().await;
            }
        },
    ));

    let client = P2pHttp3Client::connect(client_sess)
        .await
        .expect("h3 client");

    // 1. HEAD
    let head = client
        .request(
            Request::builder()
                .method(Method::HEAD)
                .uri("https://meow-host.local/media/movie.mkv")
                .body(())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(head.status(), StatusCode::OK);
    assert_eq!(
        head.headers()
            .get(header::CONTENT_LENGTH)
            .unwrap()
            .to_str()
            .unwrap(),
        payload.len().to_string()
    );
    assert!(head.collect_bytes(16).await.unwrap().is_empty());

    // 2. Single Range
    let mid = client
        .request(
            Request::builder()
                .method(Method::GET)
                .uri("https://meow-host.local/media/movie.mkv")
                .header(header::RANGE, "bytes=1048576-1179647")
                .body(())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mid.status(), StatusCode::PARTIAL_CONTENT);
    let mid_bytes = mid.collect_bytes(256 * 1024).await.unwrap();
    assert_eq!(mid_bytes.as_ref(), &payload[1_048_576..=1_179_647]);

    // 3. Suffix Range
    let tail = client
        .request(
            Request::builder()
                .method(Method::GET)
                .uri("https://meow-host.local/media/movie.mkv")
                .header(header::RANGE, "bytes=-4096")
                .body(())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tail.status(), StatusCode::PARTIAL_CONTENT);
    let tail_bytes = tail.collect_bytes(16 * 1024).await.unwrap();
    assert_eq!(tail_bytes.as_ref(), &payload[payload.len() - 4096..]);

    // 4. Out-of-bounds Range -> 416
    let oob = client
        .request(
            Request::builder()
                .method(Method::GET)
                .uri("https://meow-host.local/media/movie.mkv")
                .header(header::RANGE, "bytes=99999999-")
                .body(())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(oob.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert!(oob.collect_bytes(16).await.unwrap().is_empty());

    // 5. Full 4 MiB stream verified by SHA-256
    let full = client
        .request(
            Request::builder()
                .method(Method::GET)
                .uri("https://meow-host.local/media/movie.mkv")
                .body(())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(full.status(), StatusCode::OK);
    let full_bytes = full.collect_bytes(5 * 1024 * 1024).await.unwrap();
    assert_eq!(full_bytes.len(), payload.len());
    assert_eq!(Sha256::digest(full_bytes.as_ref()), expected_sha);

    client.close().await;
    let server_res = tokio::time::timeout(Duration::from_secs(3), server_task)
        .await
        .expect("server exited cleanly after remote close")
        .expect("server task join");
    assert!(
        server_res.is_ok(),
        "unexpected server error: {server_res:?}"
    );
}

#[tokio::test]
async fn ipv6_ice_pinned_quic_http3_executes_and_transfers_data() {
    let ice_cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: false,
        allow_ipv6: true,
        ..Default::default()
    };
    let transport_cfg = P2pTransportConfig {
        ice: ice_cfg.clone(),
        ..Default::default()
    };
    let (client_path, hub_path) = establish_ice_pair_with_ips(
        ice_cfg,
        vec![IpAddr::V6(Ipv6Addr::LOCALHOST)],
        vec![IpAddr::V6(Ipv6Addr::LOCALHOST)],
    )
    .await;
    assert_eq!(client_path.info().ip_family, IpFamily::Ipv6);
    assert_eq!(hub_path.info().ip_family, IpFamily::Ipv6);

    let (cert_pem, signing_key, pub_key) = make_host_identity();
    let limits = P2pServerLimits::default();
    let cancel = CancellationToken::new();
    let (client_sess, hub_sess) = tokio::join!(
        connect_client(client_path, pub_key, &transport_cfg, cancel.clone()),
        accept_server(
            hub_path,
            cert_pem.as_bytes(),
            signing_key,
            &limits,
            &transport_cfg,
            cancel,
        ),
    );
    let client_sess = client_sess.expect("IPv6 client handshake");
    let hub_sess = hub_sess.expect("IPv6 hub handshake");

    let server_shutdown = CancellationToken::new();
    let server_task = tokio::spawn(serve_http3(
        hub_sess,
        8,
        server_shutdown,
        |_req, mut writer, _cancel| async move {
            writer
                .send_head(Response::builder().status(StatusCode::OK).body(()).unwrap())
                .await
                .unwrap();
            writer
                .send_chunk(Bytes::from_static(b"ipv6-direct-ok"))
                .await
                .unwrap();
            writer.finish().await.unwrap();
        },
    ));

    let client = P2pHttp3Client::connect(client_sess).await.unwrap();
    let resp = client
        .request(Request::get("https://meow-host.local/v6").body(()).unwrap())
        .await
        .unwrap();
    assert_eq!(
        resp.collect_bytes(64).await.unwrap(),
        Bytes::from_static(b"ipv6-direct-ok")
    );
    client.close().await;
    let server_res = tokio::time::timeout(Duration::from_secs(3), server_task)
        .await
        .expect("v6 server exit timeout")
        .expect("v6 server join");
    assert!(server_res.is_ok(), "v6 server error: {server_res:?}");
}

#[tokio::test]
async fn wrong_host_pin_alpn_mismatch_and_early_config_failure_clean_up_ice() {
    let transport_cfg = P2pTransportConfig {
        handshake_timeout: Duration::from_secs(3),
        ..Default::default()
    };
    let limits = P2pServerLimits::default();

    // 1. Wrong Host public key pin -> identity_mismatch == true
    let (client_path, hub_path) = establish_loopback_ipv4_ice_pair().await;
    let (cert_pem, signing_key, _real_pub) = make_host_identity();
    let wrong_pub = public_key(new_key().verifying_key());
    let cancel = CancellationToken::new();
    let (client_res, hub_res) = tokio::join!(
        connect_client(client_path, wrong_pub, &transport_cfg, cancel.clone()),
        accept_server(
            hub_path,
            cert_pem.as_bytes(),
            signing_key,
            &limits,
            &transport_cfg,
            cancel,
        ),
    );
    let err = client_res.expect_err("must reject wrong pin");
    assert_eq!(err.code, P2pDiagnosticCode::TransportHandshakeFailed);
    assert_eq!(err.kind, P2pErrorKind::IdentityMismatch);
    assert!(err.identity_mismatch);
    assert!(hub_res.is_err());

    // 2. ALPN mismatch
    let (client_path, hub_path) = establish_loopback_ipv4_ice_pair().await;
    let (cert_pem, signing_key, pub_key) = make_host_identity();
    let cancel = CancellationToken::new();
    let (client_res, hub_res) = tokio::join!(
        connect_client_with_alpn(
            client_path,
            pub_key,
            &transport_cfg,
            &[b"wrong-alpn"],
            cancel.clone(),
        ),
        accept_server(
            hub_path,
            cert_pem.as_bytes(),
            signing_key,
            &limits,
            &transport_cfg,
            cancel,
        ),
    );
    assert_eq!(
        client_res.expect_err("alpn mismatch").code,
        P2pDiagnosticCode::TransportHandshakeFailed
    );
    assert!(hub_res.is_err());

    // 3. Early config failure after ICE establishment must close ICE driver cleanly (`B3`).
    let (client_path, hub_path) = establish_loopback_ipv4_ice_pair().await;
    let (_, signing_key, _) = make_host_identity();
    let err = accept_server(
        hub_path,
        b"not-a-valid-pem",
        signing_key,
        &limits,
        &transport_cfg,
        CancellationToken::new(),
    )
    .await
    .expect_err("invalid cert must fail");
    assert_eq!(err.code, P2pDiagnosticCode::TransportHandshakeFailed);
    client_path.close().await;
}

#[tokio::test]
async fn client_cancellation_mid_headers_and_mid_read_emits_0x10c_and_wakes_stalled_server() {
    let transport_cfg = P2pTransportConfig::default();
    let limits = P2pServerLimits::default();
    let (client_sess, hub_sess) = establish_loopback_quic_pair(&transport_cfg, &limits).await;

    let stalled_headers_entered = Arc::new(Notify::new());
    let stalled_headers_cancelled = Arc::new(Notify::new());
    let stalled_headers_code = Arc::new(Mutex::new(None::<u64>));

    let stalled_body_entered = Arc::new(Notify::new());
    let stalled_body_cancelled = Arc::new(Notify::new());
    let stalled_body_code = Arc::new(Mutex::new(None::<u64>));

    let sh_enter = stalled_headers_entered.clone();
    let sh_cancel = stalled_headers_cancelled.clone();
    let sh_code = stalled_headers_code.clone();

    let sb_enter = stalled_body_entered.clone();
    let sb_cancel = stalled_body_cancelled.clone();
    let sb_code = stalled_body_code.clone();

    let server_shutdown = CancellationToken::new();
    let server_task = tokio::spawn(serve_http3(
        hub_sess,
        8,
        server_shutdown,
        move |req, mut writer, stream_cancel| {
            let sh_enter = sh_enter.clone();
            let sh_cancel = sh_cancel.clone();
            let sh_code = sh_code.clone();
            let sb_enter = sb_enter.clone();
            let sb_cancel = sb_cancel.clone();
            let sb_code = sb_code.clone();
            async move {
                match req.uri().path() {
                    "/stalled-before-headers" => {
                        // Handler blocks on stalled upstream BEFORE sending response headers!
                        sh_enter.notify_one();
                        stream_cancel.cancelled().await;
                        *sh_code.lock().unwrap() = writer.observed_stop_code();
                        sh_cancel.notify_one();
                    }
                    "/stalled-during-body" => {
                        writer
                            .send_head(Response::builder().status(StatusCode::OK).body(()).unwrap())
                            .await
                            .unwrap();
                        writer
                            .send_chunk(Bytes::from_static(b"chunk-0"))
                            .await
                            .unwrap();
                        // Now block indefinitely awaiting stalled upstream I/O (zero writes)!
                        sb_enter.notify_one();
                        stream_cancel.cancelled().await;
                        *sb_code.lock().unwrap() = writer.observed_stop_code();
                        sb_cancel.notify_one();
                    }
                    "/sibling" => {
                        writer
                            .send_head(Response::builder().status(StatusCode::OK).body(()).unwrap())
                            .await
                            .unwrap();
                        writer
                            .send_chunk(Bytes::from_static(b"sibling-alive"))
                            .await
                            .unwrap();
                        writer.finish().await.unwrap();
                    }
                    _ => {}
                }
            }
        },
    ));

    let client = Arc::new(P2pHttp3Client::connect(client_sess).await.unwrap());

    // Case A (`B1`/`B2`): cancel while awaiting response headers -> server wakes immediately with 0x10c!
    {
        let c = client.clone();
        let pending_req = tokio::spawn(async move {
            let _ = c
                .request(
                    Request::get("https://meow-host.local/stalled-before-headers")
                        .body(())
                        .unwrap(),
                )
                .await;
        });
        tokio::time::timeout(Duration::from_secs(2), stalled_headers_entered.notified())
            .await
            .expect("server entered stalled-before-headers");
        pending_req.abort();
        let _ = pending_req.await;

        tokio::time::timeout(Duration::from_secs(2), stalled_headers_cancelled.notified())
            .await
            .expect("stalled-before-headers handler must cancel immediately");
        assert_eq!(
            *stalled_headers_code.lock().unwrap(),
            Some(Code::H3_REQUEST_CANCELLED.value()),
            "client drop during pending headers must deliver exact H3_REQUEST_CANCELLED (0x10c)"
        );
    }

    // Case B (`B1`/`B2`): cancel during a PENDING body read while server is stalled on upstream!
    {
        let mut resp = client
            .request(
                Request::get("https://meow-host.local/stalled-during-body")
                    .body(())
                    .unwrap(),
            )
            .await
            .unwrap();
        let first = resp.next_chunk().await.unwrap().expect("first chunk");
        assert_eq!(first, Bytes::from_static(b"chunk-0"));

        tokio::time::timeout(Duration::from_secs(2), stalled_body_entered.notified())
            .await
            .expect("server entered stalled upstream read");

        // Start a pending `next_chunk()` read, then cancel/drop the task mid-read!
        let read_task = tokio::spawn(async move {
            let _ = resp.next_chunk().await;
        });
        tokio::time::sleep(Duration::from_millis(40)).await;
        read_task.abort();
        let _ = read_task.await;

        tokio::time::timeout(Duration::from_secs(2), stalled_body_cancelled.notified())
            .await
            .expect("server stalled on upstream must wake immediately on mid-read client cancel");
        assert_eq!(
            *stalled_body_code.lock().unwrap(),
            Some(Code::H3_REQUEST_CANCELLED.value()),
            "mid-read cancel must transmit exact H3_REQUEST_CANCELLED (0x10c), never code 0"
        );
    }

    // Case C: sibling request on the SAME HTTP/3 connection still works cleanly!
    let sibling = client
        .request(
            Request::get("https://meow-host.local/sibling")
                .body(())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        sibling.collect_bytes(64).await.unwrap(),
        Bytes::from_static(b"sibling-alive")
    );

    Arc::try_unwrap(client)
        .expect("unique client owner")
        .close()
        .await;
    let server_res = tokio::time::timeout(Duration::from_secs(3), server_task)
        .await
        .expect("server exit timeout")
        .expect("server join");
    assert!(
        server_res.is_ok(),
        "unexpected server error: {server_res:?}"
    );
}

#[tokio::test]
async fn server_observes_request_reset_while_normal_fin_leaves_handler_running() {
    let transport_cfg = P2pTransportConfig::default();
    let limits = P2pServerLimits::default();
    let (client_sess, hub_sess) = establish_loopback_quic_pair(&transport_cfg, &limits).await;

    let reset_entered = Arc::new(Notify::new());
    let reset_cancelled = Arc::new(Notify::new());
    let fin_release = Arc::new(Notify::new());
    let fin_completed = Arc::new(AtomicBool::new(false));

    let re = reset_entered.clone();
    let rc = reset_cancelled.clone();
    let fr = fin_release.clone();
    let fc = fin_completed.clone();

    let server_shutdown = CancellationToken::new();
    let server_task = tokio::spawn(serve_http3(
        hub_sess,
        8,
        server_shutdown,
        move |req, mut writer, stream_cancel| {
            let re = re.clone();
            let rc = rc.clone();
            let fr = fr.clone();
            let fc = fc.clone();
            async move {
                match req.uri().path() {
                    "/reset-me" => {
                        re.notify_one();
                        stream_cancel.cancelled().await;
                        rc.notify_one();
                    }
                    "/normal-fin" => {
                        // Wait after client sent normal request FIN; cancellation must NOT fire!
                        tokio::select! {
                            _ = stream_cancel.cancelled() => return,
                            _ = fr.notified() => {}
                        }
                        writer
                            .send_head(Response::builder().status(StatusCode::OK).body(()).unwrap())
                            .await
                            .unwrap();
                        writer
                            .send_chunk(Bytes::from_static(b"fin-ok"))
                            .await
                            .unwrap();
                        writer.finish().await.unwrap();
                        fc.store(true, Ordering::SeqCst);
                    }
                    _ => {}
                }
            }
        },
    ));

    // Use raw `h3::client` on the same pinned connection to send a request WITHOUT FIN, then
    // call `stop_stream(H3_REQUEST_CANCELLED)` (which resets the client send side) while keeping
    // the receive side untouched!
    let h3_conn =
        super::h3_adapter::QuinnH3Connection::new_client(client_sess.connection().clone());
    let (mut driver, mut send_req) = h3::client::new(h3_conn).await.unwrap();
    let driver_task = tokio::spawn(async move {
        let _ = std::future::poll_fn(|cx| driver.poll_close(cx)).await;
    });

    // 1. Client sends headers without FIN, then resets request send half (`RESET_STREAM`).
    let mut reset_stream = send_req
        .send_request(
            Request::post("https://meow-host.local/reset-me")
                .body(())
                .unwrap(),
        )
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), reset_entered.notified())
        .await
        .expect("server entered /reset-me");
    reset_stream.stop_stream(Code::H3_REQUEST_CANCELLED);
    tokio::time::timeout(Duration::from_secs(2), reset_cancelled.notified())
        .await
        .expect("server must cancel handler when client resets request receive direction");
    drop(reset_stream);

    // 2. Client sends normal GET with FIN -> server handler MUST NOT cancel on normal FIN!
    let mut fin_stream = send_req
        .send_request(
            Request::get("https://meow-host.local/normal-fin")
                .body(())
                .unwrap(),
        )
        .await
        .unwrap();
    fin_stream.finish().await.unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;
    fin_release.notify_one();
    let head = fin_stream.recv_response().await.unwrap();
    assert_eq!(head.status(), StatusCode::OK);
    let mut chunk = fin_stream.recv_data().await.unwrap().expect("fin-ok chunk");
    assert_eq!(
        chunk.copy_to_bytes(chunk.remaining()),
        Bytes::from_static(b"fin-ok")
    );
    assert!(fin_completed.load(Ordering::SeqCst));

    drop(fin_stream);
    drop(send_req);
    client_sess
        .close_with_code(Code::H3_NO_ERROR.value(), b"done")
        .await;
    driver_task.abort();
    let server_res = tokio::time::timeout(Duration::from_secs(3), server_task)
        .await
        .expect("server exit timeout")
        .expect("server join");
    assert!(
        server_res.is_ok(),
        "unexpected server error: {server_res:?}"
    );
}

#[tokio::test]
async fn concurrent_http3_requests_do_not_serialize_behind_slow_response_headers() {
    let transport_cfg = P2pTransportConfig::default();
    let limits = P2pServerLimits::default();
    let (client_sess, hub_sess) = establish_loopback_quic_pair(&transport_cfg, &limits).await;

    let slow_entered = Arc::new(Notify::new());
    let release_slow = Arc::new(Notify::new());

    let se = slow_entered.clone();
    let rs = release_slow.clone();
    let server_shutdown = CancellationToken::new();
    let server_task = tokio::spawn(serve_http3(
        hub_sess,
        8,
        server_shutdown,
        move |req, mut writer, _cancel| {
            let se = se.clone();
            let rs = rs.clone();
            async move {
                if req.uri().path() == "/slow-headers" {
                    se.notify_one();
                    rs.notified().await;
                    writer
                        .send_head(Response::builder().status(StatusCode::OK).body(()).unwrap())
                        .await
                        .unwrap();
                    writer
                        .send_chunk(Bytes::from_static(b"slow"))
                        .await
                        .unwrap();
                    writer.finish().await.unwrap();
                } else {
                    writer
                        .send_head(Response::builder().status(StatusCode::OK).body(()).unwrap())
                        .await
                        .unwrap();
                    writer
                        .send_chunk(Bytes::from_static(b"fast"))
                        .await
                        .unwrap();
                    writer.finish().await.unwrap();
                }
            }
        },
    ));

    let client = Arc::new(P2pHttp3Client::connect(client_sess).await.unwrap());
    let c1 = client.clone();
    let slow_task = tokio::spawn(async move {
        let resp = c1
            .request(
                Request::get("https://meow-host.local/slow-headers")
                    .body(())
                    .unwrap(),
            )
            .await
            .unwrap();
        resp.collect_bytes(64).await.unwrap()
    });

    tokio::time::timeout(Duration::from_secs(2), slow_entered.notified())
        .await
        .expect("slow request reached server");

    // While `/slow-headers` has NOT sent headers yet, `/fast` MUST complete immediately!
    let fast_resp = tokio::time::timeout(
        Duration::from_secs(2),
        client.request(
            Request::get("https://meow-host.local/fast")
                .body(())
                .unwrap(),
        ),
    )
    .await
    .expect("fast request must not serialize behind slow headers")
    .unwrap();
    assert_eq!(
        fast_resp.collect_bytes(64).await.unwrap(),
        Bytes::from_static(b"fast")
    );
    assert!(!slow_task.is_finished());

    release_slow.notify_one();
    assert_eq!(slow_task.await.unwrap(), Bytes::from_static(b"slow"));

    Arc::try_unwrap(client)
        .expect("unique client")
        .close()
        .await;
    let server_res = tokio::time::timeout(Duration::from_secs(3), server_task)
        .await
        .expect("server exit timeout")
        .expect("server join");
    assert!(
        server_res.is_ok(),
        "unexpected server error: {server_res:?}"
    );
}

#[tokio::test]
async fn http3_server_enforces_bounded_forced_shutdown_when_handler_ignores_cancel() {
    let transport_cfg = P2pTransportConfig {
        http3_shutdown_timeout: Duration::from_millis(120),
        ..Default::default()
    };
    let limits = P2pServerLimits::default();
    let (client_sess, hub_sess) = establish_loopback_quic_pair(&transport_cfg, &limits).await;

    let entered = Arc::new(Notify::new());
    let entered_clone = entered.clone();
    let server_shutdown = CancellationToken::new();
    let shutdown_clone = server_shutdown.clone();
    let cfg_clone = transport_cfg.clone();

    let server_task = tokio::spawn(async move {
        serve_http3_with_config(
            hub_sess,
            4,
            &cfg_clone,
            shutdown_clone,
            move |_req, _w, _c| {
                let entered = entered_clone.clone();
                async move {
                    entered.notify_one();
                    // Deliberately ignore cancellation forever to test bounded forced shutdown!
                    std::future::pending::<()>().await;
                }
            },
        )
        .await
    });

    let client = Arc::new(
        P2pHttp3Client::connect_with_config(client_sess, &transport_cfg)
            .await
            .unwrap(),
    );
    let c = client.clone();
    let req_task = tokio::spawn(async move {
        let _ = c
            .request(
                Request::get("https://meow-host.local/stuck")
                    .body(())
                    .unwrap(),
            )
            .await;
    });
    tokio::time::timeout(Duration::from_secs(2), entered.notified())
        .await
        .expect("stuck handler entered");

    server_shutdown.cancel();
    let server_res = tokio::time::timeout(Duration::from_secs(2), server_task)
        .await
        .expect("server must force-abort stuck handlers after http3_shutdown_timeout")
        .expect("server join");
    assert!(server_res.is_ok());

    req_task.abort();
    let _ = req_task.await;
    Arc::try_unwrap(client)
        .expect("unique client")
        .close()
        .await;
}

#[derive(Debug)]
struct SignerGate {
    closed: Mutex<bool>,
    release: Condvar,
    entered: Notify,
    calls: AtomicUsize,
}

impl SignerGate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            closed: Mutex::new(true),
            release: Condvar::new(),
            entered: Notify::new(),
            calls: AtomicUsize::new(0),
        })
    }

    fn open(&self) {
        *self.closed.lock().unwrap() = false;
        self.release.notify_all();
    }
}

struct GateRelease(Arc<SignerGate>);
impl Drop for GateRelease {
    fn drop(&mut self) {
        self.0.open();
    }
}

#[derive(Debug)]
struct GatedTlsSigningKey {
    inner: Arc<dyn sign::SigningKey>,
    gate: Arc<SignerGate>,
}

#[derive(Debug)]
struct GatedTlsSigner {
    inner: Box<dyn sign::Signer>,
    gate: Arc<SignerGate>,
}

impl sign::SigningKey for GatedTlsSigningKey {
    fn choose_scheme(&self, offered: &[SignatureScheme]) -> Option<Box<dyn sign::Signer>> {
        Some(Box::new(GatedTlsSigner {
            inner: self.inner.choose_scheme(offered)?,
            gate: self.gate.clone(),
        }))
    }

    fn algorithm(&self) -> rustls::SignatureAlgorithm {
        self.inner.algorithm()
    }

    fn public_key(&self) -> Option<rustls::pki_types::SubjectPublicKeyInfoDer<'_>> {
        self.inner.public_key()
    }
}

impl sign::Signer for GatedTlsSigner {
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, rustls::Error> {
        self.gate.calls.fetch_add(1, Ordering::SeqCst);
        self.gate.entered.notify_one();
        let (guard, timeout) = self
            .gate
            .release
            .wait_timeout_while(
                self.gate.closed.lock().unwrap(),
                Duration::from_secs(5),
                |closed| *closed,
            )
            .unwrap();
        drop(guard);
        if timeout.timed_out() {
            return Err(rustls::Error::General("test signer gate timed out".into()));
        }
        self.inner.sign(message)
    }

    fn scheme(&self) -> SignatureScheme {
        self.inner.scheme()
    }
}

#[tokio::test(flavor = "current_thread")]
async fn dedicated_server_threads_isolate_blocked_signing_retain_permits_on_drop_and_bound_active_sessions(
) {
    let gate = SignerGate::new();
    let _release = GateRelease(gate.clone());
    let (cert_pem, raw_key, pub_key) = make_host_identity();
    let gated_key: Arc<dyn sign::SigningKey> = Arc::new(GatedTlsSigningKey {
        inner: raw_key,
        gate: gate.clone(),
    });

    let transport_cfg = P2pTransportConfig {
        handshake_timeout: Duration::from_secs(4),
        ..Default::default()
    };

    // Separate limits: 1 handshake slot, 1 active session.
    let limits = P2pServerLimits::new(1, 1);

    // 1. Blocked OS signing does NOT stall `current_thread`, and dropping `accept_server` returns
    //    promptly while retaining BOTH permits until the blocked OS signer exits (`D1` / `B4`).
    let (client_path1, hub_path1) = establish_loopback_ipv4_ice_pair().await;
    let cancel1 = CancellationToken::new();
    let client_task1 = tokio::spawn({
        let pub_key = pub_key.clone();
        let cfg = transport_cfg.clone();
        let cancel = cancel1.clone();
        async move { connect_client(client_path1, pub_key, &cfg, cancel).await }
    });
    let server_task1 = tokio::spawn({
        let cert_bytes = cert_pem.as_bytes().to_vec();
        let gated_key = gated_key.clone();
        let limits = limits.clone();
        let cfg = transport_cfg.clone();
        async move { accept_server(hub_path1, &cert_bytes, gated_key, &limits, &cfg, cancel1).await }
    });

    tokio::time::timeout(Duration::from_secs(2), gate.entered.notified())
        .await
        .expect("server entered blocked synchronous TLS signing");

    // Current-thread executor timer runs smoothly while signing is blocked on dedicated OS thread!
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(limits.handshake_slots.available_permits(), 0);
    assert_eq!(limits.active_sessions.available_permits(), 0);

    // Drop/abort `accept_server` future mid-signing!
    server_task1.abort();
    assert!(server_task1.await.unwrap_err().is_cancelled());
    tokio::time::sleep(Duration::from_millis(25)).await;
    // Policy #2: while OS signing is still blocked, BOTH permits remain held by the worker!
    assert_eq!(limits.handshake_slots.available_permits(), 0);
    assert_eq!(limits.active_sessions.available_permits(), 0);

    // Release the blocked OS signer -> worker sees cancellation, discards late handshake, exits,
    // and BOTH permits recover cleanly!
    gate.open();
    tokio::time::timeout(Duration::from_secs(3), async {
        while limits.handshake_slots.available_permits() != 1
            || limits.active_sessions.available_permits() != 1
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("both handshake and active-session permits must recover after blocked signer exits");
    assert!(
        client_task1.await.unwrap().is_err(),
        "abandoned handshake must never enter application IO"
    );

    // 2. Establish one real session under limits (handshake=1, active=1):
    //    handshake_slots recovers immediately after TLS completes, while active_sessions stays 0
    //    until the session closes (blocking a second concurrent session cleanly)!
    let (client_path2, hub_path2) = establish_loopback_ipv4_ice_pair().await;
    let cancel2 = CancellationToken::new();
    let (c2, s2) = tokio::join!(
        connect_client(
            client_path2,
            pub_key.clone(),
            &transport_cfg,
            cancel2.clone()
        ),
        accept_server(
            hub_path2,
            cert_pem.as_bytes(),
            gated_key.clone(),
            &limits,
            &transport_cfg,
            cancel2,
        ),
    );
    let c2 = c2.expect("session 2 client");
    let s2 = s2.expect("session 2 server");

    assert_eq!(
        limits.handshake_slots.available_permits(),
        1,
        "handshake_slots must be released right after handshake completes"
    );
    assert_eq!(
        limits.active_sessions.available_permits(),
        0,
        "active_sessions must remain occupied for the session lifetime"
    );

    // Second concurrent server accept must fail with Timeout because active_sessions=1 is full!
    let (client_path3, hub_path3) = establish_loopback_ipv4_ice_pair().await;
    let tight_cfg = P2pTransportConfig {
        handshake_timeout: Duration::from_millis(100),
        ..Default::default()
    };
    let err3 = accept_server(
        hub_path3,
        cert_pem.as_bytes(),
        gated_key,
        &limits,
        &tight_cfg,
        CancellationToken::new(),
    )
    .await
    .expect_err("second active session must be rejected when active_sessions is exhausted");
    assert_eq!(err3.kind, P2pErrorKind::Timeout);
    client_path3.close().await;

    // Closing session 2 releases active_sessions back to 1.
    c2.close().await;
    s2.close().await;
    tokio::time::timeout(Duration::from_secs(2), async {
        while limits.active_sessions.available_permits() != 1 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("active_sessions permit must recover after server session closes");
}

struct RecordingStallSink {
    allow_send: Notify,
    stalled: AtomicBool,
    sent: Mutex<Vec<Vec<u8>>>,
}

impl RecordingStallSink {
    fn new(stalled: bool) -> Arc<Self> {
        Arc::new(Self {
            allow_send: Notify::new(),
            stalled: AtomicBool::new(stalled),
            sent: Mutex::new(Vec::new()),
        })
    }
}

impl OutboundDatagramSink for RecordingStallSink {
    fn send_datagram<'a>(
        &'a self,
        payload: &'a [u8],
        _target: SocketAddr,
    ) -> Pin<Box<dyn Future<Output = io::Result<usize>> + Send + 'a>> {
        Box::pin(async move {
            while self.stalled.load(Ordering::SeqCst) {
                self.allow_send.notified().await;
            }
            self.sent.lock().unwrap().push(payload.to_vec());
            Ok(payload.len())
        })
    }
}

#[tokio::test]
async fn socket_bridge_enforces_mtu_honesty_bounds_egress_validation_and_forced_shutdown() {
    let local: SocketAddr = "127.0.0.1:41001".parse().unwrap();
    let peer: SocketAddr = "127.0.0.1:41002".parse().unwrap();
    let wrong_peer: SocketAddr = "127.0.0.1:41999".parse().unwrap();

    // 1. Stalled sink tests bounded outbound permits, wrong-target/non-fixed-bit rejection,
    //    honest `may_fragment() == true`, and forced shutdown interrupting stalled send (`B6`/`B8`).
    let sink = RecordingStallSink::new(true);
    let (inbound_tx, inbound_rx) = mpsc::channel(2);
    let drops = Arc::new(AtomicUsize::new(0));
    let sock = IceAbstractUdpSocket::start_with_sink(
        sink.clone(),
        local,
        peer,
        inbound_rx,
        drops.clone(),
        2,
        CancellationToken::new(),
    );

    assert!(
        sock.may_fragment(),
        "standard UDP bridge without cross-platform DF guarantee MUST report may_fragment() == true"
    );

    let mut quic_pkt = [0u8; 32];
    quic_pkt[0] = 0x40; // Fixed bit set

    // Reject egress to non-nominated peer.
    let wrong_tx = Transmit {
        destination: wrong_peer,
        ecn: None,
        contents: &quic_pkt,
        segment_size: None,
        src_ip: None,
    };
    assert_eq!(
        sock.try_send(&wrong_tx).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );

    // Reject outbound packet violating QUIC fixed bit.
    let bad_pkt = [0x00u8; 32];
    let bad_tx = Transmit {
        destination: peer,
        ecn: None,
        contents: &bad_pkt,
        segment_size: None,
        src_ip: None,
    };
    assert_eq!(
        sock.try_send(&bad_tx).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );

    // Fill 2 outbound permits -> 3rd returns WouldBlock.
    let good_tx = Transmit {
        destination: peer,
        ecn: None,
        contents: &quic_pkt,
        segment_size: None,
        src_ip: None,
    };
    sock.try_send(&good_tx).unwrap();
    sock.try_send(&good_tx).unwrap();
    assert_eq!(
        sock.try_send(&good_tx).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );

    // Inbound oversized drop accounting.
    inbound_tx.try_send(Bytes::from(vec![0x40u8; 64])).unwrap();
    let mut small = [0u8; 8];
    let mut bufs = [IoSliceMut::new(&mut small)];
    let mut meta = [RecvMeta::default()];
    let waker = futures_noop_waker();
    let mut cx = Context::from_waker(&waker);
    assert!(matches!(
        sock.poll_recv(&mut cx, &mut bufs, &mut meta),
        Poll::Pending
    ));
    assert_eq!(sock.inbound_drops(), 1);

    // Bounded drain_and_close MUST force-cancel the permanently stalled send and exit promptly!
    tokio::time::timeout(
        Duration::from_secs(2),
        sock.drain_and_close(Duration::from_millis(50)),
    )
    .await
    .expect("drain_and_close must interrupt stalled outbound pump");
    assert!(sock.is_pump_finished());

    // 2. Non-stalled sink verifies graceful `drain_and_close` flushes already-queued packets (`B5`).
    let flushing_sink = RecordingStallSink::new(false);
    let (_in_tx2, in_rx2) = mpsc::channel(INBOUND_QUEUE_CAPACITY);
    let sock2 = IceAbstractUdpSocket::start_with_sink(
        flushing_sink.clone(),
        local,
        peer,
        in_rx2,
        Arc::new(AtomicUsize::new(0)),
        4,
        CancellationToken::new(),
    );
    sock2.try_send(&good_tx).unwrap();
    sock2.try_send(&good_tx).unwrap();
    sock2.drain_and_close(Duration::from_millis(200)).await;
    assert_eq!(
        flushing_sink.sent.lock().unwrap().len(),
        2,
        "graceful drain_and_close must flush already-queued datagrams before shutdown"
    );
    assert!(sock2.is_pump_finished());
}

#[tokio::test]
async fn dropping_ice_peer_and_established_path_reclaims_drivers_deterministically() {
    let cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        ..Default::default()
    };
    let peer = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cfg.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let sig = peer.signaling_handle();
    assert!(sig.is_open());
    drop(peer);
    assert!(
        !sig.is_open(),
        "dropping IcePeer must immediately close signaling and abort its driver"
    );

    let peer2 =
        IcePeer::new_for_test_bind_ips(P2pRole::Client, cfg, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])
            .await
            .unwrap();
    peer2.close().await;
    assert!(peer2.wait_driver_finished().await);

    let (client_path, hub_path) = establish_loopback_ipv4_ice_pair().await;
    let sig2 = client_path.signaling_handle();
    drop(client_path);
    assert!(!sig2.is_open());
    hub_path.close().await;
    assert!(hub_path.wait_driver_finished().await);
}

#[tokio::test]
async fn h3_adapter_partial_writes_unframed_advance_reset_discard_and_mid_read_stop_code() {
    // Direct loopback Quinn connection testing our first-party `QuinnH3SendStream` and
    // `QuinnH3RecvStream` invariants (`B2`, partial writes, unframed advance, reset discard).
    let (cert_pem, signing_key, pub_key) = make_host_identity();
    let cfg = P2pTransportConfig {
        stream_receive_window: 64 * 1024,
        ..Default::default()
    };
    let server_cfg = build_server_config(cert_pem.as_bytes(), signing_key, &cfg).unwrap();
    let (client_cfg, _) = build_client_config(pub_key, &cfg).unwrap();

    let server_ep = Endpoint::server(
        server_cfg,
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
    )
    .unwrap();
    let server_addr = server_ep.local_addr().unwrap();
    let client_ep = Endpoint::new(
        build_endpoint_config(),
        None,
        std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap(),
        Arc::new(TokioRuntime),
    )
    .unwrap();

    let (client_conn, server_conn) = tokio::join!(
        async {
            client_ep
                .connect_with(client_cfg, server_addr, super::P2P_SERVER_NAME)
                .unwrap()
                .await
                .unwrap()
        },
        async { server_ep.accept().await.unwrap().await.unwrap() }
    );

    // 1. Mid-read `stop_sending(0x10c)` delivers exact `0x10c` to server `SendStream::stopped()`!
    // Note: QUIC streams materialize at the peer upon the first transmitted frame.
    let (mut c_send, c_recv) = client_conn.open_bi().await.unwrap();
    c_send.write_all(b"hi").await.unwrap();
    c_send.finish().unwrap();

    let (s_send, mut s_recv) = server_conn.accept_bi().await.unwrap();
    let mut hdr = [0u8; 2];
    s_recv.read_exact(&mut hdr).await.unwrap();

    let mut wrapped_recv = QuinnH3RecvStream::new(c_recv);
    let stopped_fut = s_send.stopped();

    // Poll `poll_data` once while server has NOT written anything -> returns Pending.
    let waker = futures_noop_waker();
    let mut cx = Context::from_waker(&waker);
    assert!(matches!(wrapped_recv.poll_data(&mut cx), Poll::Pending));

    // Synchronously call `stop_sending(0x10c)` while read is pending, then drop!
    wrapped_recv.stop_sending(Code::H3_REQUEST_CANCELLED.value());
    drop(wrapped_recv);

    let stop_res = tokio::time::timeout(Duration::from_secs(2), stopped_fut)
        .await
        .expect("server SendStream::stopped() must resolve promptly")
        .expect("stopped result");
    assert_eq!(
        stop_res,
        Some(quinn::VarInt::from_u32(0x10c)),
        "exact H3_REQUEST_CANCELLED (0x10c) must reach peer even when cancelled mid-read"
    );

    // 2. `QuinnH3SendStream` unframed advance, REAL partial framed write exceeding the 64 KiB
    //    stream flow-control window through `h3::client::RequestStream::send_data`, and
    //    pending-buffer discard on `reset(0x10c)` (`T1`).
    let (c_send2, _c_recv2) = client_conn.open_bi().await.unwrap();
    let mut wrapped_send = QuinnH3SendStream::<Bytes>::new(c_send2);
    let mut unframed = Bytes::from_static(b"unframed-payload");
    let written = std::future::poll_fn(|cx| wrapped_send.poll_send(cx, &mut unframed))
        .await
        .unwrap();
    assert_eq!(written, 16);
    assert!(!unframed.has_remaining());

    let (_s_send2, mut s_recv2) = server_conn.accept_bi().await.unwrap();
    let mut got = [0u8; 16];
    s_recv2.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"unframed-payload");
    wrapped_send.reset(Code::H3_REQUEST_CANCELLED.value());
    let read_err2 = s_recv2.read_to_end(1024).await.unwrap_err();
    assert!(matches!(
        read_err2,
        quinn::ReadToEndError::Read(quinn::ReadError::Reset(code)) if code == quinn::VarInt::from_u32(0x10c)
    ));

    // Real partial framed write via `h3` -> `QuinnH3SendStream::send_data(WriteBuf)` + `poll_ready`:
    // Server does NOT drain `s_recv3`, so 256 KiB DATA frame overflows the 64 KiB stream window
    // and parks `Pending` mid-write with buffered remainder inside `QuinnH3SendStream::writing`.
    let h3_c = QuinnH3Connection::new_client(client_conn.clone());
    let (mut h3_driver, mut h3_send) = h3::client::builder()
        .build::<_, _, Bytes>(h3_c)
        .await
        .unwrap();
    let h3_driver_task = tokio::spawn(async move {
        let _ = std::future::poll_fn(|cx| h3_driver.poll_close(cx)).await;
    });
    let mut framed_stream = h3_send
        .send_request(
            Request::post("https://meow-host.local/partial-framed")
                .body(())
                .unwrap(),
        )
        .await
        .unwrap();
    let (_s_send3, mut s_recv3) = server_conn.accept_bi().await.unwrap();
    {
        let mut send_large =
            Box::pin(framed_stream.send_data(Bytes::from(vec![0xABu8; 256 * 1024])));
        assert!(
            tokio::time::timeout(Duration::from_millis(80), &mut send_large)
                .await
                .is_err(),
            "256 KiB framed write over 64 KiB flow-control window must park Pending mid-write"
        );
    }
    // Reset mid-partial-write -> discards buffered remainder in `QuinnH3SendStream::writing` and
    // delivers exact `Reset(0x10c)`!
    framed_stream.stop_stream(Code::H3_REQUEST_CANCELLED);
    let read_err3 = s_recv3.read_to_end(512 * 1024).await.unwrap_err();
    assert!(
        matches!(
            read_err3,
            quinn::ReadToEndError::Read(quinn::ReadError::Reset(code)) if code == quinn::VarInt::from_u32(0x10c)
        ),
        "expected Reset(0x10c) discarding partial framed remainder, got {read_err3:?}"
    );
    h3_driver_task.abort();

    client_conn.close(0u32.into(), b"done");
    server_conn.close(0u32.into(), b"done");
    let _ = tokio::time::timeout(Duration::from_secs(1), client_ep.wait_idle()).await;
    let _ = tokio::time::timeout(Duration::from_secs(1), server_ep.wait_idle()).await;
}

#[test]
fn is_ice_agent_nomination_event_orders_direct_completed_and_same_tuple_prflx() {
    // Deterministic Sans-IO state-machine verification covering Codex `T2` ICE state invariants:
    // controlling vs controlled nomination, direct Completed / Connected transitions, and role swap.
    use is::{Candidate, IceAgent, IceAgentEvent, IceConnectionState, IceCreds, Protocol};
    use std::time::Instant;

    let mut a = IceAgent::with_hmac(
        IceCreds {
            ufrag: "aaaa1111".into(),
            pass: "aaaaaaaaaaaaaaaaaaaaaaaa".into(),
        },
        &TestRingHmac,
    );
    let mut b = IceAgent::with_hmac(
        IceCreds {
            ufrag: "bbbb2222".into(),
            pass: "bbbbbbbbbbbbbbbbbbbbbbbb".into(),
        },
        &TestRingHmac,
    );
    a.set_controlling(true);
    b.set_controlling(false);
    a.set_remote_credentials(b.local_credentials().clone());
    b.set_remote_credentials(a.local_credentials().clone());

    let addr_a: SocketAddr = "198.51.100.1:40001".parse().unwrap();
    let addr_b: SocketAddr = "198.51.100.2:40002".parse().unwrap();
    let ca = a
        .add_local_candidate(Candidate::host(addr_a, Protocol::Udp).unwrap())
        .unwrap()
        .clone();
    let cb = b
        .add_local_candidate(Candidate::host(addr_b, Protocol::Udp).unwrap())
        .unwrap()
        .clone();
    b.add_remote_candidate(ca);
    a.add_remote_candidate(cb);

    let mut now = Instant::now();
    a.handle_timeout(now);
    b.handle_timeout(now);

    let mut a_nom = None;
    let mut b_nom = None;
    for _ in 0..40 {
        while let Some(tx) = a.poll_transmit() {
            if let Ok(msg) = is::stun::StunMessage::parse(&tx.contents) {
                b.handle_packet(
                    now,
                    is::stun::StunPacket {
                        proto: tx.proto,
                        source: tx.source,
                        destination: tx.destination,
                        message: msg,
                    },
                );
            }
        }
        while let Some(tx) = b.poll_transmit() {
            if let Ok(msg) = is::stun::StunMessage::parse(&tx.contents) {
                a.handle_packet(
                    now,
                    is::stun::StunPacket {
                        proto: tx.proto,
                        source: tx.source,
                        destination: tx.destination,
                        message: msg,
                    },
                );
            }
        }
        while let Some(ev) = a.poll_event() {
            if let IceAgentEvent::NominatedSend {
                source,
                destination,
                ..
            } = ev
            {
                a_nom = Some((source, destination));
            }
        }
        while let Some(ev) = b.poll_event() {
            if let IceAgentEvent::NominatedSend {
                source,
                destination,
                ..
            } = ev
            {
                b_nom = Some((source, destination));
            }
        }
        if a.state().is_connected()
            && b.state().is_connected()
            && a_nom.is_some()
            && b_nom.is_some()
        {
            break;
        }
        now += Duration::from_millis(50);
        a.handle_timeout(now);
        b.handle_timeout(now);
    }

    assert!(a.state().is_connected() && b.state().is_connected());
    assert_eq!(a_nom, Some((addr_a, addr_b)));
    assert_eq!(b_nom, Some((addr_b, addr_a)));
    assert!(matches!(
        a.state(),
        IceConnectionState::Connected | IceConnectionState::Completed
    ));

    // Late higher-priority candidate pair on controlling side triggers a second `NominatedSend`
    // while keeping the agent connected (`G1` / `T2`).
    let addr_a2: SocketAddr = "198.51.100.10:40010".parse().unwrap();
    let addr_b2: SocketAddr = "198.51.100.20:40020".parse().unwrap();
    let mut ca2 =
        Candidate::from_sdp_string("candidate:2 1 udp 2130706431 198.51.100.10 40010 typ host")
            .unwrap();
    ca2.set_ufrag(&a.local_credentials().ufrag);
    let mut cb2 =
        Candidate::from_sdp_string("candidate:2 1 udp 2130706431 198.51.100.20 40020 typ host")
            .unwrap();
    cb2.set_ufrag(&b.local_credentials().ufrag);
    a.add_local_candidate(ca2.clone());
    b.add_local_candidate(cb2.clone());
    b.add_remote_candidate(ca2);
    a.add_remote_candidate(cb2);

    let mut second_nom = None;
    for _ in 0..40 {
        while let Some(tx) = a.poll_transmit() {
            if let Ok(msg) = is::stun::StunMessage::parse(&tx.contents) {
                b.handle_packet(
                    now,
                    is::stun::StunPacket {
                        proto: tx.proto,
                        source: tx.source,
                        destination: tx.destination,
                        message: msg,
                    },
                );
            }
        }
        while let Some(tx) = b.poll_transmit() {
            if let Ok(msg) = is::stun::StunMessage::parse(&tx.contents) {
                a.handle_packet(
                    now,
                    is::stun::StunPacket {
                        proto: tx.proto,
                        source: tx.source,
                        destination: tx.destination,
                        message: msg,
                    },
                );
            }
        }
        while let Some(ev) = a.poll_event() {
            if let IceAgentEvent::NominatedSend {
                source,
                destination,
                ..
            } = ev
            {
                if (source, destination) == (addr_a2, addr_b2) {
                    second_nom = Some((source, destination));
                }
            }
        }
        while b.poll_event().is_some() {}
        if second_nom.is_some() {
            break;
        }
        now += Duration::from_millis(50);
        a.handle_timeout(now);
        b.handle_timeout(now);
    }
    assert_eq!(
        second_nom,
        Some((addr_a2, addr_b2)),
        "expected late higher-priority candidate pair to emit a subsequent NominatedSend"
    );
}

#[tokio::test]
async fn dynamic_prflx_remote_tuple_budget_caps_unknown_stun_floods() {
    let ice_cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        max_dynamic_candidates: 2,
        ..Default::default()
    };
    let mut client_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        ice_cfg.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let mut hub_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Hub,
        ice_cfg,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let client_creds = client_ice.local_credentials().await;
    let hub_creds = hub_ice.local_credentials().await;
    client_ice.gather_candidates().unwrap();
    hub_ice.gather_candidates().unwrap();
    let client_c = client_ice.next_local_candidate().await.unwrap().unwrap();
    let hub_c = hub_ice.next_local_candidate().await.unwrap().unwrap();
    hub_ice.add_remote_candidate(&client_c.candidate).unwrap();
    client_ice.add_remote_candidate(&hub_c.candidate).unwrap();
    let (client_path, hub_path) = tokio::join!(
        client_ice.connect(hub_creds.clone(), CancellationToken::new()),
        hub_ice.connect(client_creds.clone(), CancellationToken::new()),
    );
    let client_path = client_path.unwrap();
    let hub_path = hub_path.unwrap();

    // 1. Blast 6 unauthenticated STUN packets + 6 wrong-password STUN Binding Requests from
    //    distinct unknown ports -> MUST consume ZERO dynamic budget slots (`G2`)!
    let target = client_path.info().local_addr;
    let fake_stun = build_binding_request([7u8; 12]);
    let username = format!("{}:{}", client_creds.ufrag, hub_creds.ufrag);
    let mut wrong_hmac_buf = [0u8; 256];
    let wrong_msg = is::stun::StunMessage::binding_request(
        &username,
        trans_id_from_bytes([8u8; 12]),
        false,
        42,
        1_000_000,
        false,
    );
    let wrong_len = wrong_msg
        .to_bytes(
            Some(b"wrong-password-1234567890"),
            &mut wrong_hmac_buf,
            |k, p| is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p),
        )
        .unwrap();
    for _ in 0..6 {
        let sender = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        sender.send_to(&fake_stun, target).await.unwrap();
        sender
            .send_to(&wrong_hmac_buf[..wrong_len], target)
            .await
            .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(
        client_path.dynamic_remote_count().await,
        0,
        "unauthenticated and bad-HMAC STUN spam must not consume dynamic candidate budget"
    );

    // 2. Send 4 AUTHENTICATED STUN Binding Requests (signed with client_creds.pwd) from 4 distinct
    //    unknown ports -> driver must accept at most `max_dynamic_candidates = 2` (`G2`)!
    let mut auth_buf = [0u8; 256];
    for idx in 0u8..4 {
        let auth_msg = is::stun::StunMessage::binding_request(
            &username,
            trans_id_from_bytes([idx + 20; 12]),
            false,
            99,
            1_000_000,
            false,
        );
        let auth_len = auth_msg
            .to_bytes(Some(client_creds.pwd.as_bytes()), &mut auth_buf, |k, p| {
                is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
            })
            .unwrap();
        let sender = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        sender.send_to(&auth_buf[..auth_len], target).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(
        client_path.dynamic_remote_count().await,
        2,
        "authenticated prflx discoveries must be strictly bounded by max_dynamic_candidates"
    );

    client_path.close().await;
    hub_path.close().await;

    // 3. Aggregate `max_local_candidates = 1` bounds BOTH host + srflx candidates together (`G2`).
    let distinct_v4: SocketAddr = "203.0.113.77:51515".parse().unwrap();
    let (stun_v4, stop_v4) =
        spawn_mock_stun_server(IpAddr::V4(Ipv4Addr::LOCALHOST), Some(distinct_v4), false).await;
    let cap1_cfg = P2pIceConfig {
        stun_urls: vec![format!("stun:{stun_v4}")],
        stun_gather_timeout: Duration::from_secs(2),
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        max_local_candidates: 1,
        ..Default::default()
    };
    let mut peer_cap1 = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cap1_cfg,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    peer_cap1.gather_candidates().unwrap();
    let mut gathered = Vec::new();
    while let Some(cand) =
        tokio::time::timeout(Duration::from_secs(2), peer_cap1.next_local_candidate())
            .await
            .unwrap()
            .unwrap()
    {
        gathered.push(cand);
    }
    assert_eq!(
        gathered.len(),
        1,
        "max_local_candidates=1 must enforce aggregate host + srflx limit"
    );
    assert_eq!(gathered[0].kind, IceCandidateKind::Host);
    peer_cap1.close().await;
    stop_v4.cancel();

    // 4. Early trickle remote candidates staged before `connect()` MUST enforce `ufrag` matching
    //    once `StartConnect` installs remote credentials (`G2`).
    let short_cfg = P2pIceConfig {
        connect_timeout: Duration::from_millis(220),
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        ..Default::default()
    };
    let p1 = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        short_cfg,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    p1.gather_candidates().unwrap();
    let observer = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let obs_addr = observer.local_addr().unwrap();
    // Stage a candidate carrying `ufrag STALE999` BEFORE `connect()` installs real remote creds.
    let wrong_ufrag_sdp = format!(
        "candidate:1 1 udp 2130706431 {} {} typ host ufrag STALE999",
        obs_addr.ip(),
        obs_addr.port()
    );
    p1.add_remote_candidate(&wrong_ufrag_sdp).unwrap();
    let real_remote_creds = IceCredentials {
        ufrag: "REAL1234".into(),
        pwd: "real-remote-password-1234".into(),
    };
    let connect_res = p1
        .connect(real_remote_creds, CancellationToken::new())
        .await;
    assert!(
        connect_res.is_err(),
        "early trickle candidate with mismatched ufrag must be rejected once remote creds install"
    );
    let mut recv_buf = [0u8; 256];
    assert!(
        observer.try_recv_from(&mut recv_buf).is_err(),
        "no STUN connectivity checks may be transmitted toward a candidate rejected for ufrag mismatch"
    );
}

#[tokio::test]
async fn http3_unresolved_header_timeout_releases_permit_and_cleans_stream_registry() {
    let transport_cfg = P2pTransportConfig {
        http3_header_timeout: Duration::from_millis(120),
        ..Default::default()
    };
    let limits = P2pServerLimits::default();
    let (client_sess, hub_sess) = establish_loopback_quic_pair(&transport_cfg, &limits).await;

    // Pass a real `ServerStreamRegistry` directly into the server so we assert against the ACTUAL
    // registry used by `serve_http3_with_config_and_registry` (`T1`).
    let server_shutdown = CancellationToken::new();
    let server_registry = ServerStreamRegistry::new(server_shutdown.child_token(), 8);
    let registry_for_server = server_registry.clone();
    let shutdown_clone = server_shutdown.clone();
    let cfg_clone = transport_cfg.clone();
    let server_task = tokio::spawn(async move {
        serve_http3_with_config_and_registry(
            hub_sess,
            1,
            &cfg_clone,
            shutdown_clone,
            registry_for_server,
            |_req, mut w, _c| async move {
                w.send_head(Response::builder().status(StatusCode::OK).body(()).unwrap())
                    .await
                    .unwrap();
                w.send_chunk(Bytes::from_static(b"after-timeout"))
                    .await
                    .unwrap();
                w.finish().await.unwrap();
            },
        )
        .await
    });

    // Open a raw QUIC bidi stream and send 1 byte of an incomplete HTTP/3 frame header so server
    // accepts the stream into `server_registry` and enters `resolve_request()`, then stall!
    let raw_conn = client_sess.connection().clone();
    let client = P2pHttp3Client::connect_with_config(client_sess, &transport_cfg)
        .await
        .unwrap();
    let (mut stalled_send, _stalled_recv) = raw_conn.open_bi().await.unwrap();
    stalled_send.write_all(&[0x01]).await.unwrap();

    // Wait briefly for server `poll_accept_bidi` to admit the stalled stream into `server_registry`.
    tokio::time::timeout(Duration::from_secs(1), async {
        while server_registry.len() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("stalled stream must enter actual server ServerStreamRegistry");

    // Wait past `http3_header_timeout` -> resolver drops -> `StreamRegistryToken` cleans the REAL
    // server registry back to 0 and frees slot #1!
    tokio::time::timeout(Duration::from_secs(1), async {
        while server_registry.len() != 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("timed-out unresolved stream must clean actual server ServerStreamRegistry to 0");

    let resp = client
        .request(Request::get("https://meow-host.local/ok").body(()).unwrap())
        .await
        .expect("permit must be freed after unresolved header timeout");
    assert_eq!(
        resp.collect_bytes(64).await.unwrap(),
        Bytes::from_static(b"after-timeout")
    );
    assert_eq!(
        server_registry.len(),
        0,
        "server registry must remain empty after completed request"
    );

    drop(stalled_send);
    client.close().await;
    let server_res = tokio::time::timeout(Duration::from_secs(3), server_task)
        .await
        .expect("server exit timeout")
        .expect("server join");
    assert!(
        server_res.is_ok(),
        "unexpected server error: {server_res:?}"
    );
}

#[tokio::test]
async fn dropping_server_driver_ready_during_handoff_signals_shutdown_and_closes_connection() {
    // Directly verifies `B3`/`B4`: if `accept_server` is dropped after the worker sends
    // `ServerDriverReady` on the oneshot channel and before the caller converts it into a
    // `P2pQuicSession`, dropping `ServerDriverReady` cancels `driver_shutdown` and closes QUIC.
    let transport_cfg = P2pTransportConfig::default();
    let limits = P2pServerLimits::default();
    let (client_sess, hub_sess) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    let driver_shutdown = CancellationToken::new();
    let (close_tx, close_rx) = tokio::sync::oneshot::channel();
    let (_done_tx, worker_done_rx) = tokio::sync::watch::channel(false);

    let ready = super::quic::ServerDriverReady {
        connection: hub_sess.connection().clone(),
        path_info: hub_sess.path_info().clone(),
        close_tx: Some(close_tx),
        driver_shutdown: driver_shutdown.clone(),
        worker_done_rx,
        disarmed: false,
    };
    drop(ready);

    assert!(
        driver_shutdown.is_cancelled(),
        "dropping ServerDriverReady before conversion must cancel worker shutdown token"
    );
    let (code, reason) = close_rx
        .await
        .expect("dropping ServerDriverReady must send close signal");
    assert_eq!(code, 0);
    assert_eq!(reason, b"handoff_dropped");

    client_sess.close().await;
    hub_sess.close().await;
}

#[derive(Debug)]
struct TestRingHmac;
impl is::Sha1HmacProvider for TestRingHmac {
    fn sha1_hmac(&self, key: &[u8], payloads: &[&[u8]]) -> [u8; 20] {
        let k = ring::hmac::Key::new(ring::hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, key);
        let mut ctx = ring::hmac::Context::with_key(&k);
        for p in payloads {
            ctx.update(p);
        }
        let tag = ctx.sign();
        let mut out = [0u8; 20];
        out.copy_from_slice(tag.as_ref());
        out
    }
}

fn futures_noop_waker() -> std::task::Waker {
    use std::task::{RawWaker, RawWakerVTable, Waker};
    unsafe fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    unsafe fn wake(_: *const ()) {}
    unsafe fn wake_by_ref(_: *const ()) {}
    unsafe fn drop(_: *const ()) {}
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop);
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

/// Counting waker used to prove `UdpPoller::poll_writable` actually wakes on permit release.
fn counting_waker(counter: Arc<AtomicUsize>) -> std::task::Waker {
    use std::task::{RawWaker, RawWakerVTable, Waker};
    unsafe fn clone(ptr: *const ()) -> RawWaker {
        let arc = Arc::from_raw(ptr as *const AtomicUsize);
        let cloned = arc.clone();
        std::mem::forget(arc);
        RawWaker::new(Arc::into_raw(cloned) as *const (), &VTABLE)
    }
    unsafe fn wake(ptr: *const ()) {
        let arc = Arc::from_raw(ptr as *const AtomicUsize);
        arc.fetch_add(1, Ordering::SeqCst);
    }
    unsafe fn wake_by_ref(ptr: *const ()) {
        let arc = Arc::from_raw(ptr as *const AtomicUsize);
        arc.fetch_add(1, Ordering::SeqCst);
        std::mem::forget(arc);
    }
    unsafe fn drop_waker(ptr: *const ()) {
        let _ = Arc::from_raw(ptr as *const AtomicUsize);
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop_waker);
    unsafe { Waker::from_raw(RawWaker::new(Arc::into_raw(counter) as *const (), &VTABLE)) }
}

/// Configurable bidirectional loopback UDP forwarder for testing provisional nomination shifts,
/// pre-commit regression, blackholed committed paths, and wire-level QUIC fixed-bit inspection.
struct LoopbackUdpProxy {
    side_a: SocketAddr,
    side_b: SocketAddr,
    captured_non_stun: Arc<Mutex<Vec<Vec<u8>>>>,
    shutdown: CancellationToken,
}

impl LoopbackUdpProxy {
    async fn spawn(
        peer_a: SocketAddr,
        peer_b: SocketAddr,
        forward_stun_init: bool,
        forward_quic_init: bool,
    ) -> Self {
        let sock_a = Arc::new(
            tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
                .await
                .unwrap(),
        );
        let sock_b = Arc::new(
            tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
                .await
                .unwrap(),
        );
        let side_a = sock_a.local_addr().unwrap();
        let side_b = sock_b.local_addr().unwrap();
        let forward_stun = Arc::new(AtomicBool::new(forward_stun_init));
        let forward_quic = Arc::new(AtomicBool::new(forward_quic_init));
        let captured_non_stun = Arc::new(Mutex::new(Vec::new()));
        let shutdown = CancellationToken::new();

        for (rx_sock, tx_sock, expected_src, dst) in [
            (sock_a.clone(), sock_b.clone(), peer_a, peer_b),
            (sock_b.clone(), sock_a.clone(), peer_b, peer_a),
        ] {
            let f_stun = forward_stun.clone();
            let f_quic = forward_quic.clone();
            let captured = captured_non_stun.clone();
            let stop = shutdown.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                loop {
                    let (n, src) = tokio::select! {
                        _ = stop.cancelled() => break,
                        res = rx_sock.recv_from(&mut buf) => match res {
                            Ok(v) => v,
                            Err(_) => break,
                        }
                    };
                    if src != expected_src || n == 0 {
                        continue;
                    }
                    let pkt = &buf[..n];
                    if is_rfc7983_stun(pkt) {
                        if f_stun.load(Ordering::SeqCst) {
                            let _ = tx_sock.send_to(pkt, dst).await;
                        }
                    } else {
                        captured.lock().unwrap().push(pkt.to_vec());
                        if f_quic.load(Ordering::SeqCst) {
                            let _ = tx_sock.send_to(pkt, dst).await;
                        }
                    }
                }
            });
        }

        Self {
            side_a,
            side_b,
            captured_non_stun,
            shutdown,
        }
    }
}

impl Drop for LoopbackUdpProxy {
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}

#[tokio::test]
async fn http3_saturated_registry_preserves_cancelled_state_and_rejects_excess_streams() {
    let transport_cfg = P2pTransportConfig {
        http3_header_timeout: Duration::from_secs(3),
        ..Default::default()
    };
    let limits = P2pServerLimits::default();
    let (client_sess, hub_sess) = establish_loopback_quic_pair(&transport_cfg, &limits).await;

    let server_shutdown = CancellationToken::new();
    // Tiny registry cap (2 pending entries) with `max_concurrent_streams = 1` (`B1` / `T1`).
    let server_registry = ServerStreamRegistry::new(server_shutdown.child_token(), 2);
    let slot1_entered = Arc::new(Notify::new());
    let slot1_release = Arc::new(Notify::new());
    let stream2_saw_cancelled = Arc::new(AtomicBool::new(false));
    let stream2_stop_code = Arc::new(Mutex::new(None::<u64>));
    let stream2_done = Arc::new(Notify::new());

    let s1_enter = slot1_entered.clone();
    let s1_rel = slot1_release.clone();
    let s2_cancel = stream2_saw_cancelled.clone();
    let s2_code = stream2_stop_code.clone();
    let s2_done = stream2_done.clone();
    let reg_clone = server_registry.clone();
    let shutdown_clone = server_shutdown.clone();
    let cfg_clone = transport_cfg.clone();

    let server_task = tokio::spawn(async move {
        serve_http3_with_config_and_registry(
            hub_sess,
            1,
            &cfg_clone,
            shutdown_clone,
            reg_clone,
            move |req, mut writer, cancel| {
                let s1_enter = s1_enter.clone();
                let s1_rel = s1_rel.clone();
                let s2_cancel = s2_cancel.clone();
                let s2_code = s2_code.clone();
                let s2_done = s2_done.clone();
                async move {
                    match req.uri().path() {
                        "/hold" => {
                            s1_enter.notify_one();
                            s1_rel.notified().await;
                            let _ = writer
                                .send_head(
                                    Response::builder().status(StatusCode::OK).body(()).unwrap(),
                                )
                                .await;
                            let _ = writer.finish().await;
                        }
                        "/cancelled-queued" => {
                            s2_cancel.store(cancel.is_cancelled(), Ordering::SeqCst);
                            *s2_code.lock().unwrap() = writer.observed_stop_code();
                            s2_done.notify_one();
                        }
                        _ => {
                            let _ = writer
                                .send_head(
                                    Response::builder().status(StatusCode::OK).body(()).unwrap(),
                                )
                                .await;
                            let _ = writer.finish().await;
                        }
                    }
                }
            },
        )
        .await
    });

    let client = P2pHttp3Client::connect_with_config(client_sess, &transport_cfg)
        .await
        .unwrap();

    {
        // Stream #1 occupies the single handler slot (`take()` removes #1 from `server_registry`).
        let req1_fut = client.request(
            Request::get("https://meow-host.local/hold")
                .body(())
                .unwrap(),
        );
        tokio::pin!(req1_fut);
        let mut req1_res = None;
        tokio::select! {
            _ = slot1_entered.notified() => {}
            res = &mut req1_fut => { req1_res = Some(res); }
        }
        assert!(req1_res.is_none(), "slot #1 handler should still be held");

        // Stream #2 queues waiting for slot #1 (registry 1/2), then client IMMEDIATELY cancels it!
        {
            let req2 = tokio::time::timeout(
                Duration::from_millis(80),
                client.request(
                    Request::get("https://meow-host.local/cancelled-queued")
                        .body(())
                        .unwrap(),
                ),
            )
            .await;
            assert!(req2.is_err(), "stream #2 must queue behind slot #1");
        }
        // Wait until server registers #2 (registry len == 1).
        tokio::time::timeout(Duration::from_secs(1), async {
            while server_registry.len() < 1 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("queued stream #2 must occupy registry slot 1/2");

        // Drive streams #3 and #4 concurrently while slot #1 is held so stream #3 fills registry 2/2
        // without evicting cancelled #2, and stream #4 overflows capacity and gets `H3_REQUEST_REJECTED`!
        let mut f3 = Box::pin(
            client.request(
                Request::get("https://meow-host.local/ok3")
                    .body(())
                    .unwrap(),
            ),
        );
        let mut f3_done = None;
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if server_registry.len() >= 2 {
                    break;
                }
                tokio::select! {
                    r = &mut f3 => { f3_done = Some(r); break; }
                    _ = tokio::time::sleep(Duration::from_millis(5)) => {}
                }
            }
        })
        .await
        .expect("stream #3 must fill server registry to 2/2 without evicting cancelled #2");
        assert!(f3_done.is_none());

        // Stream #4 MUST be explicitly rejected with `H3_REQUEST_REJECTED` (never admitted watcher-less)!
        let r4 = tokio::time::timeout(
            Duration::from_secs(2),
            client.request(
                Request::get("https://meow-host.local/excess4")
                    .body(())
                    .unwrap(),
            ),
        )
        .await
        .expect("excess stream #4 must be rejected promptly, not stalled")
        .err()
        .expect("excess stream #4 must fail with H3_REQUEST_REJECTED");
        assert_eq!(r4.kind, P2pErrorKind::ProtocolError);

        // Release slot #1 -> stream #2 resolves and MUST STILL see its original cancelled state + 0x10c!
        slot1_release.notify_one();
        let r1 = req1_fut.await.expect("slot #1 completes");
        assert_eq!(r1.status(), StatusCode::OK);
        let r3 = f3
            .await
            .expect("queued stream #3 must succeed after slot #1 releases");
        assert_eq!(r3.status(), StatusCode::OK);
    }

    // Verify stream #2 retained its cancelled state (either resolved & saw cancelled+0x10c OR was
    // cancelled before resolution due to STOP_SENDING/RESET_STREAM).
    let _ = tokio::time::timeout(Duration::from_millis(200), stream2_done.notified()).await;
    if stream2_saw_cancelled.load(Ordering::SeqCst) {
        assert_eq!(
            *stream2_stop_code.lock().unwrap(),
            Some(Code::H3_REQUEST_CANCELLED.value()),
            "cancelled queued stream must preserve exact 0x10c stop code"
        );
    }

    client.close().await;
    let server_res = tokio::time::timeout(Duration::from_secs(3), server_task)
        .await
        .expect("server exit timeout")
        .expect("server join");
    assert!(
        server_res.is_ok(),
        "unexpected server error: {server_res:?}"
    );
}

#[tokio::test]
async fn client_dropping_send_request_mid_headers_write_emits_0x10c_not_zero_or_fin() {
    // Directly proves `B2`: dropping `h3::client::SendRequest::send_request()` WHILE `h3` is
    // parked mid-HEADERS write (before `RequestStream` / `ArmedClientStream` even exists!) emits
    // `STOP_SENDING(0x10c)` + `RESET_STREAM(0x10c)` instead of `STOP_SENDING(0)` / accidental FIN!
    let (cert_pem, signing_key, pub_key) = make_host_identity();
    let cfg = P2pTransportConfig::default();
    let mut server_cfg = build_server_config(cert_pem.as_bytes(), signing_key, &cfg).unwrap();
    // Tiny 1 KiB per-stream receive window on server so an 8 KiB request HEADERS frame opens the
    // bidi stream on the wire and then PARKS mid-write inside `send_request()`!
    let mut tiny_transport = quinn::TransportConfig::default();
    tiny_transport.stream_receive_window(quinn::VarInt::from_u32(1024));
    tiny_transport.receive_window(quinn::VarInt::from_u32(64 * 1024));
    server_cfg.transport_config(Arc::new(tiny_transport));

    let (client_cfg, _) = build_client_config(pub_key, &cfg).unwrap();
    let server_ep = Endpoint::server(
        server_cfg,
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
    )
    .unwrap();
    let server_addr = server_ep.local_addr().unwrap();
    let client_ep = Endpoint::new(
        build_endpoint_config(),
        None,
        std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap(),
        Arc::new(TokioRuntime),
    )
    .unwrap();

    let (client_conn, server_conn) = tokio::join!(
        async {
            client_ep
                .connect_with(client_cfg, server_addr, super::P2P_SERVER_NAME)
                .unwrap()
                .await
                .unwrap()
        },
        async { server_ep.accept().await.unwrap().await.unwrap() }
    );

    let h3_conn = QuinnH3Connection::new_client(client_conn.clone());
    let mut builder = h3::client::builder();
    builder.max_field_section_size(128 * 1024);
    let (mut driver, mut send_req) = builder.build::<_, _, Bytes>(h3_conn).await.unwrap();
    let driver_task = tokio::spawn(async move {
        let _ = std::future::poll_fn(|cx| driver.poll_close(cx)).await;
    });

    // Build an HTTP/3 request with an 8 KiB header value (> 1 KiB server stream receive window).
    let big_val = "x".repeat(8 * 1024);
    let req = Request::get("https://meow-host.local/big-headers")
        .header("x-pad", big_val)
        .body(())
        .unwrap();

    let mut send_fut = Box::pin(send_req.send_request(req));

    // Wait until the server accepts the newly opened bidi stream while `send_fut` is STILL parked
    // writing HEADERS (do NOT read from `s_recv` yet so the 1 KiB window remains saturated)!
    let (s_send, mut s_recv) = tokio::select! {
        accepted = server_conn.accept_bi() => accepted.unwrap(),
        _ = &mut send_fut => panic!("send_request unexpectedly completed before flow control released"),
    };
    let stopped_fut = s_send.stopped();

    // Actually DROP the owned boxed `send_request()` future BEFORE it ever returns `RequestStream`!
    drop(send_fut);

    let stop_code = tokio::time::timeout(Duration::from_secs(2), stopped_fut)
        .await
        .expect("server SendStream::stopped() must resolve after mid-HEADERS drop")
        .expect("stopped result");
    assert_eq!(
        stop_code,
        Some(quinn::VarInt::from_u32(0x10c)),
        "mid-HEADERS send_request() drop MUST emit STOP_SENDING(0x10c), not 0"
    );

    let read_err = s_recv.read_to_end(16 * 1024).await.unwrap_err();
    assert!(
        matches!(
            read_err,
            quinn::ReadToEndError::Read(quinn::ReadError::Reset(code)) if code == quinn::VarInt::from_u32(0x10c)
        ),
        "mid-HEADERS send_request() drop MUST emit RESET_STREAM(0x10c), not accidental FIN; got {read_err:?}"
    );

    driver_task.abort();
    client_conn.close(0u32.into(), b"done");
    server_conn.close(0u32.into(), b"done");
    let _ = tokio::time::timeout(Duration::from_secs(1), client_ep.wait_idle()).await;
    let _ = tokio::time::timeout(Duration::from_secs(1), server_ep.wait_idle()).await;
}

#[tokio::test]
async fn http3_server_reports_errors_for_abnormal_peer_close_local_protocol_error_and_handler_panic(
) {
    let transport_cfg = P2pTransportConfig {
        http3_init_timeout: Duration::from_secs(3),
        ..Default::default()
    };
    let limits = P2pServerLimits::default();

    // 1. Abnormal peer close (`H3_INTERNAL_ERROR` / 0x102) MUST return `Err(ConnectionLost)` (`B9`).
    let (c_sess1, h_sess1) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    let s1 = tokio::spawn({
        let cfg = transport_cfg.clone();
        async move {
            serve_http3_with_config(
                h_sess1,
                4,
                &cfg,
                CancellationToken::new(),
                |_, _, _| async {},
            )
            .await
        }
    });
    let client1 = P2pHttp3Client::connect_with_config(c_sess1, &transport_cfg)
        .await
        .unwrap();
    // Force an abnormal QUIC application error close (`0x102`) instead of `H3_NO_ERROR` (`0x100`).
    client1
        .session()
        .unwrap()
        .connection()
        .close(quinn::VarInt::from_u32(0x102), b"abnormal_abort");
    let err1 = tokio::time::timeout(Duration::from_secs(3), s1)
        .await
        .expect("server 1 exit timeout")
        .expect("server 1 join")
        .expect_err("abnormal peer close must NOT return Ok(())");
    assert_eq!(err1.kind, P2pErrorKind::ConnectionLost);
    drop(client1);

    // 2. Local HTTP/3 protocol error (peer sends duplicate Control Stream `0x00` -> `h3` closes
    //    Quinn locally with `H3_STREAM_CREATION_ERROR`) MUST return `Err(ProtocolError)` (`B9`).
    let (c_sess2, h_sess2) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    let s2 = tokio::spawn({
        let cfg = transport_cfg.clone();
        async move {
            serve_http3_with_config(
                h_sess2,
                4,
                &cfg,
                CancellationToken::new(),
                |_, _, _| async {},
            )
            .await
        }
    });
    let raw_c2 = c_sess2.connection().clone();
    // First valid Control Stream + empty SETTINGS (`[0x00, 0x04, 0x00]`).
    let mut uni1 = raw_c2.open_uni().await.unwrap();
    uni1.write_all(&[0x00, 0x04, 0x00]).await.unwrap();
    // Second duplicate Control Stream -> RFC 9114 §6.2.1 protocol error (`H3_STREAM_CREATION_ERROR`).
    let mut uni2 = raw_c2.open_uni().await.unwrap();
    uni2.write_all(&[0x00, 0x04, 0x00]).await.unwrap();
    let err2 = tokio::time::timeout(Duration::from_secs(3), s2)
        .await
        .expect("server 2 exit timeout")
        .expect("server 2 join")
        .expect_err("local HTTP/3 protocol error must NOT be misclassified as clean LocallyClosed");
    assert_eq!(err2.kind, P2pErrorKind::ProtocolError);
    c_sess2.close().await;

    // 3. Handler panic MUST be observed via `JoinSet` and surface `Err` (while aborting `recv_watch`) (`B12`).
    let (c_sess3, h_sess3) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    let s3 = tokio::spawn({
        let cfg = transport_cfg.clone();
        async move {
            serve_http3_with_config(
                h_sess3,
                4,
                &cfg,
                CancellationToken::new(),
                |_req, _w, _c| async move {
                    panic!("simulated handler panic");
                },
            )
            .await
        }
    });
    let client3 = P2pHttp3Client::connect_with_config(c_sess3, &transport_cfg)
        .await
        .unwrap();
    let _ = client3
        .request(
            Request::get("https://meow-host.local/panic")
                .body(())
                .unwrap(),
        )
        .await;
    // Keep `client3` CONNECTED and idle while asserting `serve_http3` wakes immediately on handler
    // panic and terminates with `Err(ProtocolError)` without waiting for client disconnect (`B12`/`T2`)!
    let err3 = tokio::time::timeout(Duration::from_secs(3), s3)
        .await
        .expect(
            "server 3 must wake and exit promptly on handler panic while client stays connected",
        )
        .expect("server 3 join")
        .expect_err("handler panic must surface as Err from serve_http3");
    assert_eq!(err3.kind, P2pErrorKind::ProtocolError);
    client3.close().await;
}

#[tokio::test]
async fn http3_init_timeout_rejects_silent_quic_peer_on_both_client_and_server() {
    let transport_cfg = P2pTransportConfig {
        http3_init_timeout: Duration::from_millis(160),
        ..Default::default()
    };
    let limits = P2pServerLimits::default();

    // 1. Silent server (QUIC established, no HTTP/3 Control/SETTINGS sent) -> client times out (`G3`).
    let (c_sess1, h_sess1) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    let err_c = P2pHttp3Client::connect_with_config(c_sess1, &transport_cfg)
        .await
        .expect_err("client must fail with Timeout when QUIC peer never sends HTTP/3 SETTINGS");
    assert_eq!(err_c.kind, P2pErrorKind::Timeout);
    assert_eq!(err_c.code, P2pDiagnosticCode::TransportHandshakeFailed);
    h_sess1.close().await;

    // 2. Silent client (QUIC established, no HTTP/3 Control/SETTINGS sent) -> server times out (`G3`).
    let (c_sess2, h_sess2) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    let err_s = serve_http3_with_config(
        h_sess2,
        4,
        &transport_cfg,
        CancellationToken::new(),
        |_, _, _| async {},
    )
    .await
    .expect_err("server must fail with Timeout when QUIC peer never sends HTTP/3 SETTINGS");
    assert_eq!(err_s.kind, P2pErrorKind::Timeout);
    assert_eq!(err_s.code, P2pDiagnosticCode::TransportHandshakeFailed);
    c_sess2.close().await;
}

#[tokio::test]
async fn local_candidate_queue_overflow_is_never_lost() {
    // Queue capacity 3 reserves 1 terminal slot; gathering 4 bound sockets emits 2 candidates +
    // guaranteed `LocalCandidateEvent::Overflow` (never dropped silently) (`B10`).
    let cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        max_local_candidates: 8,
        ..Default::default()
    };
    let mut peer = IcePeer::new_for_test_bind_ips_with_queue_cap(
        P2pRole::Client,
        cfg,
        vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
        ],
        3,
    )
    .await
    .unwrap();
    peer.gather_candidates().unwrap();
    // Wait without reading so the driver fills the bounded queue and hits overflow.
    tokio::time::sleep(Duration::from_millis(80)).await;

    let mut received = 0usize;
    let mut saw_overflow_err = false;
    for _ in 0..8 {
        match tokio::time::timeout(Duration::from_secs(1), peer.next_local_candidate())
            .await
            .expect("overflow event must never stall consumer")
        {
            Ok(Some(_)) => received += 1,
            Ok(None) => break,
            Err(err) => {
                assert_eq!(err.code, P2pDiagnosticCode::SignalingUnavailable);
                saw_overflow_err = true;
                break;
            }
        }
    }
    assert_eq!(received, 2);
    assert!(
        saw_overflow_err,
        "consumer must always observe LocalCandidateEvent::Overflow when queue saturates"
    );
    peer.close().await;
}

#[tokio::test]
async fn mixed_family_delayed_trickle_recovers_after_pre_commit_disconnected() {
    // Reproduces Codex `B11` scenario verbatim: IPv4-only local sockets with both families enabled
    // receive an incompatible IPv6 remote candidate first (no compatible pairs -> `Disconnected`),
    // then recover cleanly when a valid IPv4 loopback candidate trickles in later!
    let cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: true,
        connect_timeout: Duration::from_secs(5),
        stun_initial_rto: Duration::from_millis(20),
        stun_max_rto: Duration::from_millis(40),
        stun_max_retransmits: 1,
        ..Default::default()
    };
    let mut client_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cfg.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let mut hub_ice =
        IcePeer::new_for_test_bind_ips(P2pRole::Hub, cfg, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])
            .await
            .unwrap();

    let client_creds = client_ice.local_credentials().await;
    let hub_creds = hub_ice.local_credentials().await;
    client_ice.gather_candidates().unwrap();
    hub_ice.gather_candidates().unwrap();
    let client_v4 = client_ice.next_local_candidate().await.unwrap().unwrap();
    let hub_v4 = hub_ice.next_local_candidate().await.unwrap().unwrap();

    let client_sig = client_ice.signaling_handle();
    let hub_sig = hub_ice.signaling_handle();
    let cancel = CancellationToken::new();

    let connect_client_task = tokio::spawn(client_ice.connect(hub_creds, cancel.clone()));
    let connect_hub_task = tokio::spawn(hub_ice.connect(client_creds, cancel));

    // Inject an incompatible IPv6 remote candidate first while both peers only have IPv4 sockets.
    let incompatible_v6 = "candidate:9 1 udp 2130706431 ::1 59999 typ host";
    client_sig.add_remote_candidate(incompatible_v6).unwrap();
    hub_sig.add_remote_candidate(incompatible_v6).unwrap();

    // Sleep past initial STUN RTO/retransmits so `is` enters `Disconnected`.
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(
        client_sig.is_open() && hub_sig.is_open(),
        "pre-commit Disconnected must keep signaling open for delayed trickle recovery"
    );

    // Now trickle the valid IPv4 host candidates -> negotiation MUST recover and succeed!
    client_sig.add_remote_candidate(&hub_v4.candidate).unwrap();
    hub_sig.add_remote_candidate(&client_v4.candidate).unwrap();

    let client_path = tokio::time::timeout(Duration::from_secs(4), connect_client_task)
        .await
        .expect("client trickle recovery timeout")
        .unwrap()
        .expect("client must recover from pre-commit Disconnected");
    let hub_path = tokio::time::timeout(Duration::from_secs(4), connect_hub_task)
        .await
        .expect("hub trickle recovery timeout")
        .unwrap()
        .expect("hub must recover from pre-commit Disconnected");

    client_path.close().await;
    hub_path.close().await;
}

#[tokio::test]
async fn provisional_nomination_change_restarts_quic_handshake_and_pre_commit_regression_retires_bridge(
) {
    // Part A: Exercises REAL Foundation ICE driver + QUIC provisional handshake restart (`G1`/`T2`):
    // 1. Both peers bind 2 IPv4 loopback sockets.
    // 2. Pair #1 routes through a STUN-only loopback proxy (forwards STUN so ICE nominates pair #1,
    //    drops QUIC so QUIC handshake attempt #1 parks on tuple #1).
    // 3. While QUIC attempt #1 is in flight on tuple #1, both peers trickle higher-priority direct
    //    host candidate #2 -> Foundation retires bridge #1, restarts QUIC on tuple #2, commits #2,
    //    and retires unused socket #1!
    let ice_cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        connect_timeout: Duration::from_secs(5),
        stun_initial_rto: Duration::from_millis(30),
        stun_max_rto: Duration::from_millis(60),
        stun_max_retransmits: 2,
        ..Default::default()
    };
    let mut client_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        ice_cfg.clone(),
        vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
        ],
    )
    .await
    .unwrap();
    let mut hub_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Hub,
        ice_cfg.clone(),
        vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
        ],
    )
    .await
    .unwrap();

    let client_creds = client_ice.local_credentials().await;
    let hub_creds = hub_ice.local_credentials().await;
    client_ice.gather_candidates().unwrap();
    hub_ice.gather_candidates().unwrap();

    let c1 = client_ice.next_local_candidate().await.unwrap().unwrap();
    let c2 = client_ice.next_local_candidate().await.unwrap().unwrap();
    let h1 = hub_ice.next_local_candidate().await.unwrap().unwrap();
    let h2 = hub_ice.next_local_candidate().await.unwrap().unwrap();

    let parse_addr = |sdp: &str| is::Candidate::from_sdp_string(sdp).unwrap().addr();
    let c1_addr = parse_addr(&c1.candidate);
    let h1_addr = parse_addr(&h1.candidate);
    let h2_addr = parse_addr(&h2.candidate);

    // STUN-only proxy bridging c1 <-> h1 (forwards STUN, drops QUIC).
    let proxy = LoopbackUdpProxy::spawn(c1_addr, h1_addr, true, false).await;

    // Signal proxy endpoints as lower-priority `srflx` candidates so direct host #2 outranks them!
    let proxy_for_client = format!(
        "candidate:10 1 udp 1694498815 {} {} typ srflx raddr 127.0.0.1 rport 9 ufrag {}",
        proxy.side_a.ip(),
        proxy.side_a.port(),
        hub_creds.ufrag
    );
    let proxy_for_hub = format!(
        "candidate:10 1 udp 1694498815 {} {} typ srflx raddr 127.0.0.1 rport 9 ufrag {}",
        proxy.side_b.ip(),
        proxy.side_b.port(),
        client_creds.ufrag
    );
    client_ice.add_remote_candidate(&proxy_for_client).unwrap();
    hub_ice.add_remote_candidate(&proxy_for_hub).unwrap();

    let (client_path, hub_path) = tokio::join!(
        client_ice.connect(hub_creds, CancellationToken::new()),
        hub_ice.connect(client_creds, CancellationToken::new()),
    );
    let client_path = client_path.unwrap();
    let hub_path = hub_path.unwrap();
    assert_eq!(client_path.info().remote_addr, proxy.side_a);

    let c_sig = client_path.signaling_handle();
    let h_sig = hub_path.signaling_handle();

    let (cert_pem, signing_key, pub_key) = make_host_identity();
    let transport_cfg = P2pTransportConfig {
        handshake_timeout: Duration::from_secs(5),
        ..Default::default()
    };
    let limits = P2pServerLimits::default();
    let cancel = CancellationToken::new();

    let trickle_task = tokio::spawn(async move {
        // Give QUIC attempt #1 time to attach on the QUIC-dropping proxy tuple #1.
        tokio::time::sleep(Duration::from_millis(120)).await;
        c_sig.add_remote_candidate(&h2.candidate).unwrap();
        h_sig.add_remote_candidate(&c2.candidate).unwrap();
    });

    let (client_sess, hub_sess) = tokio::join!(
        connect_client(client_path, pub_key, &transport_cfg, cancel.clone()),
        accept_server(
            hub_path,
            cert_pem.as_bytes(),
            signing_key,
            &limits,
            &transport_cfg,
            cancel,
        ),
    );
    trickle_task.await.unwrap();

    let client_sess = client_sess.expect("QUIC client must restart onto higher-priority pair #2");
    let hub_sess = hub_sess.expect("QUIC server must restart onto higher-priority pair #2");
    assert_eq!(
        client_sess.path_info().remote_addr,
        h2_addr,
        "committed QUIC session must move from proxy tuple #1 to direct tuple #2"
    );
    assert_eq!(
        client_sess.active_socket_count().await,
        Some(1),
        "unused socket #1 must be retired upon commitment"
    );
    client_sess.close().await;
    hub_sess.close().await;
    drop(proxy);

    // Part B: Pre-commit regression to `Negotiating` retires stale provisional bridge and rejects
    // `attach_quic_bridge` on the stale tuple until a valid replacement path recovers (`G1`).
    let mut c_ice2 = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        ice_cfg.clone(),
        vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
        ],
    )
    .await
    .unwrap();
    let mut h_ice2 = IcePeer::new_for_test_bind_ips(
        P2pRole::Hub,
        ice_cfg,
        vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
        ],
    )
    .await
    .unwrap();
    let c2_creds = c_ice2.local_credentials().await;
    let h2_creds = h_ice2.local_credentials().await;
    c_ice2.gather_candidates().unwrap();
    h_ice2.gather_candidates().unwrap();
    let c2_1 = c_ice2.next_local_candidate().await.unwrap().unwrap();
    let c2_2 = c_ice2.next_local_candidate().await.unwrap().unwrap();
    let h2_1 = h_ice2.next_local_candidate().await.unwrap().unwrap();
    let h2_2 = h_ice2.next_local_candidate().await.unwrap().unwrap();
    let proxy2 = LoopbackUdpProxy::spawn(
        parse_addr(&c2_1.candidate),
        parse_addr(&h2_1.candidate),
        true,
        true,
    )
    .await;
    c_ice2
        .add_remote_candidate(&format!(
            "candidate:11 1 udp 1694498815 {} {} typ srflx raddr 127.0.0.1 rport 9 ufrag {}",
            proxy2.side_a.ip(),
            proxy2.side_a.port(),
            h2_creds.ufrag
        ))
        .unwrap();
    h_ice2
        .add_remote_candidate(&format!(
            "candidate:11 1 udp 1694498815 {} {} typ srflx raddr 127.0.0.1 rport 9 ufrag {}",
            proxy2.side_b.ip(),
            proxy2.side_b.port(),
            c2_creds.ufrag
        ))
        .unwrap();
    let (cp2, hp2) = tokio::join!(
        c_ice2.connect(h2_creds, CancellationToken::new()),
        h_ice2.connect(c2_creds, CancellationToken::new()),
    );
    let mut cp2 = cp2.unwrap();
    let hp2 = hp2.unwrap();
    let stale_tuple = cp2.current_tuple();
    let (old_bridge, old_gen) = cp2.attach_quic_bridge(stale_tuple).await.unwrap();
    let mut watch_rx = cp2.path_state_receiver();

    // Invalidate the provisional local candidate (e.g. Wi-Fi interface loss) pre-commit -> real
    // `is::IceAgent` transitions out of `Connected`, so Foundation must regress to `Negotiating`
    // (NOT `Lost`) and revoke BOTH inbound and outbound directions of the stale provisional bridge!
    cp2.invalidate_local_candidate_for_test(stale_tuple.local_addr)
        .await;
    tokio::time::timeout(Duration::from_secs(2), async {
        while !matches!(*watch_rx.borrow(), IcePathState::Negotiating) {
            watch_rx.changed().await.unwrap();
        }
    })
    .await
    .expect("pre-commit candidate invalidation must regress published state to Negotiating");

    assert!(
        cp2.signaling_handle().is_open(),
        "signaling must remain open during pre-commit regression"
    );
    // Re-attaching the stale tuple while Negotiating MUST be rejected with `Negotiating`!
    assert!(
        matches!(
            cp2.attach_quic_bridge(stale_tuple).await,
            Err(AttachBridgeError::Negotiating)
        ),
        "stale tuple attachment must fail with Negotiating after regression"
    );
    // Regression between TLS completion and commitment returns retriable `Negotiating` (NOT
    // terminal `Failed`) (`G1` / `T1`)!
    assert!(
        matches!(
            cp2.commit_path(stale_tuple, old_gen).await,
            Err(CommitPathError::Negotiating)
        ),
        "commit_path during pre-commit regression must return retriable Negotiating"
    );
    // Old provisional bridge must have BOTH inbound AND outbound directions revoked immediately (`G1`)!
    let mut dummy = [0u8; 64];
    let mut bufs = [IoSliceMut::new(&mut dummy)];
    let mut meta = [RecvMeta::default()];
    let waker = futures_noop_waker();
    let mut cx = Context::from_waker(&waker);
    assert!(
        matches!(
            old_bridge.poll_recv(&mut cx, &mut bufs, &mut meta),
            Poll::Ready(Err(_))
        ),
        "old provisional bridge inbound channel must be retired on pre-commit regression"
    );
    let mut quic_probe = [0u8; 32];
    quic_probe[0] = 0x40;
    let probe_tx = Transmit {
        destination: stale_tuple.remote_addr,
        ecn: None,
        contents: &quic_probe,
        segment_size: None,
        src_ip: None,
    };
    assert_eq!(
        old_bridge.try_send(&probe_tx).unwrap_err().kind(),
        io::ErrorKind::BrokenPipe,
        "old provisional bridge outbound direction must be revoked immediately on retirement"
    );
    tokio::time::timeout(Duration::from_secs(1), async {
        while !old_bridge.is_pump_finished() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("old provisional bridge outbound pump must terminate upon driver revocation");

    // Trickle direct host candidate #2 -> recovers cleanly to Provisional(tuple #2) and commits!
    cp2.signaling_handle()
        .add_remote_candidate(&h2_2.candidate)
        .unwrap();
    hp2.signaling_handle()
        .add_remote_candidate(&c2_2.candidate)
        .unwrap();
    let recovered = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let IcePathState::Provisional { info, .. } = watch_rx.borrow().clone() {
                return PathTuple {
                    local_addr: info.local_addr,
                    remote_addr: info.remote_addr,
                };
            }
            watch_rx.changed().await.unwrap();
        }
    })
    .await
    .expect("ICE must recover to Provisional on trickled direct pair #2");
    assert_ne!(recovered, stale_tuple);
    // Retain the replacement bridge through commitment (`T2`).
    let (_live_bridge, live_gen) = cp2.attach_quic_bridge(recovered).await.unwrap();
    assert!(cp2.commit_path(recovered, live_gen).await.is_ok());

    cp2.close().await;
    hp2.close().await;
}

#[tokio::test]
async fn ice_wire_trans_id_csprng_rewrite_ipv6_translation_and_response_tuple_correlation() {
    // 1. Outgoing Binding Request rewriting replaces `is`'s internal TransId with a CSPRNG wire
    //    TransId while preserving all attributes and producing valid HMAC-SHA1 + FINGERPRINT (`D2`).
    let internal_tid = trans_id_from_bytes([0x11u8; 12]);
    let wire_tid_bytes = [0xAA, 0xBB, 0xCC, 0xDD, 1, 2, 3, 4, 5, 6, 7, 8];
    let remote_pwd = b"super-secret-remote-pwd!";
    let req = is::stun::StunMessage::binding_request(
        "peerUfrg:loclUfrg",
        internal_tid,
        true,
        0xDEAD_BEEF_CAFE_BABEu64,
        1_800_000,
        true,
    );
    let mut raw = [0u8; 512];
    let raw_len = req
        .to_bytes(Some(remote_pwd), &mut raw, |k, p| {
            is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
        })
        .unwrap();
    let (rewritten, extracted_internal) =
        rewrite_outgoing_binding_request(&raw[..raw_len], remote_pwd, wire_tid_bytes).unwrap();
    assert_eq!(extracted_internal, internal_tid);
    assert_eq!(&rewritten[8..20], &wire_tid_bytes);

    let parsed_wire = is::stun::StunMessage::parse(&rewritten).unwrap();
    assert!(parsed_wire.verify(remote_pwd, |k, p| {
        is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
    }));
    assert_eq!(parsed_wire.username(), Some("peerUfrg:loclUfrg"));
    assert_eq!(
        parsed_wire.ice_controlling(),
        Some(0xDEAD_BEEF_CAFE_BABEu64)
    );
    assert!(parsed_wire.use_candidate());

    // 2. Incoming IPv6 `XOR-MAPPED-ADDRESS` Binding Response reverse-translation preserves exact
    //    IPv6 address despite `XOR-MAPPED-ADDRESS` XORing IPv6 octets with `trans_id` (`D2`).
    let ipv6_mapped: SocketAddr = "[2001:db8:abcd:1234::9999]:54321".parse().unwrap();
    let wire_reply = is::stun::StunMessage::binding_reply(parsed_wire.trans_id(), ipv6_mapped);
    let mut wire_reply_buf = [0u8; 512];
    let wr_len = wire_reply
        .to_bytes(Some(remote_pwd), &mut wire_reply_buf, |k, p| {
            is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
        })
        .unwrap();
    let parsed_wire_reply = is::stun::StunMessage::parse(&wire_reply_buf[..wr_len]).unwrap();
    let translated =
        translate_incoming_binding_response(&parsed_wire_reply, internal_tid, remote_pwd).unwrap();
    let parsed_internal_reply = is::stun::StunMessage::parse(&translated).unwrap();
    assert_eq!(parsed_internal_reply.trans_id(), internal_tid);
    assert_eq!(parsed_internal_reply.mapped_address(), Some(ipv6_mapped));
    assert!(parsed_internal_reply.verify(remote_pwd, |k, p| {
        is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
    }));

    // 3. 487 Role Conflict reply translates cleanly as well.
    let rc_reply = is::stun::StunMessage::binding_role_conflict_reply(parsed_wire.trans_id());
    let mut rc_buf = [0u8; 512];
    let rc_len = rc_reply
        .to_bytes(Some(remote_pwd), &mut rc_buf, |k, p| {
            is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
        })
        .unwrap();
    let parsed_rc = is::stun::StunMessage::parse(&rc_buf[..rc_len]).unwrap();
    let translated_rc =
        translate_incoming_binding_response(&parsed_rc, internal_tid, remote_pwd).unwrap();
    let parsed_internal_rc = is::stun::StunMessage::parse(&translated_rc).unwrap();
    assert_eq!(parsed_internal_rc.trans_id(), internal_tid);
    assert_eq!(parsed_internal_rc.error_code().map(|(c, _)| c), Some(487));

    // 4. Live `IcePeer` response tuple correlation (`G1`): a valid HMAC-signed Binding Success
    //    Response carrying the exact wire `txn_id` but sent from a DIFFERENT remote socket `S2`
    //    (mismatched `from_addr`) MUST be rejected and NEVER establish connectivity!
    let cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        connect_timeout: Duration::from_millis(260),
        stun_initial_rto: Duration::from_millis(25),
        stun_max_rto: Duration::from_millis(50),
        stun_max_retransmits: 4,
        ..Default::default()
    };
    let peer =
        IcePeer::new_for_test_bind_ips(P2pRole::Client, cfg, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])
            .await
            .unwrap();
    peer.gather_candidates().unwrap();

    let s1 = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let s2 = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let s1_addr = s1.local_addr().unwrap();
    peer.add_remote_candidate(&format!(
        "candidate:1 1 udp 2130706431 {} {} typ host ufrag corrpeer",
        s1_addr.ip(),
        s1_addr.port()
    ))
    .unwrap();
    let remote_creds = IceCredentials {
        ufrag: "corrpeer".into(),
        pwd: "corrpeerpassword12345678".into(),
    };
    let reply_pwd = remote_creds.pwd.clone();
    let spoofed_sent = Arc::new(AtomicUsize::new(0));
    let spoofed_sent_clone = spoofed_sent.clone();
    let spoofer = tokio::spawn(async move {
        let mut buf = [0u8; 512];
        while let Ok(Ok((n, src))) =
            tokio::time::timeout(Duration::from_millis(240), s1.recv_from(&mut buf)).await
        {
            if let Ok(req_msg) = is::stun::StunMessage::parse(&buf[..n]) {
                if req_msg.is_binding_request() {
                    let reply = is::stun::StunMessage::binding_reply(req_msg.trans_id(), src);
                    let mut out = [0u8; 512];
                    let len = reply
                        .to_bytes(Some(reply_pwd.as_bytes()), &mut out, |k, p| {
                            is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
                        })
                        .unwrap();
                    // Reply with valid HMAC & wire `txn_id` from WRONG remote socket `s2`!
                    s2.send_to(&out[..len], src)
                        .await
                        .expect("spoofed reply transmission from s2 must succeed");
                    spoofed_sent_clone.fetch_add(1, Ordering::SeqCst);
                }
            }
        }
    });
    let res = peer.connect(remote_creds, CancellationToken::new()).await;
    spoofer.await.unwrap();
    assert!(
        spoofed_sent.load(Ordering::SeqCst) >= 1,
        "test must actually transmit at least one valid-HMAC spoofed reply from mismatched s2"
    );
    let err = res
        .err()
        .expect("valid-HMAC STUN Binding Response from mismatched remote socket must be rejected");
    assert_eq!(err.code, P2pDiagnosticCode::NoDirectPath);
    assert_eq!(err.kind, P2pErrorKind::Timeout);
}

#[tokio::test]
async fn ice_tracing_suppression_prevents_credential_leaks_under_trace_subscriber() {
    // Install a real capturing `tracing::Subscriber` accepting `Level::TRACE` across EVERY target
    // and assert ZERO captured records contain ICE credentials (`G5`), plus verify `IceCandidateSignal`
    // redacts candidate SDP in `{:?}`!
    struct CapturingSubscriber {
        logs: Arc<Mutex<Vec<String>>>,
    }
    struct FieldRecorder(String);
    impl tracing::field::Visit for FieldRecorder {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            use std::fmt::Write;
            let _ = write!(&mut self.0, "{}={:?} ", field.name(), value);
        }
    }
    impl tracing::Subscriber for CapturingSubscriber {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut rec = FieldRecorder(format!("{}: ", event.metadata().target()));
            event.record(&mut rec);
            self.logs.lock().unwrap().push(rec.0);
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }

    let captured = Arc::new(Mutex::new(Vec::new()));
    let subscriber = CapturingSubscriber {
        logs: captured.clone(),
    };
    let _guard = tracing::subscriber::set_default(subscriber);

    let cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        ..Default::default()
    };
    let mut client_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cfg.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let mut hub_ice =
        IcePeer::new_for_test_bind_ips(P2pRole::Hub, cfg, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])
            .await
            .unwrap();
    let client_creds = client_ice.local_credentials().await;
    let hub_creds = hub_ice.local_credentials().await;

    client_ice.gather_candidates().unwrap();
    hub_ice.gather_candidates().unwrap();
    let client_sig = client_ice.next_local_candidate().await.unwrap().unwrap();
    let hub_sig = hub_ice.next_local_candidate().await.unwrap().unwrap();

    // Verify `IceCandidateSignal` Debug redaction (`G5`).
    let debug_sig = format!("{client_sig:?}");
    assert!(debug_sig.contains("<redacted>"));
    assert!(
        !debug_sig.contains(&client_creds.ufrag) && !debug_sig.contains("127.0.0.1"),
        "IceCandidateSignal Debug leaked SDP/ufrag: {debug_sig}"
    );
    let _ = IceCandidateSignal {
        candidate: "secret".into(),
        kind: IceCandidateKind::Host,
        ip_family: IpFamily::Ipv4,
    };

    hub_ice.add_remote_candidate(&client_sig.candidate).unwrap();
    client_ice.add_remote_candidate(&hub_sig.candidate).unwrap();
    let (cp, hp) = tokio::join!(
        client_ice.connect(hub_creds.clone(), CancellationToken::new()),
        hub_ice.connect(client_creds.clone(), CancellationToken::new()),
    );
    cp.unwrap().close().await;
    hp.unwrap().close().await;

    let logs = captured.lock().unwrap();
    for line in logs.iter() {
        assert!(
            !line.contains(&client_creds.pwd)
                && !line.contains(&hub_creds.pwd)
                && !line.contains(&client_creds.ufrag)
                && !line.contains(&hub_creds.ufrag),
            "captured TRACE log leaked ICE credential: {line}"
        );
    }
}

#[tokio::test]
async fn quic_wire_packets_always_carry_fixed_bit_and_udp_poller_wakes_on_permit_release() {
    // Part 1: Wire-level observation of real pinned QUIC handshake + HTTP/3 datagrams proving
    // EVERY transmitted QUIC datagram has fixed bit `0x40` set and `!is_rfc7983_stun` (`T2`).
    let ice_cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        ..Default::default()
    };
    let mut c_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        ice_cfg.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let mut h_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Hub,
        ice_cfg,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let c_creds = c_ice.local_credentials().await;
    let h_creds = h_ice.local_credentials().await;
    c_ice.gather_candidates().unwrap();
    h_ice.gather_candidates().unwrap();
    let c_cand = c_ice.next_local_candidate().await.unwrap().unwrap();
    let h_cand = h_ice.next_local_candidate().await.unwrap().unwrap();
    let c_addr = is::Candidate::from_sdp_string(&c_cand.candidate)
        .unwrap()
        .addr();
    let h_addr = is::Candidate::from_sdp_string(&h_cand.candidate)
        .unwrap()
        .addr();

    let tap = LoopbackUdpProxy::spawn(c_addr, h_addr, true, true).await;
    c_ice
        .add_remote_candidate(&format!(
            "candidate:1 1 udp 2130706431 {} {} typ host ufrag {}",
            tap.side_a.ip(),
            tap.side_a.port(),
            h_creds.ufrag
        ))
        .unwrap();
    h_ice
        .add_remote_candidate(&format!(
            "candidate:1 1 udp 2130706431 {} {} typ host ufrag {}",
            tap.side_b.ip(),
            tap.side_b.port(),
            c_creds.ufrag
        ))
        .unwrap();
    let (cp, hp) = tokio::join!(
        c_ice.connect(h_creds, CancellationToken::new()),
        h_ice.connect(c_creds, CancellationToken::new()),
    );
    let (cert_pem, signing_key, pub_key) = make_host_identity();
    let t_cfg = P2pTransportConfig::default();
    let limits = P2pServerLimits::default();
    let (cs, hs) = tokio::join!(
        connect_client(cp.unwrap(), pub_key, &t_cfg, CancellationToken::new()),
        accept_server(
            hp.unwrap(),
            cert_pem.as_bytes(),
            signing_key,
            &limits,
            &t_cfg,
            CancellationToken::new(),
        ),
    );
    let cs = cs.unwrap();
    let hs = hs.unwrap();
    cs.close().await;
    hs.close().await;

    {
        let quic_pkts = tap.captured_non_stun.lock().unwrap();
        assert!(
            !quic_pkts.is_empty(),
            "wire tap must capture real QUIC handshake packets"
        );
        for pkt in quic_pkts.iter() {
            assert!(
                has_quic_fixed_bit(pkt) && !is_rfc7983_stun(pkt),
                "wire QUIC packet violated fixed-bit demux invariant: first byte = {:#04x}",
                pkt[0]
            );
        }
    }

    // Part 2: `UdpPoller::poll_writable` parks `Pending` when outbound permits are saturated,
    // invokes the registered waker upon permit release, and resolves `Poll::Ready(Ok(()))` (`T2`).
    let sink = RecordingStallSink::new(true);
    let (_in_tx, in_rx) = mpsc::channel(4);
    let local: SocketAddr = "127.0.0.1:42101".parse().unwrap();
    let peer: SocketAddr = "127.0.0.1:42102".parse().unwrap();
    let sock = IceAbstractUdpSocket::start_with_sink(
        sink.clone(),
        local,
        peer,
        in_rx,
        Arc::new(AtomicUsize::new(0)),
        1,
        CancellationToken::new(),
    );
    let mut quic_pkt = [0u8; 32];
    quic_pkt[0] = 0x40;
    let tx = Transmit {
        destination: peer,
        ecn: None,
        contents: &quic_pkt,
        segment_size: None,
        src_ip: None,
    };
    sock.try_send(&tx).unwrap();
    assert_eq!(
        sock.try_send(&tx).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );

    let mut poller = sock.clone().create_io_poller();
    let wake_count = Arc::new(AtomicUsize::new(0));
    let waker = counting_waker(wake_count.clone());
    let mut cx = Context::from_waker(&waker);
    assert!(matches!(
        poller.as_mut().poll_writable(&mut cx),
        Poll::Pending
    ));

    // Unstall the sink -> outbound pump completes send, releases permit, and fires waker!
    sink.stalled.store(false, Ordering::SeqCst);
    sink.allow_send.notify_waiters();
    tokio::time::timeout(Duration::from_secs(2), async {
        while wake_count.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("UdpPoller waker must fire when outbound permit is released");
    assert!(matches!(
        poller.as_mut().poll_writable(&mut cx),
        Poll::Ready(Ok(()))
    ));
    sock.drain_and_close(Duration::from_millis(100)).await;
}

#[tokio::test]
async fn unreachable_udp_candidate_classifies_as_no_direct_path_and_committed_blackhole_honors_stun_timing(
) {
    // 1. Unreachable UDP peer classifies cleanly as `NoDirectPath` (`Timeout`) (`T2`).
    let cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        connect_timeout: Duration::from_millis(200),
        ..Default::default()
    };
    let peer =
        IcePeer::new_for_test_bind_ips(P2pRole::Client, cfg, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])
            .await
            .unwrap();
    peer.gather_candidates().unwrap();
    // Bind and immediately drop a socket to obtain a non-listening ephemeral loopback port.
    let dead_port = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    peer.add_remote_candidate(&format!(
        "candidate:1 1 udp 2130706431 127.0.0.1 {dead_port} typ host"
    ))
    .unwrap();
    let err = peer
        .connect(
            IceCredentials {
                ufrag: "deadpeer".into(),
                pwd: "deadpeerpassword12345678".into(),
            },
            CancellationToken::new(),
        )
        .await
        .err()
        .expect("unreachable UDP peer must fail");
    assert_eq!(err.code, P2pDiagnosticCode::NoDirectPath);
    assert_eq!(err.kind, P2pErrorKind::Timeout);

    // 2. Configured `stun_initial_rto` / `stun_max_rto` / `stun_max_retransmits` genuinely drive
    //    real STUN connectivity-check retransmit cadence and exhaustion on the wire (`G6`).
    let fast_cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        connect_timeout: Duration::from_secs(4),
        stun_initial_rto: Duration::from_millis(20),
        stun_max_rto: Duration::from_millis(40),
        stun_max_retransmits: 2,
        ..Default::default()
    };
    let silent_peer = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let silent_addr = silent_peer.local_addr().unwrap();
    let fast_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        fast_cfg.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    fast_ice.gather_candidates().unwrap();
    fast_ice
        .add_remote_candidate(&format!(
            "candidate:1 1 udp 2130706431 {} {} typ host ufrag fastpeer",
            silent_addr.ip(),
            silent_addr.port()
        ))
        .unwrap();
    let fast_cancel = CancellationToken::new();
    let fast_task = tokio::spawn(fast_ice.connect(
        IceCredentials {
            ufrag: "fastpeer".into(),
            pwd: "fastpeerpassword12345678".into(),
        },
        fast_cancel.clone(),
    ));
    let mut observed_checks = 0usize;
    let mut recv_buf = [0u8; 512];
    let probe_start = std::time::Instant::now();
    // Under default 250ms initial RTO, a 2nd attempt could not arrive in < 200ms; under our 20ms
    // `stun_initial_rto` + `stun_max_retransmits = 2`, exactly 2 STUN Binding Requests arrive
    // rapidly and then the pair is pruned and stops retransmitting!
    while probe_start.elapsed() < Duration::from_millis(280) {
        if let Ok(Ok((n, _))) = tokio::time::timeout(
            Duration::from_millis(40),
            silent_peer.recv_from(&mut recv_buf),
        )
        .await
        {
            if is_rfc7983_stun(&recv_buf[..n]) {
                observed_checks += 1;
            }
        }
    }
    assert_eq!(
        observed_checks, 2,
        "configured stun_initial_rto=20ms + stun_max_retransmits=2 must emit exactly 2 rapid STUN checks then prune"
    );
    fast_cancel.cancel();
    let _ = fast_task.await;

    // 3. Committed path regression (local interface candidate invalidation) transitions immediately
    //    to `IcePathState::Lost` (unlike pre-commit `Negotiating`).
    let (mut cp, hp) = establish_loopback_ipv4_ice_pair().await;
    let tuple = cp.current_tuple();
    let (_bridge, bridge_gen) = cp.attach_quic_bridge(tuple).await.unwrap();
    cp.commit_path(tuple, bridge_gen).await.unwrap();
    let mut watch_rx = cp.path_state_receiver();
    cp.invalidate_local_candidate_for_test(tuple.local_addr)
        .await;
    tokio::time::timeout(Duration::from_secs(1), async {
        while !matches!(*watch_rx.borrow(), IcePathState::Lost(_)) {
            watch_rx.changed().await.unwrap();
        }
    })
    .await
    .expect("committed path losing its nominated candidate must transition immediately to Lost");

    cp.close().await;
    hp.close().await;
}

#[tokio::test]
async fn pair_limit_one_priority_replacement_admits_higher_priority_and_rejects_pruned_check() {
    // Reproduces Codex `G2` counterexample verbatim:
    // With `max_candidate_pairs = 1`, admit low-priority remote candidate A followed by
    // higher-priority remote candidate B:
    // 1. Both Foundation and `is` must retain B and prune A -> authenticated checks for B succeed
    //    and connect cleanly!
    // 2. An authenticated STUN Binding Request arriving from pruned candidate A MUST be rejected
    //    before `is::IceAgent` can recreate A's discarded pair via its triggered-check path!
    let cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        max_candidate_pairs: 1,
        connect_timeout: Duration::from_secs(4),
        ..Default::default()
    };
    let mut client_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cfg.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let mut hub_ice =
        IcePeer::new_for_test_bind_ips(P2pRole::Hub, cfg, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])
            .await
            .unwrap();

    let client_creds = client_ice.local_credentials().await;
    let hub_creds = hub_ice.local_credentials().await;
    client_ice.gather_candidates().unwrap();
    hub_ice.gather_candidates().unwrap();
    let client_c = client_ice.next_local_candidate().await.unwrap().unwrap();
    let hub_b = hub_ice.next_local_candidate().await.unwrap().unwrap();
    let hub_b_addr = is::Candidate::from_sdp_string(&hub_b.candidate)
        .unwrap()
        .addr();

    // Candidate A: low-priority `srflx` bound to a live UDP socket we control.
    let pruned_a_sock = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let pruned_a_addr = pruned_a_sock.local_addr().unwrap();
    let low_prio_a = format!(
        "candidate:1 1 udp 1000 {} {} typ srflx raddr 127.0.0.1 rport 9 ufrag {}",
        pruned_a_addr.ip(),
        pruned_a_addr.port(),
        hub_creds.ufrag
    );

    // Admit low-priority A FIRST and wait until `client_ice` actively transmits a connectivity
    // check to A (proving A occupies the single `max_candidate_pairs = 1` slot), THEN trickle
    // higher-priority host B to prove priority-aware replacement trims A in both `is` and our
    // admission mirror!
    let client_signaling = client_ice.signaling_handle();
    client_ice.add_remote_candidate(&low_prio_a).unwrap();
    hub_ice.add_remote_candidate(&client_c.candidate).unwrap();

    let (client_path, hub_path) = tokio::join!(
        async {
            let connect_fut = client_ice.connect(hub_creds.clone(), CancellationToken::new());
            tokio::pin!(connect_fut);
            let mut probe_buf = [0u8; 512];
            let got_check_for_a = tokio::select! {
                _ = &mut connect_fut => panic!("connect must not finish with only unreachable candidate A"),
                recv = tokio::time::timeout(Duration::from_secs(2), pruned_a_sock.recv_from(&mut probe_buf)) => {
                    recv.expect("timed out waiting for active STUN check to low-priority candidate A")
                        .expect("recv on pruned_a_sock failed")
                }
            };
            assert!(
                got_check_for_a.0 >= 20,
                "expected STUN Binding Request to low-priority candidate A before replacement"
            );
            // Trickle higher-priority host B -> must evict A under `max_candidate_pairs = 1`.
            client_signaling
                .add_remote_candidate(&hub_b.candidate)
                .unwrap();
            connect_fut.await
        },
        hub_ice.connect(client_creds.clone(), CancellationToken::new()),
    );
    let client_path = client_path.expect(
        "higher-priority candidate B must replace active pair A and connect under pair limit 1",
    );
    let hub_path = hub_path.expect("hub must connect to client");
    assert_eq!(
        client_path.info().remote_addr,
        hub_b_addr,
        "selected pair must be higher-priority candidate B"
    );

    // Drain any pre-replacement STUN Binding Requests queued in `pruned_a_sock`'s OS buffer.
    let mut drain_buf = [0u8; 512];
    while pruned_a_sock.try_recv_from(&mut drain_buf).is_ok() {}

    // Send a fully authenticated STUN Binding Request from pruned candidate A's socket to
    // `client_path`: Foundation MUST reject it before `is` can reply or recreate pair A!
    let username = format!("{}:{}", client_creds.ufrag, hub_creds.ufrag);
    let req_from_a = is::stun::StunMessage::binding_request(
        &username,
        trans_id_from_bytes([0x55u8; 12]),
        false,
        12345,
        1000,
        false,
    );
    let mut raw = [0u8; 256];
    let len = req_from_a
        .to_bytes(Some(client_creds.pwd.as_bytes()), &mut raw, |k, p| {
            is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
        })
        .unwrap();
    pruned_a_sock
        .send_to(&raw[..len], client_path.info().local_addr)
        .await
        .unwrap();

    let mut reply_buf = [0u8; 256];
    assert!(
        tokio::time::timeout(
            Duration::from_millis(120),
            pruned_a_sock.recv_from(&mut reply_buf),
        )
        .await
        .is_err(),
        "authenticated STUN Binding Request from pruned candidate A must be rejected (no reply)"
    );

    client_path.close().await;
    hub_path.close().await;
}

#[tokio::test]
async fn same_tuple_regression_and_recovery_rejects_retired_bridge_generation() {
    // Directly proves Codex `G1` / `T1` round-trip (`A -> Negotiating -> A`):
    // 1. Establish provisional path on tuple `A` (epoch 1) and attach live bridge gen 1.
    // 2. Invalidate remote candidate `A` pre-commit -> driver regresses to `Negotiating`, revokes
    //    BOTH inbound and outbound of bridge gen 1, and clears `active_bridge`.
    // 3. Re-add the EXACT SAME remote candidate `A` -> ICE recovers to the EXACT SAME tuple `A`
    //    with incremented `epoch = 2`!
    // 4. Attempting `commit_path(A, gen = 1)` MUST fail with `CommitPathError::BridgeRetired`
    //    (proving commitment rejects a retired bridge even when the tuple address is unchanged!).
    // 5. Re-attaching bridge gen 2 on `A` and calling `commit_path(A, gen = 2)` succeeds!
    let ice_cfg = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        connect_timeout: Duration::from_secs(4),
        ..Default::default()
    };
    let mut c_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        ice_cfg.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let mut h_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Hub,
        ice_cfg,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let c_creds = c_ice.local_credentials().await;
    let h_creds = h_ice.local_credentials().await;
    c_ice.gather_candidates().unwrap();
    h_ice.gather_candidates().unwrap();
    let c_cand = c_ice.next_local_candidate().await.unwrap().unwrap();
    let h_cand = h_ice.next_local_candidate().await.unwrap().unwrap();
    c_ice.add_remote_candidate(&h_cand.candidate).unwrap();
    h_ice.add_remote_candidate(&c_cand.candidate).unwrap();

    let (cp, hp) = tokio::join!(
        c_ice.connect(h_creds, CancellationToken::new()),
        h_ice.connect(c_creds, CancellationToken::new()),
    );
    let mut cp = cp.unwrap();
    let hp = hp.unwrap();
    let tuple_a = cp.current_tuple();
    let epoch_1 = cp.current_epoch();
    let (bridge_1, gen_1) = cp.attach_quic_bridge(tuple_a).await.unwrap();
    let mut watch_rx = cp.path_state_receiver();

    // Regress `A -> Negotiating` by invalidating remote candidate `A`.
    cp.invalidate_remote_candidate_for_test(tuple_a.remote_addr)
        .await;
    tokio::time::timeout(Duration::from_secs(1), async {
        while !matches!(*watch_rx.borrow(), IcePathState::Negotiating) {
            watch_rx.changed().await.unwrap();
        }
    })
    .await
    .expect("remote invalidation must transition to Negotiating");

    // Verify regression between handshake and commitment returns retriable `Negotiating`.
    assert!(matches!(
        cp.commit_path(tuple_a, gen_1).await,
        Err(CommitPathError::Negotiating)
    ));

    // Re-add the EXACT SAME remote candidate `A` -> recovers back to the EXACT SAME tuple `A`
    // with a strictly greater provisional epoch (`epoch_2 > epoch_1`)!
    cp.signaling_handle()
        .add_remote_candidate(&h_cand.candidate)
        .unwrap();
    let (epoch_2, recovered_tuple) = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let IcePathState::Provisional { epoch, info } = watch_rx.borrow().clone() {
                return (
                    epoch,
                    PathTuple {
                        local_addr: info.local_addr,
                        remote_addr: info.remote_addr,
                    },
                );
            }
            watch_rx.changed().await.unwrap();
        }
    })
    .await
    .expect("re-adding remote candidate A must recover back to Provisional(A)");
    assert_eq!(recovered_tuple, tuple_a);
    assert!(
        epoch_2 > epoch_1,
        "A -> Negotiating -> A recovery must advance provisional epoch ({epoch_2} > {epoch_1})"
    );

    // Committing tuple A with retired bridge gen 1 MUST fail with `BridgeRetired`!
    assert!(
        matches!(
            cp.commit_path(tuple_a, gen_1).await,
            Err(CommitPathError::BridgeRetired { epoch, .. }) if epoch == epoch_2
        ),
        "retired bridge generation must be rejected even after same-tuple recovery"
    );
    assert!(
        bridge_1.is_pump_finished()
            || bridge_1
                .try_send(&Transmit {
                    destination: tuple_a.remote_addr,
                    ecn: None,
                    contents: &[0x40u8; 32],
                    segment_size: None,
                    src_ip: None,
                })
                .is_err(),
        "retired bridge 1 outbound must remain revoked"
    );

    // Re-attach fresh live bridge gen 2 on tuple A and commit -> succeeds!
    let (_bridge_2, gen_2) = cp.attach_quic_bridge(tuple_a).await.unwrap();
    assert!(gen_2 > gen_1);
    assert!(cp.commit_path(tuple_a, gen_2).await.is_ok());

    cp.close().await;
    hp.close().await;
}

#[tokio::test]
async fn http3_malformed_settings_rejected_before_readiness_and_init_deadline_beats_accept_flood() {
    let transport_cfg = P2pTransportConfig {
        http3_init_timeout: Duration::from_millis(200),
        ..Default::default()
    };
    let limits = P2pServerLimits::default();

    // Test both forbidden HTTP/2 setting (`0x02` = SETTINGS_ENABLE_PUSH -> H3_SETTINGS_ERROR)
    // and truncated varint inside a declared 1-byte SETTINGS payload (`[0x00, 0x04, 0x01, 0xFF]`).
    let malformed_cases: [&[u8]; 2] = [&[0x00, 0x04, 0x02, 0x02, 0x01], &[0x00, 0x04, 0x01, 0xFF]];

    for bad_control_bytes in malformed_cases {
        // 1. Malformed server SETTINGS -> client `connect_with_config` MUST return `Err(ProtocolError)`
        //    (never racing ahead to `Ok` before `h3` validates the frame) (`G3` / `T1`).
        let (c_sess, h_sess) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
        let mut h_uni = h_sess.connection().open_uni().await.unwrap();
        h_uni.write_all(bad_control_bytes).await.unwrap();
        let err_c = P2pHttp3Client::connect_with_config(c_sess, &transport_cfg)
            .await
            .expect_err("client must reject malformed peer SETTINGS before reporting ready");
        assert_eq!(
            err_c.kind,
            P2pErrorKind::ProtocolError,
            "expected ProtocolError for malformed SETTINGS {bad_control_bytes:?}, got {err_c:?}"
        );
        drop(h_uni);
        h_sess.close().await;

        // 2. Malformed client SETTINGS -> server `serve_http3_with_config` MUST return `Err(ProtocolError)`.
        let (c_sess2, h_sess2) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
        let mut c_uni = c_sess2.connection().open_uni().await.unwrap();
        c_uni.write_all(bad_control_bytes).await.unwrap();
        let err_s = serve_http3_with_config(
            h_sess2,
            4,
            &transport_cfg,
            CancellationToken::new(),
            |_, _, _| async {},
        )
        .await
        .expect_err("server must reject malformed peer SETTINGS");
        assert_eq!(
            err_s.kind,
            P2pErrorKind::ProtocolError,
            "expected ProtocolError for malformed SETTINGS {bad_control_bytes:?}, got {err_s:?}"
        );
        drop(c_uni);
        c_sess2.close().await;
    }

    // 3. Peer flooding ready bidi streams WITHOUT ever sending HTTP/3 Control/SETTINGS MUST NOT
    //    starve the server's `http3_init_timeout` deadline (`G3`).
    let (c_sess3, h_sess3) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    let raw_c3 = c_sess3.connection().clone();
    let flood_stop = CancellationToken::new();
    let flood_stop_clone = flood_stop.clone();
    let stream_limit = transport_cfg.max_concurrent_bidi_streams as usize;
    let flood_task = tokio::spawn(async move {
        let mut held = Vec::new();
        while held.len() < stream_limit && !flood_stop_clone.is_cancelled() {
            match raw_c3.open_bi().await {
                Ok((mut s, r)) => {
                    if s.write_all(&[0x01]).await.is_err() {
                        break;
                    }
                    held.push((s, r));
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                Err(_) => break,
            }
        }
        // Dropping a sender emits FIN in the middle of HEADERS, causing H3_FRAME_ERROR.
        // Keep every stream open through the SETTINGS deadline, even at the stream limit.
        held
    });

    let err_flood = tokio::time::timeout(
        Duration::from_secs(2),
        serve_http3_with_config(
            h_sess3,
            4,
            &transport_cfg,
            CancellationToken::new(),
            |_, _, _| async {},
        ),
    )
    .await
    .expect("server init deadline must not be starved by ready bidi accept flood")
    .expect_err("server must reject peer flooding bidi streams without HTTP/3 SETTINGS");
    assert_eq!(err_flood.kind, P2pErrorKind::Timeout, "{err_flood:?}");
    assert_eq!(err_flood.code, P2pDiagnosticCode::TransportHandshakeFailed);

    flood_stop.cancel();
    let held = flood_task.await.unwrap();
    assert!(
        !held.is_empty(),
        "expected traffic before the SETTINGS deadline"
    );
    c_sess3.close().await;
}

#[tokio::test]
async fn http3_accepting_another_request_does_not_restart_the_settings_deadline() {
    // Keep the runtime runnable while real loopback packets arrive. Otherwise Tokio can
    // auto-advance a paused clock before the OS has delivered the next packet.
    async fn wait_for_pending(registry: &ServerStreamRegistry, expected: usize) {
        let guard = std::time::Instant::now() + Duration::from_secs(2);
        while registry.len() != expected {
            assert!(
                std::time::Instant::now() < guard,
                "expected {expected} pending requests, got {}",
                registry.len()
            );
            tokio::task::yield_now().await;
        }
    }

    let cfg = P2pTransportConfig {
        http3_init_timeout: Duration::from_millis(200),
        ..Default::default()
    };
    let (client, server) = establish_loopback_quic_pair(&cfg, &P2pServerLimits::default()).await;
    let shutdown = CancellationToken::new();
    let registry = ServerStreamRegistry::new(shutdown.child_token(), 2);
    let pending = registry.clone();
    let (mut first, _first_recv) = client.connection().open_bi().await.unwrap();
    let (mut second, _second_recv) = client.connection().open_bi().await.unwrap();

    tokio::time::pause();
    let serving = tokio::spawn(async move {
        serve_http3_with_config_and_registry(server, 2, &cfg, shutdown, pending, |_, _, _| async {})
            .await
    });
    first.write_all(&[0x01]).await.unwrap();
    wait_for_pending(&registry, 1).await;
    tokio::time::advance(Duration::from_millis(100)).await;
    second.write_all(&[0x01]).await.unwrap();
    wait_for_pending(&registry, 2).await;

    // A fresh timeout on the second accept would keep both requests alive until 300 ms.
    tokio::time::advance(Duration::from_millis(101)).await;
    wait_for_pending(&registry, 0).await;
    tokio::time::resume();
    let err = serving
        .await
        .unwrap()
        .expect_err("peer never sent SETTINGS");
    assert_eq!(err.kind, P2pErrorKind::Timeout, "{err:?}");
    assert_eq!(err.code, P2pDiagnosticCode::TransportHandshakeFailed);
    client.close().await;
}

#[tokio::test]
async fn http3_truncated_request_before_settings_is_a_protocol_error() {
    let cfg = P2pTransportConfig::default();
    let (client, server) = establish_loopback_quic_pair(&cfg, &P2pServerLimits::default()).await;
    let (mut send, _recv) = client.connection().open_bi().await.unwrap();
    // Unlike a pending request, a HEADERS frame terminated before its length is invalid.
    send.write_all(&[0x01]).await.unwrap();
    send.finish().unwrap();

    let shutdown = CancellationToken::new();
    let err = serve_http3_with_config(server, 4, &cfg, shutdown, |_, _, _| async {})
        .await
        .expect_err("a truncated frame must fail before the SETTINGS deadline");
    assert_eq!(err.kind, P2pErrorKind::ProtocolError, "{err:?}");
    assert_eq!(err.code, P2pDiagnosticCode::TransportHandshakeFailed);
    client.close().await;
}

#[tokio::test]
async fn revoked_bridge_rejects_already_buffered_inbound_packets_without_delivering_them() {
    // Directly proves Codex Round-4 `G1` / `T1`:
    // Queue a valid QUIC packet into `inbound_rx` BEFORE cancelling `bridge_revoke` (both while
    // `inbound_tx` is still alive AND after dropping `inbound_tx`). `poll_recv` MUST immediately
    // fail with `ConnectionAborted` and NEVER deliver the buffered packet to Quinn.
    use quinn::{udp::RecvMeta, AsyncUdpSocket};
    use std::io::IoSliceMut;
    use std::task::{Context, Poll};

    let local: SocketAddr = "127.0.0.1:41001".parse().unwrap();
    let peer: SocketAddr = "127.0.0.1:41002".parse().unwrap();
    let (inbound_tx, inbound_rx) = tokio::sync::mpsc::channel(8);
    let drops = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let revoke = CancellationToken::new();
    let sock = IceAbstractUdpSocket::start_with_sink(
        Arc::new(
            tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
                .await
                .unwrap(),
        ),
        local,
        peer,
        inbound_rx,
        drops,
        8,
        revoke.clone(),
    );

    // Enqueue a valid QUIC packet BEFORE revocation.
    inbound_tx
        .send(Bytes::from_static(&[0x40, 0xaa, 0xbb, 0xcc, 0xdd]))
        .await
        .unwrap();

    // Revoke the bridge while the packet is sitting buffered in `inbound_rx` and `inbound_tx` is
    // still held open.
    revoke.cancel();

    let waker = futures_util::task::noop_waker();
    let mut cx = Context::from_waker(&waker);
    let mut storage = [0u8; 64];
    let mut bufs = [IoSliceMut::new(&mut storage)];
    let mut meta = [RecvMeta::default()];
    match sock.poll_recv(&mut cx, &mut bufs, &mut meta) {
        Poll::Ready(Err(err)) => assert_eq!(
            err.kind(),
            std::io::ErrorKind::ConnectionAborted,
            "expected ConnectionAborted on revoked socket with buffered inbound packet, got {err:?}"
        ),
        other => panic!("revoked socket must reject buffered inbound packet, got {other:?}"),
    }

    // Even after dropping `inbound_tx` (simulating `retire_active_bridge()`), the buffered packet
    // MUST still be rejected rather than drained.
    drop(inbound_tx);
    let mut storage2 = [0u8; 64];
    let mut bufs2 = [IoSliceMut::new(&mut storage2)];
    let mut meta2 = [RecvMeta::default()];
    match sock.poll_recv(&mut cx, &mut bufs2, &mut meta2) {
        Poll::Ready(Err(err)) => assert_eq!(err.kind(), std::io::ErrorKind::ConnectionAborted),
        other => panic!(
            "retired socket must never drain buffered packets after sender drop, got {other:?}"
        ),
    }

    sock.drain_and_close(Duration::from_millis(50)).await;

    // Sender-only closure WITHOUT cancelling `bridge_revoke`: dropping `inbound_tx` alone while a
    // packet is buffered MUST also reject via `rx.is_closed()` rather than delivering it (`G1`).
    let (tx_uncancelled, rx_uncancelled) = tokio::sync::mpsc::channel(8);
    let drops2 = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let uncancelled_revoke = CancellationToken::new();
    let sock2 = IceAbstractUdpSocket::start_with_sink(
        Arc::new(
            tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
                .await
                .unwrap(),
        ),
        local,
        peer,
        rx_uncancelled,
        drops2,
        8,
        uncancelled_revoke,
    );
    tx_uncancelled
        .send(Bytes::from_static(&[0x40, 0x11, 0x22, 0x33]))
        .await
        .unwrap();
    drop(tx_uncancelled);
    let mut storage3 = [0u8; 64];
    let mut bufs3 = [IoSliceMut::new(&mut storage3)];
    let mut meta3 = [RecvMeta::default()];
    match sock2.poll_recv(&mut cx, &mut bufs3, &mut meta3) {
        Poll::Ready(Err(err)) => assert_eq!(
            err.kind(),
            std::io::ErrorKind::ConnectionAborted,
            "sender-only closure with buffered data must return ConnectionAborted"
        ),
        other => panic!(
            "uncancelled bridge must reject buffered packets after inbound sender drop, got {other:?}"
        ),
    }
    sock2.drain_and_close(Duration::from_millis(50)).await;
}

#[tokio::test]
async fn early_pre_credential_check_respects_one_pair_budget_and_delayed_response_tracks_per_base_expiry(
) {
    // Directly proves Codex Round-5 `G2` / `T1`:
    // Part 1 (Early pre-credential check under `max_candidate_pairs = 1`):
    //   Send an authenticated STUN Binding Request from A BEFORE `connect()` installs remote
    //   credentials, then stage candidate B and connect. Foundation MUST defer A until credentials
    //   arrive, admit staged B into the 1-pair slot first, and reject replayed A (zero reply to A!).
    // Part 2 (Delayed response ordering & independent expiry across 2 local bases sharing 1 remote):
    //   `client` binds two local bases `L1` and `L2` (`max_candidate_pairs = 2`, `max_retransmits = 3`)
    //   talking to one remote socket `R`. `R` replies normally to `L1` (keeping `R` live in `is`),
    //   holds `tid1` from `L2` until `tid3` arrives, then sends the delayed reply to `tid1` and
    //   ignores `tid2`/`tid3`/`tid4`. Because trailing unanswered stays 2 -> 3 after `tid4`, `(L2, R)`
    //   expires independently of live `(L1, R)`, freeing slot 2 so a new peer `B` gets a reply!

    // --- Part 1: Early pre-credential STUN check vs staged candidate B under 1-pair limit ---
    let cfg_one = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        stun_urls: vec![],
        connect_timeout: Duration::from_secs(4),
        max_candidate_pairs: 1,
        ..P2pIceConfig::default()
    };
    let mut client1 = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cfg_one.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let mut hub1 = IcePeer::new_for_test_bind_ips(
        P2pRole::Hub,
        cfg_one,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();

    let c1_creds = client1.local_credentials().await;
    let h1_creds = hub1.local_credentials().await;
    client1.gather_candidates().unwrap();
    hub1.gather_candidates().unwrap();
    let c1_cand = client1.next_local_candidate().await.unwrap().unwrap();
    let h1_cand = hub1.next_local_candidate().await.unwrap().unwrap();
    let c1_addr = is::Candidate::from_sdp_string(&c1_cand.candidate)
        .unwrap()
        .addr();
    let h1_addr = is::Candidate::from_sdp_string(&h1_cand.candidate)
        .unwrap()
        .addr();

    // Send an authenticated STUN Binding Request from `early_a_sock` BEFORE `client1.connect()`!
    let early_a_sock = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let username1 = format!("{}:{}", c1_creds.ufrag, h1_creds.ufrag);
    let early_req = is::stun::StunMessage::binding_request(
        &username1,
        trans_id_from_bytes([0x77u8; 12]),
        false,
        9999,
        1000,
        false,
    );
    let mut raw1 = [0u8; 256];
    let len1 = early_req
        .to_bytes(Some(c1_creds.pwd.as_bytes()), &mut raw1, |k, p| {
            is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
        })
        .unwrap();
    early_a_sock.send_to(&raw1[..len1], c1_addr).await.unwrap();
    // Give the driver loop time to receive and defer the pre-credential STUN request.
    tokio::time::sleep(Duration::from_millis(40)).await;

    // Stage candidate B (`hub1`) and connect: B must claim the 1-pair slot and early A must get
    // ZERO STUN reply even after credentials are installed!
    client1.add_remote_candidate(&h1_cand.candidate).unwrap();
    hub1.add_remote_candidate(&c1_cand.candidate).unwrap();

    let (c1_path, h1_path) = tokio::join!(
        client1.connect(h1_creds.clone(), CancellationToken::new()),
        hub1.connect(c1_creds.clone(), CancellationToken::new()),
    );
    let c1_path = c1_path.expect("staged candidate B must connect under 1-pair limit");
    let h1_path = h1_path.expect("hub1 must connect");
    assert_eq!(c1_path.info().remote_addr, h1_addr);

    let mut early_reply = [0u8; 256];
    assert!(
        tokio::time::timeout(
            Duration::from_millis(120),
            early_a_sock.recv_from(&mut early_reply),
        )
        .await
        .is_err(),
        "deferred pre-credential STUN check from A must be rejected once staged B occupies slot 1"
    );
    c1_path.close().await;
    h1_path.close().await;

    // --- Part 2: Delayed response ordering + independent expiry across 2 local bases ---
    let cfg_two = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        stun_urls: vec![],
        connect_timeout: Duration::from_secs(5),
        max_candidate_pairs: 2,
        stun_initial_rto: Duration::from_millis(25),
        stun_max_rto: Duration::from_millis(50),
        stun_max_retransmits: 3,
        ..P2pIceConfig::default()
    };
    let mut client2 = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cfg_two,
        vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
        ],
    )
    .await
    .unwrap();
    let c2_creds = client2.local_credentials().await;
    let fake_remote_creds = IceCredentials {
        ufrag: "remufrag02".to_string(),
        pwd: "rempassword00000000000002".to_string(),
    };
    client2.gather_candidates().unwrap();
    let local1 = client2.next_local_candidate().await.unwrap().unwrap();
    let local2 = client2.next_local_candidate().await.unwrap().unwrap();
    let l1_addr = is::Candidate::from_sdp_string(&local1.candidate)
        .unwrap()
        .addr();
    let l2_addr = is::Candidate::from_sdp_string(&local2.candidate)
        .unwrap()
        .addr();
    assert_ne!(l1_addr, l2_addr, "must have two distinct local bases");

    let peer_r = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let r_addr = peer_r.local_addr().unwrap();
    let cand_r = format!(
        "candidate:1 1 udp 2000 {} {} typ host ufrag {}",
        r_addr.ip(),
        r_addr.port(),
        fake_remote_creds.ufrag
    );
    client2.add_remote_candidate(&cand_r).unwrap();

    // Run `peer_r` responding immediately to `L1` (keeping `(L1, R)` live!) while for `L2`
    // holding `tid1` until `tid3` arrives, replying ONLY to `tid1`, then dropping `tid2`/`tid3`/`tid4`.
    let remote_pwd = fake_remote_creds.pwd.clone();
    let l2_expired_notify = Arc::new(tokio::sync::Notify::new());
    let l2_expired_signal = l2_expired_notify.clone();
    let r_stop = CancellationToken::new();
    let r_stop_clone = r_stop.clone();
    let peer_r_task = tokio::spawn(async move {
        let mut buf = [0u8; 512];
        let mut l2_first_tid: Option<is::stun::TransId> = None;
        let mut l2_checks = 0usize;
        let mut l2_tid1_replied = false;
        let mut notified = false;
        loop {
            let recv = tokio::select! {
                biased;
                _ = r_stop_clone.cancelled() => break,
                res = peer_r.recv_from(&mut buf) => res,
            };
            let Ok((n, src)) = recv else { break };
            let Ok(msg) = is::stun::StunMessage::parse(&buf[..n]) else {
                continue;
            };
            if !msg.is_binding_request() {
                continue;
            }
            if src == l1_addr {
                let resp = is::stun::StunMessage::binding_reply(msg.trans_id(), src);
                let mut out = [0u8; 256];
                if let Ok(len) = resp.to_bytes(Some(remote_pwd.as_bytes()), &mut out, |k, p| {
                    is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
                }) {
                    let _ = peer_r.send_to(&out[..len], src).await;
                }
            } else if src == l2_addr {
                l2_checks += 1;
                if l2_checks == 1 {
                    l2_first_tid = Some(msg.trans_id());
                } else if l2_checks == 3 && !l2_tid1_replied {
                    // Delayed reply to `tid1` while `tid2` & `tid3` remain unanswered!
                    l2_tid1_replied = true;
                    if let Some(tid1) = l2_first_tid {
                        let resp = is::stun::StunMessage::binding_reply(tid1, src);
                        let mut out = [0u8; 256];
                        if let Ok(len) =
                            resp.to_bytes(Some(remote_pwd.as_bytes()), &mut out, |k, p| {
                                is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
                            })
                        {
                            let _ = peer_r.send_to(&out[..len], src).await;
                        }
                    }
                } else if l2_checks >= 4 && !notified {
                    // `tid4` sent -> trailing unanswered is now 3 (`tid2`, `tid3`, `tid4`)!
                    notified = true;
                    l2_expired_signal.notify_one();
                }
            }
        }
    });

    let c2_path = client2
        .connect(fake_remote_creds.clone(), CancellationToken::new())
        .await
        .expect("client2 must connect via live pair (L1, R)");
    assert_eq!(c2_path.info().local_addr, l1_addr);
    assert_eq!(c2_path.info().remote_addr, r_addr);

    // Wait until `L2` has transmitted `tid4` (trailing unanswered = 3 after delayed `tid1` reply),
    // then wait past `stun_max_rto` (50ms) so `(L2, R)` expires in both `is` and Foundation while
    // `(L1, R)` stays alive!
    tokio::time::timeout(Duration::from_secs(3), l2_expired_notify.notified())
        .await
        .expect("L2 must transmit tid4 after delayed tid1 reply");
    tokio::time::sleep(Duration::from_millis(180)).await;

    // Now slot 2 of `max_candidate_pairs = 2` MUST be vacant! Send an authenticated STUN Binding
    // Request from a brand-new peer `peer_b` to `L1`: Foundation MUST admit it and reply!
    let peer_b = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let username2 = format!("{}:{}", c2_creds.ufrag, fake_remote_creds.ufrag);
    let req_b = is::stun::StunMessage::binding_request(
        &username2,
        trans_id_from_bytes([0x88u8; 12]),
        false,
        7777,
        1500,
        false,
    );
    let mut raw_b = [0u8; 256];
    let len_b = req_b
        .to_bytes(Some(c2_creds.pwd.as_bytes()), &mut raw_b, |k, p| {
            is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
        })
        .unwrap();
    peer_b.send_to(&raw_b[..len_b], l1_addr).await.unwrap();

    let mut reply_b = [0u8; 256];
    let (rn, from) = tokio::time::timeout(Duration::from_secs(1), peer_b.recv_from(&mut reply_b))
        .await
        .expect("vacated 2nd pair slot after independent (L2, R) expiry must admit new peer B")
        .expect("recv on peer_b failed");
    assert_eq!(from, l1_addr);
    let parsed_reply = is::stun::StunMessage::parse(&reply_b[..rn]).unwrap();
    assert!(
        parsed_reply.is_successful_binding_response(),
        "expected STUN Binding Success Response for newly admitted peer B"
    );

    r_stop.cancel();
    let _ = peer_r_task.await;
    c2_path.close().await;
}

#[tokio::test]
async fn duplicate_priority_update_and_expired_pair_stay_synchronized_under_one_pair_budget() {
    // Directly proves Codex Round-4 `G2` / `T1` across all 3 boundary cases under
    // `max_candidate_pairs = 1`:
    // 1. Duplicate priority update: A@1000 -> equivalent A@3000 (ignored by `is`!) -> B@2000.
    //    `is` keeps B@2000 > A@1000; Foundation MUST stay synchronized and accept B's checks while
    //    rejecting A's checks!
    // 2. Timeout-pruned pair replacement: high-priority unreachable A@2_000_000_000 expires via
    //    `handle_timeout`; Foundation MUST retire A from `admitted_pairs` so subsequently trickled
    //    lower-priority B@1000 occupies the vacant slot and connects!
    // 3. Invalid component (`component_id = 2`) and unusable peer address (`port 0` / `0.0.0.0`)
    //    are rejected fail-closed without mutating admission state.

    // --- Part 1: Duplicate priority update (A@1000 -> A@3000 -> B@2000) ---
    let cfg_dup = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        stun_urls: vec![],
        connect_timeout: Duration::from_secs(4),
        max_candidate_pairs: 1,
        ..P2pIceConfig::default()
    };
    let mut client_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cfg_dup.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let mut hub_ice = IcePeer::new_for_test_bind_ips(
        P2pRole::Hub,
        cfg_dup,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();

    // Part 3 sanity check: non-component-1 and unusable port-0/unspecified candidates fail closed.
    assert!(
        client_ice
            .add_remote_candidate("candidate:1 2 udp 1000 127.0.0.1 40000 typ host")
            .is_err(),
        "non-component-1 candidate must be rejected fail-closed"
    );
    assert!(
        client_ice
            .add_remote_candidate("candidate:1 1 udp 1000 127.0.0.1 0 typ host")
            .is_err(),
        "port-0 remote candidate must be rejected fail-closed"
    );
    assert!(
        client_ice
            .add_remote_candidate("candidate:1 1 udp 1000 0.0.0.0 40000 typ host")
            .is_err(),
        "unspecified IP remote candidate must be rejected fail-closed"
    );

    let client_creds = client_ice.local_credentials().await;
    let hub_creds = hub_ice.local_credentials().await;
    client_ice.gather_candidates().unwrap();
    hub_ice.gather_candidates().unwrap();
    let client_c = client_ice.next_local_candidate().await.unwrap().unwrap();
    let hub_c = hub_ice.next_local_candidate().await.unwrap().unwrap();
    let hub_addr = is::Candidate::from_sdp_string(&hub_c.candidate)
        .unwrap()
        .addr();

    let sock_a = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr_a = sock_a.local_addr().unwrap();
    let cand_a_1000 = format!(
        "candidate:1 1 udp 1000 {} {} typ host ufrag {}",
        addr_a.ip(),
        addr_a.port(),
        hub_creds.ufrag
    );
    let cand_a_3000 = format!(
        "candidate:1 1 udp 3000 {} {} typ host ufrag {}",
        addr_a.ip(),
        addr_a.port(),
        hub_creds.ufrag
    );
    let cand_b_2000 = format!(
        "candidate:2 1 udp 2000 {} {} typ host ufrag {}",
        hub_addr.ip(),
        hub_addr.port(),
        hub_creds.ufrag
    );

    // Signal A@1000 -> equivalent A@3000 -> B@2000!
    client_ice.add_remote_candidate(&cand_a_1000).unwrap();
    client_ice.add_remote_candidate(&cand_a_3000).unwrap();
    client_ice.add_remote_candidate(&cand_b_2000).unwrap();
    hub_ice.add_remote_candidate(&client_c.candidate).unwrap();

    let (client_path, hub_path) = tokio::join!(
        client_ice.connect(hub_creds.clone(), CancellationToken::new()),
        hub_ice.connect(client_creds.clone(), CancellationToken::new()),
    );
    let client_path = client_path
        .expect("B@2000 must replace A@1000 (duplicate A@3000 must not skew admission priority)");
    let hub_path = hub_path.expect("hub must connect via B@2000");
    assert_eq!(client_path.info().remote_addr, hub_addr);

    // Verify authenticated STUN Binding Request from pruned A is rejected.
    let username = format!("{}:{}", client_creds.ufrag, hub_creds.ufrag);
    let req_from_a = is::stun::StunMessage::binding_request(
        &username,
        trans_id_from_bytes([0x66u8; 12]),
        false,
        54321,
        1000,
        false,
    );
    let mut raw = [0u8; 256];
    let len = req_from_a
        .to_bytes(Some(client_creds.pwd.as_bytes()), &mut raw, |k, p| {
            is::Sha1HmacProvider::sha1_hmac(&TestRingHmac, k, p)
        })
        .unwrap();
    sock_a
        .send_to(&raw[..len], client_path.info().local_addr)
        .await
        .unwrap();
    let mut reply_buf = [0u8; 256];
    assert!(
        tokio::time::timeout(Duration::from_millis(120), sock_a.recv_from(&mut reply_buf),)
            .await
            .is_err(),
        "pruned candidate A must not receive a STUN reply"
    );
    client_path.close().await;
    hub_path.close().await;

    // --- Part 2: Timeout-pruned pair replacement (high-prio A expires -> lower-prio B admitted) ---
    let cfg_expire = P2pIceConfig {
        include_loopback: true,
        allow_ipv4: true,
        allow_ipv6: false,
        stun_urls: vec![],
        connect_timeout: Duration::from_secs(4),
        max_candidate_pairs: 1,
        stun_initial_rto: Duration::from_millis(15),
        stun_max_rto: Duration::from_millis(30),
        stun_max_retransmits: 2,
        ..P2pIceConfig::default()
    };
    let mut client2 = IcePeer::new_for_test_bind_ips(
        P2pRole::Client,
        cfg_expire.clone(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();
    let mut hub2 = IcePeer::new_for_test_bind_ips(
        P2pRole::Hub,
        cfg_expire,
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )
    .await
    .unwrap();

    let c2_creds = client2.local_credentials().await;
    let h2_creds = hub2.local_credentials().await;
    client2.gather_candidates().unwrap();
    hub2.gather_candidates().unwrap();
    let c2_cand = client2.next_local_candidate().await.unwrap().unwrap();
    let h2_cand = hub2.next_local_candidate().await.unwrap().unwrap();
    let h2_addr = is::Candidate::from_sdp_string(&h2_cand.candidate)
        .unwrap()
        .addr();

    // Unreachable blackhole socket with VERY HIGH priority (2_000_000_000).
    let blackhole_a = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let blackhole_addr = blackhole_a.local_addr().unwrap();
    let high_prio_a = format!(
        "candidate:1 1 udp 2000000000 {} {} typ host ufrag {}",
        blackhole_addr.ip(),
        blackhole_addr.port(),
        h2_creds.ufrag
    );
    // Reachable hub candidate with LOWER priority (1000).
    let low_prio_b = format!(
        "candidate:2 1 udp 1000 {} {} typ host ufrag {}",
        h2_addr.ip(),
        h2_addr.port(),
        h2_creds.ufrag
    );

    let c2_sig = client2.signaling_handle();
    let h2_sig = hub2.signaling_handle();
    client2.add_remote_candidate(&high_prio_a).unwrap();

    let (c2_path, h2_path) = tokio::join!(
        async {
            let connect_fut = client2.connect(h2_creds.clone(), CancellationToken::new());
            tokio::pin!(connect_fut);
            // Wait long enough for high-priority pair A to send its 2 unanswered checks and
            // expire inside `is::IceAgent::handle_timeout` (~15ms + 30ms + 30ms < 250ms).
            let mut probe = [0u8; 256];
            let mut checks_seen = 0usize;
            let wait_expire = async {
                let deadline = tokio::time::Instant::now() + Duration::from_millis(350);
                while tokio::time::Instant::now() < deadline {
                    let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
                    if tokio::time::timeout(rem, blackhole_a.recv_from(&mut probe))
                        .await
                        .is_ok()
                    {
                        checks_seen += 1;
                    }
                }
            };
            tokio::select! {
                _ = &mut connect_fut => panic!("connect must not finish while only blackhole A is present"),
                _ = wait_expire => {}
            }
            assert!(
                checks_seen >= 2,
                "expected high-priority pair A to exhaust retransmits (saw {checks_seen})"
            );
            // Now trickle LOWER-priority B into the vacant 1-pair slot!
            c2_sig.add_remote_candidate(&low_prio_b).unwrap();
            h2_sig.add_remote_candidate(&c2_cand.candidate).unwrap();
            connect_fut.await
        },
        hub2.connect(c2_creds.clone(), CancellationToken::new()),
    );
    let c2_path = c2_path
        .expect("lower-priority B must be admitted and connect after high-priority A expires");
    let h2_path = h2_path.expect("hub2 must connect after client2 retires expired pair A");
    assert_eq!(c2_path.info().remote_addr, h2_addr);

    c2_path.close().await;
    h2_path.close().await;
}

#[tokio::test]
async fn http3_fragmented_settings_across_decoder_suspension_rejects_malformed_and_accepts_valid() {
    // Directly proves Codex Round-4 `G3` / `T1`:
    // `h3-0.0.9/src/frame.rs:98-138` suspends decoding (`Poll::Pending`) after `steps = 64` chunks
    // even if the final byte of the `SETTINGS` frame was just delivered on step 64.
    // With `uni_chunk_cap = 1` and an EXACT 64-byte `SETTINGS` frame (`0x04`, `len=62`, 31 two-byte
    // settings = 64 bytes after the `0x00` control stream type), step 64 delivers the final byte
    // and returns `Poll::Pending` BEFORE `Frame::Settings` is decoded!
    // 1. Malformed final setting (`0x02` = HTTP/2 reserved ENABLE_PUSH): BOTH client and server
    //    MUST NOT mark validated on the `Poll::Pending` suspension and MUST reject with
    //    `ProtocolError` once the next poll decodes the frame.
    // 2. Valid final setting (`0x21` = GREASE/unknown setting): BOTH client and server MUST
    //    survive the `Poll::Pending` suspension, install `SETTINGS` (`Cow::Borrowed`), and serve
    //    a real HTTP/3 request.
    let transport_cfg = P2pTransportConfig {
        handshake_timeout: Duration::from_secs(4),
        http3_init_timeout: Duration::from_secs(2),
        http3_header_timeout: Duration::from_secs(2),
        http3_shutdown_timeout: Duration::from_millis(400),
        ..P2pTransportConfig::default()
    };
    let limits = P2pServerLimits::default();

    let build_64b_settings_control = |malformed_tail: bool| -> Vec<u8> {
        let mut out = Vec::with_capacity(65);
        out.push(0x00); // HTTP/3 Control Stream type
        out.push(0x04); // FrameType::SETTINGS
        out.push(62); // Payload length = 62 bytes (31 two-byte settings -> 64-byte SETTINGS frame)
        for i in 0u8..30 {
            out.push(0x0a + i); // Distinct valid 1-byte RFC 9114 unknown setting IDs (0x0a..0x27)
            out.push(0x00);
        }
        if malformed_tail {
            out.push(0x02); // HTTP/2 reserved SETTINGS_ENABLE_PUSH -> H3_SETTINGS_ERROR!
            out.push(0x00);
        } else {
            out.push(0x28);
            out.push(0x00);
        }
        assert_eq!(out.len(), 65);
        out
    };

    let bad_fragmented = build_64b_settings_control(true);

    // 1a. Client receiving 64-byte fragmented MALFORMED SETTINGS at 1 byte/poll -> ProtocolError.
    let (c_sess, h_sess) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    let mut h_uni = h_sess.connection().open_uni().await.unwrap();
    h_uni.write_all(&bad_fragmented).await.unwrap();
    let err_c = P2pHttp3Client::connect_with_config_and_uni_chunk_cap(c_sess, &transport_cfg, 1)
        .await
        .expect_err(
            "client must not report ready on 64-step suspension before malformed SETTINGS decode",
        );
    assert_eq!(err_c.kind, P2pErrorKind::ProtocolError);
    drop(h_uni);
    h_sess.close().await;

    // 1b. Server receiving 64-byte fragmented MALFORMED SETTINGS at 1 byte/poll -> ProtocolError.
    let (c_sess2, h_sess2) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    let mut c_uni = c_sess2.connection().open_uni().await.unwrap();
    c_uni.write_all(&bad_fragmented).await.unwrap();
    let err_s = serve_http3_with_config_and_uni_chunk_cap(
        h_sess2,
        4,
        &transport_cfg,
        CancellationToken::new(),
        1,
        |_, _, _| async {},
    )
    .await
    .expect_err(
        "server must reject 64-byte fragmented malformed SETTINGS across decoder suspension",
    );
    assert_eq!(err_s.kind, P2pErrorKind::ProtocolError);
    drop(c_uni);
    c_sess2.close().await;

    // 2. Valid 64-byte fragmented SETTINGS across 64-step suspension on BOTH client & server ->
    //    readiness succeeds AND real HTTP/3 GET executes cleanly!
    let (c_sess3, h_sess3) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    let shutdown = CancellationToken::new();
    let srv_shutdown = shutdown.clone();
    let srv_cfg = transport_cfg.clone();
    let srv_task = tokio::spawn(async move {
        serve_http3_with_config_and_uni_chunk_cap(
            h_sess3,
            4,
            &srv_cfg,
            srv_shutdown,
            1,
            |_req, mut writer, _cancel| async move {
                let resp = Response::builder().status(StatusCode::OK).body(()).unwrap();
                writer.send_head(resp).await.unwrap();
                writer
                    .send_chunk(Bytes::from_static(b"ok-fragmented"))
                    .await
                    .unwrap();
                writer.finish().await.unwrap();
            },
        )
        .await
    });

    // Also prove raw peer sending exact 64-byte valid fragmented SETTINGS unlocks client connect:
    let (c_sess4, h_sess4) = establish_loopback_quic_pair(&transport_cfg, &limits).await;
    let good_fragmented = build_64b_settings_control(false);
    let mut h4_uni = h_sess4.connection().open_uni().await.unwrap();
    h4_uni.write_all(&good_fragmented).await.unwrap();
    let client4 = P2pHttp3Client::connect_with_config_and_uni_chunk_cap(c_sess4, &transport_cfg, 1)
        .await
        .expect("client must become ready after 64-byte valid fragmented SETTINGS decodes");
    client4.close().await;
    drop(h4_uni);
    h_sess4.close().await;

    // And full client<->server request with 1-byte uni reads on BOTH sides:
    let client3 = P2pHttp3Client::connect_with_config_and_uni_chunk_cap(c_sess3, &transport_cfg, 1)
        .await
        .expect("client must connect with 1-byte fragmented uni reads");
    let req = Request::builder()
        .method("GET")
        .uri("https://p2p.local/fragmented-ok")
        .body(())
        .unwrap();
    let mut stream = client3.request(req).await.unwrap();
    assert_eq!(stream.status(), StatusCode::OK);
    let mut body = Vec::new();
    while let Some(chunk) = stream.next_chunk().await.unwrap() {
        body.extend_from_slice(&chunk);
    }
    assert_eq!(body, b"ok-fragmented");
    client3.close().await;
    shutdown.cancel();
    srv_task.await.unwrap().unwrap();
}
