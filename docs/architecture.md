# Architecture

```
browser A ──WebSocket──┐     Worker (checks, routing)      ┌──WebSocket── browser B
  (peer, WASM)         └──► Durable Object, one per room ◄─┘        (peer, WASM)

browser A ═══════════ WebRTC media: peer to peer, or relayed by TURN ═══════════ browser B
```

The Worker also serves `static/`.

## A meeting

1. The page puts a random 128-bit room id in the URL fragment. That link is the invitation.
2. On Join, the client captures media, then opens `/websocket/<room>?peer=<id>`.
3. When the second client arrives, both receive `Ready` with their role and ICE
   servers. The initiator sends the offer.
4. The server relays `Offer`, `Answer` and `IceCandidate` between the two.
5. Signaling stays open. A failed ICE connection is restarted by the initiator,
   and when one side leaves, the other gets `PeerLeft` and waits for a new one.

## Protection

- The room id is the only credential. Anyone who has the link can take a free place.
- Upgrades must come from the same origin.
- Each client address gets 30 connections a minute, counted per Cloudflare location.
- Messages over 64 KiB, or that are not a `Signal`, remove the sender.
- Cloudflare TURN credentials are created per session and expire after a day.
  The TURN key stays in the Worker. A fixed relay login (`TURN_SERVER`,
  `TURN_USERNAME`, `TURN_PASSWORD`) is sent to every client as it is.
- The room id is part of the WebSocket path, so it appears in request logs if you
  turn on Workers observability.

## Limits and open items

- Deployed at https://meeting-rs.beamlight.workers.dev. Not yet verified there:
  hibernation wake-up, TURN, and media between two browsers.
- A dropped signaling socket restarts the call, even if media was still flowing.
- There are no browser tests; `tests/smoke.py` covers signaling only.

## Costs

[Durable Objects](https://developers.cloudflare.com/durable-objects/platform/pricing)
are on the free plan with a daily request cap.
[TURN](https://developers.cloudflare.com/realtime/sfu/pricing) is free for the
first 1,000 GB a month, shared with the SFU, then $0.05 per GB (checked December 2026).
