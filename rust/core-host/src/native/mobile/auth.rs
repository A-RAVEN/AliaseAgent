use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

pub(super) fn secret() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}
pub(super) fn digest(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub(super) fn save(path: &Path, value: &Value) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.pending", new_id()));
    let mut file = File::create_new(&tmp)?;
    file.write_all(value.to_string().as_bytes())?;
    file.sync_data()?;
    drop(file);
    fs::rename(tmp, path)
}
#[derive(Default)]
pub(super) struct Credentials {
    pub devices: Value,
    pub origin: Option<String>,
    sessions: HashMap<String, (String, i64)>,
    pair: Option<(String, i64, usize)>,
    pub tickets: HashMap<u64, (String, String, i64)>,
}
impl Credentials {
    #[cfg(feature = "mobile-fixture")]
    pub(super) fn expire_session(&mut self, hash: &str) -> bool {
        if let Some((_, until)) = self.sessions.get_mut(hash) {
            *until = now_ms() - 1;
            return true;
        }
        false
    }
    pub fn bind(&mut self, origin: Option<String>) {
        self.origin = origin;
        self.sessions.clear();
        self.tickets.clear();
        self.pair = None;
    }
    pub fn list(&self) -> Vec<Value> {
        self.devices
            .as_object()
            .into_iter()
            .flat_map(|o| o.iter())
            .filter(|(_, v)| v["expires"].as_i64().unwrap_or(0) > now_ms())
            .map(|(id, v)| {
                json!({"id":id,"origin":v["origin"],"created":v["created"],"lastSeen":v["lastSeen"],
                "label":v["label"].as_str().unwrap_or("手机浏览器")})
            })
            .collect()
    }
    pub fn invitation_expiry(&self) -> Option<i64> {
        self.pair.as_ref().and_then(|(_, expires, attempts)| {
            (*expires > now_ms() && *attempts < 20).then_some(*expires)
        })
    }
    pub fn open(&mut self) -> RpcResult {
        let origin = self
            .origin
            .as_deref()
            .ok_or_else(|| RpcError::invalid("公网入口尚未就绪"))?;
        let code = secret();
        let expires = now_ms() + 120000;
        self.pair = Some((digest(&code), expires, 0));
        Ok(json!({"url":format!("{origin}/pair#{code}"),"expiresAt":expires}))
    }
    pub fn authorize(&self, hash: &str) -> Option<&str> {
        let origin = self.origin.as_deref()?;
        let (id, until) = self.sessions.get(hash)?;
        let device = &self.devices[id];
        (*until > now_ms() && device["origin"] == origin && device["expires"].as_i64()? > now_ms())
            .then_some(id)
    }
    #[cfg(test)]
    pub fn exchange(
        &mut self,
        path: &Path,
        code: &str,
        agent: &str,
    ) -> Option<(String, Option<String>)> {
        self.exchange_checked(path, code, agent).unwrap()
    }
    pub fn exchange_checked(
        &mut self,
        path: &Path,
        code: &str,
        agent: &str,
    ) -> io::Result<Option<(String, Option<String>)>> {
        let origin = self.origin.as_deref().ok_or(io::ErrorKind::NotConnected)?;
        let Some((hash, until, failed)) = self.pair.as_mut() else {
            return Ok(None);
        };
        if *failed >= 20 || *until <= now_ms() {
            return Ok(None);
        }
        if digest(code) != *hash {
            *failed += 1;
            return Ok(None);
        }
        let label = [
            ("Android", "Android 手机"),
            ("iPhone", "iPhone"),
            ("iPad", "iPad"),
            ("Windows", "Windows 浏览器"),
        ]
        .into_iter()
        .find(|(ua, _)| agent.contains(ua))
        .map_or("手机浏览器", |(_, s)| s);
        let device = secret();
        let id = secret()[..16].to_string();
        let mut next = self.devices.clone();
        next.as_object_mut()
            .ok_or(io::ErrorKind::InvalidData)?
            .retain(|_, v| v["expires"].as_i64().unwrap_or(0) > now_ms());
        next[&id] = json!({"label":label,"origin":origin,"created":now_ms(),"lastSeen":now_ms(),
            "expires":now_ms()+90*86400000i64,"digest":digest(&device)});
        save(path, &next)?;
        self.pair = None;
        self.devices = next;
        Ok(Some((self.issue(id), Some(device))))
    }
    #[cfg(test)]
    pub fn renew(&mut self, path: &Path, device: &str) -> Option<(String, Option<String>)> {
        self.renew_checked(path, device).ok().flatten()
    }
    pub fn renew_checked(
        &mut self,
        path: &Path,
        device: &str,
    ) -> io::Result<Option<(String, Option<String>)>> {
        if device.len() != 43 {
            return Ok(None);
        }
        let origin = self.origin.as_deref().ok_or(io::ErrorKind::NotConnected)?;
        let hash = digest(device);
        let devices = self.devices.as_object().ok_or(io::ErrorKind::InvalidData)?;
        let Some((id, record)) = devices.iter().find(|(_, v)| v["digest"] == hash) else {
            return Ok(None);
        };
        if record["origin"] != origin {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if record["expires"]
            .as_i64()
            .ok_or(io::ErrorKind::InvalidData)?
            <= now_ms()
        {
            return Ok(None);
        }
        let id = id.to_owned();
        let mut next = self.devices.clone();
        next[&id]["lastSeen"] = json!(now_ms());
        save(path, &next)?;
        self.devices = next;
        Ok(Some((self.issue(id), None)))
    }
    fn issue(&mut self, id: String) -> String {
        self.sessions.retain(|_, (_, t)| *t > now_ms());
        let token = secret();
        self.sessions
            .insert(digest(&token), (id, now_ms() + 1800000));
        token
    }
    pub fn revoke(&mut self, path: &Path, id: &str) -> Result<(), RpcError> {
        let mut next = self.devices.clone();
        next.as_object_mut()
            .ok_or_else(|| RpcError::invalid("设备记录无效"))?
            .remove(id);
        save(path, &next)?;
        self.devices = next;
        self.sessions.retain(|_, (d, _)| d != id);
        Ok(())
    }
    pub fn permit(&mut self, id: u64, hash: &str) -> Option<String> {
        self.authorize(hash)?;
        self.tickets.retain(|_, (_, _, until)| *until > now_ms());
        if self.tickets.len() >= 128 || self.tickets.contains_key(&id) {
            return None;
        }
        let token = secret();
        self.tickets
            .insert(id, (token.clone(), hash.to_string(), now_ms() + 10000));
        Some(token)
    }
    pub fn consume(&mut self, id: u64, token: &str) -> Option<String> {
        let (want, hash, until) = self.tickets.remove(&id)?;
        if want != token || until <= now_ms() {
            return None;
        }
        self.authorize(&hash)?;
        Some(hash)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn renewal_http_contract_distinguishes_failure_and_reissue() {
        let dir = env::temp_dir().join(new_id());
        fs::create_dir_all(&dir).unwrap();
        let core = crate::native::fixture::core(&dir);
        let file = folder(&core).join("devices.json");
        let (session, device, id) = {
            let mut g = core.mobile.inner.lock().unwrap();
            g.enabled = true;
            g.epoch = 1;
            g.trace.phase = "ready";
            g.auth.devices = json!({});
            g.auth.bind(Some("https://fixture.invalid".into()));
            let invite = g.auth.open().unwrap();
            let code = invite["url"].as_str().unwrap().split_once('#').unwrap().1;
            let (session, device) = g.auth.exchange(&file, code, "Android").unwrap();
            let id = g.auth.authorize(&digest(&session)).unwrap().to_owned();
            (session, device.unwrap(), id)
        };
        let mut meta = json!({"path":"/pair/renew","epoch":1,"headers":[["host","fixture.invalid"],["origin","https://fixture.invalid"],["cookie",format!("__Host-aa_device={device}; __Host-aa_session={session}")]]});
        let active = handle_inner(&core, "mobile", "POST", &meta, &[])
            .await
            .unwrap();
        assert_eq!(active.status, 204);
        assert!(active.cookies.is_empty());
        {
            let mut g = core.mobile.inner.lock().unwrap();
            assert!(g.trace.renewal_attempt.is_some() && g.trace.renewal.is_none());
            g.auth.sessions.get_mut(&digest(&session)).unwrap().1 = now_ms() - 1;
        }
        // Make the destination unwritable without changing the device grant.
        fs::rename(&file, file.with_extension("backup")).unwrap();
        fs::create_dir(&file).unwrap();
        let failed = handle_inner(&core, "mobile", "POST", &meta, &[])
            .await
            .unwrap();
        assert_eq!(failed.status, 503);
        assert!(
            failed.cookies.is_empty() && core.mobile.inner.lock().unwrap().trace.renewal.is_none()
        );
        fs::remove_dir(&file).unwrap();
        fs::rename(file.with_extension("backup"), &file).unwrap();
        let renewed = handle_inner(&core, "mobile", "POST", &meta, &[])
            .await
            .unwrap();
        assert_eq!(renewed.status, 204);
        assert_eq!(renewed.cookies.len(), 1);
        let at = core.mobile.inner.lock().unwrap().trace.renewal.unwrap();
        meta["epoch"] = json!(0);
        assert_eq!(
            handle_inner(&core, "mobile", "POST", &meta, &[])
                .await
                .unwrap()
                .status,
            403
        );
        meta["epoch"] = json!(1);
        core.mobile
            .inner
            .lock()
            .unwrap()
            .auth
            .revoke(&file, &id)
            .unwrap();
        let denied = handle_inner(&core, "mobile", "POST", &meta, &[])
            .await
            .unwrap();
        assert_eq!(denied.status, 401);
        assert_eq!(denied.body, b"pairing_required");
        assert!(denied.cookies.is_empty());
        assert_eq!(core.mobile.inner.lock().unwrap().trace.renewal, Some(at));
        drop(core);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn expired_session_denies_pending_grants_but_only_its_device_needs_renewal() {
        let dir = env::temp_dir().join(new_id());
        let path = dir.join("devices.json");
        let mut auth = Credentials {
            devices: json!({}),
            ..Default::default()
        };
        auth.bind(Some("https://test.invalid".to_owned()));
        let register = |a: &mut Credentials| {
            let qr = a.open().unwrap();
            let code = qr["url"].as_str().unwrap().split_once('#').unwrap().1;
            let (token, device) = a.exchange(&path, code, "Android").unwrap();
            (digest(token), device.unwrap())
        };
        let (first, device) = register(&mut auth);
        let (second, _) = register(&mut auth);
        let grant = auth.permit(1, &first).unwrap();
        let id = auth.authorize(&first).unwrap().to_owned();
        auth.sessions.get_mut(&first).unwrap().1 = now_ms() - 1;
        assert!(auth.consume(1, &grant).is_none());
        assert!(auth.authorize(&first).is_none());
        assert!(auth.authorize(&second).is_some());
        let before = auth.devices.clone();
        assert!(auth.renew_checked(&path.join("invalid"), &device).is_err());
        assert_eq!(auth.devices, before);
        let renewed = digest(auth.renew(&path, &device).unwrap().0);
        assert_eq!(auth.authorize(&renewed), Some(id.as_str()));
        auth.devices[&id]["expires"] = json!(now_ms() - 1);
        assert!(auth.renew(&path, &device).is_none());
        assert!(auth.authorize(&renewed).is_none());
        assert!(auth.authorize(&second).is_some());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn device_survives_restart_but_grants_do_not() {
        let dir = env::temp_dir().join(new_id());
        let path = dir.join("devices.json");
        let mut auth = Credentials {
            devices: json!({}),
            ..Default::default()
        };
        auth.bind(Some("https://test.invalid".to_string()));
        let qr = auth.open().unwrap();
        let code = qr["url"].as_str().unwrap().split_once('#').unwrap().1;
        assert_eq!(auth.invitation_expiry(), qr["expiresAt"].as_i64());
        fs::create_dir_all(&dir).unwrap();
        let blocked = dir.join("blocked");
        fs::write(&blocked, "test").unwrap();
        assert!(
            auth.exchange_checked(&blocked.join("devices"), code, "Android")
                .is_err()
        );
        assert_eq!(auth.invitation_expiry(), qr["expiresAt"].as_i64());
        assert!(auth.list().is_empty());
        fs::remove_file(&blocked).unwrap();
        let (ticket, Some(device)) = auth.exchange(&path, code, "Android").unwrap() else {
            panic!()
        };
        assert_eq!(auth.invitation_expiry(), None);
        assert!(auth.exchange(&path, code, "Android").is_none());
        assert!(!fs::read_to_string(&path).unwrap().contains(&device));
        let session = digest(ticket);
        let permit = auth.permit(44, &session).unwrap();
        assert!(auth.consume(43, &permit).is_none());
        assert_eq!(auth.consume(44, &permit), Some(session.clone()));
        assert!(auth.consume(44, &permit).is_none());
        let mut restored = Credentials {
            devices: serde_json::from_slice(&fs::read(&path).unwrap()).unwrap(),
            ..Default::default()
        };
        restored.bind(Some("https://other.invalid".to_string()));
        assert!(restored.renew(&path, &device).is_none());
        restored.bind(auth.origin.clone());
        assert!(restored.authorize(&session).is_none());
        let new = digest(restored.renew(&path, &device).unwrap().0);
        let id = restored.authorize(&new).unwrap().to_owned();
        restored.revoke(&path, &id).unwrap();
        assert!(restored.authorize(&new).is_none());
        assert!(restored.renew(&path, &device).is_none());
        fs::remove_file(&path).unwrap();
        fs::remove_dir(&dir).unwrap();
    }
}
