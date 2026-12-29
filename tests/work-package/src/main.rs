//! Test-only process boundary. The parent supplies a finite stdin stream.
use std::io::{self, Write};
use work_package_lab::{fixtures::REGISTRY, Verified};

fn main() -> io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--observation") {
        use std::io::Read;
        use work_package_lab::receipts::{Observation, ObservationKey};
        let mut raw = Vec::new();
        io::stdin().take(16385).read_to_end(&mut raw)?;
        if raw.len() > 16384 {
            std::process::exit(2);
        }
        let (expected, actual): (ObservationKey, Observation) = serde_json::from_slice(&raw)?;
        let outcome = actual.current(&expected, 0, 30000);
        println!("{}", serde_json::to_string(&outcome)?);
        return Ok(());
    }
    let work = match Verified::receive(io::stdin().lock(), REGISTRY) {
        Ok(work) => work,
        Err(problem) => {
            eprintln!("{}", serde_json::to_string(&problem)?);
            std::process::exit(2);
        }
    };
    let mut out = io::stdout().lock();
    writeln!(out, "{}", work.id())?;
    work.send(out)
}
