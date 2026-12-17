//! Signaling server: a Worker that routes each room to its own Durable Object.
//!
//! Sockets are hibernatable, so per-connection state lives in each socket's
//! attachment rather than in memory.

use protocol::{
    Admission, IceServer, MAX_MESSAGE_BYTES, Role, ServerMessage, Signal, admit, is_valid_id,
};
use serde::Deserialize;
use worker::*;

const STUN_URL: &str = "stun:stun.cloudflare.com:3478";

/// Lifetime of TURN credentials. Longer than any expected call.
const TURN_TTL_SECONDS: u32 = 86_400;

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let path = req.path();
    let Some(room) = path.strip_prefix("/websocket/") else {
        return Response::error("Not found", 404);
    };
    if !is_valid_id(room) || peer_id(&req)?.is_none() {
        return Response::error("Invalid room or peer", 400);
    }
    if req.headers().get("Upgrade")?.as_deref() != Some("websocket") {
        return Response::error("Expected a WebSocket", 426);
    }
    // Browsers always send `Origin`; refuse pages served from elsewhere.
    let origin = req.headers().get("Origin")?;
    let same_origin = origin
        .and_then(|origin| Url::parse(&origin).ok())
        .is_some_and(|origin| req.url().is_ok_and(|url| url.origin() == origin.origin()));
    if !same_origin {
        return Response::error("Forbidden", 403);
    }
    let client = req.headers().get("CF-Connecting-IP")?.unwrap_or_default();
    if !env.rate_limiter("JOIN_LIMIT")?.limit(client).await?.success {
        return Response::error("Too many requests", 429);
    }

    env.durable_object("ROOMS")?
        .get_by_name(room)?
        .fetch_with_request(req)
        .await
}

/// The `peer` query parameter, if well formed.
fn peer_id(req: &Request) -> Result<Option<String>> {
    Ok(req
        .url()?
        .query_pairs()
        .find(|(key, value)| key == "peer" && is_valid_id(value))
        .map(|(_, value)| value.into_owned()))
}

#[durable_object]
pub struct Room {
    state: State,
    env: Env,
}

impl Room {
    /// The attachment is the peer id while the socket occupies a place in the
    /// room, and empty afterwards.
    fn member_id(ws: &WebSocket) -> Option<String> {
        ws.deserialize_attachment::<String>()
            .ok()
            .flatten()
            .filter(|id| !id.is_empty())
    }

    fn is_member(ws: &WebSocket) -> bool {
        Self::member_id(ws).is_some()
    }

    fn members(&self) -> Vec<WebSocket> {
        self.state
            .get_websockets()
            .into_iter()
            .filter(Self::is_member)
            .collect()
    }

    /// Frees the socket's place and tells whoever is left.
    fn leave(&self, ws: &WebSocket) -> Result<()> {
        if !Self::is_member(ws) {
            return Ok(());
        }
        ws.serialize_attachment("")?;
        for peer in self.members() {
            // The peer may be closing too; there is nobody to tell then.
            let _ = peer.send(&ServerMessage::PeerLeft);
        }
        Ok(())
    }

    /// Cloudflare TURN if configured, otherwise STUN plus the fixed relay if
    /// there is one.
    async fn ice_servers(&self) -> Vec<IceServer> {
        match self.turn_servers().await {
            Ok(Some(servers)) => return servers,
            Ok(None) => {}
            Err(error) => console_error!("TURN credentials unavailable: {error}"),
        }
        let mut servers = vec![IceServer {
            urls: vec![STUN_URL.into()],
            username: None,
            credential: None,
        }];
        servers.extend(self.fixed_relay());
        servers
    }

    /// A relay from any provider that issues a fixed username and password.
    fn fixed_relay(&self) -> Option<IceServer> {
        let secret = |name| Some(self.env.secret(name).ok()?.to_string());
        Some(IceServer::relay(
            &secret("TURN_SERVER")?,
            secret("TURN_USERNAME")?,
            secret("TURN_PASSWORD")?,
        ))
    }

