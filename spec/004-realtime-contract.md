# SPEC 004 - Realtime Contract (v1)

## 1) Tujuan

Mendefinisikan kontrak realtime lintas mode agar sink state client konsisten.

## 2) Event Types

- `record.created`
- `record.updated`
- `record.deleted`

## 3) Event Envelope

```json
{
  "event_id": "evt_01...",
  "event_version": 1,
  "type": "record.updated",
  "project_id": "proj_123",
  "collection": "tasks",
  "record_id": "rec_123",
  "ts": "2026-02-24T00:00:00Z",
  "payload": {}
}
```

## 4) Delivery Semantics

- Delivery v1: **at-least-once**.
- Client wajib dedup via `event_id`.
- Retry/resend diperbolehkan saat reconnect.

## 5) Ordering Semantics

- Ordered per key: `project_id + collection + record_id`.
- Tidak menjamin global order lintas collection.

## 6) Subscribe Model

Channel logical:

- `project/{project_id}/collection/{name}`

Mode behavior:

- Starter: subscribe memakai internal default project context.
- Cluster/Cloud: subscribe hanya untuk project context yang dimiliki token.

## 7) Reconnect and Replay

- Client dapat kirim `last_event_id` saat subscribe ulang.
- Server replay event dalam retention window.
- Jika di luar retention, server kirim status sink-required.

## 8) Backpressure and Limits

- max connections per project configurable
- max msg/sec per connection configurable
- overload policy default: disconnect + reason code

## 9) Failure Modes

- Event bus unavailable: subscribe baru dapat ditolak `SERVICE_UNAVAILABLE`.
- Slow consumer: warning lalu disconnect.

## 10) Compatibility

- `event_version` naik saat payload breaking.
- Client lawas harus bisa deteksi versi tidak didukung.
