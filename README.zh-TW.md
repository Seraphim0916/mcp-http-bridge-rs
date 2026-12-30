<div align="center">

# mcp-http-bridge-rs

<img src="docs/hero.zh-TW.png" alt="mcp-http-bridge 把本機 MCP stdio 指令與 HTTP 上游透過同一個監聽埠對外提供，並以允許清單與 Bearer 權杖把關" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · **繁體中文** · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

</div>

## mcp-http-bridge-rs 是什麼？

mcp-http-bridge-rs 把固定的本機 MCP stdio 指令和固定的 HTTP 上游，透過同一個 HTTP 監聽埠對外提供。每條路由都有名稱、一組槽位和逾時設定。不論是健康檢查還是工具呼叫，來源位址都必須在允許清單內，而且要帶 Bearer 值。這個橋接器只用 Rust 標準函式庫，預設監聽 `127.0.0.1:8080`。

## 快速上手

```sh
# 1. 建置（不需要下載任何 crate）
cargo build --locked --offline

# 2. 透過啟動環境提供一個不公開的 Bearer 值
export BRIDGE_BEARER='choose-a-private-value'

# 3. 安裝你自己的 MCP 伺服器，改掉 example.toml 裡的指令，然後啟動
target/debug/mcp-http-bridge-rs --config example.toml
```

準備好之後，橋接器會印出 `listening 127.0.0.1:8080`。[example.toml](example.toml) 定義了一條指令路由和一條代理路由：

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

同樣的設定也可以用旗標給。每個端點各寫一次 `--route`，每個指令引數各寫一次 `--arg`。指令不會經過 shell 執行。

```sh
target/debug/mcp-http-bridge-rs --listen 127.0.0.1:8080 \
  --allow 127.0.0.1/32,::1/128 --token-env BRIDGE_BEARER \
  --route tools --command my-mcp-tool --arg serve --pool 1 --timeout-ms 30000 \
  --route relay --upstream http://127.0.0.1:9200/mcp --pool 4 --timeout-ms 15000
```

## 選項

```text
mcp-http-bridge-rs [--config FILE] [--listen IP:PORT] [--allow CIDR,...] [--token-env NAME]
                   --route NAME (--command PROGRAM [--arg VALUE]... | --upstream http://IP:PORT/path)
                   [--pool N] [--timeout-ms N] [--route ...]
```

| 旗標 | 預設值 | 說明 |
|---|---|---|
| `--config FILE` | — | 從檔案讀取設定。必須單獨使用，不能和其他旗標混用。 |
| `--listen IP:PORT` | `127.0.0.1:8080` | 監聽位址。 |
| `--allow CIDR,...` | `127.0.0.1/32,::1/128` | 允許連線的來源位址。 |
| `--token-env NAME` | `BRIDGE_BEARER` | 存放 Bearer 值的環境變數名稱。 |
| `--route NAME` | — | 開始定義一條路由。可用英數字、`-`、`_`；`health` 和 `ready` 是保留名稱。 |
| `--command PROGRAM` | — | 把這條路由設為 stdio MCP 指令。 |
| `--arg VALUE` | — | 替指令加一個引數，可重複。 |
| `--upstream URL` | — | 把這條路由設為轉往 `http://IP:PORT/path` 的代理。 |
| `--pool N` | `1` | 這條路由的槽位數，1 到 128。 |
| `--timeout-ms N` | `30000` | 這條路由的逾時，單位是毫秒。 |
| `--help`、`-h` | — | 印出用法。 |

每條路由必須在 `--command` 和 `--upstream` 之間擇一。Bearer 值不能是空的，只能用不含空白的可列印 ASCII 字元。無效的設定會在綁定監聽埠之前就被擋下。

**設定檔。** 讀取器只接受 TOML 的一個子集：整行註解、每個鍵一個不含跳脫字元的字串或正的十進位數字，以及每條路由一個 `[[routes]]` 表格。每個表格裡 `name` 要放第一個。`args` 是寫在同一行的字串陣列，字串內不能有逗號。超出這個子集的值請改用旗標。

## 通訊協定

請以 HTTP/1.1 傳送，並帶上 `Authorization: Bearer <value>`。用戶端可以把下面這則 JSON-RPC 訊息 POST 到 `/tools`，`Content-Length` 的位元組數要正確，並加上 `Accept: text/event-stream`：

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"example","version":"1"}}}
```

**指令路由。** POST 會把一則壓成單行、以換行分隔的訊息送給子行程。字串和有號整數的 ID 會拿來和回覆配對。每個回應都是 JSON；用戶端接受 `text/event-stream` 時，則是一則 SSE 訊息。通知會回 202。子行程在第一次請求時才啟動。有狀態的用戶端請只用一個槽位，並且每個信任邊界各用一條專屬路由；多出來的槽位是給彼此獨立、無狀態的工作行程用的。沒有工作階段親和性、批次模式、伺服器主動發出的雙向請求，也沒有長時間的通知串流。

**代理路由。** GET、POST、DELETE 會送到設定好的上游路徑。只會轉送內容協商標頭，以及 MCP 的工作階段、版本和事件 ID 標頭（`Content-Type`、`Accept`、`Mcp-Session-Id`、`Mcp-Protocol-Version`、`Last-Event-ID`），Bearer 值不會轉送。串流回應會原樣轉送。只支援可信任、以數字位址指定的純 HTTP 上游。

**探測端點。** GET `/health` 回報存活狀態。GET `/ready` 回報是否每條路由都還有空槽位。兩者和工具呼叫一樣，都要符合來源檢查並帶 Bearer 值。

| 狀態碼 | 意義 |
|---|---|
| `200` | JSON 或 SSE 回應。 |
| `202` | 已接受通知。 |
| `400` | 請求或 JSON-RPC 訊息格式錯誤。 |
| `401` | 沒有帶 Bearer 值，或值不正確。 |
| `403` | 來源不在允許清單內，或請求帶了 `Origin` 標頭。 |
| `404` | 沒有這條路由。 |
| `405` | 不允許的方法。 |
| `413` | 本文超過 1 MiB。 |
| `502` | 子行程無法啟動或提前結束，或上游失敗。 |
| `503` | 這條路由的槽位全部忙碌，或 `/ready` 發現有路由沒有空槽位。 |
| `504` | 逾時。逾時的子行程會被丟棄。 |

代理的逾時是套用在每一次個別的 I/O 等待上。

## 安全注意事項

- 請讓監聽埠留在可信任的網路內。需要傳輸層保護時，請在這個程式之外處理。
- 來源檢查看的是 socket 位址。帶有瀏覽器 `Origin` 標頭的請求會被拒絕。
- 存放 Bearer 值的環境變數會從工具行程的環境中移除；其他繼承而來的環境變數，工具行程仍然看得到。
- HTTP 輸入有上限：標頭 16 KiB、本文 1 MiB，每個本文只能有一個 `Content-Length`，每條連線只處理一個請求。

## 開發

請在 Unix 上使用近期的 stable 版 Rust 工具鏈。

```sh
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
```

整合測試會在臨時連接埠上啟動 loopback 監聽，並使用本機指令。不需要帳號、不需要從套件庫下載，也不需要遠端伺服器。這個 crate 禁用 `unsafe`。

## 授權

MIT 授權，詳見 [LICENSE](LICENSE)。
