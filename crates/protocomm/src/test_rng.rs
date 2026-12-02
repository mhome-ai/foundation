//! Fault ports only; no production entrypoint can select these generators.
use rand::{CryptoRng, RngCore};

pub struct Failing;
impl CryptoRng for Failing {}
impl RngCore for Failing {
    fn next_u32(&mut self) -> u32 {
        panic!("use fallible entropy")
    }
    fn next_u64(&mut self) -> u64 {
        panic!("use fallible entropy")
    }
    fn fill_bytes(&mut self, _: &mut [u8]) {
        panic!("use fallible entropy")
    }
    fn try_fill_bytes(&mut self, out: &mut [u8]) -> Result<(), rand::Error> {
        out.fill(0xaa); // Partial mutation must not escape as successful entropy.
        Err(rand::Error::new(std::io::Error::other(
            "injected entropy failure",
        )))
    }
}

#[derive(Default)]
pub struct Zero {
    pub calls: usize,
}
impl CryptoRng for Zero {}
impl RngCore for Zero {
    fn next_u32(&mut self) -> u32 {
        panic!("use bounded byte requests")
    }
    fn next_u64(&mut self) -> u64 {
        panic!("use bounded byte requests")
    }
    fn fill_bytes(&mut self, _: &mut [u8]) {
        panic!("use fallible entropy")
    }
    fn try_fill_bytes(&mut self, out: &mut [u8]) -> Result<(), rand::Error> {
        self.calls += 1;
        out.fill(0);
        Ok(())
    }
}
