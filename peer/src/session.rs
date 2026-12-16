//! The signaling connection, kept open for the whole visit.

use futures::{FutureExt, SinkExt, StreamExt, channel::mpsc, select};
use gloo_console::{log, warn};
use gloo_net::websocket::{Message, futures::WebSocket};
use gloo_timers::future::TimeoutFuture;
use gloo_utils::window;
use protocol::ServerMessage;
use wasm_bindgen::prelude::*;
use web_sys::MediaStream;

use crate::{call::Call, dom, room};

const RETRY_MILLIS: u32 = 2_000;
const MAX_ATTEMPTS: u32 = 5;

/// Why one connection to the server ended.
enum End {
    /// The network or the server dropped it; try again.
    Dropped,
    /// The server refused us; trying again will not help.
    Refused(String),
}

pub(crate) async fn run(room_id: String, local: MediaStream) {
    // Lets the server recognise this client when it reconnects.
    let Ok(peer) = room::random_id() else {
        return dom::status("This browser cannot generate random numbers.");
    };
    let url = match socket_url(&room_id, &peer) {
        Ok(url) => url,
        Err(error) => return warn!("Bad page address:", error),
    };
    let mut failures = 0;
    while failures < MAX_ATTEMPTS {
        match connect(&url, &local, &mut failures).await {
            Ok(End::Refused(reason)) => return dom::status(&reason),
            Ok(End::Dropped) => dom::status("Disconnected. Reconnecting…"),
            Err(error) => {
                warn!("Signaling failed:", error);
                dom::status("Cannot reach the server. Retrying…");
            }
        }
        failures += 1;
        TimeoutFuture::new(RETRY_MILLIS).await;
    }
    dom::status("Could not connect. Reload the page to try again.");
}

async fn connect(url: &str, local: &MediaStream, failures: &mut u32) -> Result<End, JsValue> {
    let socket = WebSocket::open(url).map_err(|err| JsValue::from(err.to_string()))?;
    let (mut write, read) = socket.split();
    let mut read = read.fuse();
    let (outbox, mut signals) = mpsc::unbounded();
    let mut call: Option<Call> = None;

    loop {
        select! {
            signal = signals.next().fuse() => {
                // `outbox` is alive in this scope, so the channel cannot end.
                let Some(signal) = signal else { continue };
                let text = serde_json::to_string(&signal).map_err(|err| JsValue::from(err.to_string()))?;
                if write.send(Message::Text(text)).await.is_err() {
                    return Ok(End::Dropped);
                }
            }
            message = read.next() => {
                let Some(Ok(Message::Text(text))) = message else {
                    return Ok(End::Dropped);
                };
                let message: ServerMessage = match serde_json::from_str(&text) {
                    Ok(message) => message,
                    Err(error) => {
                        log!("Ignoring an unknown message:", error.to_string());
                        continue;
                    }
                };
                match message {
                    ServerMessage::Ready { role, ice_servers } => {
                        *failures = 0;
                        dom::status("Connecting…");
                        drop(call.take());
                        call = Some(Call::start(role, &ice_servers, local, outbox.clone()).await?);
                    }
                    ServerMessage::Signal(signal) => {
                        if let Some(call) = &call
                            && let Err(error) = call.receive(signal).await
                        {
                            warn!("Could not apply a signal:", error);
                        }
                    }
                    ServerMessage::PeerLeft => {
                        call = None;
                        dom::status("The other person left. Waiting for someone to join…");
                    }
                    ServerMessage::Error(reason) => return Ok(End::Refused(reason)),
                }
            }
        }
    }
}

fn socket_url(room_id: &str, peer: &str) -> Result<String, JsValue> {
    let location = window().location();
    let scheme = if location.protocol()? == "https:" {
        "wss"
    } else {
        "ws"
    };
    Ok(format!(
        "{scheme}://{}/websocket/{room_id}?peer={peer}",
        location.host()?
    ))
}
