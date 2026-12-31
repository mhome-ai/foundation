//! In-process ABI for meow_onboard/host.h. No wire command exposes this port.
use super::{hub::Progress, ApplianceHost, VerifyingKey};
use crate::authority::Authority;
use anyhow::{ensure, Context, Result};
use onboard_api::{Plan, Product};
use std::{
    ffi::{c_char, c_uint, c_void, CStr},
    panic::{catch_unwind, AssertUnwindSafe},
    slice, str,
    sync::Arc,
};

const INSPECT: c_uint = 1;
const REGISTER: c_uint = 2;
const READY: c_uint = 3;
const WAIT: c_uint = 4;
const STOP: c_uint = 5;
const CLEAR: c_uint = 6;
const HUB: c_uint = 7;
const MISSING: i32 = 2;
const PENDING: i32 = 3;
const LOCAL: i32 = 4;
const ACTIVE: i32 = 5;
const BLOCKED: i32 = -9;

#[repr(C)]
pub struct HostRequest {
    product_json: *const c_char,
    plan_json: *const c_char,
    proof: *const u8,
    points: *const u8,
    proof_size: usize,
    key_count: usize,
    utc_ms: Option<unsafe extern "C" fn(*mut c_void) -> u64>,
    clock: *mut c_void,
    core_port: u16,
    known_hub: *const c_char,
    observed_hub: *mut c_char,
}

/// The native device loop and this port run on the same serialized thread,
/// outside async tasks. A current-thread runtime is sufficient for registration.
pub struct HostWorker {
    host: ApplianceHost,
    runtime: tokio::runtime::Runtime,
}

impl HostWorker {
    pub fn new(host: ApplianceHost, runtime: tokio::runtime::Runtime) -> Self {
        Self { host, runtime }
    }

    pub fn authority(&self) -> Arc<Authority> {
        self.host.authority()
    }

    /// Synchronous mo_host_port.call. Only the trusted local engine can
    /// publish a confirmed role. Never retain the request or expose proofs.
    ///
    /// # Safety
    /// context exclusively borrows a live HostWorker for this call. request
    /// must follow host.h (including NUL strings, lengths and live clock).
    /// The clock must not reenter the worker.
    pub unsafe extern "C" fn call(
        context: *mut c_void,
        op: c_uint,
        request: *const HostRequest,
    ) -> i32 {
        let Some(worker) = (unsafe { context.cast::<Self>().as_mut() }) else {
            return BLOCKED;
        };
        match catch_unwind(AssertUnwindSafe(|| unsafe { worker.apply(op, request) })) {
            Ok(Ok(code)) => code,
            _ => {
                let _ = worker.host.suspend();
                BLOCKED
            }
        }
    }

    unsafe fn apply(&mut self, op: c_uint, request: *const HostRequest) -> Result<i32> {
        if op == STOP || op == CLEAR {
            self.host.suspend()?;
            if op == CLEAR {
                self.host.clear_for_reset()?;
            }
            return Ok(0);
        }
        let r = unsafe { request.as_ref() }.context("missing Host request")?;
        ensure!(!r.product_json.is_null(), "missing product");
        let product: Product =
            serde_json::from_slice(unsafe { CStr::from_ptr(r.product_json) }.to_bytes())?;
        let plan: Option<Plan> = if r.plan_json.is_null() {
            None
        } else {
            Some(serde_json::from_slice(
                unsafe { CStr::from_ptr(r.plan_json) }.to_bytes(),
            )?)
        };
        match op {
            INSPECT => {
                if !self.host.inspect(&product, plan.as_ref())? {
                    return Ok(MISSING);
                }
            }
            WAIT => self.host.publish(&product, None)?,
            READY => self
                .host
                .publish(&product, Some(plan.as_ref().context("missing ready plan")?))?,
            REGISTER | HUB => {
                let plan = plan.context("missing registration plan")?;
                let now = r.utc_ms.context("missing issuer clock")?;
                ensure!(
                    !r.proof.is_null()
                        && (1..=8192).contains(&r.proof_size)
                        && !r.points.is_null()
                        && (1..=8).contains(&r.key_count),
                    "invalid registration input"
                );
                let proof =
                    str::from_utf8(unsafe { slice::from_raw_parts(r.proof, r.proof_size) })?;
                let keys = unsafe { slice::from_raw_parts(r.points, r.key_count * 65) }
                    .chunks_exact(65)
                    .map(VerifyingKey::from_sec1_bytes)
                    .collect::<Result<Vec<_>, _>>()?;
                let registrar = self.host.registrar()?;
                ensure!(registrar.product == product, "installed product changed");
                let clock = || Ok(unsafe { now(r.clock) });
                if op == REGISTER {
                    self.runtime
                        .block_on(registrar.register(&plan, proof, &keys, clock))?;
                } else {
                    ensure!(!r.observed_hub.is_null(), "missing Hub output");
                    let known = if r.known_hub.is_null() {
                        None
                    } else {
                        Some(unsafe { CStr::from_ptr(r.known_hub) }.to_str()?)
                    };
                    let result = self.runtime.block_on(registrar.drive_hub(
                        &plan,
                        proof,
                        &keys,
                        clock,
                        r.core_port,
                        known,
                    ));
                    let (code, id) = match result {
                        Ok(Progress::Pending) => return Ok(PENDING),
                        Ok(Progress::Local(id)) => (LOCAL, id),
                        Ok(Progress::Active(id)) => (ACTIVE, id),
                        // A failed Hub exchange doesn't revoke a confirmed Host.
                        Err(_) => return Ok(BLOCKED),
                    };
                    ensure!(
                        (1..=64).contains(&id.len()) && !id.as_bytes().contains(&0),
                        "bad Hub identity"
                    );
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            id.as_ptr(),
                            r.observed_hub.cast::<u8>(),
                            id.len(),
                        );
                        *r.observed_hub.add(id.len()) = 0;
                    }
                    return Ok(code);
                }
            }
            _ => anyhow::bail!("unknown Host operation"),
        }
        Ok(0)
    }
}
