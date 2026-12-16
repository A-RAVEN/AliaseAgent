//! Test-only loopback adapter. Compiled separately from the Windows release.
//! The real gateway, device store, listener and WebSocket permit still run.
use super::*;
const NAME: &str = "aliasagent-fixture.cpolar.cn";
const ORIGIN: &str = "https://aliasagent-fixture.cpolar.cn";
struct Port(PathBuf);
impl Drop for Port {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub(super) async fn run(
    core: &Core,
    port: u16,
    epoch: u64,
    code: &str,
    lost: Arc<Notify>,
) -> Result<(), &'static str> {
    if core.profile != "test" {
        return Err("test profile required");
    }
    let config =
        load(&core.root.join("mobile-fixture.json")).map_err(|_| "invalid mobile fixture")?;
    if config["origin"] != ORIGIN || config["tlsPort"] != 19466 {
        return Err("fixture endpoint mismatch");
    }
    let ca = fs::read(core.root.join("mobile-fixture-ca.pem")).map_err(|_| "missing fixture CA")?;
    let root = reqwest::Certificate::from_pem(&ca).map_err(|_| "invalid fixture CA")?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .tls_built_in_root_certs(false)
        .add_root_certificate(root)
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .resolve(NAME, std::net::SocketAddr::from(([127, 0, 0, 1], 19466)))
        .build()
        .map_err(|_| "fixture TLS initialization failed")?;
    let marker = Port(core.root.join("mobile-fixture-port"));
    let temp = marker.0.with_extension(format!("{}.tmp", new_id()));
    fs::write(&temp, format!("{port}\n"))
        .and_then(|_| fs::rename(temp, &marker.0))
        .map_err(|_| "fixture port publish failed")?;
    eprintln!("[fixture] waiting for trusted localhost relay, epoch={epoch} port={port}");
    let mut response = client
        .get(format!("{ORIGIN}/mobile-health"))
        .send()
        .await
        .map_err(|e| {
            eprintln!("[fixture] TLS request failed: {e:?}");
            "fixture health failed"
        })?;
    if response.status() != 200
        || response
            .remote_addr()
            .is_none_or(|addr| !addr.ip().is_loopback() || addr.port() != 19466)
    {
        return Err("unexpected fixture peer or status");
    }
    let mut bytes = vec![];
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "health response interrupted")?
    {
        if bytes.len() + chunk.len() > code.len() {
            return Err("oversized challenge");
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes != code.as_bytes() {
        return Err("health challenge mismatch");
    }
    {
        let mut g = core.mobile.inner.lock().unwrap();
        if g.epoch != epoch || !g.enabled {
            return Err("fixture superseded");
        }
        g.checked(core, "startup", Some(true));
        g.ready(core, ORIGIN.to_owned());
    }
    eprintln!("[fixture] trusted TLS and challenge verified, epoch={epoch}");
    lost.notified().await;
    Err("fixture listener lost")
}
