# Next Steps — Guardian Agent

Prioritized roadmap to move from **~70%** toward **85%+** open source and production ready. Ordered by impact and feasibility.

> **Status update, 2026-12-09/10:** the 0.3.0 remediation session landed most of
> Phases 1–4 (see CHANGELOG [0.3.0] for the full record). Items below are marked
> ✅ DONE with the commit that closed them. The remaining open items are the
> honest residue — mostly hardening that needs real infrastructure (load tests,
> CI) or new feature work (TLS, forensics, tenants, cloud backups).

---

## Phase 1: Quick wins (1–2 days)

| # | Step | Status |
|---|------|--------|
| 1 | **CONTRIBUTING.md** | ✅ DONE (was already in place from the 0.2.0 launch) |
| 2 | **SECURITY.md** | ✅ DONE (was already in place from the 0.2.0 launch) |
| 3 | **CHANGELOG.md** | ✅ DONE (Keep-a-Changelog format, 0.3.0 release notes with breaking-change migration) |
| 4 | **Benchmarks in CI** | ⚠️ PARTIAL: all four benches compile again (36f05f9: signatures fixed, `profile.bench panic=unwind`, criterion `async_tokio`), but no CI job runs them yet — and CI itself is dormant until the repo has a live Actions runner |
| 5 | **README "Production" note** | ✅ DONE (limitations section rewritten per release; 0.3.0 auth posture stated) |

---

## Phase 2: Security & production (≈1 week)

| # | Step | Status |
|---|------|--------|
| 6 | **Per-route RBAC** | ✅ DONE (4504aa9): authorization middleware inside the auth layer; route→permission matrix; denials audited as `rbac_denied`; loud posture warnings. Off by default (`rbac.enabled`), authentication on by default (0.3.0) |
| 7 | **TLS documentation** | ✅ DONE: README + DEPLOYMENT state "reverse proxy for HTTPS"; native TLS remains backlog item 17 |
| 8 | **Request timeout** | 🔴 OPEN: no global/per-route timeout layer; slow clients can hold connections |
| 9 | **Async locks in middleware** | 🔴 OPEN: `std::sync` Mutex/RwLock still in the rate-limit/lockout/session hot paths |

---

## Phase 3: Observability & load (≈3–5 days)

| # | Step | Status |
|---|------|--------|
| 10 | **One HTTP load test** | 🔴 OPEN: no automated load validation yet |
| 11 | **Baseline numbers in README** | 🔴 OPEN: the "10k+ req/s" table remains unmeasured; benches run in-process only |
| 12 | **Container image scan in CI** | 🔴 OPEN: `cargo audit` job exists in rust-ci.yml; no image scan job (and CI is dormant until a live runner exists) |

---

## Phase 4: Durability & polish (≈1–2 weeks)

| # | Step | Status |
|---|------|--------|
| 13 | **Durable audit log** | ✅ DONE (db40de0): append-only JSONL journal in `state_dir`, replayed ring-capped at startup; legal holds and RBAC users durable too |
| 14 | **MFA secret persistence** | ✅ DONE (db40de0): TOTP secrets persist to `state_dir` (0600); restarts no longer lock out enrolled users |
| 15 | **API versioning / stability** | ✅ DONE: CHANGELOG preamble states the 0.x policy — breaking changes noted with migration guidance (as demonstrated by 0.3.0) |
| 16 | **Stub documentation** | ✅ DONE: README Phase 2/3 feature list states per feature what is real, stubbed, or absent; FULL_SYSTEM_ANALYSIS carries a remediation banner |

---

## Phase 5: Later (backlog)

| # | Step | Notes |
|---|------|--------|
| 17 | Native TLS (rustls) | 🔴 OPEN: wire `tls` feature to rustls; bind TLS in `start_server` when enabled |
| 18 | Backup to S3/Azure | 🔴 OPEN: implement real upload in `backup.rs` |
| 19 | Forensics implementation | 🔴 OPEN: build index from log files; implement query/timeline/correlate (API surface + fail-closed empty results exist; the decryption read path for encrypted logs belongs here too) |
| 20 | Per-request tenant context | 🔴 OPEN: enforce tenant_id (header or claim) and scope data access in handlers (tenant definitions are real; isolation semantics are not) |
| 21 | Response cache | 🔴 OPEN: `cache:` config parses and the counters exist, but nothing caches — either implement or remove the knobs |
| 22 | Encryption key rotation | 🔴 OPEN: `/encryption/rotate` is an unimplemented stub returning an error; a rotation design must also solve the decrypt-read path |
| 23 | AWS KMS / Azure key sources | 🔴 OPEN: permanent errors today; Vault and Local work. An enabled encryption that cannot initialize is fatal since 0f04d21 (never silent) |

---

## Recommended order for what remains

1. **Request timeout + async middleware locks** (items 8–9) — small, they close the last known hot-path weaknesses; the X-Forwarded-For client-key spoofing caveat in FULL_SYSTEM_ANALYSIS §2.2 should be addressed in the same pass (trust a proxy-supplied identity only behind a documented proxy, else derive from the socket).
2. **HTTP load test + measured baselines** (items 10–11) — replaces the inherited marketing numbers with real ones; `cargo bench` can also join CI once a runner exists.
3. **Native TLS** (17) — removes the reverse-proxy dependency for the simplest deployments.
4. **Forensics + decrypt read path** (19, 22) — the first real feature investment; it unlocks the encrypted-logs story end to end.

Use this as a living list: tick items in the repo or in this doc as you complete them.
