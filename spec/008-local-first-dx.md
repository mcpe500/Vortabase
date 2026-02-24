# SPEC 008 - Local-First DX Contract (v1)

## 1) Tujuan

Memastikan developer dapat mulai memakai Vortabase dalam menit, tanpa Docker, dengan resource ringan.

## 2) Supported Install Paths

Keduanya first-class:

- Single binary download (`linux`, `macos`, `windows`).
- `cargo install vortabase`.

## 3) Default First Run

Command default:

```bash
vortabase run
```

Perilaku first run:

- membuat config default,
- membuat SQLite DB `.data/vortabase.db`,
- membuat folder `.data/files`,
- menghasilkan bootstrap token one-time untuk admin,
- menampilkan API URL dan dashboard URL.

## 4) No-Docker Guarantee

- Starter tidak membutuhkan Docker.
- Starter tidak membutuhkan Postgres/Redis/NATS.
- Jika dependency cluster tidak ada, starter tetap berjalan.

## 5) Local Docker Positioning

Docker Compose di local:

- **opsional**, untuk parity/integration testing.
- bukan jalur default onboarding.
- tidak boleh menurunkan kualitas jalur no-Docker.

## 6) UX Targets

- Time-to-first-success user baru: < 2 menit.
- Startup target setelah terpasang: < 3 detik cold start.
- Error message wajib actionable.

## 7) Required Error UX

Kasus minimal:

- port conflict
- path tidak writable
- sqlite lock
- config invalid

Setiap error wajib menyertakan langkah recovery.

## 8) Bootstrap Security

- Token bootstrap one-time.
- TTL token pendek.
- Token tidak ditulis ke persistent log.

## 9) Dev Convenience Commands

- `vortabase doctor` untuk diagnostics.
- `vortabase init` untuk custom config.
- `vortabase reset --dev` opsional untuk reset lokal.

## 10) DX Acceptance Tests

- Fresh machine: `run` sukses tanpa Docker.
- Run kedua idempotent.
- Token bootstrap reuse gagal.
- Local compose path tetap lulus parity smoke test.
