# Changelog

All notable changes to Guardian Agent are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) for the public API and config where possible. The `0.x` series may introduce breaking changes in config or API; we will note them here.

## [Unreleased]

- Per-route RBAC enforcement defaults (planned: make `rbac.enabled` default true)
- Durable audit log option for the admin audit ring in clustered setups (planned)
- HTTP-level load test in CI (planned)

## [0.3.0] - 2026-12-09

**Breaking change — authentication is now enabled by default.** A Guardian server started without an `auth:` section (or with no config file at all) refuses unauthenticated calls on every route except the health endpoints. Any deployment that relied on the old open default — including integrations that POST to `/validate` without credentials — must either configure `auth.api_keys` (or `auth.jwt_secret`) or explicitly opt out with `auth.enabled: false` (the server logs a loud warning at startup when opted out). The shipped `guardian.yaml` explicitly opts out so the documented quick start works unchanged, and the Helm chart renders a real `auth` section (`auth.enabled`, `auth.apiKeys`, `auth.jwtSecret` values) with the same quick-start default. Migrating: add credentials to every client (e.g. an `X-API-Key` header) or add `auth: {enabled: false}` to your config while you roll out keys.

### Added

- **`POST /validate/batch`:** the documented-but-absent batch endpoint now exists. Accepts `{"actions": [<same shape as /validate>, ...], "parallel": false|true}`, validates sequentially or concurrently, and returns `{results, total_latency_ms, success_count, denied_count}`. A per-action internal error does not abort the batch: that entry returns denied-for-safety, matching the single endpoint's fail-closed posture.
- **Prometheus `/metrics`:** the endpoint now serves real Prometheus text format (0.0.4) instead of JSON — `guardian_validations_total/_allowed/_denied`, `guardian_errors_total` + `guardian_errors_by_type{type}`, `guardian_llm_reasoning_total`, `guardian_cache_hits/_misses`, and the `guardian_validation_latency_seconds` histogram with cumulative 1ms-5s buckets. The latency histogram, error and LLM-reasoning counters are actually recorded now (they were declared but never called, so the JSON output was static zeros); a JSON snapshot remains available via `/health`.
- **Durable component state:** legal holds, MFA TOTP secrets, the admin audit journal and runtime-added RBAC users now persist to a state directory (`state_dir` config key; defaults to `<parent of log_path>/state`, e.g. `/var/lib/guardian/state`), via a new `state_store` module that writes atomically (temp file + fsync + rename) with owner-only 0600 permissions. Previously a restart resumed deleting files under legal hold, permanently locked out every MFA-enrolled user, wiped the admin audit trail, and dropped runtime RBAC users. Config users remain the source of truth on first boot; persisted users win afterwards. State reads fail open with a warning (a corrupt state file can never prevent startup); persistence failures are logged and never block the in-memory operation. The audit journal is an append-only JSONL file replayed (tail-capped) at startup.
- **Per-route RBAC enforcement:** with `auth.enabled` and `rbac.enabled` both set, permissions are enforced per route by a new authorization middleware that runs inside the authentication layer: `ManageRBAC` on `/rbac*`/`/tenants*`, `ManageRetention` on `/retention*`/`/legal-hold*`/`/admin/backup*`, `ManageEncryption` on `/encryption*`, `ManagePolicies` on `/policies/reload`/`/mcp/config*`, `ReadLogs` on `/pii*`/`/admin/audit`, `ReadLogsFiltered` on `/forensics*`/`/analytics*`/`/regulatory*`/`/chain-of-custody*`, `ExportLogs` on `/compliance*`. The validation API stays open to any authenticated caller; an `api_keys` entry pointing at a user with no `rbac.users` record gets validation-only access. Denials are audited as `rbac_denied` and logged. `guardian-server` warns loudly at startup while authentication is opted out, when it is enabled without credentials, and when it is enabled without RBAC. Authentication defaults to on (see the breaking-change note); `rbac.enabled` still defaults to off — flip it on for per-route role enforcement.

### Fixed

