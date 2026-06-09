//! chaiklang-discord-rs — a small, well-typed Discord *connect + reply* client.
//!
//! All decision logic lives here as pure functions so it can be unit-tested
//! without a network connection or a bot token. Rules for this crate:
//!   - **no `unwrap` / `expect`** — every fallible path returns `Result`
//!   - **explicit types** — no inference holes on public APIs
//!   - the gateway flow mirrors what we studied: Hello(op10) → Heartbeat(op1)
//!     → Identify(op2) → Dispatch(op0, MESSAGE_CREATE), then reply over REST.

use serde_json::{json, Value};
use std::fmt;

/// Errors this library can produce. No panics anywhere.
#[derive(Debug, PartialEq, Eq)]
pub enum DiscordError {
    Parse(String),
    MissingField(&'static str),
}

impl fmt::Display for DiscordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiscordError::Parse(s) => write!(f, "parse error: {s}"),
            DiscordError::MissingField(s) => write!(f, "missing field: {s}"),
        }
    }
}

impl std::error::Error for DiscordError {}

/// Discord gateway opcodes we handle.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Opcode {
    Dispatch,
    Heartbeat,
    Identify,
    Hello,
    HeartbeatAck,
    Other(u8),
}

impl Opcode {
    pub fn from_u8(n: u8) -> Opcode {
        match n {
            0 => Opcode::Dispatch,
            1 => Opcode::Heartbeat,
            2 => Opcode::Identify,
            10 => Opcode::Hello,
            11 => Opcode::HeartbeatAck,
            other => Opcode::Other(other),
        }
    }
}

/// A parsed gateway frame: `{ "op", "s", "t", "d" }`.
#[derive(Debug, Clone)]
pub struct GatewayFrame {
    pub op: Opcode,
    pub seq: Option<u64>,
    pub event_type: Option<String>,
    pub data: Value,
}

/// Parse a raw gateway text frame into a typed [`GatewayFrame`].
pub fn parse_frame(raw: &str) -> Result<GatewayFrame, DiscordError> {
    let v: Value = serde_json::from_str(raw).map_err(|e| DiscordError::Parse(e.to_string()))?;
    let op_n: u64 = v
        .get("op")
        .and_then(Value::as_u64)
        .ok_or(DiscordError::MissingField("op"))?;
    let op: Opcode = Opcode::from_u8(op_n as u8);
    let seq: Option<u64> = v.get("s").and_then(Value::as_u64);
    let event_type: Option<String> = v.get("t").and_then(Value::as_str).map(str::to_string);
    let data: Value = v.get("d").cloned().unwrap_or(Value::Null);
    Ok(GatewayFrame { op, seq, event_type, data })
}

/// Pull `heartbeat_interval` (ms) out of a Hello frame's data.
pub fn heartbeat_interval_ms(hello_data: &Value) -> Result<u64, DiscordError> {
    hello_data
        .get("heartbeat_interval")
        .and_then(Value::as_u64)
        .ok_or(DiscordError::MissingField("heartbeat_interval"))
}

/// Build an op-1 heartbeat payload (echoes last sequence, or null).
pub fn heartbeat_payload(seq: Option<u64>) -> String {
    json!({ "op": 1, "d": seq }).to_string()
}

/// Build an op-2 identify payload.
pub fn identify_payload(token: &str, intents: u32) -> String {
    json!({
        "op": 2,
        "d": {
            "token": token,
            "intents": intents,
            "properties": { "os": "linux", "browser": "chaiklang-rs", "device": "chaiklang-rs" }
        }
    })
    .to_string()
}

/// The subset of a MESSAGE_CREATE payload we act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboundMessage {
    pub id: String,
    pub channel_id: String,
    pub author_id: String,
    pub content: String,
    pub mentions: Vec<String>,
}

/// Parse a MESSAGE_CREATE `d` object into an [`InboundMessage`].
pub fn parse_message_create(data: &Value) -> Result<InboundMessage, DiscordError> {
    let str_field = |key: &'static str| -> Result<String, DiscordError> {
        data.get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or(DiscordError::MissingField(key))
    };
    let author_id: String = data
        .get("author")
        .and_then(|a| a.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or(DiscordError::MissingField("author.id"))?;
    let mentions: Vec<String> = data
        .get("mentions")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let content: String = data
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Ok(InboundMessage {
        id: str_field("id")?,
        channel_id: str_field("channel_id")?,
        author_id,
        content,
        mentions,
    })
}

/// Access policy — mirrors the Discord plugin's `access.json` group.
#[derive(Debug, Clone)]
pub struct Policy {
    pub allow_from: Vec<String>,
    pub require_mention: bool,
    pub bot_id: String,
}

/// Decide whether the bot should reply: skip own messages, enforce the
/// allowlist, and honor `requireMention` (anti-pile-on in shared rooms).
pub fn should_reply(msg: &InboundMessage, policy: &Policy) -> bool {
    if msg.author_id == policy.bot_id {
        return false;
    }
    if !policy.allow_from.is_empty() && !policy.allow_from.contains(&msg.author_id) {
        return false;
    }
    if policy.require_mention && !msg.mentions.contains(&policy.bot_id) {
        return false;
    }
    true
}

