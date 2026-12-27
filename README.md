# MCP HTTP bridge

Expose fixed local MCP stdio commands and fixed HTTP upstreams through one listener.
Uses the Rust standard library. The default listener is `127.0.0.1:8080`; both health
probes and tool calls require an allowed peer and a bearer value.

## Start

Build with `cargo build --locked --offline`. Supply a private value for
`BRIDGE_BEARER` through the launching environment. Install your own MCP server
and change the command in [example.toml](example.toml) before starting.

```sh
target/debug/mcp-http-bridge-rs --config example.toml
```

The same configuration can be supplied with flags. Repeat `--route` for each
endpoint and `--arg` for each command argument. Commands run without a shell.

```sh
target/debug/mcp-http-bridge-rs --listen 127.0.0.1:8080 \
  --allow 127.0.0.1/32,::1/128 --token-env BRIDGE_BEARER \
  --route tools --command my-mcp-tool --arg serve --pool 1 --timeout-ms 30000 \
  --route relay --upstream http://127.0.0.1:9200/mcp --pool 4 --timeout-ms 15000
```

The file reader accepts a TOML subset. Use whole-line comments, one unescaped
string or positive decimal number per key, and one `[[routes]]` table per route.
Put `name` first. Arguments are a single-line array of strings without embedded
commas. Use flags for values outside this subset.

## Protocol

Send HTTP/1.1 with `Authorization: Bearer <value>`. A client can post this
single JSON-RPC message to `/tools` with a byte-accurate Content-Length and
`Accept: text/event-stream`.

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"example","version":"1"}}}
```

* POST on a command route sends one compact, newline-framed message. String
  and signed integer IDs are matched against replies. Each response is JSON
  or one SSE message. Notifications return 202. Use a single slot for a
  stateful client, with a dedicated route per trust boundary. Additional
  slots are for independent, stateless workers. There is no session affinity,
  batch mode, bidirectional server requests or long-lived notification feed.
* GET, POST and DELETE on a proxy route use the configured upstream path.
  Only content negotiation and MCP session, version and event ID headers
  are forwarded. Streaming responses pass through unchanged. Only trusted
  plain HTTP upstreams at numeric socket addresses are supported.
* GET `/health` reports liveness. GET `/ready` reports available capacity
  on every route. Children start lazily. Saturation returns 503. A timed-out
  child is discarded with 504. Proxy timeouts apply to individual I/O waits.
* Keep the listener on a trusted network. Use transport protection outside
  the process when needed. Peer checks use the socket address. Browser
  Origin headers are rejected. The bearer environment variable is removed
  from tool processes. Other inherited environment variables remain available.
  HTTP inputs are bounded to 16 KiB headers and 1 MiB bodies, with one
  Content-Length per body and one request per connection.

## Check

Use a recent stable Rust toolchain on Unix. Run `cargo test --locked --offline`
and `cargo clippy --locked --offline --all-targets -- -D warnings`.
Integration tests start loopback listeners on ephemeral ports and use local
commands. No account, registry download or remote server is required.

MIT licensed. See [LICENSE](LICENSE).
