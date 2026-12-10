# Open Source & Production Readiness Assessment

Assessment of Guardian Agent’s readiness as an **open source** project and for **production** use, plus **performance baseline**, **benchmarks**, and **load** posture.

---

## 1. Open Source + Production Ready: Percentage

### Summary

| Dimension | Score | Weight | Notes |
|-----------|-------|--------|--------|
| **Open source readiness** | ~75% | 40% | License, code, CI; missing CONTRIBUTING, SECURITY, CHANGELOG |
| **Production readiness** | ~65% | 60% | Core works; gaps in RBAC, TLS, durability, load validation |
| **Combined (weighted)** | **~69%** | — | Solid base; clear path to 85%+ |

Rounded: **~70%** open source + production ready.

---

### 1.1 Open Source Readiness (~75%)

| Criterion | Status | Score |
|-----------|--------|--------|
| **License** | MIT, permissive | ✅ 100% |
| **Source** | Full codebase in repo | ✅ 100% |
| **README** | Detailed (quick start, config, API, performance) | ✅ 95% |
| **Documentation** | docs/ (compliance, deployment, monitoring, analysis) | ✅ 90% |
| **CI/CD** | Tests, fmt, clippy, multi-target, cargo audit, Docker | ✅ 90% |
| **Contributing** | No CONTRIBUTING.md | ❌ 0% |
| **Security** | No SECURITY.md / vulnerability process | ❌ 0% |
| **Changelog** | No CHANGELOG | ❌ 0% |
| **API stability** | No versioning policy stated | ⚠️ 50% |

**Rough score:** (100+100+95+90+90+0+0+0+50)/9 ≈ **58%** raw; adjusted up for strong README/docs/CI → **~75%**.

**To reach ~90%:** Add CONTRIBUTING.md, SECURITY.md, CHANGELOG (or release notes), and a short API/versioning policy.

---

### 1.2 Production Readiness (~65%)

| Criterion | Status | Score |
|-----------|--------|--------|
| **Core functionality** | Validation, logging, retention, PII, encryption, RBAC, MFA, backup | ✅ 90% |
| **Security** | Auth, MFA, headers, sanitization, rate limit, lockout | ✅ 85% |
| **Hardening** | CORS, request size, graceful shutdown, health probes | ✅ 85% |
| **Per-route RBAC** | ✅ DONE (4504aa9): enforced per route inside the auth layer when `rbac.enabled`; denials audited. Still opt-in (`rbac.enabled` defaults off) | ✅ 90% |
| **TLS** | Config only; “use reverse proxy”; no in-process TLS | ⚠️ 50% |
| **Durability** | ✅ DONE (db40de0): legal holds, MFA secrets, the audit journal and runtime RBAC users persist to `state_dir`; cloud backup still stubbed | ✅ 85% |
| **Observability** | ✅ UPGRADED (601756a): real Prometheus text `/metrics`; latency/error/LLM counters actually recorded; JSON snapshot via `/health` | ✅ 90% |
| **Deploy** | Docker, Helm, examples — all schemas verified parseable since e7e928c | ✅ 90% |
| **Load / perf validation** | No formal load tests; benches compile again but run in-process only | ⚠️ 45% |
| **Stubs** | Forensics, analytics, regulatory, chain-of-custody empty — but per-feature status now stated in README/docs (0f04d21) | ⚠️ 60% |
| **Authentication default** | ✅ CHANGED (0.3.0): on by default; explicit opt-out warns loudly | ✅ 90% |

**Rough score:** ~**65%** production ready.

**To reach ~85%:** Enforce RBAC on routes, document or implement TLS, add durable audit (and/or MFA persistence), add HTTP-level load tests and track baselines in CI.

---

### 1.3 Combined Percentage

- **Open source:** 75% × 40% = 30%
- **Production:** 65% × 60% = 39%
- **Total:** **~69%** → **~70%** *(pre-0.3.0 audit figures; the production scorecard above was updated post-remediation, so this total understates the current state — the remaining gap is load validation, native TLS and the feature stubs)*

Interpretation (updated): with the 0.3.0 remediation, Guardian is **production-usable with a reverse proxy and an informed configuration** — authentication on by default, per-route RBAC available, durable compliance state, honest metrics — with named limitations (no native TLS, no load-test baselines, Phase 2/3 compliance features are documented stubs).

---

## 2. Performance Baseline

Documented baselines (from `docs/PERFORMANCE_IMPACT_ANALYSIS.md` and `README.md`). These are **targets/estimates**, not currently produced by automated benchmarks in CI.

### 2.1 Documented Baseline (Minimal Config)

| Metric | Value | Notes |
|--------|--------|--------|
| **Binary size** | 4 MB | Release, default server feature |
| **Memory** | 5–10 MB | Idle / light load |
| **Throughput** | 10,000+ req/s | In-process validation (see Benchmarks) |
| **Latency (cached)** | 0.1–1 ms | Policy/validation cache hit |
| **Latency (uncached)** | 1–5 ms | OPA/fallback path |
| **Startup time** | ~50 ms | Agent init (no HTTP listen) |

### 2.2 With Compliance Features On

| Metric | Value |
|--------|--------|
| **Binary** | 4–6 MB |
| **Memory** | 10–20 MB |
| **Throughput** | 5,000–10,000 req/s |
| **Latency** | 2–10 ms |

### 2.3 Caveats