- **Config contract:** the shipped `guardian.yaml`, the README examples, and the Helm `configmap.yaml` did not match the `GuardianConfig` schema and could not be loaded: `policy_paths` rendered as null, `log_path` and `rate_limiting` were missing required top-level keys, `cache.enable` was used instead of `cache.enabled`, the `retention` block was missing `per_event_policies`, `encryption.key_source` needed serde_yaml's tagged form (`!Local`), and one MCP regex contained an invalid YAML escape. Worse, the binary silently fell back to built-in defaults on parse failure, quietly disabling every configured compliance feature. The config files now parse; a regression test pins the shipped `guardian.yaml` to the schema; `guardian-server` fails fast with a clear error instead of silently running with defaults. Helm note: the `config.enableRateLimiting` value now maps to `rate_limiting.enabled` (per-action `rateLimits` were never read by the server).
- **API response contract:** `POST /validate` now returns the `capability_token` it mints (present when the action is allowed and the context requested one — previously the token was issued and then dropped, so no HTTP client could ever obtain one). `POST /pii/test` no longer echoes unredacted PII originals to the caller (previously an unauthenticated PII oracle; now reports type, field and redacted value alongside the redacted payload). `POST /capability` returns 401 for malformed/expired tokens instead of 500 (a bad token is an invalid credential, not a server error; claim mismatches still return 200 with `valid: false`).
- **Build:** all four criterion benches compile again (throughput/latency used a `validate_action` signature that never existed; the hostage was `profile.bench` inheriting `panic = "abort"`, which criterion cannot survive — `[profile.bench]` now uses `panic = "unwind"` and criterion enables `async_tokio` for `to_async`). Removed unused dependencies (`ring`, `anyhow`, `once_cell`, `async-trait`, `config`) and the leftover Python CI workflow (`tests.yml` pip/pytest job for a repo with no Python application). The `python` (pyo3) bindings compile again and `cargo test --all-features` passes for the first time: the two ambiguous `Option`-then-required constructors carry explicit `#[pyo3(signature)]` annotations, dict payloads convert through a recursive dict<->JSON bridge (pyo3 has no `FromPyObject` for `serde_json::Value`), and `build.rs` passes `-Wl,-undefined,dynamic_lookup` to the cdylib on macOS so the extension's `_Py*` symbols resolve from the interpreter.
- **Integrity hazards closed:** a signing-key file that exists but is not exactly 32 bytes is now a hard error instead of being silently regenerated (a regenerated key broke HMAC verification of every previously signed log entry; the file is left untouched and the error says so). Explicitly enabled encryption that cannot initialize (unwritable key source, bad KMS config) is now a fatal startup error instead of a silent downgrade to plaintext logs. `capabilities.ttl_seconds` is now actually used (it was parsed and ignored; TTL was hardcoded to 300s); a non-HS256 `capabilities.algorithm` logs a warning.
- **Helm:** the chart's `GUARDIAN_SIGNING_KEY` env is finally read (the configmap now renders `signing_key_env` when a signing key is provided — previously every pod generated a fresh random key, changing `device_id` on restart and making cross-restart log verification impossible). The default install no longer mounts a Secret it does not create (which made default installs unschedulable); the `keys` volume appears only when the chart creates it.
- **Tests:** every vacuous assertion in the integration suite (`assert!(x || !x)` constructions that could never fail, plus an `assert!(true)` placeholder in the encryption test) is replaced with real, falsifiable contracts: fail-closed denial without OPA/reasoner, PII detection and in-payload redaction, unknown-user-deny plus per-role allowance under RBAC, forensic query returning an honest empty result, and encryption-at-rest proven by the absence of plaintext in the log file. Placeholder URLs (`yourusername`, dead srex-dev origin) across Cargo.toml, CHANGELOG, README and docs now point at the live repository; the Makefile `run` target uses the real binary name; the 0.2.0 CHANGELOG date is corrected to 2026-01-29. The README's Phase 2/3 feature list now states per feature what is implemented, stubbed, or absent.

## [0.2.0] - 2026-01-29

### Added

- **MFA (TOTP):** TOTP-based multi-factor authentication; `/auth/mfa/setup`, `/auth/mfa/verify`, `/auth/mfa/disable`; auth middleware requires `X-MFA-Code` when user has MFA enabled.
- **Backup:** Scheduled backups (cron); local backup directory; `POST /admin/backup`, `GET /admin/backup/status`; S3/Azure stubbed for future use.
- **Audit logging:** In-memory audit log for admin operations; `GET /admin/audit` with filters.
- **Account lockout:** Configurable lockout after N failed auth attempts; lockout duration in minutes.
- **Session management:** Optional per-user sessions with TTL and max concurrent sessions.
- **Structured logging:** Configurable log level and JSON format (tracing).
- **Input validation:** Path sanitization, ID validation, framework allowlist, request size limit.
- **Security headers:** HSTS, CSP, X-Frame-Options, X-Content-Type-Options, X-XSS-Protection.
- **Error sanitization:** Client-facing errors generic unless `GUARDIAN_DEBUG` is set.
- **CORS:** Configurable allowed origins; empty = same-origin only.
- **Health probes:** `/health/live`, `/health/ready` for Kubernetes-style probes.
- **Graceful shutdown:** Server shuts down on SIGINT (Ctrl+C).
- **Secrets from env:** Signing key and JWT secret from environment (e.g. `GUARDIAN_SIGNING_KEY`, `GUARDIAN_JWT_SECRET`).
- **Retention:** Legal hold list, last-run stats, API for holds and stats.
- **RBAC:** User CRUD, access log; agent methods for user management.
- **Compliance:** Requirements by framework; forensics/analytics/regulatory/chain-of-custody APIs (implementations stubbed or partial).
- **Documentation:** Full system analysis, open source & production readiness, next steps, performance impact.

### Changed

- Server binary name: `guardian-server` (from `guardian`).
- Auth config: added lockout, session, and MFA issuer options.
- Config: added `backup`, `audit`, `logging` sections.

### Fixed

- Error sanitization applied in server handlers.
- CORS uses configurable origins instead of permissive default.

### Security

- Account lockout reduces brute-force risk.
- MFA adds second factor for authenticated users.
- Security headers and error sanitization reduce information leakage.

## [0.1.0] - Initial release

- Policy validation (OPA integration).
- Immutable logging with cryptographic signatures.
- Capability gates (JWT).
- Retention, PII detection, encryption at rest, RBAC, compliance reporting.
- HTTP server (Axum), authentication (JWT/API key), rate limiting.
- Docker, Helm, examples.

[Unreleased]: https://github.com/jkershawrh/guardian/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/jkershawrh/guardian/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/jkershawrh/guardian/releases/tag/v0.1.0
