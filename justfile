wrangler := "npx --yes wrangler@4.175.0"

# Build the web client into static/pkg.
peer:
    @wasm-pack build --release --weak-refs --no-pack --no-typescript -t web -d ../static/pkg peer

# Run everything locally on http://localhost:8787 (needs worker-build and Node).
dev: peer
    @{{wrangler}} dev

lint:
    cargo fmt --all --check
    cargo clippy --locked -p protocol --all-targets -- -D warnings
    cargo clippy --locked -p peer -p worker-signaling --target wasm32-unknown-unknown -- -D warnings

test:
    cargo test --locked -p protocol

# Signaling tests against a running `just dev`.
smoke:
    python3 tests/smoke.py 8787

deploy: peer
    @{{wrangler}} deploy
