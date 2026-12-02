//! Device side of the security 2 handshake (`prov-session`), equivalent to
//! ESP-IDF `protocomm_security2`.
use prost::Message;
use rand::{rngs::OsRng, CryptoRng, RngCore};
use zeroize::Zeroizing;

use crate::proto::{self, Status};
use crate::sec2::{new_device_nonce_with_rng, Sec2Cipher};
use crate::srp::{SrpError, SrpServer, GROUP_BYTES, PROOF_BYTES};

/// The patch level this responder implements: the nonce advances per record.
pub const SECURITY_PATCH_VERSION: u32 = 1;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SessionError {
    #[error("secure randomness unavailable")]
    Entropy,
    #[error("invalid local SRP verifier")]
    InvalidVerifier,
    #[error("malformed session message")]
    Malformed,
    #[error("unexpected session message")]
    UnexpectedMessage,
    #[error("unknown username")]
    UnknownUser,
    #[error("client public key must be {GROUP_BYTES} bytes")]
    InvalidPublicKey,
    #[error("client proof rejected")]
    ProofRejected,
    #[error("session is not established")]
    NotEstablished,
    #[error("record authentication failed")]
    Record,
}

enum State {
    AwaitingCommand0,
    AwaitingCommand1 {
        srp: Box<SrpServer>,
        client_pubkey: Vec<u8>,
    },
    Established(Box<Sec2Cipher>),
}

pub struct SessionResponder {
    username: String,
    salt: Vec<u8>,
    verifier: Zeroizing<Vec<u8>>,
    state: State,
}

impl SessionResponder {
    pub fn new(username: &str, salt: Vec<u8>, verifier: Vec<u8>) -> Self {
        Self {
            username: username.to_string(),
            salt,
            verifier: Zeroizing::new(verifier),
            state: State::AwaitingCommand0,
        }
    }

    pub fn is_established(&self) -> bool {
        matches!(self.state, State::Established(_))
    }

    /// Forgets the session, as when the central disconnects.
    pub fn reset(&mut self) {
        self.state = State::AwaitingCommand0;
    }

    /// A `SessionCommand0` restarts the handshake from any state. A rejected
    /// proof returns to awaiting `SessionCommand0`.
    pub fn handle(&mut self, request: &[u8]) -> Result<Vec<u8>, SessionError> {
        self.handle_with_rng(request, &mut OsRng)
    }

    fn handle_with_rng(
        &mut self,
        request: &[u8],
        rng: &mut (impl RngCore + CryptoRng),
    ) -> Result<Vec<u8>, SessionError> {
        use proto::sec2_payload::Payload;
        use proto::session_data::Proto;

        let data = proto::SessionData::decode(request).map_err(|_| SessionError::Malformed)?;
        if data.sec_ver != proto::SecSchemeVersion::SecScheme2 as i32 {
            return Err(SessionError::Malformed);
        }
        let Some(Proto::Sec2(payload)) = data.proto else {
            return Err(SessionError::Malformed);
        };
        match payload.payload {
            Some(Payload::Sc0(cmd)) => {
                self.state = State::AwaitingCommand0;
                if cmd.client_username != self.username.as_bytes() {
                    return Err(SessionError::UnknownUser);
                }
                if cmd.client_pubkey.len() != GROUP_BYTES {
                    return Err(SessionError::InvalidPublicKey);
                }
                let srp = SrpServer::new_with_rng(&self.username, &self.salt, &self.verifier, rng)
                    .map_err(|error| {
                        if error == SrpError::Entropy {
                            SessionError::Entropy
                        } else {
                            SessionError::InvalidVerifier
                        }
                    })?;
                let response = reply(
                    proto::Sec2MsgType::S2SessionResponse0,
                    Payload::Sr0(proto::S2SessionResp0 {
                        status: Status::Success as i32,
                        device_pubkey: srp.public_key(),
                        device_salt: self.salt.clone(),
                    }),
                );
                self.state = State::AwaitingCommand1 {
                    srp: Box::new(srp),
                    client_pubkey: cmd.client_pubkey,
                };
                Ok(response)
            }
            Some(Payload::Sc1(cmd)) => {
                let State::AwaitingCommand1 { srp, client_pubkey } = &self.state else {
                    return Err(SessionError::UnexpectedMessage);
                };
                if cmd.client_proof.len() != PROOF_BYTES {
                    return Err(SessionError::Malformed);
                }
                let session = match srp.verify_client(client_pubkey, &cmd.client_proof) {
                    Ok(session) => session,
                    Err(_) => {
                        self.state = State::AwaitingCommand0;
                        return Err(SessionError::ProofRejected);
                    }
                };
                let nonce = match new_device_nonce_with_rng(rng) {
                    Ok(nonce) => nonce,
                    Err(_) => {
                        self.state = State::AwaitingCommand0;
                        return Err(SessionError::Entropy);
                    }
                };
                let cipher = Sec2Cipher::new(&session.key, &nonce, SECURITY_PATCH_VERSION)
                    .map_err(|_| SessionError::Malformed)?;
                self.state = State::Established(Box::new(cipher));
                Ok(reply(
                    proto::Sec2MsgType::S2SessionResponse1,
                    Payload::Sr1(proto::S2SessionResp1 {
                        status: Status::Success as i32,
                        device_proof: session.device_proof,
                        device_nonce: nonce.to_vec(),
                    }),
                ))
            }
            _ => Err(SessionError::UnexpectedMessage),
        }
    }

