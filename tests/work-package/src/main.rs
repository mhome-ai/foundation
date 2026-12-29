//! Test-only process boundary. The parent supplies a finite stdin stream.
use std::io::{self, Write};
use work_package_lab::{fixtures::REGISTRY, Verified};

fn main() -> io::Result<()> {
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
