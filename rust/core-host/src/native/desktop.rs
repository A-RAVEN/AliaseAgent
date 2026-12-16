//! Only a source dev worker launched independently of the desktop can be attached.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::Sha256;

// This handle is created and owned by the desktop for this single launch.
// Standalone workers do not have a waiting shell.
#[cfg(windows)]
pub(super) fn signal_shutdown(generation: &str) {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent},
    };
    let name: Vec<u16> = format!("Local\\AliasAgent.CoreShutdown.{generation}\0")
        .encode_utf16()
        .collect();
    // SAFETY: the name is NUL-terminated and the handle is closed exactly once.
    unsafe {
        let handle = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if !handle.is_null() {
            if SetEvent(handle) == 0 {
                eprintln!("[rust-worker] shutdown event failed: {}", io::Error::last_os_error());
            } else {
                eprintln!("[rust-worker] desktop shutdown signalled");
            }
            CloseHandle(handle);
        }
    }
}

pub(super) struct Attachment {
    key: [u8; 32],
    path: PathBuf,
}

impl Attachment {
    pub fn publish(root: &Path, config: &Path, program: &Path, port: u16) -> io::Result<Self> {
        let key = rand::random::<[u8; 32]>();
        let path = root.join("core.desktop.json");
        let record = json!({"key":STANDARD.encode(key),"port":port,"pid":std::process::id(),
            "config":config,"webRoot":program.join("web/dist")});
        let pending = root.join(format!("core.desktop.{}.tmp", new_id()));
        let mut file = File::create_new(&pending)?;
        let result = (|| {
            file.write_all(record.to_string().as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&pending, &path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&pending);
        }
        result?;
        Ok(Self { key, path })
    }

    pub fn proof(&self, challenge: &str) -> Option<String> {
        if challenge.len() != 64
            || !challenge
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))
        {
            return None;
        }
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.key).ok()?;
        mac.update(challenge.as_bytes());
        Some(STANDARD.encode(mac.finalize().into_bytes()))
    }
}
impl Drop for Attachment {
    fn drop(&mut self) {
        // Released under the profile lock, before a new instance can publish.
        if let Err(err) = fs::remove_file(&self.path) {
            eprintln!("[rust-worker] cannot remove desktop record: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standalone_proof_is_fresh_and_matches_record() {
        let dir = env::temp_dir().join(new_id());
        fs::create_dir(&dir).unwrap();
        let challenge = "AD".repeat(32);
        let path = dir.join("core.desktop.json");
        let old = {
            let proof = Attachment::publish(&dir, &dir.join("config.json"), &dir, 12345).unwrap();
            let record: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(record["pid"], std::process::id());
            assert_eq!(record["port"], 12345);
            assert!(proof.proof(&challenge.to_lowercase()).is_none());
            assert!(proof.proof("A").is_none());
            let response = proof.proof(&challenge).unwrap();
            let mut verifier = Hmac::<Sha256>::new_from_slice(
                &STANDARD.decode(record["key"].as_str().unwrap()).unwrap(),
            )
            .unwrap();
            verifier.update(challenge.as_bytes());
            verifier
                .verify_slice(&STANDARD.decode(&response).unwrap())
                .unwrap();
            response
        };
        assert!(!path.exists());
        let next = Attachment::publish(&dir, &dir.join("config.json"), &dir, 12345).unwrap();
        assert_ne!(next.proof(&challenge).unwrap(), old);
        drop(next);
        fs::remove_dir(dir).unwrap();
    }
}
