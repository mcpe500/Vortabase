# SPEC 005 - SQLite to Postgres Migration Runbook (v1)

## 1) Tujuan

Menetapkan prosedur migrasi aman dari `starter` (SQLite, single-app surface) ke `cluster` (Postgres, multi-project surface) dengan downtime terencana.

## 2) Migration Mode

Default v1: **planned downtime**.

- Source masuk read-only window saat cutover.
- Tidak ada dual-write pada v1.

## 3) CLI Entry

```bash
vortabase migrate sqlite:///path/to/vortabase.db postgres://user:pass@host/db
```

Opsional yang direkomendasikan:

```bash
vortabase migrate <src> <dst> --target-project-id <project_id>
```

Jika `--target-project-id` tidak diberikan:

- Cluster membuat satu project default target,
- semua data starter dipetakan ke project tersebut.

## 4) Tahapan Wajib

### 4.1 Preflight

- Validasi akses source/target.
- Validasi versi metadata internal `__vb_*`.
- Validasi type compatibility SQLite -> Postgres.
- Estimasi waktu migrasi.

### 4.2 Freeze Window

- Set source ke read-only.
- Pastikan tidak ada write aktif.
- Simpan timestamp freeze.

### 4.3 Schema Materialization

- Buat internal tables `__vb_*` di target.
- Buat collection tables dan indexes.
- Siapkan mapping project target.

### 4.4 Data Transfer

- Export batch dari SQLite.
- Import batch ke Postgres (chunked transaction).
- Terapkan mapping starter-context -> target `project_id`.

### 4.5 Verification

- Row count per collection harus identik.
- Checksum sample harus cocok.
- Rules/index metadata harus identik.

### 4.6 Cutover

- Update config ke profile cluster.
- Restart service cluster.
- Jalankan smoke test core API.

### 4.7 Rollback

- Jika verification gagal: batalkan cutover.
- Kembalikan source ke read-write.
- Simpan report kegagalan untuk audit.

## 5) Migration Report Schema

Report minimal:

- `started_at`
- `ended_at`
- `duration_ms`
- `source_mode`
- `target_mode`
- `target_project_id`
- `collections_processed`
- `rows_exported`
- `rows_imported`
- `verification_status`
- `warnings[]`
- `errors[]`

## 6) Acceptance Gates

- Row count mismatch tolerance: `0`.
- Verification critical failure: cutover dilarang lanjut.
- Semua langkah tercatat dengan `trace_id`.
