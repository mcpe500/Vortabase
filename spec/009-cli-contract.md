# SPEC 009 - CLI Contract (v1)

## 1) Tujuan

Menetapkan perilaku CLI yang konsisten untuk:

- local-first starter,
- self-host cluster di VPS,
- migration path antar mode.

## 2) Commands

### `vortabase run`

- Default mode: `starter`.
- Auto-bootstrap jika belum inisialisasi.
- Tidak mensyaratkan Docker.

### `vortabase serve --profile cluster`

- Menjalankan mode cluster.
- Fail-fast jika dependency cluster tidak reachable.

### `vortabase init`

- Membuat config file (interactive/non-interactive).
- Tidak memulai server.

### `vortabase doctor`

Diagnostics wajib:

- cek port availability
- cek permission data path
- cek sqlite accessibility
- cek config parse
- pada cluster profile: cek DB/Redis/NATS connectivity

Policy checks tambahan:

- cek threshold starter (ws, storage, RPS, queue depth, latency breach)
- keluarkan warning jika limit terlampaui
- tampilkan rekomendasi migrasi command yang actionable

### `vortabase migrate <src> <dst>`

- Menjalankan migration runbook resmi.
- Menampilkan mode downtime sebelum eksekusi.
- Menghasilkan migration report.

### `vortabase backup`

- Membuat snapshot data + metadata.

### `vortabase restore`

- Restore dari backup file.

## 3) Exit Codes

- `0`: sukses
- `1`: runtime error umum
- `2`: config invalid
- `3`: dependency unavailable
- `4`: auth/bootstrap failure
- `5`: migration verification failed
- `6`: limit threshold exceeded (warning/non-zero behavior configurable)

## 4) Output Contract

CLI output:

- human-readable by default
- `--json` untuk automasi
- error menyertakan `code` dan `hint`
- doctor warning menyertakan `severity` dan `recommended_action`

## 5) Safety Rules

- command destruktif wajib explicit confirmation (`--yes` atau prompt)
- `reset --dev` hanya untuk starter
- migrate wajib menampilkan ringkasan cutover sebelum jalan

## 6) Compatibility Rules

- perubahan flag/argument yang breaking hanya di major
- deprecated command minimal dipertahankan 1 minor release
- semantics exit code harus stabil di minor release
