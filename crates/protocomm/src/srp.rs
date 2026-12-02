//! SRP6a over the RFC 5054 3072-bit group with SHA-512, byte-compatible with
//! the ESP-IDF `esp_srp` device side.
//!
//! - `x = H(salt as an integer | H(I ":" P))`: leading zero bytes of the salt are
//!   dropped, as `esp_srp_gen_salt_verifier` does.
//! - `u = H(PAD(A) | PAD(B))`, `k = H(N | PAD(g))`.
//! - `M = H(H(N) xor H(PAD(g)) | H(I) | salt | A | B | K)` and
//!   `H(AMK) = H(A | M | K)` use the salt, `A` and `B` bytes as exchanged.
//! - `A` travels as exactly 384 bytes; `B` without leading zeros.
use std::sync::OnceLock;

use crypto_bigint::{modular::ConstMontyForm, U1024, U256, U3072, U512};
use rand::{rngs::OsRng, CryptoRng, RngCore};
use sha2::{Digest, Sha512};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const N_HEX: &str = concat!(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74",
    "020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F1437",
    "4FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED",
    "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF05",
    "98DA48361C55D39A69163FA8FD24CF5F83655D23DCA3AD961C62F356208552BB",
    "9ED529077096966D670C354E4ABC9804F1746C08CA18217C32905E462E36CE3B",
    "E39E772C180E86039B2783A2EC07A28FB5C55DF06F4C52C9DE2BCBF695581718",
    "3995497CEA956AE515D2261898FA051015728E5A8AAAC42DAD33170D04507A33",
    "A85521ABDF1CBA64ECFB850458DBEF0A8AEA71575D060C7DB3970F85A6E1E4C7",
    "ABF5AE8CDB0933D71E8C94E04A25619DCEE3D2261AD2EE6BF12FFA06D98A0864",
    "D87602733EC86A64521F2B18177B200CBBE117577A615D6C770988C0BAD946E2",
    "08E24FA074E5AB3143DB5BFCE0FD108E4B82D120A93AD2CAFFFFFFFFFFFFFFFF",
);
const GENERATOR: u32 = 5;
/// Size of the group, of `A` on the wire and of padded hash inputs.
pub const GROUP_BYTES: usize = 384;
pub const SALT_BYTES: usize = 16;
pub const PROOF_BYTES: usize = 64;
const EPHEMERAL_BYTES: usize = 32;
const MAX_RANDOM_ATTEMPTS: usize = 64;

mod modulus {
    use crypto_bigint::{const_monty_params, U3072};
    const_monty_params!(SrpModulus, U3072, super::N_HEX);
}
use modulus::SrpModulus;
type Element = ConstMontyForm<SrpModulus, { U3072::LIMBS }>;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SrpError {
    #[error("peer public key or salt is invalid")]
    InvalidPublicKey,
    #[error("peer proof does not match")]
    ProofMismatch,
    #[error("secure randomness unavailable")]
    Entropy,
    #[error("invalid SRP ephemeral")]
    InvalidEphemeral,
    #[error("invalid SRP salt or verifier")]
    InvalidVerifier,
}

struct Group {
    g: Element,
    k: Element,
    hn_xor_hg: [u8; 64],
}

fn group() -> &'static Group {
    static GROUP: OnceLock<Group> = OnceLock::new();
    GROUP.get_or_init(|| {
        let n = U3072::from_be_hex(N_HEX).to_be_bytes();
        let g = U3072::from_u32(GENERATOR);
        let padded_g = g.to_be_bytes();
        let k = U512::from_be_slice(&hash(&[&n, &padded_g])).resize();
        let hn = hash(&[&n]);
        let hg = hash(&[&padded_g]);
        let mut hn_xor_hg = [0u8; 64];
        for (i, byte) in hn_xor_hg.iter_mut().enumerate() {
            *byte = hn[i] ^ hg[i];
        }
        Group {
            g: Element::new(&g),
            k: Element::new(&k),
            hn_xor_hg,
        }
    })
}

