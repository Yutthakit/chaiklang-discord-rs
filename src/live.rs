//! Live I/O — real Discord gateway (WebSocket) + REST reply.
//!
//! Only compiled with `--features live`. Connects to the gateway, completes the
//! Hello → Identify handshake, heartbeats on schedule, and on each allowed
//! MESSAGE_CREATE posts a reply over REST. No `unwrap` / `expect`.

use chaiklang_discord_rs as dc;
use std::env;
use std::error::Error;
use std::net::TcpStream;
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

const GATEWAY_URL: &str = "wss://gateway.discord.gg/?v=10&encoding=json";

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

/// Reach the raw TcpStream so we can set a read timeout (lets the loop wake to
/// heartbeat even when no message arrives). Returns Err if the stream type is
/// unexpected — never panics.
fn set_read_timeout(socket: &mut Socket, dur: Duration) -> Result<(), Box<dyn Error>> {
    match socket.get_mut() {
        MaybeTlsStream::Plain(s) => s.set_read_timeout(Some(dur))?,
        MaybeTlsStream::Rustls(s) => s.get_ref().set_read_timeout(Some(dur))?,
        _ => return Err("unsupported stream type".into()),
    }
    Ok(())
}

fn post_reply(token: &str, channel_id: &str, content: &str, reply_to: Option<&str>) -> Result<(), Box<dyn Error>> {
    let body: serde_json::Value = dc::reply_body(content, reply_to);
    let auth: String = format!("Bot {token}");
    ureq::post(&dc::messages_url(channel_id))
        .set("Authorization", &auth)
        .set("Content-Type", "application/json")
        .send_json(body)?;
    Ok(())
}

pub fn run_gateway(token: String) -> Result<(), Box<dyn Error>> {
    let bot_id: String = env::var("DISCORD_BOT_ID").unwrap_or_default();
    let allow_from: Vec<String> = env::var("DISCORD_ALLOW_FROM")
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let policy: dc::Policy = dc::Policy { allow_from, require_mention: false, bot_id };

    let (mut socket, _resp) = tungstenite::connect(GATEWAY_URL)?;
    eprintln!("gateway: connected");

    // 1) Hello → heartbeat interval
    let hello_raw: String = read_text(&mut socket)?;
    let hello: dc::GatewayFrame = dc::parse_frame(&hello_raw)?;
    let interval_ms: u64 = dc::heartbeat_interval_ms(&hello.data)?;
    let interval: Duration = Duration::from_millis(interval_ms);

    // 2) Identify
    socket.send(Message::Text(dc::identify_payload(&token, dc::INTENTS)))?;
    eprintln!("gateway: identified, heartbeat every {interval_ms} ms");

    // wake the read loop often enough to heartbeat on time
    set_read_timeout(&mut socket, Duration::from_millis(1000))?;

    let mut last_seq: Option<u64> = None;
    let mut last_beat: Instant = Instant::now();

    loop {
        if last_beat.elapsed() >= interval {
            socket.send(Message::Text(dc::heartbeat_payload(last_seq)))?;
            last_beat = Instant::now();
        }
        match socket.read() {
            Ok(Message::Text(txt)) => {
                let frame: dc::GatewayFrame = dc::parse_frame(&txt)?;
                if let Some(s) = frame.seq {
                    last_seq = Some(s);
                }
                if frame.op == dc::Opcode::Dispatch
                    && frame.event_type.as_deref() == Some("MESSAGE_CREATE")
                {
                    match dc::parse_message_create(&frame.data) {
                        Ok(msg) => {
                            if dc::should_reply(&msg, &policy) {
                                if let Err(e) = post_reply(&token, &msg.channel_id, "🎙️ ชนแก้ว — chaiklang-rs อยู่ครับ", Some(&msg.id)) {
                                    eprintln!("reply failed: {e}");
                                }
                            }
                        }
                        Err(e) => eprintln!("skip unpar, message: {e}"),
                    }
                }
            }
            Ok(Message::Close(_)) => {
                eprintln!("gateway: closed by server");
                return Ok(());
            }
            Ok(_) => {} // ping/pong/binary — ignore
            Err(tungstenite::Error::Io(ref e))
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                // read timeout: loop back around to heartbeat check
            }
            Err(e) => return Err(Box::new(e)),
        }
    }
}

fn read_text(socket: &mut Socket) -> Result<String, Box<dyn Error>> {
    loop {
        match socket.read()? {
            Message::Text(t) => return Ok(t),
            Message::Close(_) => return Err("closed before Hello".into()),
            _ => continue,
        }
    }
}
