# SPEC 006 - Runtime Parity Test Matrix (v1)

## 1) Tujuan

Membuktikan kontrak parity untuk area core antara:

- `starter` (local-lite)
- `cluster` (self-host production)

`cloud` harus mengikuti hasil parity `cluster` untuk area core.

## 2) Test Scope

### 2.1 Must-Match Scope

- Auth core behavior
- Data CRUD behavior
- Query behavior
- Rules allow/deny behavior
- Error envelope structure

### 2.2 Allowed-Divergence Scope

- Endpoint availability mode-specific (`/v1/projects`)
- Infra-level capabilities (HA/autoscaling)
- Throughput envelope

## 3) Matrix Kasus Wajib

### 3.1 Auth

- Signup/login sukses menghasilkan claim semantics setara.
- Refresh rotation + revoke behavior setara.
- Invalid credentials -> `UNAUTHORIZED` setara.

### 3.2 CRUD

- Create/read/update/delete hasil setara.
- Injected `project_id` behavior aman dan setara.
- Immutable project scope enforcement setara.

### 3.3 Query

- Operator filter menghasilkan dataset setara.
- Sort multi-field + tie-break `id` setara.
- Cursor pagination boundary setara.

### 3.4 Rules

- Decision allow/deny setara untuk context identik.
- Update `before+after` constraints setara.
- Invalid DSL error mapping setara.

### 3.5 Mode Surface Gating

- Di starter, `GET /v1/projects` -> `MODE_UNSUPPORTED`.
- Di cluster, `GET /v1/projects` -> sukses bila auth valid.

## 4) Golden Dataset

- Fixture dataset deterministik digunakan pada kedua runtime.
- Seed dataset dipin versi dan hash.

## 5) Execution Strategy

- Jalankan suite yang sama ke dua target base URL.
- Normalisasi output snapshot (kecuali field runtime-specific).
- Diff harus kosong untuk `Must-Match Scope`.

## 6) Pass/Fail

- Semua test `Must-Match Scope` wajib pass 100%.
- `Allowed-Divergence Scope` wajib sesuai daftar resmi SPEC 001.
