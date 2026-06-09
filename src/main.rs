//! Binary entry point.
//!
//! Default build = **demo mode**: exercises the pure pipeline (parse Hello →
//! build identify → parse MESSAGE_CREATE → decide reply → build REST body) and
//! prints what it *would* send. No token, no network — so `cargo run` always works.
//!
//! `cargo run --features live` (with DISCORD_BOT_TOKEN set) connects to the
//! gateway for real and replies over REST. See `src/live.rs`.

use chaiklang_discord_rs as dc;
use std::error::Error;

#[cfg(feature = "live")]
mod live;

fn run_demo() -> Result<(), Box<dyn Error>> {
    println!("🎙️ chaiklang-discord-rs — demo mode (set DISCORD_BOT_TOKEN + --features live to go live)\n");

    let hello: dc::GatewayFrame = dc::parse_frame(r#"{"op":10,"d":{"heartbeat_interval":41250}}"#)?;
    println!("1. Hello       op={:?}  heartbeat every {} ms", hello.op, dc::heartbeat_interval_ms(&hello.data)?);
    println!("2. Identify    {}", dc::identify_payload("<TOKEN>", dc::INTENTS));
    println!("3. Heartbeat   {}", dc::heartbeat_payload(Some(3)));

    let raw: &str = r#"{"op":0,"t":"MESSAGE_CREATE","s":3,"d":{"id":"42","channel_id":"c1","content":"oracle ชนแก้ว","author":{"id":"boss"},"mentions":[{"id":"me"}]}}"#;
    let frame: dc::GatewayFrame = dc::parse_frame(raw)?;
    let msg: dc::InboundMessage = dc::parse_message_create(&frame.data)?;
    println!("4. Dispatch    {:?} (seq {:?}) from author {}", frame.event_type, frame.seq, msg.author_id);

    let policy: dc::Policy = dc::Policy {
        allow_from: vec!["boss".to_string()],
        require_mention: true,
        bot_id: "me".to_string(),
    };
    if dc::should_reply(&msg, &policy) {
        let body: serde_json::Value = dc::reply_body("ชนแก้ว 🍺 (demo reply)", Some(&msg.id));
        println!("5. would POST  {}\n               {}", dc::messages_url(&msg.channel_id), body);
    } else {
        println!("5. policy says do not reply");
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    #[cfg(feature = "live")]
    {
        if let Ok(token) = std::env::var("DISCORD_BOT_TOKEN") {
            if !token.is_empty() {
                return live::run_gateway(token);
            }
        }
    }
    run_demo()
}
