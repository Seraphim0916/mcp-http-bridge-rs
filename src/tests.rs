use super::*;

fn service() -> Gateway {
    let args = [
        "--route",
        "tools",
        "--command",
        "sh",
        "--arg",
        "-c",
        "--arg",
        r#"n=0; while IFS= read -r msg; do n=$((n+1)); printf '{"id":1,"result":%s}\n' "$n"; done"#,
    ];
    let config = Config::parse(args.into_iter().map(str::to_owned)).unwrap();
    Gateway::new(config, "example").unwrap()
}

fn send(g: &Gateway, path: &str, peer: &str) -> Result<String, u16> {
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    let raw = format!(
        "POST /{path} HTTP/1.1\r\nAuthorization: Bearer example\r\nAccept: text/event-stream\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let mut out = Vec::new();
    g.dispatch(
        peer.parse().unwrap(),
        Request::read(raw.as_bytes())?,
        &mut out,
    )?;
    Ok(String::from_utf8(out).unwrap())
}

#[test]
fn reuses_process_and_frames_events() {
    let g = service();
    for n in 1..=2 {
        let result = send(&g, "tools", "127.0.0.1").unwrap();
        assert!(result.contains("Content-Type: text/event-stream"));
        assert!(result.ends_with(&format!(
            "event: message\ndata: {{\"id\":1,\"result\":{n}}}\n\n"
        )));
    }
}

#[test]
fn rejects_wrong_peer_missing_auth_and_busy_route() {
    let g = service();
    assert_eq!(send(&g, "tools", "192.0.2.1"), Err(403));
    assert_eq!(send(&g, "absent", "127.0.0.1"), Err(404));
    let req = Request::read(&b"GET /health HTTP/1.1\r\n\r\n"[..]).unwrap();
    assert_eq!(
        g.dispatch("::1".parse().unwrap(), req, &mut Vec::new()),
        Err(401)
    );
    let _guard = g.pools[0].slots[0].lock().unwrap();
    assert_eq!(send(&g, "tools", "::1"), Err(503));
}

#[test]
fn rejects_ambiguous_framing_and_removes_inbound_credentials() {
    for headers in [
        "Content-Length: 0\r\nContent-Length: 0",
        "Transfer-Encoding: chunked",
        "Content-Length: 9999999",
    ] {
        let raw = format!("POST /x HTTP/1.1\r\n{headers}\r\n\r\n");
        assert!(Request::read(raw.as_bytes()).is_err());
    }
    let raw =
        b"GET /x HTTP/1.1\r\nAuthorization: Bearer example\r\nAccept: text/event-stream\r\n\r\n";
    let req = Request::read(&raw[..]).unwrap();
    let out = req.upstream_request("127.0.0.1:8000".parse().unwrap(), "/mcp");
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with("GET /mcp HTTP/1.1"));
    assert!(!text.contains("example"));
    assert!(text.contains("accept: text/event-stream"));
}

#[test]
fn authenticated_probes_and_notification() {
    let g = service();
    let peer = "::1".parse().unwrap();
    for path in ["health", "ready"] {
        let raw = format!("GET /{path} HTTP/1.1\r\nAuthorization: Bearer example\r\n\r\n");
        let mut response = Vec::new();
        g.dispatch(peer, Request::read(raw.as_bytes()).unwrap(), &mut response)
            .unwrap();
        assert!(response.starts_with(b"HTTP/1.1 200 OK"));
        assert!(response.ends_with(br#"{"ok":true}"#));
    }
    let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    let raw = format!(
        "POST /tools HTTP/1.1\r\nAuthorization: Bearer example\r\nContent-Length: {}\r\n\r\n{note}",
        note.len()
    );
    let mut response = Vec::new();
    g.dispatch(peer, Request::read(raw.as_bytes()).unwrap(), &mut response)
        .unwrap();
    assert!(response.starts_with(b"HTTP/1.1 202 Accepted"));
}
