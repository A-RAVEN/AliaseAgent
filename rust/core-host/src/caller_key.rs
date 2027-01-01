//! Shared by the local CLI and core. No bearer key crosses the socket.
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

#[cfg(all(test, windows))]
fn test_store() -> &'static std::sync::Mutex<std::collections::HashMap<String, [u8; 32]>> {
    static STORE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, [u8; 32]>>,
    > = std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

#[cfg(windows)]
fn local(profile: &str, id: &str, create: bool) -> Option<[u8; 32]> {
    use windows_sys::Win32::Security::Credentials::*;
    uuid::Uuid::parse_str(id).ok()?;
    #[cfg(test)]
    if profile == "test" {
        let key_name = format!("AliasAgent/{profile}/participant/{id}");
        let mut guard = test_store().lock().unwrap();
        if create {
            let key = rand::random::<[u8; 32]>();
            guard.insert(key_name, key);
            return Some(key);
        }
        return guard.get(&key_name).copied();
    }
    let mut target: Vec<u16> = format!("AliasAgent/{profile}/participant/{id}\0")
        .encode_utf16()
        .collect();
    if create {
        let mut key = rand::random::<[u8; 32]>();
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            CredentialBlobSize: 32,
            CredentialBlob: key.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // All input buffers remain live through the synchronous call.
        return (unsafe { CredWriteW(&cred, 0) } != 0).then_some(key);
    }
    let mut ptr = std::ptr::null_mut();
    // The credential and its blob belong to one CredRead allocation.
    unsafe {
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 || ptr.is_null() {
            return None;
        }
        let value = if (*ptr).CredentialBlobSize == 32 && !(*ptr).CredentialBlob.is_null() {
            std::slice::from_raw_parts((*ptr).CredentialBlob, 32)
                .try_into()
                .ok()
        } else {
            None
        };
        CredFree(ptr.cast());
        value
    }
}
#[cfg(not(windows))]
fn local(_: &str, _: &str, _: bool) -> Option<[u8; 32]> {
    None
}

fn mac(
    profile: &str,
    id: &str,
    challenge: &str,
    action: &str,
    params: &Value,
) -> Option<Hmac<Sha256>> {
    let key = local(profile, id, false)?;
    let mut tag = Hmac::<Sha256>::new_from_slice(&key).ok()?;
    tag.update(
        json!([
            "aliasagent.participant.v1",
            profile,
            id,
            challenge,
            action,
            params
        ])
        .to_string()
        .as_bytes(),
    );
    Some(tag)
}
#[allow(dead_code)]
pub fn create(profile: &str, id: &str) -> bool {
    local(profile, id, true).is_some()
}
#[allow(dead_code)]
pub fn sign(profile: &str, id: &str, nonce: &str, action: &str, p: &Value) -> Option<String> {
    Some(STANDARD.encode(mac(profile, id, nonce, action, p)?.finalize().into_bytes()))
}
#[allow(dead_code)]
pub fn verify(profile: &str, id: &str, nonce: &str, action: &str, p: &Value, proof: &str) -> bool {
    let Ok(raw) = STANDARD.decode(proof) else {
        return false;
    };
    mac(profile, id, nonce, action, p).is_some_and(|m| m.verify_slice(&raw).is_ok())
}

pub fn root_tag(root: &std::path::Path) -> String {
    use sha2::Digest;
    let path = root.canonicalize().unwrap_or_else(|_| root.to_owned());
    format!(
        "{:x}",
        Sha256::digest(path.to_string_lossy().to_lowercase().as_bytes())
    )
}
