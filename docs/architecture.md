# Architecture review (December 2026)

## Today

```
browser A ──WebSocket──┐                      ┌──WebSocket── browser B
  (peer, WASM)         ├── coordinator (axum) ┤        (peer, WASM)
                       │   pairs by passphrase│
browser A ═════════════ WebRTC media, peer to peer ═════════════ browser B
                        (Google STUN, no TURN)
```

`protocol` defines the messages, `coordinator` pairs two clients and relays
between them, `peer` drives WebRTC. The split is sound and worth keeping.

## Problems

| # | Problem | Where | How we know |
|---|---|---|---|
| 1 | One non-JSON message aborts the whole server (`unwrap` with `panic = "abort"`) | `coordinator/src/router.rs` | Reproduced |
| 2 | A passphrase stays taken if the first client leaves before the second joins | `router.rs`, waiting on the notification channel | Reproduced |
| 3 | No TURN server, so calls fail between some networks | `peer/src/lib.rs` | Code reading |
| 4 | The passphrase is the only access control, has no rate limit, and is logged by default | `router.rs`, `main.rs` | Code reading |
| 5 | The join counter is a `u8` that wraps in release builds after 256 attempts, letting a later client become Initiator | `db.rs` | Code reading |
| 6 | The second client can signal before the first has subscribed, leaving the first waiting forever (narrow window) | `router.rs` | Code reading |
| 7 | Signaling closes once ICE connects, so there is no ICE restart or rejoin | `peer/src/lib.rs` | Code reading |
| 8 | Pressing Enter before choosing what to share hides the form and sends nothing | `peer/src/lib.rs`, `static/script.js` | Code reading |
| 9 | No automated tests | whole repository | Observed |

## Proposals, in order

1. **Stop the crash.** Reject bad messages instead of unwrapping, on both server
   and client. Cap message size. Small change, do it whatever else is decided.
2. **Replace `db.rs` with a room type.** A `Mutex<HashMap<Passphrase, Room>>`
   holding up to two senders does everything the Redis imitation does, with no
   counter, no notification channel and no separate cleanup. Fixes 2, 5 and 6.
   Put the pairing rules in a pure function so they can be unit tested, and share
   it with any Worker version.
3. **Move to Cloudflare** (below). Then delete `coordinator` instead of keeping
   two servers.
4. **Add TURN.** The server hands out short-lived credentials when a session
   starts, so no secret ships in the client. Fixes 3.
5. **Replace passphrases with random room links.** It fixes 4, and gives a room id
   that is safe to route on.
6. **Simplify the client.** Let Rust own all UI state (drop `script.js`), ask for
   media after Join, show errors on the page, and keep signaling open for the
   length of the call. Fixes 7 and 8.

Smaller items: move to Rust edition 2024, and reconsider `panic = "abort"` for
the native server.

## Cloudflare probe

Code: [experiments/cloudflare](../experiments/cloudflare).

| Part | Today | On Cloudflare |
|---|---|---|
| Static files | `ServeDir` | Workers static assets |
| Signaling | axum WebSocket | Worker plus Durable Object with WebSocket hibernation |
| Session state | in-process map | attached to each socket |
| STUN | Google | `stun.cloudflare.com` |
| TURN | none | Realtime TURN |
| TLS | your own proxy | built in |

**Result: it works locally.** Under `wrangler dev`, the Worker passed all three
checks in `smoke.py` (pairing and relay, freeing an abandoned passphrase,
surviving bad input). The native server passes only the first. Two browser tabs
loaded the unchanged client from the Worker and exchanged offer, answer and ICE
candidates.

**Not verified:** a real deployment, waking from hibernation, TURN, and media
actually flowing (WebRTC did not connect in the test browser, even within a
single page).

**Cost** ([Durable Objects](https://developers.cloudflare.com/durable-objects/platform/pricing),
[TURN](https://developers.cloudflare.com/realtime/sfu/pricing), checked December
2026): the free plan covers SQLite-backed Durable Objects, with a daily cap of
100,000 requests. TURN is free for the first 1,000 GB a month, shared with the
SFU, then $0.05 per GB.

**Before production**

- Route each room to its own object. The probe uses one for everything, because
  the passphrase arrives only after the socket is open. Proposal 5 solves this.
- Add rate limiting and an `Origin` check.
- Add a deploy workflow with a scoped API token.

**Recommendation:** adopt it. It fits this app (small, idle most of the time,
two sockets per room) and removes the server you would otherwise run.
