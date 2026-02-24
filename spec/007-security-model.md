# SPEC 007 - Security Model (v1)

## 1) Tujuan

Menetapkan baseline keamanan untuk model hybrid:

- Starter: single-app public surface
- Cluster/Cloud: multi-project workspace surface

Walau surface berbeda, invariant keamanan tenant tetap konsisten.

## 2) Identity and Access

### 2.1 Entities

- `User`
- `Project`
- `Membership`
- `Session`
- `ServiceAccount` (opsional v1)

### 2.2 Roles

- `owner`
- `admin`
- `editor`
- `viewer`

Role berlaku per project.

## 3) Hybrid Tenant Isolation Invariants

- Semua request data butuh access token valid.
- Semua record memiliki `project_id` internal.
- Query layer selalu inject tenant scope predicate.
- `project_id` immutable setelah create.

Mode behavior:

- Starter: semua request dipetakan ke internal default project.
- Cluster/Cloud: project context berasal dari membership/session.

## 4) Authentication Controls

- Password hashing: Argon2id.
- Access token short TTL.
- Refresh token disimpan hashed.
- Refresh rotation wajib.
- Reuse detection wajib revoke token family.

## 5) JWT Requirements

Mandatory claims:

- `iss`, `aud`, `sub`, `exp`, `nbf`, `iat`, `jti`
- `project_id`, `role`, `session_id`

Validation:

- Verify signature.
- Verify issuer/audience.
- Verify expiry/not-before.

## 6) Key Management

- Minimal dua key aktif: `current` dan `previous`.
- Rotation period terjadwal.
- Grace window untuk key lama.

## 7) Transport and Input Security

- TLS wajib di production.
- Request size limit wajib aktif.
- Input validation per endpoint.
- SQL wajib prepared statements.

## 8) Audit Logging

Wajib dicatat:

- login/logout
- role/membership changes
- schema change
- rule change
- key rotation event

## 9) Abuse Controls

- Rate limit login.
- Rate limit API per project context.
- Upload limits + content-type allowlist.
- Realtime connection caps per project.

## 10) Security Test Baseline

- Cross-tenant access attempts ditolak.
- Refresh token replay terdeteksi.
- Crafted payload privilege escalation gagal.
- Starter default context tidak boleh bypass rule enforcement.
