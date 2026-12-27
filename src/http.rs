use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn read(mut input: impl BufRead) -> Result<Self, u16> {
        let mut head = input.by_ref().take(16384);
        let mut first = String::new();
        head.read_line(&mut first).map_err(|_| 400u16)?;
        let mut fields = first.split_ascii_whitespace();
        let method = fields.next().ok_or(400u16)?;
        let path = fields
            .next()
            .and_then(|p| p.strip_prefix('/'))
            .ok_or(400u16)?;
        if !matches!(method, "POST" | "GET" | "DELETE") {
            return Err(405);
        }
        if fields.next() != Some("HTTP/1.1") || fields.next().is_some() {
            return Err(400);
        }
        let mut headers = BTreeMap::new();
        loop {
            let mut line = String::new();
            head.read_line(&mut line).map_err(|_| 400u16)?;
            if line == "\r\n" {
                break;
            }
            let (key, val) = line
                .strip_suffix("\r\n")
                .and_then(|s| s.split_once(':'))
                .ok_or(400u16)?;
            if key.is_empty()
                || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                || val.chars().any(char::is_control)
                || headers
                    .insert(key.to_ascii_lowercase(), val.trim().to_owned())
                    .is_some()
            {
                return Err(400);
            }
        }
        if headers.contains_key("transfer-encoding") || headers.contains_key("expect") {
            return Err(400);
        }
        let n = headers
            .get("content-length")
            .map_or(Ok(0), |s| s.parse::<usize>())
            .map_err(|_| 400u16)?;
        if n > crate::rpc::LIMIT {
            return Err(413);
        }
        let mut body = vec![0; n];
        input.read_exact(&mut body).map_err(|_| 400u16)?;
        Ok(Self {
            method: method.into(),
            path: path.into(),
            headers,
            body,
        })
    }

    pub fn upstream_request(&self, addr: SocketAddr, path: &str) -> Vec<u8> {
        let mut head = format!(
            "{} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
            self.method,
            self.body.len()
        );
        for name in [
            "content-type",
            "accept",
            "mcp-session-id",
            "mcp-protocol-version",
            "last-event-id",
        ] {
            if let Some(val) = self.headers.get(name) {
                head.push_str(&format!("{name}: {val}\r\n"));
            }
        }
        head.push_str("\r\n");
        let mut data = head.into_bytes();
        data.extend_from_slice(&self.body);
        data
    }

    pub fn proxy(
        &self,
        addr: SocketAddr,
        path: &str,
        timeout: Duration,
        out: &mut impl Write,
    ) -> Result<(), u16> {
        let mut upstream = TcpStream::connect_timeout(&addr, timeout).map_err(|_| 502u16)?;
        upstream
            .set_read_timeout(Some(timeout))
            .map_err(|_| 502u16)?;
        upstream
            .set_write_timeout(Some(timeout))
            .map_err(|_| 502u16)?;
        upstream
            .write_all(&self.upstream_request(addr, path))
            .map_err(|_| 502u16)?;
        let mut first = [0; 8];
        upstream
            .read_exact(&mut first)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => 504u16,
                _ => 502,
            })?;
        if &first != b"HTTP/1.1" && &first != b"HTTP/1.0" {
            return Err(502);
        }
        if out.write_all(&first).is_ok() {
            // Once headers start, a timeout closes the stream; never append a second status.
            let _ = std::io::copy(&mut upstream, out);
        }
        Ok(())
    }
}

pub fn reply(out: &mut impl Write, code: u16, mime: &str, body: &str) {
    let reason = match code {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Content Too Large",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Error",
    };
    let auth = if code == 401 {
        "WWW-Authenticate: Bearer\r\n"
    } else {
        ""
    };
    let _ = write!(
        out,
        "HTTP/1.1 {code} {reason}\r\n{auth}Content-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}
