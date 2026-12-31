//! Test-only bridge linked into the C control-service probe.
use core_api::{runtime_space::RuntimeSpacePolicy, RuntimeEnv};
use host_auth::authority::{
    appliance::{ApplianceHost, HostRequest, HostWorker},
    StateAccess,
};
use onboard_api::Identity;
use p256::{ecdsa::SigningKey, pkcs8::DecodePrivateKey};
use std::{
    ffi::{c_char, c_uint, c_void, CStr},
    path::PathBuf,
    slice,
    sync::Arc,
};

/// # Safety
/// Called with valid C strings and a borrowed ephemeral fixture key.
#[no_mangle]
pub unsafe extern "C" fn test_host_open(
    dir: *const c_char,
    base: *const c_char,
    der: *const u8,
    len: usize,
    screen_kid: *const c_char,
    init: i32,
) -> *mut HostWorker {
    let path = PathBuf::from(unsafe { CStr::from_ptr(dir) }.to_str().unwrap()).join("host");
    let base = unsafe { CStr::from_ptr(base) }.to_str().unwrap();
    assert!(base.starts_with("http://127.0.0.1:"));
    let key = SigningKey::from_pkcs8_der(unsafe { slice::from_raw_parts(der, len) }).unwrap();
    // Public fixture certificate only. The TLS peer owns the ephemeral key.
    if init == 1 {
        let cert = host_auth::tls::certificate_with_signer(Arc::new(key.clone())).unwrap();
        std::fs::write(path.parent().unwrap().join("fixture.pem"), cert).unwrap();
    }
    let screen = Identity {
        id: "fixture-pod".into(),
        key_id: unsafe { CStr::from_ptr(screen_kid) }
            .to_str()
            .unwrap()
            .into(),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let access = if init == 1 {
        StateAccess::Initialize
    } else {
        StateAccess::Open
    };
    let host = runtime
        .block_on(ApplianceHost::open(
            path,
            "fixture-host".into(),
            RuntimeEnv::Dev,
            base,
            Arc::new(key),
            access,
            move || Ok(screen.clone()),
        ))
        .unwrap();
    Box::into_raw(Box::new(HostWorker::new(host, runtime)))
}

/// # Safety
/// Same contract as HostWorker::call.
#[no_mangle]
pub unsafe extern "C" fn test_host_call(
    ctx: *mut c_void,
    op: c_uint,
    r: *const HostRequest,
) -> i32 {
    unsafe { HostWorker::call(ctx, op, r) }
}

/// # Safety
/// worker must be a live pointer from test_host_open, between calls.
#[no_mangle]
pub unsafe extern "C" fn test_host_ready(worker: *const HostWorker) -> i32 {
    match unsafe { &*worker }.authority().runtime_policy() {
        Ok(Some(RuntimeSpacePolicy::Single { space }))
            if space.space_id == "fictional-home" && space.tenant_id == "fictional-tenant" =>
        {
            1
        }
        Ok(None) => 0,
        Err(_) => -1,
        _ => panic!("unexpected Host access"),
    }
}

/// # Safety
/// Consume the unique worker pointer once, after all calls have returned.
#[no_mangle]
pub unsafe extern "C" fn test_host_close(worker: *mut HostWorker) {
    let worker = unsafe { Box::from_raw(worker) };
    let authority = worker.authority();
    drop(worker);
    assert!(authority.runtime_policy().is_err());
}
