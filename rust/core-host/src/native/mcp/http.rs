use super::{protocol::Failure, *};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::{
    Client, Url,
    header::{HeaderMap, HeaderName, HeaderValue},
};

pub(super) struct Streamable {
    client: Client,
    url: Url,
    headers: HeaderMap,
    session: Option<HeaderValue>,
}

fn encode(value: &str) -> String {
    let sentinel = value.starts_with("=?base64?") && value.ends_with("?=") && value.len() > 11;
    if !sentinel && value.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return value.into();
    }
    format!("=?base64?{}?=", STANDARD.encode(value.as_bytes()))
}

fn http_error(e: reqwest::Error) -> Failure {
    Failure {
        // A connection timeout is not an elapsed user-specified tools/call limit.
        message: format!("HTTP 请求失败 {}", e.without_url()),
        ..Default::default()
    }
}

#[derive(Default)]
struct EventStream {
    line: Vec<u8>,
    data: Vec<u8>,
    cr: bool,
}
impl EventStream {
    fn push(&mut self, chunk: &[u8], id: u64) -> Result<Option<Value>, Failure> {
        for &b in chunk {
            let cr = self.cr;
            self.cr = b == b'\r';
            if cr && b == b'\n' {
                continue;
            }
            if !matches!(b, b'\r' | b'\n') {
                if self.line.len() + self.data.len() >= 256 * 1024 * 1024 {
                    return Err(Failure::new("HTTP SSE 消息超出大小限制"));
                }
                self.line.push(b);
                continue;
            }
            if self.line.is_empty() {
                if let Ok(v) = serde_json::from_slice::<Value>(&self.data)
                    && v["id"] == id
                    && v["method"].is_null()
                {
                    return Ok(Some(v));
                }
                self.data.clear();
            } else if let Some(bytes) = self.line.strip_prefix(b"data:") {
                self.data
                    .extend_from_slice(bytes.strip_prefix(b" ").unwrap_or(bytes));
                self.data.push(b'\n');
            }
            self.line.clear();
        }
        Ok(None)
    }
}

impl Streamable {
    pub fn new(config: &Value, connect: Duration) -> Result<Self, String> {
        let url =
            Url::parse(config["url"].as_str().unwrap()).map_err(|_| "无效的 HTTP 服务地址")?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err("仅支持 http 和 https 地址".into());
        }
        let mut headers = HeaderMap::new();
        if let Some(map) = config["headers"].as_object() {
            for (k, v) in map {
                let name =
                    HeaderName::from_bytes(k.as_bytes()).map_err(|_| "无效的 HTTP 请求头名")?;
                let mut val = HeaderValue::from_str(v.as_str().unwrap())
                    .map_err(|_| "无效的 HTTP 请求头值")?;
                val.set_sensitive(true);
                headers.insert(name, val);
            }
        }
        headers.insert(
            "accept",
            HeaderValue::from_static("application/json, text/event-stream"),
        );
        headers.insert("content-type", HeaderValue::from_static("application/json"));
        let client = Client::builder()
            .connect_timeout(connect)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|e| http_error(e).message)?;
        Ok(Self {
            client,
            url,
            headers,
            session: None,
        })
    }
    fn request_headers(&self, request: &Value, version: &'static str) -> HeaderMap {
        let mut headers = self.headers.clone();
        if !version.is_empty() {
            headers.insert("mcp-protocol-version", HeaderValue::from_static(version));
        }
        if version == protocol::MODERN {
            let method = request["method"].as_str().unwrap();
            headers.insert("mcp-method", HeaderValue::from_str(method).unwrap());
            if method == "tools/call"
                && let Some(name) = request["params"]["name"].as_str()
            {
                headers.insert("mcp-name", HeaderValue::from_str(&encode(name)).unwrap());
            }
        } else if let Some(session) = &self.session {
            headers.insert("mcp-session-id", session.clone());
        }
        headers
    }
    pub async fn send(&mut self, req: &Value, version: &'static str) -> Result<Value, Failure> {
        let headers = self.request_headers(req, version);
        let mut response = self
            .client
            .post(self.url.clone())
            .headers(headers)
            .json(req)
            .send()
            .await
            .map_err(http_error)?;
        // These headers alone settle the request. Do not keep waiting for
        // a streaming error body or adopt a rejected session identifier.
        let status = response.status();
        if matches!(status.as_u16(), 401 | 403 | 404) {
            return Err(Failure {
                message: format!("HTTP {status}"),
                status: Some(status.as_u16()),
                ..Default::default()
            });
        }
        if let Some(id) = response
            .headers()
            .get("mcp-session-id")
            .filter(|v| !v.is_empty())
        {
            self.session = Some(id.clone());
        }
        let Some(id) = req["id"].as_u64() else {
            return if status.is_success() {
                Ok(Value::Null)
            } else {
                Err(Failure::new(format!("HTTP {status}")))
            };
        };
        if status.as_u16() == 202 {
            return Err(Failure::new("HTTP 202，服务端没有返回 JSON-RPC 结果"));
        }
        let sse = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').next())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("text/event-stream"));
        let mut events = EventStream::default();
        let mut body = vec![];
        while let Some(chunk) = response.chunk().await.map_err(http_error)? {
            if status.is_success() && sse {
                if let Some(v) = events.push(&chunk, id)? {
                    return Ok(v);
                }
            } else {
                if body.len() + chunk.len() > 256 * 1024 * 1024 {
                    return Err(Failure::new("HTTP 响应超出大小限制"));
                }
                body.extend_from_slice(&chunk);
            }
        }
        let parsed = serde_json::from_slice::<Value>(&body)
            .ok()
            .filter(Value::is_object);
        if !status.is_success() {
            if let Some(mut v) = parsed.filter(|v| v["error"].is_object()) {
                if v["id"].is_null() {
                    v["id"] = json!(id)
                }
                return Ok(v);
            }
            return Err(Failure {
                message: format!("HTTP {status}"),
                status: Some(status.as_u16()),
                ..Default::default()
            });
        }
        parsed.ok_or_else(|| {
            Failure::new(if sse {
                "SSE 结束，未收到对应响应"
            } else {
                "HTTP 响应不是 JSON 对象"
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_stream_matches_only_the_expected_id_across_utf8_and_crlf_splits() {
        let s = ":hi\r\ndata: {\"id\":1}\r\n\r\ndata: {\"id\":2,\r\ndata: \"result\":{\"text\":\"明\"}}\r\n\r\n";
        let mut stream = EventStream::default();
        let mut values = vec![];
        for b in s.bytes() {
            if let Some(v) = stream.push(&[b], 2).unwrap() {
                values.push(v)
            }
        }
        assert_eq!(values, vec![json!({"id":2,"result":{"text":"明"}})]);
    }
    #[test]
    fn name_header_encodes_unicode_and_literal_sentinels() {
        assert_eq!(encode("ok name"), "ok name");
        assert_eq!(encode("雪"), "=?base64?6Zuq?=");
        assert_ne!(encode("=?base64?6Zuq?="), "=?base64?6Zuq?=");
        assert!(!encode("a\r\nb").contains('\r'));
    }
}
