//! Probe: the coordinator as a Cloudflare Worker with one Durable Object.
//!
//! It speaks the same protocol as `coordinator`, so the web client is unchanged.
//! Sockets are hibernatable, so per-connection state lives in each socket's
//! attachment rather than in memory.

use protocol::{Event, Role};
use serde::{Deserialize, Serialize};
use worker::*;

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    if req.path() != "/websocket" {
        return Response::error("Not found", 404);
    }
    // A single object pairs everyone. See the README for how to shard it.
    env.durable_object("LOBBY")?
        .get_by_name("lobby")?
        .fetch_with_request(req)
        .await
}

#[derive(Serialize, Deserialize)]
struct Member {
    passphrase: String,
    role: Role,
}

#[durable_object]
pub struct Lobby {
    state: State,
}

impl Lobby {
    fn member(ws: &WebSocket) -> Option<Member> {
        ws.deserialize_attachment().ok().flatten()
    }

    fn members(&self, passphrase: &str) -> Vec<WebSocket> {
        self.state
            .get_websockets()
            .into_iter()
            .filter(|ws| Self::member(ws).is_some_and(|m| m.passphrase == passphrase))
            .collect()
    }

    fn join(&self, ws: &WebSocket, passphrase: String) -> Result<()> {
        let others = self.members(&passphrase);
        let role = match others.as_slice() {
            [] => Role::Initiator,
            [_] => Role::Responder,
            _ => return reject(ws, "A session with the same passphrase already exists!"),
        };
        ws.serialize_attachment(Member {
            passphrase,
            role: role.clone(),
        })?;

        if let [first] = others.as_slice() {
            send(first, &Event::Role(role.opposite()))?;
            send(ws, &Event::Role(role))?;
        }
        Ok(())
    }

    /// Ends a session: forget both members and close both sockets.
    fn leave(&self, ws: &WebSocket) {
        let Some(member) = Self::member(ws) else {
            return;
        };
        for socket in self.members(&member.passphrase) {
            // Clear the attachment first so a closing socket no longer counts.
            let _ = socket.serialize_attachment(None::<Member>);
            let _ = socket.close(Some(1000), Some("session ended"));
        }
    }
}

impl DurableObject for Lobby {
    fn new(state: State, _env: Env) -> Self {
        Self { state }
    }

    async fn fetch(&self, _req: Request) -> Result<Response> {
        let pair = WebSocketPair::new()?;
        self.state.accept_web_socket(&pair.server);
        Response::from_websocket(pair.client)
    }

    async fn websocket_message(
        &self,
        ws: WebSocket,
        message: WebSocketIncomingMessage,
    ) -> Result<()> {
        let WebSocketIncomingMessage::String(text) = message else {
            return reject(&ws, "Expected a text message.");
        };
        let Ok(event) = serde_json::from_str::<Event>(&text) else {
            return reject(&ws, "Invalid message.");
        };

        match (Self::member(&ws), event) {
            (None, Event::Passphrase(passphrase)) => self.join(&ws, passphrase),
            (None, _) => reject(&ws, "First message should be a passphrase string."),
            (Some(_), Event::CloseConnection) => {
                // Only this side is done; the other may still be connecting.
                ws.serialize_attachment(None::<Member>)?;
                ws.close(Some(1000), Some("done"))
            }
            (Some(member), _) => {
                for peer in self.members(&member.passphrase) {
                    if Self::member(&peer)
                        .is_some_and(|m| m.role.to_string() != member.role.to_string())
                    {
                        peer.send_with_str(&text)?;
                    }
                }
                Ok(())
            }
        }
    }

    async fn websocket_close(
        &self,
        ws: WebSocket,
        _code: usize,
        _reason: String,
        _was_clean: bool,
    ) -> Result<()> {
        self.leave(&ws);
        Ok(())
    }

    async fn websocket_error(&self, ws: WebSocket, _error: Error) -> Result<()> {
        self.leave(&ws);
        Ok(())
    }
}

fn send(ws: &WebSocket, event: &Event) -> Result<()> {
    ws.send(event)
}

fn reject(ws: &WebSocket, reason: &str) -> Result<()> {
    send(ws, &Event::Error(reason.into()))?;
    ws.close(Some(1008), Some("rejected"))
}
