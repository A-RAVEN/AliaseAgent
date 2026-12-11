use serde::{Deserialize, Serialize};
use std::io;
use tokio::io::{AsyncBufRead, AsyncBufReadExt};

pub const MAX_TEXT: usize = 32 * 1024 * 1024;
const MAX_LINE: usize = 256 * 1024 * 1024;

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum WorkerFrame {
    Ready {},
    Text { id: u64, text: String },
    Close { id: u64, code: u16, reason: String },
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum HostFrame {
    Open { id: u64, compact: bool },
    Text { id: u64, text: String },
    Binary { id: u64 },
    Close { id: u64 },
}

pub async fn read_frame(
    reader: &mut (impl AsyncBufRead + Unpin),
) -> io::Result<Option<WorkerFrame>> {
    let Some(line) = read_line(reader, MAX_LINE).await? else {
        return Ok(None);
    };
    let frame = serde_json::from_slice(&line)
        .map_err(|error| invalid(&format!("invalid worker frame at byte {}", error.column())))?;
    match &frame {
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
            Some(WorkerFrame::Ready {})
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
