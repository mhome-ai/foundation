//! Local Windows Host endpoints shared by Host clients and managed Plugins.
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};
use std::{os::windows::io::AsRawHandle, path::Path};

/// Match the Host's existing location even when the launcher's path separators differ.
pub fn meowhost_named_pipe_name_for_workdir(workdir: &Path) -> Result<String> {
    let root = std::path::absolute(workdir)?;
    Ok(format!(
        r"\\.\pipe\meowhost-{}",
        URL_SAFE_NO_PAD.encode(Sha256::digest(root.to_string_lossy().as_bytes()))
    ))
}

/// Check the connected server against this installation's Host process before sending any request.
pub fn verify_meowhost_pipe_owner(workdir: &Path, pipe: &impl AsRawHandle) -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Owner {
        #[serde(rename = "processId")]
        process_id: u32,
    }

    let owner: Owner = serde_json::from_slice(&std::fs::read(
        workdir.join("run/meowhost/control-api.json"),
    )?)?;
    let mut actual = 0u32;
    // SAFETY: the caller retains the open pipe and actual is a writable DWORD.
    let ok = unsafe {
        windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId(
            pipe.as_raw_handle(),
            &mut actual,
        )
    };
    ensure!(
        ok != 0 && actual != 0 && actual == owner.process_id,
        "Host pipe process owner mismatch"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};

    #[test]
    fn host_names_preserve_the_launched_root() -> Result<()> {
        let root = Path::new(r"C:\Data\Meow Link\中文");
        let expected = format!(
            r"\\.\pipe\meowhost-{}",
            URL_SAFE_NO_PAD.encode(Sha256::digest(root.to_string_lossy().as_bytes()))
        );
        assert_eq!(meowhost_named_pipe_name_for_workdir(root)?, expected);
        assert_eq!(
            meowhost_named_pipe_name_for_workdir(Path::new("C:/Data/Meow Link/中文"))?,
            expected
        );
        assert_ne!(
            meowhost_named_pipe_name_for_workdir(&root.join("dev"))?,
            expected
        );
        Ok(())
    }

    #[tokio::test]
    async fn host_pipe_requires_a_matching_local_owner() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let name = meowhost_named_pipe_name_for_workdir(root)?;
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .create(&name)?;
        let client = ClientOptions::new().open(&name)?;
        server.connect().await?;
        let record = root.join("run/meowhost/control-api.json");
        std::fs::create_dir_all(record.parent().unwrap())?;
        assert!(verify_meowhost_pipe_owner(root, &client).is_err());
        for data in [
            "{}",
            "bad",
            r#"{"processId":0}"#,
            r#"{"processId":4294967296}"#,
        ] {
            std::fs::write(&record, data)?;
            assert!(verify_meowhost_pipe_owner(root, &client).is_err());
        }
        for id in [std::process::id() + 1, std::process::id()] {
            std::fs::write(&record, serde_json::json!({"processId": id}).to_string())?;
            assert_eq!(
                verify_meowhost_pipe_owner(root, &client).is_ok(),
                id == std::process::id()
            );
        }
        Ok(())
    }
}
