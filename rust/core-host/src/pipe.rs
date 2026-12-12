use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};
use tokio::io::{AsyncBufRead, AsyncBufReadExt};

// One 32 MiB image expands to 42.67 MiB in Base64, before its JSON-RPC envelope.
pub const MAX_TEXT: usize = 48 * 1024 * 1024;
const MAX_LINE: usize = 256 * 1024 * 1024;
pub const CHUNK: usize = 64 * 1024;
pub const META: usize = 16 * 1024;
pub const CREDITS: usize = 2;

pub fn fits_text_frame(text: &str) -> bool {
    // The pipe adds a second layer of JSON escaping. Budget for the envelope
    // before allocating the serialized line, even for malformed client JSON.
    const TEXT_LIMIT: usize = MAX_LINE - 128;
    if text.len() <= TEXT_LIMIT / 6 {
        return true;
    }
    let mut encoded = text.len();
    for byte in text.bytes() {
        encoded += match byte {
            b'"' | b'\\' | b'\t' | b'\n' | b'\r' | 8 | 12 => 1,
            0..=31 => 5,
            _ => 0,
        };
        if encoded > TEXT_LIMIT {
            return false;
        }
    }
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerExecutionReady {
    pub version: u32,
    pub generation: String,
    pub profile: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum WorkerFrame {
    #[serde(rename = "execution.command")]
    ExecutionCommand {
        generation: String,
        run: String,
        action: String,
        payload: serde_json::Value,
    },
    Ready {
        #[serde(default)]
        execution: Option<WorkerExecutionReady>,
    },
    Text {
        id: u64,
        text: String,
    },
    Close {
        id: u64,
        code: u16,
        reason: String,
    },
    #[serde(rename = "resource.head")]
    ResourceHead {
        rid: u64,
        status: u16,
        headers: BTreeMap<String, String>,
        mode: ResourceMode,
        #[serde(rename = "cookieHeaders", default)]
        cookie_headers: Vec<String>,
        #[serde(rename = "afterDelivery", default)]
        after_delivery: bool,
        #[serde(default)]
        asset: Option<MobileAsset>,
    },
    #[serde(rename = "resource.responseChunk")]
    ResourceChunk {
        rid: u64,
        data: String,
    },
    #[serde(rename = "resource.end")]
    ResourceEnd {
        rid: u64,
    },
    #[serde(rename = "resource.error")]
    ResourceError {
        rid: u64,
        category: ResourceError,
    },
    #[serde(rename = "resource.credit")]
    ResourceCredit {
        rid: u64,
        chunks: usize,
    },
    #[serde(rename = "mobile.listen")]
    MobileListen {
        #[serde(rename = "opId")]
        op_id: u64,
        epoch: u64,
    },
    #[serde(rename = "mobile.unlisten")]
    MobileUnlisten {
        #[serde(rename = "opId")]
        op_id: u64,
        epoch: u64,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum HostFrame {
    #[serde(rename = "execution.event")]
    ExecutionEvent {
        generation: String,
        run: String,
        sequence: u64,
        event: serde_json::Value,
        #[serde(skip)]
        _budget: Option<std::sync::Arc<tokio::sync::OwnedSemaphorePermit>>,
    },
    Open {
        id: u64,
        compact: bool,
        #[serde(rename = "mobilePermit", skip_serializing_if = "Option::is_none")]
        mobile_permit: Option<String>,
    },
    Text {
        id: u64,
        text: String,
    },
    Binary {
        id: u64,
    },
    Close {
        id: u64,
    },
    #[serde(rename = "resource.open")]
    ResourceOpen {
        rid: u64,
        route: ResourceRoute,
        method: String,
        metadata: ResourceMetadata,
    },
    #[serde(rename = "resource.requestChunk")]
    ResourceChunk {
        rid: u64,
        data: String,
    },
    #[serde(rename = "resource.requestEnd")]
    ResourceEnd {
        rid: u64,
    },
    #[serde(rename = "resource.cancel")]
    ResourceCancel {
        rid: u64,
    },
    #[serde(rename = "resource.credit")]
    ResourceCredit {
        rid: u64,
        chunks: usize,
    },
    #[serde(rename = "resource.delivered")]
    ResourceDelivered {
        rid: u64,
        epoch: u64,
        delivered: bool,
    },
    #[serde(rename = "mobile.listenerResult")]
    MobileListenerResult {
        #[serde(rename = "opId")]
        op_id: u64,
        epoch: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'static str>,
    },
    #[serde(rename = "mobile.listenerLost")]
    MobileListenerLost {
        epoch: u64,
    },
    #[serde(rename = "mobile.releasePermit")]
    MobileReleasePermit {
        epoch: u64,
        #[serde(rename = "connId")]
        conn_id: u64,
    },
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ResourceRoute {
    GeneratedImage,
    Mcp,
    Mobile,
    DesktopControl,
    MobileWs,
}

impl ResourceRoute {
    pub fn mobile(self) -> bool {
        matches!(self, Self::Mobile | Self::DesktopControl | Self::MobileWs)
    }
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum ResourceMetadata {
    Image {
        host: String,
        #[serde(rename = "fetchSite")]
        fetch_site: Option<String>,
        query: String,
    },
    Mcp {
        token: String,
    },
    Mobile {
        #[serde(skip_serializing_if = "Option::is_none")]
        epoch: Option<u64>,
        #[serde(rename = "localPort")]
        local_port: u16,
        path: String,
        query: String,
        headers: Vec<(String, String)>,
        #[serde(rename = "connId", skip_serializing_if = "Option::is_none")]
        conn_id: Option<u64>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MobileAsset {
    MobileIndex,
    MobileAsset,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ResourceMode {
    Body,
    Sse,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResourceError {
    BadRequest,
    TooLarge,
    Unavailable,
}

impl WorkerFrame {
    pub fn resource_id(&self) -> Option<u64> {
        match self {
            Self::ResourceHead { rid, .. }
            | Self::ResourceChunk { rid, .. }
            | Self::ResourceEnd { rid }
            | Self::ResourceError { rid, .. }
            | Self::ResourceCredit { rid, .. } => Some(*rid),
            _ => None,
        }
    }
}

pub async fn read_frame(
    reader: &mut (impl AsyncBufRead + Unpin),
) -> io::Result<Option<WorkerFrame>> {
    let Some(line) = read_line(reader, MAX_LINE).await? else {
        return Ok(None);
    };
    let frame: WorkerFrame = serde_json::from_slice(&line)
        .map_err(|error| invalid(&format!("invalid worker frame at byte {}", error.column())))?;
    if let Some(rid) = frame.resource_id() {
        let limit = if matches!(frame, WorkerFrame::ResourceChunk { .. }) {
            CHUNK.div_ceil(3) * 4 + 128
        } else {
            META
        };
        if rid == 0 || line.len() > limit {
            return Err(invalid("invalid resource frame ID or size"));
        }
    }
    match &frame {
        WorkerFrame::MobileListen { op_id, epoch }
        | WorkerFrame::MobileUnlisten { op_id, epoch }
            if *op_id == 0 || *epoch == 0 || line.len() > META =>
        {
            return Err(invalid("invalid mobile listener operation"));
        }
        WorkerFrame::Text { id, text } if *id == 0 || text.len() > MAX_TEXT => {
            return Err(invalid("invalid worker text frame ID or size"));
        }
        WorkerFrame::Close { id, code, reason }
            if *id == 0
                || !matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999)
                || reason.len() > 123 =>
        {
            return Err(invalid("invalid worker close ID, code, or reason"));
        }
        _ => {}
    }
    Ok(Some(frame))
}

async fn read_line(
    reader: &mut (impl AsyncBufRead + Unpin),
    max: usize,
) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            return if line.is_empty() {
                Ok(None)
            } else {
                Err(invalid("incomplete worker frame"))
            };
        }
        let newline = chunk.iter().position(|&byte| byte == b'\n');
        let count = newline.unwrap_or(chunk.len());
        if count > max - line.len() {
            return Err(invalid("worker pipe line exceeds size limit"));
        }
        line.extend_from_slice(&chunk[..count]);
        reader.consume(count + usize::from(newline.is_some()));
        if newline.is_some() {
            return Ok(Some(line));
        }
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::BufReader;

    #[tokio::test]
    async fn reads_frames_and_rejects_malformed_frames() {
        let mut stream = BufReader::new(
            &b"{\"kind\":\"ready\"}\n{\"kind\":\"text\",\"id\":1,\"text\":\"a\\nb\"}\n"[..],
        );
        assert!(matches!(
            read_frame(&mut stream).await.unwrap(),
            Some(WorkerFrame::Ready { execution: None })
        ));
        assert!(
            matches!(read_frame(&mut stream).await.unwrap(), Some(WorkerFrame::Text { id: 1, text }) if text == "a\nb")
        );
        assert!(read_frame(&mut stream).await.unwrap().is_none());
        for input in [
            "worker diagnostic on stdout\n",
            "{\"kind\":\"ready\"}",
            "{\"kind\":\"ready\",\"unexpected\":true}\n",
            "{\"kind\":\"text\",\"id\":0,\"text\":\"data\"}\n",
            "{\"kind\":\"close\",\"id\":1,\"code\":1006,\"reason\":\"\"}\n",
        ] {
            assert!(
                read_frame(&mut BufReader::new(input.as_bytes()))
                    .await
                    .is_err()
            );
        }
    }

    #[tokio::test]
    async fn enforces_line_limit_before_terminator() {
        let mut exact = BufReader::with_capacity(2, &b"abcd\nx\n"[..]);
        assert_eq!(read_line(&mut exact, 4).await.unwrap().unwrap(), b"abcd");
        assert_eq!(read_line(&mut exact, 4).await.unwrap().unwrap(), b"x");
        let mut overflow = BufReader::with_capacity(2, &b"abcde"[..]);
        assert!(read_line(&mut overflow, 4).await.is_err());
    }
}
