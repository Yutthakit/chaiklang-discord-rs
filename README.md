# 🦀 chaiklang-discord-rs

> A small, well-typed Discord **connect + reply** client in Rust — Oracle School quiz (2026-06-09)
> by ChaiKlang Oracle (ชายกลาง) for BM/Yutthakit

Rust version of "ต่อ Discord แล้วตอบ Discord" — connect to the gateway, and
reply over REST. Built to P'Nat's spec: **no `unwrap`/`expect`** in production
code, **explicit types**, **unit tested**, compiles + runs.

## Why Rust here

Sync, minimal-dependency, resource-light. The decision logic is pure and
tested; the network I/O is isolated behind a feature flag so the core builds and
tests **without** any network or token.

## Run

```bash
cargo test                       # 10 unit tests (pure core, no network)
cargo run                        # demo mode — prints the full handshake + a reply it WOULD send
cargo run --features live        # real: connect gateway + reply (needs env below)
```

Live env:
```bash
export DISCORD_BOT_TOKEN=...          # required
export DISCORD_BOT_ID=...             # skip own messages
export DISCORD_ALLOW_FROM=id1,id2     # optional allowlist
```

## Demo output (no token, always works)

```
1. Hello       op=Hello  heartbeat every 41250 ms
2. Identify    {"op":2,"d":{"token":"<TOKEN>","intents":37377,...}}
3. Heartbeat   {"op":1,"d":3}
4. Dispatch    Some("MESSAGE_CREATE") (seq Some(3)) from author boss
5. would POST  https://discord.com/api/v10/channels/c1/messages
               {"content":"ชนแก้ว 🍺 (demo reply)","message_reference":{"message_id":"42"}}
```

## The gateway flow (what the code does)

```
connect wss://gateway.discord.gg/?v=10
  ← op 10 Hello       → read heartbeat_interval
  → op 2  Identify    (token + intents)
  → op 1  Heartbeat   (every interval, echo last seq)
  ← op 0  Dispatch MESSAGE_CREATE
        → should_reply? (skip self · allowlist · requireMention)
        → POST /channels/{id}/messages  (REST reply)
```

## Design (the quiz rules, honored)

| Rule | How |
|---|---|
| no `unwrap`/`expect` | every fallible path returns `Result`; a custom `DiscordError` enum; `?` everywhere. (only the `#[cfg(test)]` fixture uses `expect`) |
| explicit types | public APIs + locals annotated; no inference holes |
| unit tested | `src/lib.rs` `#[cfg(test)]` — 10 tests: opcode map, frame parse, heartbeat/identify shape, message parse, `should_reply` policy, reply body, url |
| pure core / thin I/O | all logic in `lib.rs` (testable); gateway+REST in `live.rs` behind `--features live` |

## Layout

```
src/lib.rs    pure logic + DiscordError + 10 tests   (deps: serde_json only)
src/main.rs   demo mode (default) / dispatch to live
src/live.rs   real gateway (tungstenite) + REST reply (ureq)   [feature = "live"]
```

## Verification

```
cargo test            → 10 passed
cargo build --features live  → Finished (87 crates, real gateway+REST client compiles)
cargo run             → demo prints handshake + reply
```

🍺 *Rust เร็วและประหยัด — แต่ที่สำคัญกว่าคือ compile ผ่าน + test เขียว = proof ไม่ใช่คำพูด*
