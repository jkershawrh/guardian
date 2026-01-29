# Next Steps — Guardian Agent

Prioritized roadmap to move from **~70%** toward **85%+** open source and production ready. Ordered by impact and feasibility.

---

## Phase 1: Quick wins (1–2 days)

High impact, low effort. Do these first.

| # | Step | Why | Action |
|---|------|-----|--------|
| 1 | **CONTRIBUTING.md** | Open source contributors need a path | Add: how to build, test, submit PRs, code style (fmt/clippy), branch policy. |
| 2 | **SECURITY.md** | Expected for serious OSS; vulnerability handling | Add: how to report vulnerabilities (e.g. private email or GitHub Security Advisories), no public issues for vulns. |
| 3 | **CHANGELOG.md** | Transparency and upgrade path | Add: file with [Keep a Changelog](https://keepachangelog.com/) format; seed with current version (0.2.0) and recent features (MFA, backup, audit, etc.). |
| 4 | **Benchmarks in CI** | Catch performance regressions | In `.github/workflows/rust-ci.yml`: add job (e.g. Ubuntu) that runs `cargo bench --bench throughput --bench latency` and uploads or compares results (e.g. criterion’s baseline). |
| 5 | **README “Production” note** | Set expectations | Add a short “Production deployment” or “Limitations” subsection: TLS via reverse proxy, per-route RBAC coming, audit/MFA in-memory; link to `docs/DEPLOYMENT.md` and `docs/FULL_SYSTEM_ANALYSIS.md`. |

**Outcome:** OSS readiness ~85%; baseline tracking started.

---

## Phase 2: Security & production (≈1 week)

Critical for production and compliance.

| # | Step | Why | Action |
|---|------|-----|--------|
| 6 | **Per-route RBAC** | Any authenticated user can call any route today | For admin/sensitive handlers, call `state.agent.check_permission(actor_id, Permission::X)` before acting; return `403 Forbidden` if missing. Map routes to permissions (e.g. backup → ManageRetention or Admin, user CRUD → ManageRBAC, policy reload → ManagePolicies). |
| 7 | **TLS documentation** | Config implies TLS but code doesn’t implement it | In README and/or `docs/DEPLOYMENT.md`: state clearly “HTTPS: use a reverse proxy (nginx, Caddy, Traefik).” Optionally add a small “Production TLS” section with example proxy config. |
| 8 | **Request timeout** | Slow clients can hold connections | Add a global or per-route request timeout (e.g. tower timeout layer, 30–60s) so long-running requests are aborted. |
| 9 | **Async locks in middleware** | Sync Mutex/RwLock can block the async runtime under load | Replace `std::sync::Mutex` in `RateLimitStore` and `std::sync::RwLock` in `LockoutStore`/`SessionStore` with `tokio::sync::Mutex`/`RwLock` (or equivalent) so middleware doesn’t block the executor. |

**Outcome:** Production readiness ~75%; RBAC and latency behavior improved.

---

## Phase 3: Observability & load (≈3–5 days)

Validate and document real-world behavior.

| # | Step | Why | Action |
|---|------|-----|--------|
| 10 | **One HTTP load test** | Today there’s no automated load validation | Add a minimal load test: e.g. `wrk` or `k6` script against `POST /validate` (or `GET /health`) in CI or `scripts/`. Record req/s and p95; document in README “Performance” section. |
| 11 | **Baseline numbers in README** | Docs say “10k+ req/s” but it’s not measured in CI | After #10: update README/PERFORMANCE with “Measured with X (command, env)” and one line: e.g. “~N req/s, p95 Y ms on Z.” |
| 12 | **Container image scan in CI** | Security best practice | In rust-ci (or separate workflow): add Trivy (or similar) scan of the built Docker image; fail or warn on HIGH/CRITICAL. |

**Outcome:** Load and security posture visible; production readiness ~78%.

---

## Phase 4: Durability & polish (≈1–2 weeks)

Important for strict compliance and long-term OSS.

| # | Step | Why | Action |
|---|------|-----|--------|
| 13 | **Durable audit log** | In-memory audit is lost on restart | Add optional file (or external) audit sink: e.g. append-only file or syslog; config toggle. Keep in-memory ring for fast reads; optionally “flush on shutdown.” |
| 14 | **MFA secret persistence** | TOTP secrets lost on restart | Either: (a) persist encrypted MFA secrets (e.g. file or KMS/Vault), or (b) document clearly “MFA resets on restart” and recommend small instance count / sticky sessions. |
| 15 | **API versioning / stability** | Contributors and integrators need expectations | Add a short “Versioning” or “API stability” note in README or CONTRIBUTING: e.g. “0.x = unstable; we’ll try not to break config/API without a minor bump and changelog.” |
| 16 | **Stub documentation** | Forensics, analytics, regulatory, chain-of-custody return empty | In README or docs: one sentence per area: “Forensics/analytics/regulatory/chain-of-custody APIs are present; implementations are planned (see docs/FULL_SYSTEM_ANALYSIS.md).” |

**Outcome:** Compliance story clearer; OSS and production ~82–85%.

---

## Phase 5: Later (backlog)

Lower urgency or larger effort.

| # | Step | Notes |
|---|------|--------|
| 17 | Native TLS (rustls) | Wire `tls` feature to rustls; bind TLS in `start_server` when enabled. |
| 18 | Backup to S3/Azure | Implement real upload in `backup.rs` (e.g. aws-sdk-s3 / Azure Blob). |
| 19 | Forensics implementation | Build index from log files; implement query/timeline/correlate. |
| 20 | Per-request tenant context | Enforce tenant_id (header or claim) and scope data access in handlers. |

---

## Summary checklist

**This week (Phase 1)**  
- [ ] Add CONTRIBUTING.md  
- [ ] Add SECURITY.md  
- [ ] Add CHANGELOG.md (seed with 0.2.0)  
- [ ] Run benchmarks in CI  
- [ ] Add “Production / limitations” note in README  

**Next (Phase 2)**  
- [ ] Enforce per-route RBAC on admin/sensitive endpoints  
- [ ] Document “TLS via reverse proxy” clearly  
- [ ] Add request timeout  
- [ ] Switch middleware to async locks  

**Then (Phase 3–4)**  
- [ ] One HTTP load test + document baseline  
- [ ] Container scan in CI  
- [ ] Durable audit (optional) and/or MFA persistence (or doc)  
- [ ] API versioning note and stub docs  

Use this as a living list: tick items in the repo or in this doc as you complete them.
