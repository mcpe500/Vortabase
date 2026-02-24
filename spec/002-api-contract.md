# SPEC 002 - API Contract (v1)

## 1) Tujuan

Dokumen ini mendefinisikan kontrak API publik Vortabase untuk model hybrid:

- `starter`: single-app surface (simple local DX)
- `cluster/cloud`: multi-project workspace surface

Paritas wajib berlaku di area core API yang tersedia di semua mode.

## 2) Konvensi Umum

- Base path: `/v1`
- Content-Type: `application/json`
- Auth header: `Authorization: Bearer <access_token>`

### 2.1 Success envelope

```json
{
  "data": {},
  "meta": {
    "trace_id": "trc_..."
  }
}
```

### 2.2 Error envelope

```json
{
  "error": {
    "code": "FORBIDDEN",
    "message": "Access denied by rules",
    "hint": "Check collection rule for read",
    "trace_id": "trc_..."
  }
}
```

## 3) Error Codes (stabil)

- `BAD_REQUEST`
- `UNAUTHORIZED`
- `FORBIDDEN`
- `NOT_FOUND`
- `CONFLICT`
- `RATE_LIMITED`
- `PAYLOAD_TOO_LARGE`
- `UNPROCESSABLE`
- `MODE_UNSUPPORTED`
- `INTERNAL`
- `SERVICE_UNAVAILABLE`

`MODE_UNSUPPORTED` dipakai untuk endpoint yang tidak aktif pada mode tertentu.

## 4) Mode Surface Contract

- `starter`
  - Tidak expose endpoint workspace/project management.
  - Semua operasi core memakai internal default project context.
- `cluster/cloud`
  - Endpoint workspace/project management aktif.
  - Project context berasal dari token/session atau input endpoint yang relevan.

## 5) Endpoint Availability Tags

- `[all]` = tersedia pada semua mode.
- `[cluster,cloud]` = tidak tersedia di starter.

## 6) Bootstrap Endpoints

### `[all] GET /v1/system/bootstrap/status`

Output:

- `initialized`: boolean
- `mode`: `starter` | `cluster` | `cloud`

### `[all] POST /v1/system/bootstrap/complete`

Body:

- `bootstrap_token`
- `email`
- `password`
- `display_name`

Behavior:

- Token one-time, TTL pendek.
- Starter: membuat admin + default app context.
- Cluster/Cloud: membuat admin + workspace default.

## 7) Auth Endpoints

### `[all] POST /v1/auth/signup`

Body:

- `email`
- `password`
- `metadata` (opsional)
- `project_id` (opsional, `cluster/cloud` only)

Behavior:

- Starter: `project_id` harus kosong dan di-map ke default app context.
- Cluster/Cloud: `project_id` opsional jika user hanya punya satu membership; wajib jika multi-membership dan tidak ada active project context.

### `[all] POST /v1/auth/login`

Body:

- `email`
- `password`
- `project_id` (opsional; aturan sama seperti signup)

Output:

- `access_token`
- `refresh_token`
- `expires_in`
- `token_type`

### `[all] POST /v1/auth/refresh`

Body:

- `refresh_token`

Behavior:

- Rotation wajib.
- Reuse detection revoke token family.

### `[all] POST /v1/auth/logout`

Body:

- `session_id` (opsional)

### `[all] POST /v1/auth/password/reset/request`

Body:

- `email`

### `[all] POST /v1/auth/password/reset/confirm`

Body:

- `token`
- `new_password`

## 8) Project and Membership

### `[cluster,cloud] GET /v1/projects`

List project/workspace yang user bisa akses.

### `[cluster,cloud] GET /v1/projects/{project_id}/members`

List membership project.

### `[cluster,cloud] POST /v1/projects/{project_id}/members`

Body:

- `user_id`
- `role` (`owner|admin|editor|viewer`)

Starter behavior:

- Endpoint di atas mengembalikan `MODE_UNSUPPORTED`.

## 9) Collection Schema Endpoints

### `[all] GET /v1/collections`

### `[all] POST /v1/collections`

Body:

- `name`
- `fields[]`
- `indexes[]`
- `rules` (`read`, `create`, `update`, `delete`)

### `[all] PATCH /v1/collections/{name}`

Schema evolution terbatas dan versioned.

## 10) Record CRUD Endpoints

### `[all] POST /v1/collections/{name}/records`

Body:

- fields sesuai schema

Behavior:

- Client tidak boleh mengirim `project_id`.
- Runtime mengisi `project_id` dari context mode/session.

### `[all] GET /v1/collections/{name}/records/{id}`

### `[all] PATCH /v1/collections/{name}/records/{id}`

Behavior:

- `project_id` immutable.
- Rules check before+after wajib.

### `[all] DELETE /v1/collections/{name}/records/{id}`

### `[all] POST /v1/collections/{name}/records/query`

Body:

- `filter`
- `sort[]`
- `limit`
- `cursor`
- `offset` (admin/debug only)
- `select[]`

Output:

- `items[]`
- `next_cursor`

## 11) Storage Endpoints

### `[all] POST /v1/storage/buckets`

Body:

- `name`
- `visibility` (`public|private`)

### `[all] POST /v1/storage/{bucket}/objects/upload-url`

Body:

- `path`
- `content_type`
- `size`

Behavior:

- Starter dapat direct upload API fallback.
- Cluster/Cloud mengembalikan signed URL.

### `[all] POST /v1/storage/{bucket}/objects/download-url`

Body:

- `path`

### `[all] DELETE /v1/storage/{bucket}/objects`

Body:

- `path`

## 12) Realtime Endpoint

### `[all] GET /v1/realtime/ws`

Handshake via WebSocket dengan access token.

Subscribe frame:

```json
{
  "op": "subscribe",
  "project_id": "proj_123",
  "collection": "tasks",
  "last_event_id": "evt_0001"
}
```

Behavior:

- Starter: `project_id` optional dan dipetakan ke default app context.
- Cluster/Cloud: `project_id` wajib bila tidak tersedia active project context di token/session.

## 13) Health and Admin

### `[all] GET /health/live`

### `[all] GET /health/ready`

### `[all] GET /v1/admin/audit-logs`

Akses role-admin berdasarkan context mode.

## 14) API Compatibility Rules

- Minor release tidak menghapus field wajib.
- Field baru harus additive.
- Error codes existing tidak berubah makna.
- Perubahan availability mode harus dianggap breaking jika memengaruhi endpoint existing.