/// Build the REST reply body for `POST /channels/{id}/messages`.
pub fn reply_body(content: &str, reply_to: Option<&str>) -> Value {
    match reply_to {
        Some(message_id) => json!({
            "content": content,
            "message_reference": { "message_id": message_id }
        }),
        None => json!({ "content": content }),
    }
}

/// REST endpoint for a channel's messages.
pub fn messages_url(channel_id: &str) -> String {
    format!("https://discord.com/api/v10/channels/{channel_id}/messages")
}

/// Gateway intents we need: GUILDS | GUILD_MESSAGES | MESSAGE_CONTENT | DIRECT_MESSAGES.
pub const INTENTS: u32 = (1 << 0) | (1 << 9) | (1 << 15) | (1 << 12);

#[cfg(test)]
mod tests {
    use super::*;

    fn back(s: &str) -> Value {
        // tests parse payloads back to Value (key order is irrelevant this way)
        serde_json::from_str(s).expect("test fixture must be valid json")
    }

    #[test]
    fn opcode_mapping() {
        assert_eq!(Opcode::from_u8(0), Opcode::Dispatch);
        assert_eq!(Opcode::from_u8(10), Opcode::Hello);
        assert_eq!(Opcode::from_u8(11), Opcode::HeartbeatAck);
        assert_eq!(Opcode::from_u8(7), Opcode::Other(7));
    }

    #[test]
    fn parses_hello_and_reads_interval() -> Result<(), DiscordError> {
        let frame = parse_frame(r#"{"op":10,"d":{"heartbeat_interval":41250}}"#)?;
        assert_eq!(frame.op, Opcode::Hello);
        assert_eq!(heartbeat_interval_ms(&frame.data)?, 41250);
        Ok(())
    }

    #[test]
    fn missing_op_is_error_not_panic() {
        assert_eq!(parse_frame(r#"{"d":{}}"#).err(), Some(DiscordError::MissingField("op")));
        assert!(matches!(parse_frame("not json"), Err(DiscordError::Parse(_))));
    }

    #[test]
    fn heartbeat_payload_shape() {
        let v = back(&heartbeat_payload(Some(7)));
        assert_eq!(v["op"], json!(1));
        assert_eq!(v["d"], json!(7));
        let null_seq = back(&heartbeat_payload(None));
        assert_eq!(null_seq["d"], Value::Null);
    }

    #[test]
    fn identify_payload_shape() {
        let v = back(&identify_payload("TOKEN123", INTENTS));
        assert_eq!(v["op"], json!(2));
        assert_eq!(v["d"]["token"], json!("TOKEN123"));
        assert_eq!(v["d"]["intents"], json!(INTENTS));
        assert_eq!(v["d"]["properties"]["browser"], json!("chaiklang-rs"));
    }

    #[test]
    fn parse_message_create_extracts_fields() -> Result<(), DiscordError> {
        let data = json!({
            "id": "111", "channel_id": "222", "content": "hi",
            "author": { "id": "333" },
            "mentions": [ { "id": "999" } ]
        });
        let m = parse_message_create(&data)?;
        assert_eq!(m.id, "111");
        assert_eq!(m.channel_id, "222");
        assert_eq!(m.author_id, "333");
        assert_eq!(m.mentions, vec!["999".to_string()]);
        Ok(())
    }

    fn msg(author: &str, mentions: &[&str]) -> InboundMessage {
        InboundMessage {
            id: "1".into(),
            channel_id: "c".into(),
            author_id: author.into(),
            content: "x".into(),
            mentions: mentions.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn should_reply_respects_allowlist_self_and_mention() {
        let policy = Policy {
            allow_from: vec!["boss".into()],
            require_mention: true,
            bot_id: "me".into(),
        };
        assert!(!should_reply(&msg("me", &["me"]), &policy)); // own message
        assert!(!should_reply(&msg("stranger", &["me"]), &policy)); // not allowlisted
        assert!(!should_reply(&msg("boss", &[]), &policy)); // allowed but no mention
        assert!(should_reply(&msg("boss", &["me"]), &policy)); // allowed + mentioned
    }

    #[test]
    fn should_reply_empty_allowlist_allows_anyone() {
        let policy = Policy { allow_from: vec![], require_mention: false, bot_id: "me".into() };
        assert!(should_reply(&msg("anyone", &[]), &policy));
        assert!(!should_reply(&msg("me", &[]), &policy)); // still skip self
    }

    #[test]
    fn reply_body_with_and_without_reference() {
        let with = reply_body("hello", Some("555"));
        assert_eq!(with["content"], json!("hello"));
        assert_eq!(with["message_reference"]["message_id"], json!("555"));
        let plain = reply_body("hi", None);
        assert_eq!(plain.get("message_reference"), None);
    }

    #[test]
    fn messages_url_is_v10() {
        assert_eq!(messages_url("42"), "https://discord.com/api/v10/channels/42/messages");
    }
}
