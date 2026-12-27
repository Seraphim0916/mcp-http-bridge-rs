#![forbid(unsafe_code)]

use std::process::Command;

const PROGRAM: &str = env!("CARGO_BIN_EXE_mcp-http-bridge-rs");

#[test]
fn usage() {
    let out = Command::new(PROGRAM).arg("--help").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8(out.stdout).unwrap().contains("--config"));
}

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Stdio};
use std::time::Duration;

struct Server(Child, SocketAddr);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Server {
    fn start(args: &[&str]) -> Self {
        let mut child = Command::new(PROGRAM)
            .args(["--listen", "127.0.0.1:0", "--route", "tools"])
            .args(args)
            .env("BRIDGE_BEARER", "example")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let addr = line
            .trim()
            .strip_prefix("listening ")
            .expect("listener did not start");
        Self(child, addr.parse().unwrap())
    }

    fn request(&self, path: &str, key: &str, body: &str) -> String {
        let mut conn = TcpStream::connect_timeout(&self.1, Duration::from_secs(2)).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        let method = if body.is_empty() { "GET" } else { "POST" };
        write!(conn, "{method} /{path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {key}\r\nAccept: text/event-stream\r\nContent-Length: {}\r\n\r\n{body}", self.1, body.len()).unwrap();
        let mut result = String::new();
        conn.read_to_string(&mut result).unwrap();
        result
    }
}

#[test]
fn rejects_invalid_route_before_binding() {
    for args in [
        ["--pool", "0"],
        ["--timeout-ms", "0"],
        ["--allow", "192.0.2.1/33"],
    ] {
        let out = Command::new(PROGRAM)
            .args(["--route", "x", "--command", "cat"])
            .args(args)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8(out.stderr).unwrap().contains("invalid"));
    }
}

#[test]
fn authenticated_health_and_events() {
    let s = Server::start(&["--command", "cat"]);
    assert!(s.request("health", "wrong", "").starts_with("HTTP/1.1 401"));
    for path in ["health", "ready"] {
        assert!(s.request(path, "example", "").ends_with("{\"ok\":true}"));
    }
    let body = r#"{"jsonrpc":"2.0","method":"ping","id":42}"#;
    assert!(
        s.request("tools", "example", body)
            .ends_with(&format!("data: {body}\n\n"))
    );
    assert!(
        s.request(
            "tools",
            "example",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
        )
        .starts_with("HTTP/1.1 202")
    );
}

#[test]
fn timeout_yields_gateway_timeout() {
    let s = Server::start(&["--command", "sleep", "--arg", "3", "--timeout-ms", "100"]);
    assert!(
        s.request("tools", "example", r#"{"id":42}"#)
            .starts_with("HTTP/1.1 504")
    );
}

#[test]
fn reverse_proxy_streams_without_bearer() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/feed", upstream.local_addr().unwrap());
    let s = Server::start(&["--upstream", &url, "--timeout-ms", "1500"]);
    let peer = std::thread::spawn(move || {
        let (mut conn, _) = upstream.accept().unwrap();
        let mut head = String::new();
        for line in BufReader::new(&conn).lines() {
            let line = line.unwrap();
            if line.is_empty() {
                break;
            }
            head.push_str(&line);
        }
        assert!(head.starts_with("GET /feed HTTP/1.1"));
        assert!(!head.contains("example"));
        conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: ok\n\n").unwrap();
    });
    assert!(s.request("tools", "example", "").ends_with("data: ok\n\n"));
    peer.join().unwrap();
}
