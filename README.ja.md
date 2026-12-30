<div align="center">

# mcp-http-bridge-rs

<img src="docs/hero.ja.png" alt="mcp-http-bridge はローカルの MCP stdio コマンドと HTTP アップストリームを 1 つのリスナーで公開し、許可リストと Bearer トークンで保護する" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · [繁體中文](README.zh-TW.md) · [简体中文](README.zh-CN.md) · **日本語** · [한국어](README.ko.md)

</div>

## mcp-http-bridge-rs とは？

mcp-http-bridge-rs は、固定のローカル MCP stdio コマンドと固定の HTTP アップストリームを、1 つの HTTP リスナーで公開します。ルートごとに名前、スロットのプール、タイムアウトを設定します。ヘルスチェックでもツール呼び出しでも、許可された接続元アドレスと Bearer 値の両方が必要です。使うのは Rust の標準ライブラリだけで、既定のリスナーは `127.0.0.1:8080` です。

## クイックスタート

```sh
# 1. ビルド（クレートのダウンロードは不要）
cargo build --locked --offline

# 2. 起動する環境から、非公開の Bearer 値を渡す
export BRIDGE_BEARER='choose-a-private-value'

# 3. 自分の MCP サーバーをインストールし、example.toml のコマンドを書き換えてから起動する
target/debug/mcp-http-bridge-rs --config example.toml
```

準備ができると `listening 127.0.0.1:8080` と表示されます。[example.toml](example.toml) では、コマンドルートとプロキシルートを 1 つずつ定義しています。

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

同じ設定はフラグでも指定できます。エンドポイントごとに `--route` を、コマンド引数ごとに `--arg` を繰り返してください。コマンドはシェルを介さずに実行されます。

```sh
target/debug/mcp-http-bridge-rs --listen 127.0.0.1:8080 \
  --allow 127.0.0.1/32,::1/128 --token-env BRIDGE_BEARER \
  --route tools --command my-mcp-tool --arg serve --pool 1 --timeout-ms 30000 \
  --route relay --upstream http://127.0.0.1:9200/mcp --pool 4 --timeout-ms 15000
```

## オプション

```text
mcp-http-bridge-rs [--config FILE] [--listen IP:PORT] [--allow CIDR,...] [--token-env NAME]
                   --route NAME (--command PROGRAM [--arg VALUE]... | --upstream http://IP:PORT/path)
                   [--pool N] [--timeout-ms N] [--route ...]
```

| フラグ | 既定値 | 意味 |
|---|---|---|
| `--config FILE` | — | 設定をファイルから読み込みます。ほかのフラグとは併用せず、単独で使います。 |
| `--listen IP:PORT` | `127.0.0.1:8080` | リスナーのアドレス。 |
| `--allow CIDR,...` | `127.0.0.1/32,::1/128` | 接続を許可する接続元アドレス。 |
| `--token-env NAME` | `BRIDGE_BEARER` | Bearer 値を保持する環境変数の名前。 |
| `--route NAME` | — | ルートの定義を開始します。英数字、`-`、`_` が使えます。`health` と `ready` は予約済みです。 |
| `--command PROGRAM` | — | そのルートを stdio MCP コマンドにします。 |
| `--arg VALUE` | — | コマンドに引数を 1 つ追加します。繰り返し指定できます。 |
| `--upstream URL` | — | そのルートを `http://IP:PORT/path` へのプロキシにします。 |
| `--pool N` | `1` | ルートのスロット数。1 から 128 まで。 |
| `--timeout-ms N` | `30000` | ルートごとのタイムアウト（ミリ秒）。 |
| `--help`、`-h` | — | 使い方を表示します。 |

各ルートには `--command` か `--upstream` のどちらか一方だけを指定します。Bearer 値は空にできず、空白を含まない印字可能な ASCII 文字で指定します。不正な設定は、リスナーをバインドする前に拒否されます。

