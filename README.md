# Meeting.rs

Meeting.rs is a one-to-one video meeting application built with WebRTC, Rust and WebAssembly. Signaling runs on Cloudflare Workers, and audio and video flow directly between the two browsers.

**Try it, free:** https://meeting-rs.beamlight.workers.dev

The public site runs on Cloudflare's free plan without a TURN relay, so calls between some networks may not connect.

<details>

- [Features](#features)
- [Usage](#usage)
- [Deployment](#deployment)
- [Layout](#layout)
- [Contribution](#contribution)
- [Contact](#contact)
- [Community](#community)
- [License](#license)
</details>

## Features

- [x] Peer to peer connection through WebRTC, with low latency
- [x] Video and audio communication
- [x] Mute or unmute video and audio
- [x] Screen sharing
- [x] Private meetings by random invite link
- [x] TURN relay for restrictive networks (when configured)
- [x] Automatic reconnection

## Usage

You need the [Rust toolchain](https://rustup.rs), [wasm-pack](https://rustwasm.github.io/wasm-pack/installer/), [just](https://github.com/casey/just) and [Node.js](https://nodejs.org), plus:

```sh
rustup target add wasm32-unknown-unknown
```

```sh
cargo install worker-build
```

Then run everything locally:

```sh
just dev
```

1. Open http://localhost:8787. The page shows an invite link.
2. Send the link to the other person, or open it in a second tab.
3. Each of you chooses to join with video and audio, or sharing the screen, and grants the permission the browser asks for.

`just lint` and `just test` check the code. `just smoke` tests signaling against a running `just dev`.

## Deployment

The app deploys to your Cloudflare account. It fits in the free plan for light use.

```sh
just deploy
```

The `Deploy` workflow does the same for tags starting with `v`. It needs the repository secrets `CLOUDFLARE_API_TOKEN` (with permission to edit Workers) and `CLOUDFLARE_ACCOUNT_ID`.

### TURN

Without TURN, only STUN is used and calls fail between some networks. To enable it, create a TURN key in the Cloudflare dashboard (Realtime), then store its id and API token as Worker secrets:

```sh
npx wrangler secret put TURN_KEY_ID
```

```sh
npx wrangler secret put TURN_KEY_API_TOKEN
```

## Layout

| Path | Contents |
|---|---|
| `protocol` | Messages and room rules, shared by both sides |
| `worker` | Signaling server: a Worker and one Durable Object per room |
| `peer` | Web client, compiled to WebAssembly |
| `static` | Page and styles |

See [docs/architecture.md](docs/architecture.md) for how it fits together.

## Contribution

Contributions to the project are welcome and encouraged!

## Contact

For further information or to discuss your specific requirements, please feel free to reach out to me:

- Email: williamlsh@protonmail.com

## License

GPL-3.0