fn hash(parts: &[&[u8]]) -> [u8; 64] {
    let mut hasher = Sha512::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

fn pad(bytes: &[u8]) -> [u8; GROUP_BYTES] {
    // All wire input lengths are checked before reaching this fixed-size helper.
    let mut out = [0; GROUP_BYTES];
    out[GROUP_BYTES - bytes.len()..].copy_from_slice(bytes);
    out
}

fn strip(bytes: &[u8]) -> &[u8] {
    let first = bytes
        .iter()
        .position(|byte| *byte != 0)
        .unwrap_or(bytes.len());
    &bytes[first..]
}

fn random_ephemeral(
    rng: &mut (impl RngCore + CryptoRng),
) -> Result<Zeroizing<[u8; EPHEMERAL_BYTES]>, SrpError> {
    let mut bytes = Zeroizing::new([0; EPHEMERAL_BYTES]);
    rng.try_fill_bytes(&mut bytes[..])
        .map_err(|_| SrpError::Entropy)?;
    bytes[0] |= 0x80;
    Ok(bytes)
}

fn compute_x(salt: &[u8], username: &str, password: &str) -> Zeroizing<U512> {
    let inner = Zeroizing::new(hash(&[username.as_bytes(), b":", password.as_bytes()]));
    let digest = Zeroizing::new(hash(&[strip(salt), &inner[..]]));
    Zeroizing::new(U512::from_be_slice(&digest[..]))
}

fn compute_u(a_pub: &[u8], b_pub: &[u8]) -> U512 {
    U512::from_be_slice(&hash(&[&pad(a_pub), &pad(b_pub)]))
}

fn compute_m(username: &str, salt: &[u8], a_pub: &[u8], b_pub: &[u8], key: &[u8]) -> [u8; 64] {
    let hu = hash(&[username.as_bytes()]);
    hash(&[&group().hn_xor_hg, &hu, salt, a_pub, b_pub, key])
}

fn compute_h_amk(a_pub: &[u8], m: &[u8], key: &[u8]) -> [u8; 64] {
    hash(&[a_pub, m, key])
}

fn session_key(secret: &Element) -> Zeroizing<[u8; 64]> {
    let value = Zeroizing::new(secret.retrieve());
    let bytes = Zeroizing::new(value.to_be_bytes());
    // ESP-IDF hashes the minimal integer encoding, not a new padded profile.
    Zeroizing::new(hash(&[strip(&bytes[..])]))
}

/// A device-side salt and verifier. Randomness failure is an error, never a
/// panic, a fixed value or an unbounded retry. The caller owns the verifier.
pub fn generate_salt_verifier(
    username: &str,
    password: &str,
) -> Result<(Vec<u8>, Vec<u8>), SrpError> {
    generate_with_rng(username, password, &mut OsRng)
}

fn generate_with_rng(
    username: &str,
    password: &str,
    rng: &mut (impl RngCore + CryptoRng),
) -> Result<(Vec<u8>, Vec<u8>), SrpError> {
    let mut salt = vec![0; SALT_BYTES];
    for _ in 0..MAX_RANDOM_ATTEMPTS {
        rng.try_fill_bytes(&mut salt)
            .map_err(|_| SrpError::Entropy)?;
        if salt[0] != 0 {
            let verifier = verifier_for(&salt, username, password);
            return Ok((salt, verifier));
        }
    }
    Err(SrpError::Entropy)
}

pub fn verifier_for(salt: &[u8], username: &str, password: &str) -> Vec<u8> {
    let x = compute_x(salt, username, password);
    let v = Zeroizing::new(group().g.pow(&x));
    let value = Zeroizing::new(v.retrieve());
    let bytes = Zeroizing::new(value.to_be_bytes());
    strip(&bytes[..]).to_vec()
}

/// The commissioner side. Password and owned secret intermediates are wiped on
/// drop, including rejected handshakes and cancellation of an async caller.
pub struct SrpClient {
    username: String,
    password: Zeroizing<String>,
    a: Zeroizing<U256>,
    a_pub: Vec<u8>,
}

pub struct ClientProof {
    pub proof: Vec<u8>,
    expected_device_proof: [u8; 64],
    key: Zeroizing<[u8; 64]>,
}

impl ClientProof {
    /// Checks the device proof without prefix-dependent comparison and transfers
    /// the secret key to a wipe-on-drop owner.
    pub fn verify(self, device_proof: &[u8]) -> Result<Zeroizing<[u8; 64]>, SrpError> {
        if !bool::from(device_proof.ct_eq(&self.expected_device_proof)) {
            return Err(SrpError::ProofMismatch);
        }
        Ok(self.key)
    }
}

impl SrpClient {
    /// ESP-IDF requires a full 384-byte A. Retry a bounded number of admissible
    /// random ephemerals; no deterministic substitute is used on entropy error.
    pub fn new(username: &str, password: &str) -> Result<Self, SrpError> {
        Self::new_with_rng(username, password, &mut OsRng)
    }

    fn new_with_rng(
        username: &str,
        password: &str,
        rng: &mut (impl RngCore + CryptoRng),
    ) -> Result<Self, SrpError> {
        for _ in 0..MAX_RANDOM_ATTEMPTS {
            let bytes = random_ephemeral(rng)?;
            if let Ok(client) = Self::with_ephemeral(username, password, &bytes) {
                return Ok(client);
            }
        }
        Err(SrpError::Entropy)
    }

    /// Deterministic vector entrypoint. Exactly 256 bits; zero and a short A are
    /// rejected. Production callers must use `new` instead of supplying a secret.
    pub fn with_ephemeral(
        username: &str,
        password: &str,
        bytes: &[u8; EPHEMERAL_BYTES],
    ) -> Result<Self, SrpError> {
        let a = Zeroizing::new(U256::from_be_slice(bytes));
        if *a == U256::ZERO {
            return Err(SrpError::InvalidEphemeral);
        }
        let a_pub = group().g.pow(&a).retrieve().to_be_bytes();
        if a_pub[0] == 0 {
            return Err(SrpError::InvalidEphemeral);
        }
        Ok(Self {
            username: username.to_string(),
            password: Zeroizing::new(password.to_string()),
            a,
            a_pub: a_pub.to_vec(),
        })
    }

    pub fn public_key(&self) -> Vec<u8> {
        self.a_pub.clone()
    }

    pub fn process_challenge(
        &self,
        salt: &[u8],
        device_pubkey: &[u8],
    ) -> Result<ClientProof, SrpError> {
        if salt.len() != SALT_BYTES || device_pubkey.is_empty() || device_pubkey.len() > GROUP_BYTES
        {
            return Err(SrpError::InvalidPublicKey);
        }
        let group = group();
        let b_pub = Element::new(&U3072::from_be_slice(&pad(device_pubkey)));
        if b_pub == Element::ZERO {
            return Err(SrpError::InvalidPublicKey);
        }
        let u = compute_u(&self.a_pub, device_pubkey);
        if u == U512::ZERO {
            return Err(SrpError::InvalidPublicKey);
        }
        let x = compute_x(salt, &self.username, &self.password);
        let v = Zeroizing::new(group.g.pow(&x));
        let kv = Zeroizing::new(group.k * *v);
        let base = Zeroizing::new(b_pub - *kv);
        // 512-bit u*x plus a 256-bit a fits 1024 bits, without reducing the
        // exponent modulo N. All exponent widths are fixed, never secret-derived.
        let ux = Zeroizing::new(u.concatenating_mul::<{ U512::LIMBS }, { U1024::LIMBS }>(&x));
        let a = Zeroizing::new(self.a.resize());
        let exponent = Zeroizing::new(ux.wrapping_add(&a));
        let s = Zeroizing::new(base.pow(&exponent));
        let key = session_key(&s);
        let m = compute_m(&self.username, salt, &self.a_pub, device_pubkey, &key[..]);
        let expected_device_proof = compute_h_amk(&self.a_pub, &m, &key[..]);
        Ok(ClientProof {
            proof: m.to_vec(),
            expected_device_proof,
            key,
        })
    }
}

/// Device side: the password is absent, and the owned verifier/ephemeral are
/// wipe-on-drop values. The verifier is still a credential and must be protected.
pub struct SrpServer {
    username: String,
    salt: Vec<u8>,
    v: Zeroizing<Element>,
    b: Zeroizing<U256>,
    b_pub: Vec<u8>,
}

pub struct ServerSession {
    pub device_proof: Vec<u8>,
    pub key: Zeroizing<[u8; 64]>,
}

impl SrpServer {
    pub fn new(username: &str, salt: &[u8], verifier: &[u8]) -> Result<Self, SrpError> {
        Self::new_with_rng(username, salt, verifier, &mut OsRng)
    }

    pub(crate) fn new_with_rng(
        username: &str,
        salt: &[u8],
        verifier: &[u8],
        rng: &mut (impl RngCore + CryptoRng),
    ) -> Result<Self, SrpError> {
        let bytes = random_ephemeral(rng)?;
        Self::with_ephemeral(username, salt, verifier, &bytes)
    }

    pub fn with_ephemeral(
        username: &str,
        salt: &[u8],
        verifier: &[u8],
        bytes: &[u8; EPHEMERAL_BYTES],
    ) -> Result<Self, SrpError> {
        if salt.len() != SALT_BYTES || verifier.is_empty() || verifier.len() > GROUP_BYTES {
            return Err(SrpError::InvalidVerifier);
        }
        let encoded = Zeroizing::new(pad(verifier));
        let value = Zeroizing::new(U3072::from_be_slice(&encoded[..]));
        let v = Zeroizing::new(Element::new(&value));
        if *v == Element::ZERO {
            return Err(SrpError::InvalidVerifier);
        }
        let b = Zeroizing::new(U256::from_be_slice(bytes));
        if *b == U256::ZERO {
            return Err(SrpError::InvalidEphemeral);
        }
        let gb = Zeroizing::new(group().g.pow(&b));
        let kv = Zeroizing::new(group().k * *v);
        let b_pub = (*kv + *gb).retrieve().to_be_bytes();
        Ok(Self {
            username: username.to_string(),
            salt: salt.to_vec(),
            v,
            b,
            b_pub: strip(&b_pub).to_vec(),
        })
    }

    /// B without leading zero bytes, as ESP-IDF sends it.
    pub fn public_key(&self) -> Vec<u8> {
        self.b_pub.clone()
    }
    pub fn salt(&self) -> &[u8] {
        &self.salt
    }

    pub fn verify_client(
        &self,
        client_pubkey: &[u8],
        client_proof: &[u8],
    ) -> Result<ServerSession, SrpError> {
        if client_pubkey.len() != GROUP_BYTES {
            return Err(SrpError::InvalidPublicKey);
        }
        if client_proof.len() != PROOF_BYTES {
            return Err(SrpError::ProofMismatch);
        }
        let a_pub = Element::new(&U3072::from_be_slice(client_pubkey));
        if a_pub == Element::ZERO {
            return Err(SrpError::InvalidPublicKey);
        }
        let u = compute_u(client_pubkey, &self.b_pub);
        if u == U512::ZERO {
            return Err(SrpError::InvalidPublicKey);
        }
        let vu = Zeroizing::new(self.v.pow(&u));
        let base = Zeroizing::new(a_pub * *vu);
        let s = Zeroizing::new(base.pow(&self.b));
        let key = session_key(&s);
        let m = compute_m(
            &self.username,
            &self.salt,
            client_pubkey,
            &self.b_pub,
            &key[..],
        );
        if !bool::from(client_proof.ct_eq(&m)) {
            return Err(SrpError::ProofMismatch);
        }
        Ok(ServerSession {
            device_proof: compute_h_amk(client_pubkey, &m, &key[..]).to_vec(),
            key,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entropy_errors_propagate_and_rejection_sampling_is_bounded() {
        use crate::test_rng::{Failing, Zero};
        assert_eq!(
            generate_with_rng("meow", "code", &mut Failing).err(),
            Some(SrpError::Entropy)
        );
        assert_eq!(
            SrpClient::new_with_rng("meow", "code", &mut Failing).err(),
            Some(SrpError::Entropy)
        );
        let verifier = verifier_for(&[7; SALT_BYTES], "meow", "code");
        assert_eq!(
            SrpServer::new_with_rng("meow", &[7; SALT_BYTES], &verifier, &mut Failing).err(),
            Some(SrpError::Entropy)
        );
        let mut zero = Zero::default();
        assert_eq!(
            generate_with_rng("meow", "code", &mut zero).err(),
            Some(SrpError::Entropy)
        );
        assert_eq!(zero.calls, MAX_RANDOM_ATTEMPTS);
    }

    #[test]
    fn malformed_secrets_and_peer_values_do_not_panic_or_truncate() {
        assert!(SrpClient::with_ephemeral("meow", "code", &[0; 32]).is_err());
        for verifier in [
            vec![],
            vec![0; GROUP_BYTES],
            vec![1; GROUP_BYTES + 1],
            U3072::from_be_hex(N_HEX).to_be_bytes().to_vec(),
        ] {
            assert!(
                SrpServer::with_ephemeral("meow", &[7; SALT_BYTES], &verifier, &[7; 32]).is_err()
            );
        }
        let verifier = verifier_for(&[7; SALT_BYTES], "meow", "code");
        assert!(SrpServer::with_ephemeral("meow", &[7; SALT_BYTES], &verifier, &[0; 32]).is_err());
        let client = SrpClient::new("meow", "code").unwrap();
        assert!(client.process_challenge(&[], &[1]).is_err());
        assert!(client.process_challenge(&[7; SALT_BYTES], &[]).is_err());
        assert!(client
            .process_challenge(&[7; SALT_BYTES + 1], &[1])
            .is_err());
    }

    #[test]
    fn every_proof_byte_and_wrong_lengths_are_rejected() {
        let (salt, verifier) = generate_salt_verifier("meow", "code").unwrap();
        let server = SrpServer::new("meow", &salt, &verifier).unwrap();
        let client = SrpClient::new("meow", "code").unwrap();
        let proof = client
            .process_challenge(&salt, &server.public_key())
            .unwrap();
        let session = server
            .verify_client(&client.public_key(), &proof.proof)
            .unwrap();
        for index in 0..PROOF_BYTES {
            let mut client_proof = proof.proof.clone();
            client_proof[index] ^= 1;
            assert_eq!(
                server
                    .verify_client(&client.public_key(), &client_proof)
                    .err(),
                Some(SrpError::ProofMismatch)
            );
            let mut device_proof = session.device_proof.clone();
            device_proof[index] ^= 1;
            let candidate = ClientProof {
                proof: proof.proof.clone(),
                expected_device_proof: proof.expected_device_proof,
                key: Zeroizing::new(*proof.key),
            };
            assert_eq!(
                candidate.verify(&device_proof).err(),
                Some(SrpError::ProofMismatch)
            );
        }
        for length in [0, 63, 65, 128] {
            assert_eq!(
                server
                    .verify_client(&client.public_key(), &vec![0; length])
                    .err(),
                Some(SrpError::ProofMismatch)
            );
        }
    }

    #[test]
    fn password_hash_state_and_session_keys_have_drop_cleanup() {
        fn wipes<T: zeroize::ZeroizeOnDrop>() {}
        wipes::<Sha512>();
        wipes::<Zeroizing<U256>>();
        wipes::<Zeroizing<U512>>();
        wipes::<Zeroizing<U1024>>();
        wipes::<Zeroizing<Element>>();
        wipes::<Zeroizing<[u8; 64]>>();
    }

    #[test]
    fn client_and_server_agree_and_reject_a_wrong_code() {
        let (salt, verifier) = generate_salt_verifier("meow", "042137").unwrap();
        assert_eq!(salt.len(), SALT_BYTES);
        assert_ne!(salt[0], 0);
        let server = SrpServer::new("meow", &salt, &verifier).unwrap();
        let client = SrpClient::new("meow", "042137").unwrap();
        assert_eq!(client.public_key().len(), GROUP_BYTES);
        let proof = client
            .process_challenge(server.salt(), &server.public_key())
            .unwrap();
        let session = server
            .verify_client(&client.public_key(), &proof.proof)
            .unwrap();
        assert_eq!(*proof.verify(&session.device_proof).unwrap(), *session.key);

        let wrong = SrpClient::new("meow", "042138").unwrap();
        let wrong_proof = wrong
            .process_challenge(server.salt(), &server.public_key())
            .unwrap();
        assert_eq!(
            server
                .verify_client(&wrong.public_key(), &wrong_proof.proof)
                .err(),
            Some(SrpError::ProofMismatch)
        );
    }

    #[test]
    fn rejects_degenerate_public_keys() {
        let (salt, verifier) = generate_salt_verifier("meow", "042137").unwrap();
        let server = SrpServer::new("meow", &salt, &verifier).unwrap();
        let client = SrpClient::new("meow", "042137").unwrap();
        assert!(client.process_challenge(&salt, &[0u8; 384]).is_err());
        assert!(client.process_challenge(&salt, &[1u8; 385]).is_err());
        let n = U3072::from_be_hex(N_HEX).to_be_bytes();
        assert_eq!(
            server.verify_client(&n, &[0u8; 64]).err(),
            Some(SrpError::InvalidPublicKey)
        );
    }
}