**設定ファイル。** リーダーが受け付けるのは TOML のサブセットです。行全体のコメント、キーごとにエスケープなしの文字列か正の 10 進数を 1 つ、ルートごとに `[[routes]]` テーブルを 1 つ、という形式です。各テーブルでは `name` を最初に書いてください。`args` は 1 行に収めた文字列の配列で、文字列の中にカンマは使えません。このサブセットに収まらない値にはフラグを使ってください。

## プロトコル

HTTP/1.1 で、`Authorization: Bearer <value>` を付けて送信します。クライアントは次の JSON-RPC メッセージ 1 件を、バイト数の正確な `Content-Length` と `Accept: text/event-stream` を付けて `/tools` に POST できます。

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"example","version":"1"}}}
```

**コマンドルート。** POST は、1 行にまとめた改行区切りのメッセージを 1 件、子プロセスに送ります。文字列と符号付き整数の ID を応答と突き合わせます。応答は JSON で、クライアントが `text/event-stream` を受け付ける場合は SSE メッセージ 1 件になります。通知には 202 を返します。子プロセスは最初のリクエストが来たときに起動します。ステートフルなクライアントにはスロットを 1 つだけ使い、信頼境界ごとに専用のルートを用意してください。それ以上のスロットは、互いに独立したステートレスなワーカー向けです。セッションアフィニティ、バッチモード、サーバー発の双方向リクエスト、長時間の通知フィードはありません。

**プロキシルート。** GET、POST、DELETE を、設定したアップストリームのパスに送ります。転送するのは、コンテンツネゴシエーションのヘッダーと、MCP のセッション、バージョン、イベント ID のヘッダーだけです（`Content-Type`、`Accept`、`Mcp-Session-Id`、`Mcp-Protocol-Version`、`Last-Event-ID`）。Bearer 値は転送しません。ストリーミング応答はそのまま通過します。対応しているのは、数値のソケットアドレスで指定した、信頼できる平文 HTTP のアップストリームだけです。

**プローブ。** GET `/health` は死活を報告します。GET `/ready` は、すべてのルートに空きスロットがあるかどうかを報告します。どちらも、ツール呼び出しと同じ接続元チェックと Bearer 値が必要です。

| ステータス | 意味 |
|---|---|
| `200` | JSON または SSE の応答。 |
| `202` | 通知を受け付けた。 |
| `400` | リクエストまたは JSON-RPC メッセージの形式が不正。 |
| `401` | Bearer 値がない、または誤っている。 |
| `403` | 接続元が許可リストにない、または `Origin` ヘッダーが付いている。 |
| `404` | 該当するルートがない。 |
| `405` | 許可されていないメソッド。 |
| `413` | ボディが 1 MiB を超えている。 |
| `502` | 子プロセスを起動できない、途中で終了した、またはアップストリームが失敗した。 |
| `503` | そのルートのスロットがすべて使用中、または `/ready` で空きスロットのないルートが見つかった。 |
| `504` | タイムアウト。タイムアウトした子プロセスは破棄されます。 |

プロキシのタイムアウトは、個々の I/O 待ちに対して適用されます。

## セキュリティ上の注意

- リスナーは信頼できるネットワーク内に置いてください。通信経路の保護が必要な場合は、このプロセスの外側で行ってください。
- 接続元のチェックにはソケットアドレスを使います。ブラウザの `Origin` ヘッダーが付いたリクエストは拒否します。
- Bearer 値を保持する環境変数は、ツールのプロセスからは取り除かれます。それ以外の継承された環境変数は、ツールのプロセスからも参照できます。
- HTTP の入力には上限があります。ヘッダーは 16 KiB、ボディは 1 MiB、`Content-Length` はボディにつき 1 つ、リクエストは接続につき 1 件です。

## 開発

Unix 上で最近の stable 版 Rust ツールチェーンを使ってください。

```sh
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
```

結合テストは、一時的なポートでループバックのリスナーを起動し、ローカルのコマンドを使います。アカウントも、レジストリからのダウンロードも、リモートサーバーも必要ありません。このクレートは `unsafe` を禁止しています。

## ライセンス

MIT ライセンスです。[LICENSE](LICENSE) をご覧ください。
