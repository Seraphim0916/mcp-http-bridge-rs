<div align="center">

# mcp-http-bridge-rs

<img src="docs/hero.png" alt="mcp-http-bridge exposes local MCP stdio commands and HTTP upstreams through one listener, behind an allow-list and a bearer token" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

**English** · [繁體中文](README.zh-TW.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

</div>

## What is mcp-http-bridge-rs?

mcp-http-bridge-rs exposes fixed local MCP stdio commands and fixed HTTP upstreams through one HTTP listener. Each route has a name, a pool of slots and a timeout. Health probes and tool calls both require an allowed peer address and a bearer value. The bridge uses only the Rust standard library, and its default listener is `127.0.0.1:8080`.

## Quick start

```sh
# 1. Build (no crates to download)
cargo build --locked --offline

# 2. Supply a private bearer value through the launching environment
export BRIDGE_BEARER='choose-a-private-value'

# 3. Install your own MCP server, change the command in example.toml, then start
target/debug/mcp-http-bridge-rs --config example.toml
```

The bridge prints `listening 127.0.0.1:8080` when it is ready. [example.toml](example.toml) defines one command route and one proxy route:

```toml
listen = "127.0.0.1:8080"
allow = "127.0.0.1/32,::1/128"
token_env = "BRIDGE_BEARER"

[[routes]]
name = "tools"
command = "my-mcp-tool"
args = ["serve"]
pool = 1
timeout_ms = 30000

[[routes]]
name = "relay"
upstream = "http://127.0.0.1:9200/mcp"
pool = 4
timeout_ms = 15000
```

The same configuration can be given with flags. Repeat `--route` for each endpoint and `--arg` for each command argument. Commands run without a shell.

```sh
target/debug/mcp-http-bridge-rs --listen 127.0.0.1:8080 \
  --allow 127.0.0.1/32,::1/128 --token-env BRIDGE_BEARER \
  --route tools --command my-mcp-tool --arg serve --pool 1 --timeout-ms 30000 \
  --route relay --upstream http://127.0.0.1:9200/mcp --pool 4 --timeout-ms 15000
```

## Options

```text
mcp-http-bridge-rs [--config FILE] [--listen IP:PORT] [--allow CIDR,...] [--token-env NAME]
                   --route NAME (--command PROGRAM [--arg VALUE]... | --upstream http://IP:PORT/path)
                   [--pool N] [--timeout-ms N] [--route ...]
```

| Flag | Default | Meaning |
|---|---|---|
| `--config FILE` | — | Read the configuration from a file. Use it alone, without other flags. |
| `--listen IP:PORT` | `127.0.0.1:8080` | Listener address. |
| `--allow CIDR,...` | `127.0.0.1/32,::1/128` | Peer addresses allowed to connect. |
| `--token-env NAME` | `BRIDGE_BEARER` | Environment variable that holds the bearer value. |
| `--route NAME` | — | Start a route. Letters, digits, `-` and `_`; `health` and `ready` are reserved. |
| `--command PROGRAM` | — | Make the route a stdio MCP command. |
| `--arg VALUE` | — | Add one argument to the command. Repeatable. |
| `--upstream URL` | — | Make the route a proxy to `http://IP:PORT/path`. |
| `--pool N` | `1` | Slots for the route, 1 to 128. |
| `--timeout-ms N` | `30000` | Per-route timeout in milliseconds. |
| `--help`, `-h` | — | Print the usage line. |

Each route needs exactly one of `--command` or `--upstream`. The bearer value must be non-empty, printable ASCII without spaces. Invalid settings are rejected before the listener binds.

**Configuration file.** The reader accepts a TOML subset: whole-line comments, one unescaped string or positive decimal number per key, and one `[[routes]]` table per route. Put `name` first in each table. `args` is a single-line array of strings without embedded commas. Use flags for values outside this subset.

## Protocol

Send HTTP/1.1 with `Authorization: Bearer <value>`. A client can post this single JSON-RPC message to `/tools` with a byte-accurate `Content-Length` and `Accept: text/event-stream`:

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"example","version":"1"}}}
```

**Command routes.** POST sends one compact, newline-framed message to the child. String and signed integer IDs are matched against replies. Each response is JSON, or one SSE message when the client accepts `text/event-stream`. Notifications return 202. Children start lazily, on the first request. Use a single slot for a stateful client, with a dedicated route per trust boundary; additional slots are for independent, stateless workers. There is no session affinity, batch mode, bidirectional server requests or long-lived notification feed.

**Proxy routes.** GET, POST and DELETE use the configured upstream path. Only content negotiation headers and the MCP session, version and event ID headers are forwarded (`Content-Type`, `Accept`, `Mcp-Session-Id`, `Mcp-Protocol-Version`, `Last-Event-ID`); the bearer value is not. Streaming responses pass through unchanged. Only trusted plain HTTP upstreams at numeric socket addresses are supported.

**Probes.** GET `/health` reports liveness. GET `/ready` reports whether every route has a free slot. Both need the same peer check and bearer value as tool calls.

| Status | Meaning |
|---|---|
| `200` | JSON or SSE response. |
| `202` | Notification accepted. |
| `400` | Malformed request or JSON-RPC message. |
| `401` | Missing or wrong bearer value. |
| `403` | Peer not in the allow-list, or an `Origin` header is present. |
| `404` | Unknown route. |
| `405` | Method not allowed. |
| `413` | Body larger than 1 MiB. |
| `502` | Child could not be started or ended early, or the upstream failed. |
| `503` | Every slot on the route is busy, or `/ready` found a route without a free slot. |
| `504` | Timeout. A timed-out child is discarded. |

Proxy timeouts apply to individual I/O waits.

## Security notes

- Keep the listener on a trusted network. Use transport protection outside the process when needed.
- Peer checks use the socket address. Requests with a browser `Origin` header are rejected.
- The bearer environment variable is removed from tool processes. Other inherited environment variables remain available to them.
- HTTP inputs are bounded: 16 KiB of headers, 1 MiB of body, one `Content-Length` per body and one request per connection.

## Development

Use a recent stable Rust toolchain on Unix.

```sh
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
```

Integration tests start loopback listeners on ephemeral ports and use local commands. No account, registry download or remote server is required. The crate forbids `unsafe` code.

## License

MIT. See [LICENSE](LICENSE).
