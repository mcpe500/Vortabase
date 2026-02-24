# Vortabase

Vortabase is a local-first BaaS prototype with a starter runtime:

- single binary mindset
- SQLite backend with WAL defaults
- bootstrap + auth + collections + records CRUD APIs

## Codespaces Setup (Persistent)

This repo includes a devcontainer, so new Codespaces auto-install Rust and project prerequisites.

### What is configured

- Rust stable toolchain via `rustup`
- `rustfmt` and `clippy`
- system packages (`sqlite3`, `build-essential`, `pkg-config`, `libssl-dev`, `curl`, `git`)
- VS Code Rust extensions
- forwarded port `8787`

### First open in Codespaces

1. Open this repo in GitHub Codespaces.
2. Let container build complete.
3. `postCreateCommand` runs:

```bash
bash scripts/setup-codespace.sh
```

This validates toolchain, fetches crates, checks formatting, and runs auth tests.

### If post-create fails

Run manually from repo root:

```bash
bash scripts/setup-codespace.sh
```

or use:

```bash
make setup
```

## Run Starter Server

```bash
cargo run -p vortabase-cli -- run
```

First run creates `.data/starter.toml` and prints a one-time bootstrap token.

## Quick Verification

```bash
curl http://127.0.0.1:8787/health/live
curl http://127.0.0.1:8787/v1/system/bootstrap/status
```

## Starter Endpoints (Vertical Slice)

- `GET /health/live`
- `GET /health/ready`
- `GET /v1/system/bootstrap/status`
- `POST /v1/system/bootstrap/complete`
- `POST /v1/auth/login`
- `POST /v1/auth/refresh`
- `GET /v1/projects` (returns `MODE_UNSUPPORTED` in starter)
- `GET|POST /v1/collections`
- `POST /v1/collections/{name}/records`
- `GET|PATCH|DELETE /v1/collections/{name}/records/{id}`
- `POST /v1/collections/{name}/records/query`

## Useful Commands

```bash
make check
make test
make run
```
