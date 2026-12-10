pub mod agent_gateway;
pub mod audiobridge;
pub mod llm;
pub mod thread;

/// Revisions are per Node type. Bump only the affected entry when its Core-facing
/// protocol breaks. Private UI/CLI APIs do not change these revisions.
/// Revision 4 requires Full operation results and the typed Hub invocation control envelope.
/// Source ownership (first/third party) is separate from this protocol boundary.
pub fn first_party_core_protocol_version(node_type: &str) -> Option<u32> {
    match node_type {
        "camera" => Some(4),
        "matter" => Some(4),
        "llm" => Some(4),
        "storage" => Some(2),
        "audiobridge" => Some(4),
        "mac" => Some(4),
        "ble-relay" => Some(2),
        thread::NODE_TYPE => Some(thread::CORE_PROTOCOL_VERSION),
        _ => None,
    }
}

#[cfg(test)]
mod admission_tests {
    #[test]
    fn first_party_contracts_include_mac_ble_and_thread_but_not_extensions() {
        for node_type in ["camera", "matter", "llm", "audiobridge", "mac"] {
            assert_eq!(super::first_party_core_protocol_version(node_type), Some(4));
        }
        // Storage and ble-relay use protocol version 2; Thread Border Router uses protocol version 1.
        assert_eq!(super::first_party_core_protocol_version("storage"), Some(2));
        assert_eq!(
            super::first_party_core_protocol_version("ble-relay"),
            Some(2)
        );
        assert_eq!(super::first_party_core_protocol_version("thread"), Some(1));
        assert_eq!(
            super::first_party_core_protocol_version("third-party"),
            None
        );
    }
}
