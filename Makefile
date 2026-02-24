.PHONY: setup check run test

setup:
	bash scripts/setup-codespace.sh

check:
	cargo fmt --all --check
	cargo check --workspace

test:
	cargo test --workspace

run:
	cargo run -p vortabase-cli -- run