    pub fn decrypt(&mut self, record: &[u8]) -> Result<Vec<u8>, SessionError> {
        match &mut self.state {
            State::Established(cipher) => cipher.decrypt(record).map_err(|_| SessionError::Record),
            _ => Err(SessionError::NotEstablished),
        }
    }

    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, SessionError> {
        match &mut self.state {
            State::Established(cipher) => {
                cipher.encrypt(plaintext).map_err(|_| SessionError::Record)
            }
            _ => Err(SessionError::NotEstablished),
        }
    }

    /// Decrypts a request, runs `handler` on it and encrypts its response.
    pub fn respond(
        &mut self,
        record: &[u8],
        handler: impl FnOnce(&[u8]) -> Vec<u8>,
    ) -> Result<Vec<u8>, SessionError> {
        let request = Zeroizing::new(self.decrypt(record)?);
        let response = Zeroizing::new(handler(&request));
        self.encrypt(&response)
    }
}

fn reply(msg: proto::Sec2MsgType, payload: proto::sec2_payload::Payload) -> Vec<u8> {
    proto::SessionData {
        sec_ver: proto::SecSchemeVersion::SecScheme2 as i32,
        proto: Some(proto::session_data::Proto::Sec2(proto::Sec2Payload {
            msg: msg as i32,
            payload: Some(payload),
        })),
    }
    .encode_to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{srp, test_rng::Failing};

    #[test]
    fn failed_entropy_never_establishes_or_retains_a_half_session() {
        use proto::sec2_payload::Payload;
        let (salt, verifier) = srp::generate_salt_verifier("meow", "123456").unwrap();
        let mut responder = SessionResponder::new("meow", salt, verifier);
        let client = srp::SrpClient::new("meow", "123456").unwrap();
        let cmd0 = reply(
            proto::Sec2MsgType::S2SessionCommand0,
            Payload::Sc0(proto::S2SessionCmd0 {
                client_username: b"meow".to_vec(),
                client_pubkey: client.public_key(),
            }),
        );
        assert_eq!(
            responder.handle_with_rng(&cmd0, &mut Failing),
            Err(SessionError::Entropy)
        );
        assert!(!responder.is_established());

        for fail_nonce in [true, false] {
            let response = responder.handle(&cmd0).unwrap();
            let data = proto::SessionData::decode(response.as_slice()).unwrap();
            let Some(proto::session_data::Proto::Sec2(data)) = data.proto else {
                panic!("sec2")
            };
            let Some(Payload::Sr0(response)) = data.payload else {
                panic!("SRP challenge")
            };
            let proof = client
                .process_challenge(&response.device_salt, &response.device_pubkey)
                .unwrap();
            let cmd1 = reply(
                proto::Sec2MsgType::S2SessionCommand1,
                Payload::Sc1(proto::S2SessionCmd1 {
                    client_proof: proof.proof.clone(),
                }),
            );
            if fail_nonce {
                assert_eq!(
                    responder.handle_with_rng(&cmd1, &mut Failing),
                    Err(SessionError::Entropy)
                );
                assert!(!responder.is_established());
                assert_eq!(
                    responder.encrypt(b"never sent"),
                    Err(SessionError::NotEstablished)
                );
                assert_eq!(
                    responder.handle(&cmd1),
                    Err(SessionError::UnexpectedMessage)
                );
            } else {
                let response = responder.handle(&cmd1).unwrap();
                let data = proto::SessionData::decode(response.as_slice()).unwrap();
                let Some(proto::session_data::Proto::Sec2(data)) = data.proto else {
                    panic!("sec2")
                };
                let Some(Payload::Sr1(response)) = data.payload else {
                    panic!("SRP proof")
                };
                let key = proof.verify(&response.device_proof).unwrap();
                let mut cipher = Sec2Cipher::new(&key, &response.device_nonce, 1).unwrap();
                assert!(responder.is_established());
                assert_eq!(
                    responder
                        .decrypt(&cipher.encrypt(b"authenticated").unwrap())
                        .unwrap(),
                    b"authenticated"
                );
            }
        }
        // Starting over must discard an existing key even if new entropy fails.
        assert_eq!(
            responder.handle_with_rng(&cmd0, &mut Failing),
            Err(SessionError::Entropy)
        );
        assert!(!responder.is_established());
        assert_eq!(
            responder.encrypt(b"old key"),
            Err(SessionError::NotEstablished)
        );
    }
}
