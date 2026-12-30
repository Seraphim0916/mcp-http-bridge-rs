<div align="center">

# mcp-http-bridge-rs

<img src="docs/hero.ko.png" alt="mcp-http-bridge는 로컬 MCP stdio 명령과 HTTP 업스트림을 하나의 리스너로 노출하고, 허용 목록과 Bearer 토큰으로 보호한다" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · [繁體中文](README.zh-TW.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · **한국어**

</div>

## mcp-http-bridge-rs란?

mcp-http-bridge-rs는 고정된 로컬 MCP stdio 명령과 고정된 HTTP 업스트림을 하나의 HTTP 리스너로 노출합니다. 라우트마다 이름, 슬롯 풀, 타임아웃이 있습니다. 상태 확인과 도구 호출 모두 허용된 피어 주소와 Bearer 값이 있어야 합니다. Rust 표준 라이브러리만 사용하며 기본 리스너는 `127.0.0.1:8080`입니다.

## 빠른 시작

```sh
# 1. 빌드 (내려받을 크레이트 없음)
cargo build --locked --offline

# 2. 실행 환경을 통해 비공개 Bearer 값을 전달합니다
export BRIDGE_BEARER='choose-a-private-value'

# 3. 사용할 MCP 서버를 설치하고 example.toml의 명령을 바꾼 뒤 시작합니다
target/debug/mcp-http-bridge-rs --config example.toml
```

준비가 되면 `listening 127.0.0.1:8080`이 출력됩니다. [example.toml](example.toml)은 명령 라우트 하나와 프록시 라우트 하나를 정의합니다.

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

같은 설정을 플래그로도 줄 수 있습니다. 엔드포인트마다 `--route`를, 명령 인자마다 `--arg`를 반복하세요. 명령은 셸을 거치지 않고 실행됩니다.

```sh
target/debug/mcp-http-bridge-rs --listen 127.0.0.1:8080 \
  --allow 127.0.0.1/32,::1/128 --token-env BRIDGE_BEARER \
  --route tools --command my-mcp-tool --arg serve --pool 1 --timeout-ms 30000 \
  --route relay --upstream http://127.0.0.1:9200/mcp --pool 4 --timeout-ms 15000
```

## 옵션

```text
mcp-http-bridge-rs [--config FILE] [--listen IP:PORT] [--allow CIDR,...] [--token-env NAME]
                   --route NAME (--command PROGRAM [--arg VALUE]... | --upstream http://IP:PORT/path)
                   [--pool N] [--timeout-ms N] [--route ...]
```

| 플래그 | 기본값 | 의미 |
|---|---|---|
| `--config FILE` | — | 파일에서 설정을 읽습니다. 다른 플래그 없이 단독으로 사용합니다. |
| `--listen IP:PORT` | `127.0.0.1:8080` | 리스너 주소. |
| `--allow CIDR,...` | `127.0.0.1/32,::1/128` | 연결을 허용할 피어 주소. |
| `--token-env NAME` | `BRIDGE_BEARER` | Bearer 값을 담은 환경 변수 이름. |
| `--route NAME` | — | 라우트 정의를 시작합니다. 영문자, 숫자, `-`, `_`를 쓸 수 있으며 `health`와 `ready`는 예약되어 있습니다. |
| `--command PROGRAM` | — | 라우트를 stdio MCP 명령으로 만듭니다. |
| `--arg VALUE` | — | 명령에 인자 하나를 추가합니다. 반복할 수 있습니다. |
| `--upstream URL` | — | 라우트를 `http://IP:PORT/path`로 가는 프록시로 만듭니다. |
| `--pool N` | `1` | 라우트의 슬롯 수. 1부터 128까지. |
| `--timeout-ms N` | `30000` | 라우트별 타임아웃(밀리초). |
| `--help`, `-h` | — | 사용법을 출력합니다. |

라우트마다 `--command`와 `--upstream` 중 정확히 하나가 필요합니다. Bearer 값은 비어 있으면 안 되고, 공백 없는 출력 가능한 ASCII 문자여야 합니다. 잘못된 설정은 리스너를 바인드하기 전에 거부됩니다.

**설정 파일.** 리더는 TOML의 일부만 받아들입니다. 한 줄 전체 주석, 키마다 이스케이프 없는 문자열 또는 양의 십진수 하나, 라우트마다 `[[routes]]` 테이블 하나입니다. 각 테이블에서는 `name`을 맨 먼저 적으세요. `args`는 한 줄에 쓰는 문자열 배열이며 문자열 안에 쉼표를 넣을 수 없습니다. 이 범위를 벗어나는 값은 플래그로 지정하세요.

## 프로토콜

HTTP/1.1로 `Authorization: Bearer <value>`를 붙여 보냅니다. 클라이언트는 아래의 JSON-RPC 메시지 하나를 바이트 수가 정확한 `Content-Length`와 `Accept: text/event-stream`을 붙여 `/tools`로 POST할 수 있습니다.

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"example","version":"1"}}}
```

**명령 라우트.** POST는 한 줄로 압축해 줄바꿈으로 구분한 메시지 하나를 자식 프로세스에 보냅니다. 문자열 ID와 부호 있는 정수 ID를 응답과 대조합니다. 응답은 JSON이며, 클라이언트가 `text/event-stream`을 받아들이면 SSE 메시지 하나가 됩니다. 알림에는 202를 돌려줍니다. 자식 프로세스는 첫 요청이 올 때 시작됩니다. 상태를 가지는 클라이언트에는 슬롯을 하나만 쓰고, 신뢰 경계마다 전용 라우트를 두세요. 추가 슬롯은 서로 독립적이고 상태가 없는 워커를 위한 것입니다. 세션 고정, 배치 모드, 서버가 보내는 양방향 요청, 장시간 알림 피드는 없습니다.

**프록시 라우트.** GET, POST, DELETE는 설정된 업스트림 경로로 전달됩니다. 콘텐츠 협상 헤더와 MCP 세션, 버전, 이벤트 ID 헤더(`Content-Type`, `Accept`, `Mcp-Session-Id`, `Mcp-Protocol-Version`, `Last-Event-ID`)만 전달하며 Bearer 값은 전달하지 않습니다. 스트리밍 응답은 그대로 통과합니다. 숫자 소켓 주소로 지정한, 신뢰할 수 있는 평문 HTTP 업스트림만 지원합니다.

**프로브.** GET `/health`는 생존 여부를 알려 줍니다. GET `/ready`는 모든 라우트에 빈 슬롯이 있는지 알려 줍니다. 둘 다 도구 호출과 똑같이 피어 확인과 Bearer 값이 필요합니다.

| 상태 코드 | 의미 |
|---|---|
| `200` | JSON 또는 SSE 응답. |
| `202` | 알림을 받았습니다. |
| `400` | 요청 또는 JSON-RPC 메시지 형식이 잘못되었습니다. |
| `401` | Bearer 값이 없거나 틀렸습니다. |
| `403` | 피어가 허용 목록에 없거나 `Origin` 헤더가 있습니다. |
| `404` | 알 수 없는 라우트입니다. |
| `405` | 허용되지 않는 메서드입니다. |
| `413` | 본문이 1 MiB를 넘습니다. |
| `502` | 자식 프로세스를 시작하지 못했거나 일찍 종료되었거나, 업스트림이 실패했습니다. |
| `503` | 라우트의 모든 슬롯이 사용 중이거나, `/ready`에서 빈 슬롯이 없는 라우트가 발견되었습니다. |
| `504` | 시간 초과. 시간 초과된 자식 프로세스는 폐기됩니다. |

프록시 타임아웃은 각각의 I/O 대기에 적용됩니다.

## 보안 참고 사항

- 리스너는 신뢰할 수 있는 네트워크 안에 두세요. 전송 구간 보호가 필요하면 이 프로세스 바깥에서 처리하세요.
- 피어 확인에는 소켓 주소를 사용합니다. 브라우저의 `Origin` 헤더가 있는 요청은 거부됩니다.
- Bearer 값을 담은 환경 변수는 도구 프로세스에서 제거됩니다. 그 밖에 상속된 환경 변수는 도구 프로세스에서도 그대로 사용할 수 있습니다.
- HTTP 입력에는 한도가 있습니다. 헤더 16 KiB, 본문 1 MiB, 본문당 `Content-Length` 하나, 연결당 요청 하나입니다.

## 개발

Unix에서 최신 stable Rust 툴체인을 사용하세요.

```sh
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
```

통합 테스트는 임시 포트에서 루프백 리스너를 시작하고 로컬 명령을 사용합니다. 계정, 레지스트리 다운로드, 원격 서버가 필요 없습니다. 이 크레이트는 `unsafe` 코드를 금지합니다.

## 라이선스

MIT 라이선스입니다. [LICENSE](LICENSE)를 참고하세요.