    async fn turn_servers(&self) -> Result<Option<Vec<IceServer>>> {
        let (Ok(key_id), Ok(token)) = (
            self.env.secret("TURN_KEY_ID"),
            self.env.secret("TURN_KEY_API_TOKEN"),
        ) else {
            return Ok(None);
        };

        let headers = Headers::new();
        headers.set("Authorization", &format!("Bearer {token}"))?;
        headers.set("Content-Type", "application/json")?;
        let mut init = RequestInit::new();
        init.with_method(Method::Post)
            .with_headers(headers)
            .with_body(Some(
                serde_json::json!({ "ttl": TURN_TTL_SECONDS })
                    .to_string()
                    .into(),
            ));
        let url = format!(
            "https://rtc.live.cloudflare.com/v1/turn/keys/{key_id}/credentials/generate-ice-servers"
        );

        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Credentials {
            ice_servers: Vec<IceServer>,
        }
        let mut response = Fetch::Request(Request::new_with_init(&url, &init)?)
            .send()
            .await?;
        if !(200..300).contains(&response.status_code()) {
            return Err(format!("status {}", response.status_code()).into());
        }
        Ok(Some(response.json::<Credentials>().await?.ice_servers))
    }
}

impl DurableObject for Room {
    fn new(state: State, env: Env) -> Self {
        Self { state, env }
    }

    async fn fetch(&self, req: Request) -> Result<Response> {
        let Some(id) = peer_id(&req)? else {
            return Response::error("Invalid peer", 400);
        };
        // Fetched before counting members: other requests can run during an await,
        // and everything from the count onwards must happen in one go.
        let ice_servers = if self.members().len() < protocol::ROOM_SIZE {
            self.ice_servers().await
        } else {
            Vec::new()
        };

        // A returning client takes over its own seat. Telling the old socket why
        // matters if it is alive, as in a duplicated tab: the two would otherwise
        // keep replacing each other.
        for stale in self.members() {
            if Self::member_id(&stale).as_ref() == Some(&id) {
                stale.serialize_attachment("")?;
                let _ = reject(&stale, "You joined this meeting from another tab.");
            }
        }
        let others = self.members();
        let pair = WebSocketPair::new()?;
        self.state.accept_web_socket(&pair.server);
        match admit(others.len()) {
            Admission::Wait => pair.server.serialize_attachment(&id)?,
            Admission::Pair => {
                pair.server.serialize_attachment(&id)?;
                for peer in &others {
                    let _ = peer.send(&ServerMessage::Ready {
                        role: Role::Initiator,
                        ice_servers: ice_servers.clone(),
                    });
                }
                pair.server.send(&ServerMessage::Ready {
                    role: Role::Responder,
                    ice_servers,
                })?;
            }
            Admission::Full => reject(&pair.server, "This meeting already has two people.")?,
        }
        Response::from_websocket(pair.client)
    }

    async fn websocket_message(
        &self,
        ws: WebSocket,
        message: WebSocketIncomingMessage,
    ) -> Result<()> {
        if !Self::is_member(&ws) {
            return Ok(());
        }
        let signal = match message {
            WebSocketIncomingMessage::String(text) if text.len() <= MAX_MESSAGE_BYTES => {
                serde_json::from_str::<Signal>(&text).ok()
            }
            _ => None,
        };
        let Some(signal) = signal else {
            self.leave(&ws)?;
            return reject(&ws, "Invalid message.");
        };
        let relayed = ServerMessage::Signal(signal);
        for peer in self.members() {
            if peer != ws {
                peer.send(&relayed)?;
            }
        }
        Ok(())
    }

    async fn websocket_close(
        &self,
        ws: WebSocket,
        _code: usize,
        _reason: String,
        _was_clean: bool,
    ) -> Result<()> {
        self.leave(&ws)
    }

    async fn websocket_error(&self, ws: WebSocket, _error: Error) -> Result<()> {
        self.leave(&ws)
    }
}

fn reject(ws: &WebSocket, reason: &str) -> Result<()> {
    ws.send(&ServerMessage::Error(reason.into()))?;
    ws.close(Some(1008), Some("rejected"))
}