- **No HTTP in baseline:** Numbers refer to **in-process** `GuardianAgent::validate_action` (and similar), not full HTTP stack (Axum, middleware, auth, rate limit, JSON).
- **No CI regression:** Baselines are not re-measured in CI; regressions are not automatically detected.
- **Environment:** “10,000+ req/s” is typically single machine, release build; actual throughput depends on hardware, OPA/LLM, and features enabled.

**Recommendation:** Run Criterion benchmarks in CI (e.g. Linux) and record baseline throughput/latency; add a simple HTTP load test (e.g. `/validate` or `/health`) and track req/s and p95 in CI.

---

## 3. Benchmarks

### 3.1 What Exists

| Benchmark | File | What it measures |
|-----------|------|-------------------|
| **Throughput** | `benches/throughput.rs` | Iterations per second of `GuardianAgent::validate_action` (single action, in-process). |
| **Latency** | `benches/latency.rs` | Latency distribution for `validate_action` by action type (file_write, file_read, network_request); sample size 1000, 10s. |
| **Memory** | `benches/memory.rs` | Time to create `GuardianAgent` (effectively agent init cost; not memory footprint in MB). |
| **Startup** | `benches/startup.rs` | Same as memory: time to run `GuardianAgent::new` (startup time). |

All use **Criterion**, **temp dir** for log path, and **default config** with `policies: ["allow_all"]`.

### 3.2 What They Do *Not* Cover

- **HTTP layer:** No Axum, no middleware (auth, rate limit, MFA), no JSON parse/serialize.
- **End-to-end:** No real OPA or LLM; fallback validation path.
- **Memory footprint:** No RSS/heap measurement (e.g. with `memory_stats` or external tools).
- **Concurrent load:** Single-threaded iteration; no multi-connection load.

So: **baseline and benchmarks = in-process agent behavior**, not “server under load.”

### 3.3 Running Benchmarks

```bash
# All benchmarks (requires lib + server features; may hit link issues on some setups)
cargo bench

# Individual suites
cargo bench --bench throughput
cargo bench --bench latency
cargo bench --bench memory
cargo bench --bench startup
```

On Windows, `cargo bench` can fail with linker errors (lib vs bin name collision). Running on Linux in CI is more reliable.

### 3.4 Suggested Additions

- **CI:** Run `cargo bench` (at least throughput + latency) on Linux and save results (e.g. as artifacts or to a simple report).
- **HTTP:** Add a small benchmark or script that hits `POST /validate` (or `/health`) under load (e.g. wrk, k6, or a small Rust client) and record req/s and p95.
- **Memory:** Add a bench or script that measures RSS after N requests or after startup (e.g. with `getrusage` or `/proc/self/status`).

---

## 4. Load

### 4.1 Current State

- **No load test suite in repo:** No k6, wrk, artillery, or Rust-based load tests committed.
- **README only:** Example commands for manual load checks:
  - `ab -n 10000 -c 100 http://localhost:8080/health`
  - `wrk -t12 -c400 -d30s http://localhost:8080/health`
- **Target:** Docs and README cite “10,000+ req/s” and “1000 req/s” (Python vs Rust); these are design targets, not automatically verified.

So: **load posture = manual, health-only examples; no automated load or capacity validation.**

### 4.2 Capacity / Load (Interpretation)

- **In-process capacity:** With default config and fallback validation, the agent can likely do on the order of **tens of thousands** of validations per second on a single core (Rust, async). The **10,000+ req/s** in the docs is a reasonable target for the **agent core**.
- **HTTP capacity:** Full stack (Axum + middleware + JSON) will be lower; **5,000–10,000 req/s** for a simple endpoint (e.g. `/validate` with auth disabled) is a plausible range on a single node; with auth, MFA checks, and rate limiting, expect less (e.g. **~5,000–8,000 req/s** in docs).
- **No official “max load” or “recommended load”** is stated; no sustained load or stress tests are run in CI.

### 4.3 Recommendations

- Add a **minimal load test** (e.g. wrk or k6) against `POST /validate` or `GET /health`, run in CI or release process, and record:
  - Requests per second
  - p95/p99 latency
- Optionally add a **“Performance”** or **“Load testing”** section in the README with:
  - Baseline numbers (from benchmarks + one HTTP scenario)
  - How to reproduce (command, env, flags)
  - Note that TLS and auth are via reverse proxy / config

---

## 5. One-Page Summary

| Question | Answer |
|----------|--------|
| **Open source + production ready %** | **~70%** (69% weighted: ~75% OSS, ~65% prod). |
| **Performance baseline** | **Doc baseline:** 4 MB binary, 5–10 MB memory, 10k+ req/s (in-process), 0.1–5 ms latency, ~50 ms startup; with compliance: 5–10k req/s, 2–10 ms. Not auto-measured in CI. |
| **Benchmarks** | **4 Criterion benches:** throughput + latency (validate_action), “memory” + “startup” (agent creation time). All **in-process**, no HTTP. Not run in CI. |
| **Load** | **No automated load suite.** README examples (ab/wrk) for `/health` only. No k6/wrk/artillery in repo; no CI load or capacity gates. |
| **Quick wins** | Add CONTRIBUTING.md, SECURITY.md, CHANGELOG; run `cargo bench` in CI; add one HTTP load check and document baseline. |
| **Larger lifts** | Per-route RBAC, durable audit (and/or MFA), optional native TLS; implement or document forensics/analytics/regulatory/CoC. |

---

*Last updated to reflect the current codebase and docs.*
