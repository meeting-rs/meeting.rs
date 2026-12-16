# Cloudflare probe

The coordinator rewritten as a Worker plus one Durable Object, serving the
existing `static/` client. Findings are in [docs/architecture.md](../../docs/architecture.md).

Run locally (no Cloudflare account needed), from the repository root:

```sh
just peer
cargo install worker-build
cd experiments/cloudflare && npx wrangler@4.175.0 dev
```

Signaling test, for this Worker (8787) or the native coordinator (3000):

```sh
python3 experiments/cloudflare/smoke.py 8787
```

Not production ready: all sessions share one object, and nothing limits who can
connect or how often.
