//! Local, same-user, same-session transport for the TLS broker. The signing
//! frame, semaphore limits, request deadlines and signer lifetime are shared.
use super::VERSION;
use crate::windows_security;
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr,
    time::{Duration, Instant},
};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::{
    Foundation::{ERROR_NO_DATA, ERROR_PIPE_BUSY},
    Storage::FileSystem::{ReadFile, SECURITY_IDENTIFICATION},
    System::{Pipes::*, RemoteDesktop::ProcessIdToSessionId, Threading::GetCurrentProcessId},
};

pub(super) fn pipe_name(path: &Path) -> Result<String> {
    ensure!(path.is_absolute(), "Host signing endpoint must be absolute");
    let dir = path
        .parent()
        .context("Host signing endpoint needs a parent")?;
    let file = path
        .file_name()
        .context("Host signing endpoint needs a name")?;
    let mut hash = Sha256::new();
    for unit in dir.canonicalize()?.join(file).as_os_str().encode_wide() {
        hash.update(unit.to_le_bytes());
    }
    Ok(format!(r"\\.\pipe\meow-host-tls-{:x}", hash.finalize()))
}

fn check_peer(stream: &impl AsRawHandle, server: bool) -> Result<()> {
    let handle = stream.as_raw_handle();
    let mut pid = 0;
    let (mut peer_session, mut our_session) = (0, 0);
    // SAFETY: the connected pipe remains open during these queries. Neither
    // identity is taken from the caller's request or from the pipe name.
    unsafe {
        let ok = if server {
            GetNamedPipeClientProcessId(handle, &mut pid)
        } else {
            GetNamedPipeServerProcessId(handle, &mut pid)
        };
        ensure!(
            ok != 0 && pid != 0 && windows_security::same_user_process(pid),
            "Host signing peer user mismatch"
        );
        ensure!(
            ProcessIdToSessionId(pid, &mut peer_session) != 0
                && ProcessIdToSessionId(GetCurrentProcessId(), &mut our_session) != 0
                && peer_session == our_session,
            "Host signing peer session mismatch"
        );
    }
    Ok(())
}

pub(super) struct PipeLease {
    _lock: File,
}

pub(super) struct Listener {
    name: String,
    server: NamedPipeServer,
}
impl Listener {
    fn create(name: &str, first: bool) -> Result<NamedPipeServer> {
        let mut security =
            windows_security::local_user_pipe_security().map_err(anyhow::Error::msg)?;
        // SAFETY: security owns the descriptor through CreateNamedPipe.
        Ok(unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(name, security.as_mut_ptr())?
        })
    }

    pub(super) fn bind(path: &Path) -> Result<(PipeLease, Self)> {
        let name = pipe_name(path)?;
        // Deny sharing while any outstanding signing work retains State,
        // including after cancellation of the accept loop.
        let mut lock_name = path.as_os_str().to_owned();
        lock_name.push(".lock");
        let lock = windows_security::exclusive_lease(Path::new(&lock_name))?;
        let server = Self::create(&name, true)?;
        Ok((PipeLease { _lock: lock }, Self { name, server }))
    }

    pub(super) async fn accept(&mut self) -> Result<Option<NamedPipeServer>> {
        let connected = self.server.connect().await;
        let stream = std::mem::replace(&mut self.server, Self::create(&self.name, false)?);
        if let Err(e) = connected {
            if e.raw_os_error() == Some(ERROR_NO_DATA as i32)
                || e.kind() == io::ErrorKind::BrokenPipe
            {
                return Ok(None);
            }
            return Err(e.into());
        }
        Ok(check_peer(&stream, true).ok().map(|_| stream))
    }
}

// rustls calls Signer synchronously. Use one bounded, nonblocking byte-mode
// exchange without re-entering the executor or replaying a submitted signature.
pub(super) fn request(path: &Path, hash: &[u8], deadline: Instant) -> Result<[u8; 64]> {
    let name = pipe_name(path)?;
    let wait = || -> Result<()> {
        ensure!(Instant::now() < deadline, "Host signing broker timed out");
        std::thread::sleep(Duration::from_millis(1));
        Ok(())
    };
    let mut stream = loop {
        ensure!(Instant::now() < deadline, "Host signing broker timed out");
        match OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(&name)
        {
            Ok(stream) => break stream,
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => wait()?,
            Err(e) => return Err(e.into()),
        }
    };
    check_peer(&stream, false)?;
    // SAFETY: valid pipe and mode pointer. The two optional outputs are unused.
    if unsafe {
        SetNamedPipeHandleState(
            stream.as_raw_handle(),
            &PIPE_NOWAIT,
            ptr::null(),
            ptr::null(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    let mut frame = vec![VERSION, hash.len() as u8];
    frame.extend_from_slice(hash);
    ensure!(Instant::now() < deadline, "Host signing broker timed out");
    stream.write_all(&frame)?;
    let mut raw = [0; 64];
    let mut read = 0;
    while read < raw.len() {
        // File::read maps both ERROR_NO_DATA and ERROR_BROKEN_PIPE to EOF.
        // Only the former means this PIPE_NOWAIT client should keep waiting.
        let mut received = 0;
        let remaining = &mut raw[read..];
        // SAFETY: this is a synchronous handle. The output slice (at most 64
        // bytes) and byte count stay writable for the duration of ReadFile.
        let ok = unsafe {
            ReadFile(
                stream.as_raw_handle(),
                remaining.as_mut_ptr(),
                remaining.len() as u32,
                &mut received,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_NO_DATA as i32) {
                wait()?;
                continue;
            }
            return Err(error).context("Host signing broker read failed");
        }
        ensure!(received != 0, "Host signing broker closed");
        read += received as usize;
    }
    ensure!(Instant::now() < deadline, "Host signing broker timed out");
    Ok(raw)
}
