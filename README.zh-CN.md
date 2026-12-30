<div align="center">

# mcp-http-bridge-rs

<img src="docs/hero.zh-CN.png" alt="mcp-http-bridge 把本地 MCP stdio 命令和 HTTP 上游通过同一个监听端口对外提供，并由允许列表和 Bearer 令牌把关" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · [繁體中文](README.zh-TW.md) · **简体中文** · [日本語](README.ja.md) · [한국어](README.ko.md)

</div>

## mcp-http-bridge-rs 是什么？

mcp-http-bridge-rs 把固定的本地 MCP stdio 命令和固定的 HTTP 上游，通过同一个 HTTP 监听端口对外提供。每条路由都有名称、一组槽位和超时设置。无论是健康检查还是工具调用，来源地址都必须在允许列表内，并且要携带 Bearer 值。这个桥接器只用 Rust 标准库，默认监听 `127.0.0.1:8080`。

## 快速上手

```sh
# 1. 构建（不需要下载任何 crate）
cargo build --locked --offline

# 2. 通过启动环境提供一个不公开的 Bearer 值
export BRIDGE_BEARER='choose-a-private-value'

# 3. 安装你自己的 MCP 服务器，改掉 example.toml 里的命令，然后启动
target/debug/mcp-http-bridge-rs --config example.toml
```

就绪后，桥接器会打印 `listening 127.0.0.1:8080`。[example.toml](example.toml) 定义了一条命令路由和一条代理路由：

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

同样的配置也可以用命令行参数给出。每个端点各写一次 `--route`，每个命令参数各写一次 `--arg`。命令不会经过 shell 运行。

```sh
target/debug/mcp-http-bridge-rs --listen 127.0.0.1:8080 \
  --allow 127.0.0.1/32,::1/128 --token-env BRIDGE_BEARER \
  --route tools --command my-mcp-tool --arg serve --pool 1 --timeout-ms 30000 \
  --route relay --upstream http://127.0.0.1:9200/mcp --pool 4 --timeout-ms 15000
```

## 选项

```text
mcp-http-bridge-rs [--config FILE] [--listen IP:PORT] [--allow CIDR,...] [--token-env NAME]
                   --route NAME (--command PROGRAM [--arg VALUE]... | --upstream http://IP:PORT/path)
                   [--pool N] [--timeout-ms N] [--route ...]
```

| 参数 | 默认值 | 说明 |
|---|---|---|
| `--config FILE` | — | 从文件读取配置。必须单独使用，不能与其他参数混用。 |
| `--listen IP:PORT` | `127.0.0.1:8080` | 监听地址。 |
| `--allow CIDR,...` | `127.0.0.1/32,::1/128` | 允许连接的来源地址。 |
| `--token-env NAME` | `BRIDGE_BEARER` | 存放 Bearer 值的环境变量名。 |
| `--route NAME` | — | 开始定义一条路由。可用字母、数字、`-`、`_`；`health` 和 `ready` 是保留名称。 |
| `--command PROGRAM` | — | 把这条路由设为 stdio MCP 命令。 |
| `--arg VALUE` | — | 给命令添加一个参数，可重复。 |
| `--upstream URL` | — | 把这条路由设为转发到 `http://IP:PORT/path` 的代理。 |
| `--pool N` | `1` | 这条路由的槽位数，1 到 128。 |
| `--timeout-ms N` | `30000` | 这条路由的超时，单位是毫秒。 |
| `--help`、`-h` | — | 打印用法。 |

每条路由必须在 `--command` 和 `--upstream` 中二选一。Bearer 值不能为空，只能使用不含空白的可打印 ASCII 字符。无效的设置会在绑定监听端口之前就被拒绝。

**配置文件。** 读取器只接受 TOML 的一个子集：整行注释、每个键一个不含转义的字符串或正的十进制数，以及每条路由一个 `[[routes]]` 表。每个表里 `name` 要放在第一位。`args` 是写在同一行的字符串数组，字符串内不能有逗号。超出这个子集的值请改用命令行参数。

## 协议

请使用 HTTP/1.1 发送，并带上 `Authorization: Bearer <value>`。客户端可以把下面这条 JSON-RPC 消息 POST 到 `/tools`，`Content-Length` 的字节数要准确，并加上 `Accept: text/event-stream`：

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"example","version":"1"}}}
```

**命令路由。** POST 会把一条压成单行、以换行分隔的消息发给子进程。字符串和有符号整数的 ID 会用来与回复配对。每个响应都是 JSON；客户端接受 `text/event-stream` 时，则是一条 SSE 消息。通知返回 202。子进程在第一次请求时才启动。有状态的客户端请只用一个槽位，并且每个信任边界各用一条专属路由；多出来的槽位是给彼此独立、无状态的工作进程用的。没有会话亲和性、批处理模式、服务器主动发起的双向请求，也没有长时间的通知流。

**代理路由。** GET、POST、DELETE 会发往配置好的上游路径。只转发内容协商头，以及 MCP 的会话、版本和事件 ID 头（`Content-Type`、`Accept`、`Mcp-Session-Id`、`Mcp-Protocol-Version`、`Last-Event-ID`），Bearer 值不会转发。流式响应原样透传。只支持可信的、以数字地址指定的纯 HTTP 上游。

**探测端点。** GET `/health` 报告存活状态。GET `/ready` 报告是否每条路由都还有空闲槽位。两者与工具调用一样，都要通过来源检查并携带 Bearer 值。

| 状态码 | 含义 |
|---|---|
| `200` | JSON 或 SSE 响应。 |
| `202` | 已接受通知。 |
| `400` | 请求或 JSON-RPC 消息格式错误。 |
| `401` | 没有携带 Bearer 值，或值不正确。 |
| `403` | 来源不在允许列表内，或请求带有 `Origin` 头。 |
| `404` | 没有这条路由。 |
| `405` | 不允许的方法。 |
| `413` | 请求体超过 1 MiB。 |
| `502` | 子进程无法启动或提前退出，或上游失败。 |
| `503` | 这条路由的槽位全部被占用，或 `/ready` 发现有路由没有空闲槽位。 |
| `504` | 超时。超时的子进程会被丢弃。 |

代理的超时作用于每一次单独的 I/O 等待。

## 安全注意事项

- 请把监听端口放在可信的网络内。需要传输层保护时，请在本进程之外处理。
- 来源检查依据的是 socket 地址。带有浏览器 `Origin` 头的请求会被拒绝。
- 存放 Bearer 值的环境变量会从工具进程的环境中移除；其他继承来的环境变量，工具进程仍然可以读取。
- HTTP 输入有上限：请求头 16 KiB、请求体 1 MiB，每个请求体只能有一个 `Content-Length`，每个连接只处理一个请求。

## 开发

请在 Unix 上使用较新的 stable 版 Rust 工具链。

```sh
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
```

集成测试会在临时端口上启动回环监听，并使用本地命令。不需要账号、不需要从注册表下载，也不需要远程服务器。这个 crate 禁用 `unsafe`。

## 许可证

MIT 许可证，详见 [LICENSE](LICENSE)。
