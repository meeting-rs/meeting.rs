//! Messages between the browser and the signaling server, and the rules of a room.

use serde::{Deserialize, Serialize};

/// Largest signaling message the server accepts, in bytes.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;

/// Peers in one room.
pub const ROOM_SIZE: usize = 2;

/// Length of the room and peer ids the client generates.
pub const ID_LEN: usize = 32;

/// What one peer sends to the other. This is all a client may send.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Signal {
    Offer(String),
    Answer(String),
    IceCandidate(IceCandidate),
    /// Whether the sender has a picture to show. A receiver cannot tell by
    /// itself: its last frame just stays frozen.
    Video(bool),
}

/// What the server sends to a client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ServerMessage {
    /// Both peers are present. The initiator makes the offer.
    Ready {
        role: Role,
        ice_servers: Vec<IceServer>,
    },
    /// Relayed from the other peer.
    Signal(Signal),
    /// The other peer is gone. Another may join.
    PeerLeft,
    /// The server refused this client and will close the connection.
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Role {
    Initiator,
    Responder,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IceCandidate {
    pub candidate: String,
    pub sdp_mid: Option<String>,
    pub sdp_m_line_index: Option<u16>,
}

/// Same shape as the browser's `RTCIceServer`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IceServer {
    pub urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

impl IceServer {
    /// A TURN relay with a fixed login, given as `host:port`. TCP is offered
    /// too, for networks that block UDP.
    pub fn relay(server: &str, username: String, credential: String) -> Self {
        Self {
            urls: vec![
                format!("turn:{server}"),
                format!("turn:{server}?transport=tcp"),
            ],
            username: Some(username),
            credential: Some(credential),
        }
    }
}

/// What happens to a client that wants to join a room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Admission {
    /// The first one in waits.
    Wait,
    /// The room is now complete.
    Pair,
    /// No space left.
    Full,
}

/// Decides admission from the number of peers already in the room.
pub fn admit(occupants: usize) -> Admission {
    match occupants + 1 {
        n if n < ROOM_SIZE => Admission::Wait,
        ROOM_SIZE => Admission::Pair,
        _ => Admission::Full,
    }
}

/// Room ids are unguessable: [`ID_LEN`] lowercase hex digits (128 bits). Peer
/// ids, which let a reconnecting client reclaim its place, look the same.
pub fn is_valid_id(id: &str) -> bool {
    id.len() == ID_LEN && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixed_relay_is_offered_over_udp_and_tcp() {
        let server = IceServer::relay("example.com:3478", "user".into(), "secret".into());
        assert_eq!(
            server.urls,
            [
                "turn:example.com:3478",
                "turn:example.com:3478?transport=tcp"
            ]
        );
        assert_eq!(server.username.as_deref(), Some("user"));
        assert_eq!(server.credential.as_deref(), Some("secret"));
    }

    #[test]
    fn a_room_holds_two_peers() {
        assert_eq!(admit(0), Admission::Wait);
        assert_eq!(admit(1), Admission::Pair);
        assert_eq!(admit(2), Admission::Full);
        assert_eq!(admit(300), Admission::Full);
    }

    #[test]
    fn ids_are_128_bit_hex() {
        assert!(is_valid_id(&"0af9".repeat(8)));
        assert!(!is_valid_id(""));
        assert!(!is_valid_id("hello"));
        assert!(!is_valid_id(&"0".repeat(31)));
        assert!(!is_valid_id(&"0".repeat(33)));
        assert!(!is_valid_id(&"A".repeat(32)));
        assert!(!is_valid_id(&"/".repeat(32)));
    }

    #[test]
    fn clients_cannot_send_server_messages() {
        for text in [r#""PeerLeft""#, r#"{"Error":"x"}"#, "not json", "{}"] {
            assert!(serde_json::from_str::<Signal>(text).is_err(), "{text}");
        }
    }

    #[test]
    fn wire_format_matches_the_browser() {
        let server: IceServer = serde_json::from_str(r#"{"urls":["stun:a"]}"#).unwrap();
        assert_eq!(
            serde_json::to_string(&server).unwrap(),
            r#"{"urls":["stun:a"]}"#
        );
        assert_eq!(
            serde_json::to_string(&ServerMessage::Signal(Signal::Offer("o".into()))).unwrap(),
            r#"{"Signal":{"Offer":"o"}}"#
        );
    }
}
