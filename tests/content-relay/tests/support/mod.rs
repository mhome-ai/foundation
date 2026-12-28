//! A single pre-authorized pair. No directory, general destination, or public listener.
//! Admission represents the result of control-plane authorization, never a client DTO.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{sleep_until, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    App,
    Hub,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Admission {
    pub role: Role,
    pub pair: &'static str,
}

pub struct Lease {
    pub pair: &'static str,
    pub deadline: Instant,
    pub limit: u64,
    pub revoked: CancellationToken,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    NotPaired,
    Expired,
    Revoked,
    Limit,
    Closed,
}

#[derive(Debug)]
pub struct Report {
    pub stop: Stop,
    pub to_app: u64,
    pub to_hub: u64,
}

#[derive(Default)]
struct Meter {
    to_app: AtomicU64,
    to_hub: AtomicU64,
}

impl Lease {
    // Consuming the lease models one use. Production must redeem both credentials
    // against the same authoritative pairing, including across service instances.
    pub async fn bridge(
        self,
        (app_id, app): (Admission, TcpStream),
        (hub_id, hub): (Admission, TcpStream),
    ) -> Report {
        let meter = Meter::default();
        let remaining = AtomicU64::new(self.limit);
        let (app_read, app_write) = app.into_split();
        let (hub_read, hub_write) = hub.into_split();
        let stop = if app_id.role != Role::App
            || hub_id.role != Role::Hub
            || app_id.pair != self.pair
            || hub_id.pair != self.pair
        {
            Stop::NotPaired
        } else if self.deadline <= Instant::now() {
            Stop::Expired
        } else if self.limit == 0 {
            Stop::Limit
        } else {
            tokio::select! {
                biased;
                _ = self.revoked.cancelled() => Stop::Revoked,
                _ = sleep_until(self.deadline) => Stop::Expired,
                result = pump(app_read, hub_write, &remaining, &meter.to_hub) => result,
                result = pump(hub_read, app_write, &remaining, &meter.to_app) => result,
            }
        };
        Report {
            stop,
            to_app: meter.to_app.load(Relaxed),
            to_hub: meter.to_hub.load(Relaxed),
        }
    }
}

// The only data-plane operation. Reserve from one bidirectional allowance before
// writing and count actual writes. A stalled peer cannot grow the buffer.
async fn pump(
    mut from: tokio::net::tcp::OwnedReadHalf,
    mut to: tokio::net::tcp::OwnedWriteHalf,
    remaining: &AtomicU64,
    written: &AtomicU64,
) -> Stop {
    let mut buf = [0u8; 8192];
    loop {
        let n = match from.read(&mut buf).await {
            Err(_) | Ok(0) => return Stop::Closed,
            Ok(n) => n as u64,
        };
        let available = remaining
            .fetch_update(Relaxed, Relaxed, |left| Some(left.saturating_sub(n)))
            .unwrap();
        let mut data = &buf[..n.min(available) as usize];
        while !data.is_empty() {
            let Ok(count @ 1..) = to.write(data).await else {
                return Stop::Closed;
            };
            written.fetch_add(count as u64, Relaxed);
            data = &data[count..];
        }
        if n >= available {
            return Stop::Limit;
        }
    }
}

// Both endpoints dial out. Hand the relay only its accepted sockets. No end
// in this test can supply a destination address to the relay.
pub async fn outbound() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = TcpStream::connect(listener.local_addr().unwrap())
        .await
        .unwrap();
    let (relay, _) = listener.accept().await.unwrap();
    (endpoint, relay)
}
