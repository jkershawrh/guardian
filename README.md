# Guardian Agent

A lightweight, high-performance safety coprocessor for AI workflows and infrastructure. Guardian Agent is a drop-in sidecar that validates, reasons, and logs actions in real-time, enforcing the principle:

> **"Only do what you're allowed to do, and always explain why."**

## 🦀 Built with Rust

**Ultra-fast, tiny binary (4MB), production-ready, runs everywhere!**

- 🚀 **10-100x faster** than Python implementations
- 📦 **4MB binary** (50x smaller than Python containers)
- 💾 **5-10MB memory** (10x lower than Python)
- ⚡ **50ms startup** (10x faster than Python)
- 🌍 **Cross-platform** - Linux, macOS, Windows, ARM, x86_64
- 🔒 **Memory safe** - No GC, compile-time safety guarantees

## 📌 Status & Production Use

**Currently in beta.** Suitable for evaluation, development, and non-critical deployments.

- **Authentication is ON by default since 0.3.0** — a server with no configuration rejects unauthenticated calls everywhere except `/health*`. The shipped `guardian.yaml` opts out explicitly for the quick start (with a loud startup warning); production should configure `auth.api_keys` (or a JWT secret) and enable `rbac` for per-route role enforcement.
- **Production:** Use behind a **reverse proxy** (nginx, Caddy, Traefik) for TLS (HTTPS). Native TLS is not yet implemented; the server runs HTTP only.
- **Limitations:** Authentication defaults to **on** since 0.3.0; the shipped config opts out explicitly for the quick start and the server warns about it at startup. Per-route RBAC (`rbac.enabled`) still defaults to off; with both on, roles are enforced per route and denials land in the admin audit log (see the Configuration section). Legal holds, MFA secrets, the admin audit journal and runtime-added RBAC users persist to the state directory (`state_dir`, default `/var/lib/guardian/state`); native TLS is still not built, so use a reverse proxy for HTTPS. See [docs/FULL_SYSTEM_ANALYSIS.md](docs/FULL_SYSTEM_ANALYSIS.md) for a full analysis and [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md) for deployment guidance.

## 🎯 What Is Guardian Agent?

Guardian Agent is a **safety coprocessor** — a lightweight runtime that sits beside any system (AI workflow, API, infrastructure pipeline) and continuously validates, reasons, and logs what that system is doing.

### Core Principle

**"Only do what you're allowed to do, and always explain why."**

### Architecture

```
┌──────────────────────────────┐
│ Your App / Agent / Model     │
│ (e.g. LLM, API, CI runner)   │
└──────────────┬───────────────┘
               │ API / Hook
┌──────────────┴───────────────┐
│ Guardian Agent Sidecar       │
│ • Policy validator (OPA)     │
│ • LLM reasoner (Ollama)      │
│ • Token gate / capability    │
│ • Immutable local log        │
└──────────────┬───────────────┘
               │
         Local or Remote
         Audit Collector
```

## ✨ Features

### Core Features
- 🔒 **Policy Validation**: OPA (Open Policy Agent) integration for rule-based validation
- 🧠 **LLM Reasoning**: Local LLM (Ollama) for gray-area policy decisions
- 🎫 **Capability Gates**: Short-lived JWT tokens for privileged actions
- 📝 **Immutable Logging**: Cryptographically signed, append-only audit logs
- ⚡ **High Performance**: Async I/O, 10000+ req/s throughput
- 📊 **Observability**: Built-in metrics collection
- 🌍 **Cross-Platform**: Linux, macOS, Windows, ARM, x86_64
- 🐳 **Docker Ready**: Multi-architecture Docker images
- 📦 **Single Binary**: No dependencies, easy deployment

### Enterprise Compliance Features (NEW!)

#### Phase 1: Critical Compliance
- 📅 **Data Retention Policies**: Automatic log archival and deletion with legal hold support (HIPAA, GDPR, PCI-DSS)
- 🔍 **PII Detection & Redaction**: Automatic detection and redaction of SSN, email, credit cards, etc. (HIPAA, GDPR, PCI-DSS)
- 🔐 **Encryption at Rest**: AES-256-GCM encryption with KMS integration (AWS KMS, Azure Key Vault, HashiCorp Vault) (HIPAA, PCI-DSS)
- 👥 **RBAC for Log Access**: Role-based access control with audit logging (SOC 2, HIPAA, PCI-DSS, GDPR)

#### Phase 2: Important Compliance
- 📋 **Compliance Reporting**: Framework requirement checklists (SOC 2, HIPAA, GDPR, PCI-DSS, ISO 27001). Reports are static checklists today; automated evidence collection is on the roadmap.
- ⚖️ **Legal Hold**: Litigation hold with log preservation (SOC 2, HIPAA, GDPR) — holds are durable and survive restarts.
- 🔎 **Forensic Capabilities**: API surface present; querying/search/timeline implementation is not yet built (see docs/NEXT_STEPS.md).
- 🏢 **Multi-Tenancy**: Tenant definitions via API; request-scoped isolation and per-tenant keys are not yet enforced.

#### Phase 3: Advanced Compliance
- 🔗 **Chain of Custody**: Not yet implemented (requires an RFC 3161 timestamping authority).
- 📊 **Regulatory Framework Mappings**: Not yet implemented.
- 📈 **Advanced Analytics**: Not yet implemented.

#### MCP (Model Context Protocol) Monitoring
- 🔍 **MCP Protocol Monitoring**: Monitor all MCP communications between AI agents
- 🛡️ **Tool Call Validation**: Validate and block unauthorized tool calls
- 🔐 **Resource Access Control**: Control access to resources (files, APIs, etc.)
- 📝 **MCP Audit Logging**: Complete audit trail of all MCP interactions
- ⚖️ **Policy Enforcement**: Apply governance policies to MCP traffic

## 🚀 Quick Start

### Prerequisites

- **Rust** (1.75+) - [Install Rust](https://rustup.rs/)
- **OPA** (Optional) - [Install OPA](https://www.openpolicyagent.org/docs/latest/#running-opa)
- **Ollama** (Optional, for LLM reasoning) - [Install Ollama](https://ollama.ai)

### Installation

```bash
# Clone the repository
git clone https://github.com/jkershawrh/guardian.git
cd Guardian-Agent

# Build (takes ~1 minute first time)
cargo build --release --features server

# Binary is ready: target/release/guardian-server (or guardian-server.exe on Windows)
```

### Run

```bash
# Run the server
./target/release/guardian-server

# Or with configuration
GUARDIAN_CONFIG=guardian.yaml PORT=8080 ./target/release/guardian-server
```

### Test

```bash
# Health check
curl http://localhost:8080/health

# Validate an action
curl -X POST http://localhost:8080/validate \
  -H "Content-Type: application/json" \
  -d '{
    "action": {
      "type": "file_write",
      "resource": "/tmp/test.txt"
    },
    "context": {
      "user_id": "test_user"
    }
  }'
```

## 📖 Configuration

Create a `guardian.yaml` file:

```yaml
# Policy rules (natural-language prompts passed to the LLM reasoner)
policies:
  - "no external http post except approved domains"
  - "mask pii fields before log write"
  - "require human review for model retrain"

# Paths to Rego policy files (evaluated by the OPA server; see opa_url)
policy_paths:
  - "./policies/base.rego"
  - "./policies/security.rego"

# OPA server URL (optional - for OPA server mode)
# opa_url: "http://localhost:8181"

# Audit log path (append-only, HMAC-signed JSONL)
log_path: "/var/lib/guardian/log.jsonl"
# signing_key_env: "GUARDIAN_SIGNING_KEY"  # hex/base64, 32 bytes (preferred in production)

# LLM Reasoner configuration (optional)
reasoner:
  model: "local:mistral-7b"  # Ollama model name
  temperature: 0.0
  max_tokens: 512
  base_url: "http://localhost:11434"  # Ollama default

# Capability/token gate configuration
capabilities:
  ttl_seconds: 300  # 5 minutes
  algorithm: "HS256"

# Structured logging (tracing): error, warn, info, debug, trace
logging:
  level: "info"
  json_format: false

# Cache configuration
cache:
  enabled: true
  ttl_seconds: 300
  max_size: 1000

# Rate limiting (token bucket, keyed per client)
rate_limiting:
  enabled: false
  default_capacity: 100
  default_refill_rate: 10.0  # requests per second
```

## 🏗️ Architecture

### Core Components

1. **Policy Validator** (`src/policy_validator.rs`)
   - Integrates with OPA for policy evaluation
   - Supports OPA server mode (HTTP) or CLI mode
   - Fallback validation when OPA unavailable
   - Fast: 1-5ms per validation

2. **Immutable Logger** (`src/logger.rs`)
   - Zero-copy logging with HMAC-SHA256 signatures
   - Append-only JSONL format
   - Automatic log rotation
   - Device key management

3. **Capability Gate** (`src/capability_gate.rs`)
   - JWT token issuance and validation
   - Short-lived tokens (configurable TTL)
   - Fast: 0.1-0.5ms per operation

4. **Guardian Agent** (`src/agent.rs`)
   - Main orchestrator
   - Coordinates validation, reasoning, logging
   - Manages policy reloading

5. **HTTP Server** (`src/server.rs`)
   - Axum-based async HTTP server
   - High throughput: 10000+ req/s
   - RESTful API endpoints

6. **Metrics Collector** (`src/metrics.rs`)
   - Thread-safe atomic counters
   - Performance tracking
   - Prometheus-compatible

### Workflow

```
1. Action Request → Guardian Agent
2. Policy Validation (OPA) → Allow/Deny/Ambiguous
3. If Ambiguous → LLM Reasoning (Ollama)
4. Generate Verdict → Allow/Deny + Reason
5. Issue Capability Token (if needed)
6. Log Event (signed, immutable)
7. Return Response
```

## 📡 API Endpoints

### `POST /validate`

Validate an action.

**Request:**
```json
{
  "action": {
    "type": "file_write",
    "resource": "/tmp/test.txt",
    "method": "write"
  },
  "input_data": {},
  "context": {
    "user_id": "user123",
    "environment": "production"
  }
}
```

**Response:**
```json
{
  "allowed": true,
  "reason": "Policy evaluation completed",
  "verdict_id": "abc123",
  "device_id": "def456",
  "confidence": 1.0,
  "latency_ms": 2.5,
  "capability_token": "eyJhbGciOiJIUzI1NiIs..."
}
```

`capability_token` is present only when the action is allowed **and** the request context set `"requires_capability": true`; it is a short-lived token (default TTL 300s) that can be checked with `POST /capability` before the action executes.

### `POST /validate/batch`

Validate multiple actions in batch (parallel processing).

**Request:**
```json
{
  "actions": [
    {
      "action": {"type": "file_write", "resource": "/tmp/test1.txt"}
    },
    {
      "action": {"type": "file_write", "resource": "/tmp/test2.txt"}
    }
  ],
  "parallel": true
}
```

**Response:**
```json
{
  "results": [...],
  "total_latency_ms": 25.5,
  "success_count": 2,
  "denied_count": 0
}
```

### `POST /capability`

Validate a capability token. Tokens are issued by `POST /validate` (see above). A malformed or expired token returns **401**; a well-formed token whose action/resource claims do not match returns **200** with `"valid": false`.

**Request:**
```json
{
  "token": "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9...",
  "action": "file_write",
  "resource": "/tmp/test.txt"
}
```

**Response:**
```json
{
  "valid": true,
  "reason": "Token is valid",
  "payload": {
    "action": "file_write",
    "resource": "/tmp/test.txt",
    "exp": 1234567890
  }
}
```

### `GET /health`

Health check with metrics.

**Response:**
```json
{
  "status": "healthy",
  "device_id": "abc123",
  "uptime_seconds": 3600.0,
  "metrics": {
    "validations_total": 1000,
    "validations_allowed": 950,
    "validations_denied": 50,
    "cache_hits": 800,
    "cache_misses": 200
  }
}
```

### `GET /metrics`

Prometheus metrics endpoint.

### `POST /policies/reload`

Reset the internal policy bundle. Note: true zero-downtime policy reload is not implemented yet — in OPA-server mode the policies live in (and are reloaded on) the OPA server itself; inline `policies` are re-read from config only on restart (see docs/NEXT_STEPS.md).

### Phase 1: Compliance Endpoints

#### `GET /retention/policies`
Get current retention policies.

#### `POST /retention/policies`
Update retention policies.

#### `POST /retention/process`
Manually trigger retention processing.

#### `GET /legal-hold/holds`
List all legal holds.

#### `POST /legal-hold/holds`
Add a legal hold to preserve logs.

#### `POST /pii/test`
Test PII detection on sample data. Returns detections (type, field, redacted value) plus the fully redacted payload; unredacted originals are never returned over HTTP.

#### `GET /encryption/keys`
Get encryption key information.

#### `POST /encryption/rotate`
Rotate encryption keys.

#### `GET /rbac/users`
List all RBAC users.

#### `POST /rbac/users`
Create a new RBAC user.

#### `GET /rbac/access-log`
Get RBAC access audit log.

### Phase 2: Compliance Endpoints

#### `GET /compliance/frameworks`
List available compliance frameworks.

#### `POST /compliance/reports`
Generate compliance report for a framework.

#### `GET /compliance/requirements/:framework`
Get requirements for a compliance framework.

#### `POST /forensics/query`
Query logs with filters and date ranges.

#### `POST /forensics/timeline`
Generate timeline of events.

#### `GET /tenants`
List all tenants (multi-tenancy).

#### `POST /tenants`
Create a new tenant.

### Phase 3: Advanced Endpoints

#### `GET /chain-of-custody/:id`
Get chain of custody for a log entry.

#### `GET /regulatory/mappings/:framework`
Get regulatory framework mappings.

#### `POST /regulatory/gap-analysis/:framework`
Perform gap analysis for a framework.

#### `GET /analytics/anomalies`
Detect anomalies in logs.

#### `GET /analytics/risk-score/:framework`
Calculate compliance risk score.

## 🌍 Cross-Platform Deployment

### Build for Different Platforms

#### Linux (x86_64)
```bash
cargo build --release --target x86_64-unknown-linux-gnu --features server
```

#### Linux (ARM64 - Raspberry Pi, AWS Graviton)
```bash
cargo build --release --target aarch64-unknown-linux-gnu --features server
```

#### macOS (Intel)
```bash
cargo build --release --target x86_64-apple-darwin --features server
```

#### macOS (Apple Silicon)
```bash
cargo build --release --target aarch64-apple-darwin --features server
```

#### Windows
```bash
cargo build --release --features server
```

### Static Binary (Most Portable)

Build a static binary with no dependencies:

```bash
# Install musl target
rustup target add x86_64-unknown-linux-musl

# Build static binary
cargo build --release --target x86_64-unknown-linux-musl --features server

# Result: Single binary, works on any Linux!
```

### Cross-Compilation

Use the `cross` tool for easy cross-compilation:

```bash
# Install cross
cargo install cross

# Build for Linux from Windows/macOS
cross build --release --target x86_64-unknown-linux-gnu --features server
```

## 🐳 Docker Deployment

### Single Architecture

```bash
# Build
docker build -t guardian:latest .

# Run
docker run -p 8080:8080 \
  -v $(pwd)/guardian.yaml:/app/guardian.yaml:ro \
  -v $(pwd)/policies:/app/policies:ro \
  -v guardian-logs:/var/lib/guardian \
  guardian:latest
```

### Multi-Architecture

```bash
# Build for multiple platforms
docker buildx build --platform linux/amd64,linux/arm64 \
  -t guardian:latest \
  --push \
  .

# Docker automatically selects correct architecture
docker run -p 8080:8080 guardian:latest
```

### Docker Compose

```yaml
version: '3.8'

services:
  guardian:
    build: .
    ports:
      - "8080:8080"
    volumes:
      - ./guardian.yaml:/app/guardian.yaml:ro
      - ./policies:/app/policies:ro
      - guardian-logs:/var/lib/guardian
    environment:
      - GUARDIAN_CONFIG=/app/guardian.yaml
      - PORT=8080
```

## 📊 Performance

> **Note:** the numbers below are inherited targets from the project's early
> marketing, not measured baselines — no HTTP load test has been run in CI, and
> the criterion benches (which compile again since 0.3.0) measure the library
> in-process only. Treat them as directional until measured; see
> docs/NEXT_STEPS.md items 10–11.

### Benchmarks

| Metric | Value |
|--------|-------|
| **Throughput** | 10000+ req/s |
| **Latency (cached)** | 0.1-1ms |
| **Latency (uncached)** | 1-5ms |
| **Memory Usage** | 5-10MB |
| **Startup Time** | 50ms |
| **Binary Size** | 4MB |

### Comparison with Python

| Metric | Python | Rust | Improvement |
|--------|--------|------|-------------|
| Policy Validation | 10-50ms | 1-5ms | **10x** |
| JWT Operations | 1-5ms | 0.1-0.5ms | **10x** |
| Log Writing | 2-10ms | 0.2-1ms | **10x** |
| HTTP Throughput | 1000 req/s | 10000+ req/s | **10x+** |
| Memory Usage | 50-100MB | 5-10MB | **10x** |
| Startup Time | 500ms | 50ms | **10x** |
| Binary Size | 200MB | 4MB | **50x** |

## 🔧 Development

### Build

```bash
# Debug build
cargo build

# Release build
cargo build --release --features server

# With optimizations
RUSTFLAGS="-C target-cpu=native" cargo build --release --features server
```

### Test

```bash
# Run all tests
cargo test

# Run with output
cargo test -- --nocapture

# Run specific test
cargo test test_policy_validator
```

### Run

```bash
# Run directly
cargo run --release --features server

# Run with config
GUARDIAN_CONFIG=guardian.yaml cargo run --release --features server
```

### Format & Lint

```bash
# Format code
cargo fmt

# Lint
cargo clippy

# Lint with fixes
cargo clippy --fix
```

## 📝 Policy Examples

### Basic Policy (Rego)

Create `policies/example.rego`:

```rego
package guardian

default allow = false

# Allow file writes to /tmp
allow {
    input.action.type == "file_write"
    input.action.resource = startswith("/tmp/")
}

# Allow file writes to home directories
allow {
    input.action.type == "file_write"
    input.action.resource = startswith("/home/")
}

# Deny writes to system directories
deny {
    input.action.type == "file_write"
    input.action.resource = startswith("/etc/")
}

# Final decision
allow {
    not deny
}
```

### Policy Configuration

In `guardian.yaml`:

```yaml
policy_paths:
  - "./policies/example.rego"

# Or use OPA server
opa_url: "http://localhost:8181"
```

## 🔐 Security

### Features

- ✅ **Memory safety** - Rust's compile-time guarantees
- ✅ **Cryptographic signatures** - HMAC-SHA256 for log integrity
- ✅ **Capability tokens** - Short-lived JWTs for privileged actions
- ✅ **Immutable logs** - Append-only, tamper-evident
- ✅ **Input validation** - Type-safe API
- ✅ **Rate limiting** - Prevent abuse

### Best Practices

1. **Secure key storage** - Store signing keys securely
2. **Policy review** - Review policies before deployment
3. **Log monitoring** - Monitor audit logs regularly
4. **Rate limiting** - Enable rate limiting in production
5. **HTTPS** - Use HTTPS in production (reverse proxy)

## 🚀 Deployment Examples

### Kubernetes

```yaml
apiVersion: apps/v1
kind: Deployment
metadata:
  name: guardian-agent
spec:
  replicas: 1
  selector:
    matchLabels:
      app: guardian
  template:
    metadata:
      labels:
        app: guardian
    spec:
      containers:
      - name: guardian
        image: guardian:latest
        ports:
        - containerPort: 8080
        volumeMounts:
        - name: config
          mountPath: /app/guardian.yaml
          subPath: guardian.yaml
        - name: policies
          mountPath: /app/policies
        - name: logs
          mountPath: /var/lib/guardian
      volumes:
      - name: config
        configMap:
          name: guardian-config
      - name: policies
        configMap:
          name: guardian-policies
      - name: logs
        emptyDir: {}
```

### Systemd Service

Create `/etc/systemd/system/guardian.service`:

```ini
[Unit]
Description=Guardian Agent
After=network.target

[Service]
Type=simple
User=guardian
WorkingDirectory=/opt/guardian
ExecStart=/opt/.guardian
Environment="GUARDIAN_CONFIG=/etc/.guardian.yaml"
Environment="PORT=8080"
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
```

### Docker Compose (Production)

```yaml
version: '3.8'

services:
  guardian:
    image: guardian:latest
    ports:
      - "8080:8080"
    volumes:
      - ./guardian.yaml:/app/guardian.yaml:ro
      - ./policies:/app/policies:ro
      - guardian-logs:/var/lib/guardian
    environment:
      - GUARDIAN_CONFIG=/app/guardian.yaml
      - PORT=8080
    restart: unless-stopped
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:8080/health"]
      interval: 30s
      timeout: 10s
      retries: 3

volumes:
  guardian-logs:
```

## 📊 Monitoring

### Metrics

Access Prometheus metrics at `/metrics`:

```bash
curl http://localhost:8080/metrics
```

### Key Metrics

- `guardian_validations_total` - Total validations (also `_allowed`, `_denied`)
- `guardian_validation_latency_seconds` - Validation latency histogram (cumulative buckets 1ms-5s, `_sum`, `_count`)
- `guardian_errors_total` and `guardian_errors_by_type{type=...}` - Validation errors (policy, LLM reasoning, capability)
- `guardian_llm_reasoning_total` - Times the LLM reasoner was consulted
- `guardian_cache_hits` / `guardian_cache_misses` - Cache counters (note: no response cache is implemented yet, so these stay at 0)

### Health Check

```bash
curl http://localhost:8080/health
```

Returns:
- Status
- Device ID
- Uptime
- Metrics snapshot

## 🧪 Testing

### Unit Tests

```bash
cargo test
```

### Integration Tests

```bash
# Start server
./target/release/guardian-server &

# Test endpoints
curl http://localhost:8080/health
curl -X POST http://localhost:8080/validate ...
```

### Load Testing

```bash
# Using Apache Bench
ab -n 10000 -c 100 http://localhost:8080/health

# Using wrk
wrk -t12 -c400 -d30s http://localhost:8080/health
```

## 🐛 Troubleshooting

### Server Won't Start

```bash
# Check if port is in use
netstat -an | grep 8080

# Check logs
RUST_LOG=debug ./target/release/guardian-server
```

### OPA Not Found

```bash
# Install OPA
# See: https://www.openpolicyagent.org/docs/latest/#running-opa

# Or use OPA server mode
opa_url: "http://localhost:8181"
```

### Ollama Connection Failed

```bash
# Start Ollama
ollama serve

# Check connection
curl http://localhost:11434/api/tags
```

### Policy Not Loading

```bash
# Check policy file paths
ls -la policies/

# Check configuration
cat guardian.yaml

# Enable debug logging
RUST_LOG=debug ./target/release/guardian-server
```

## 📚 Advanced Usage

### Reset the Policy Bundle

```bash
# Ask the agent to discard its cached policy bundle
curl -X POST http://localhost:8080/policies/reload
```

True zero-downtime policy reload is not implemented yet: in OPA-server mode the policies live in the OPA server and reload there; inline `policies` are re-read from config only on restart (**not** a hot reload — see docs/NEXT_STEPS.md).

### Batch Validation

```bash
curl -X POST http://localhost:8080/validate/batch \
  -H "Content-Type: application/json" \
  -d '{
    "actions": [
      {"action": {"type": "file_write", "resource": "/tmp/test1.txt"}},
      {"action": {"type": "file_write", "resource": "/tmp/test2.txt"}}
    ],
    "parallel": true
  }'
```

### Capability Tokens

```bash
# Validate capability token
curl -X POST http://localhost:8080/capability \
  -H "Content-Type: application/json" \
  -d '{
    "token": "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9...",
    "action": "file_write",
    "resource": "/tmp/test.txt"
  }'
```

## 📚 Documentation

- **[SIDECAR_INTEGRATION_GUIDE.md](docs/SIDECAR_INTEGRATION_GUIDE.md)** - Complete guide for Kubernetes, Docker, and Systemd sidecar deployments
- **[COMPLIANCE_CONFIGURATION_GUIDE.md](COMPLIANCE_CONFIGURATION_GUIDE.md)** - Guide to configuring enterprise compliance features
- **[COMPLIANCE_ROADMAP.md](COMPLIANCE_ROADMAP.md)** - Full implementation roadmap and todo list
- **[COMPLIANCE_AND_GOVERNANCE_ANALYSIS.md](COMPLIANCE_AND_GOVERNANCE_ANALYSIS.md)** - Compliance framework analysis and gaps
- **[INTEGRATION_ANALYSIS.md](INTEGRATION_ANALYSIS.md)** - Integration patterns and performance analysis
- **[EPHEMERAL_NANOSERVICE_ANALYSIS.md](EPHEMERAL_NANOSERVICE_ANALYSIS.md)** - Event-driven, serverless architecture patterns
- **[docs/MCP_MONITORING.md](docs/MCP_MONITORING.md)** - Complete guide to MCP (Model Context Protocol) monitoring and governance

## 🔗 Integration Examples

### AI Inference Wrapper

```rust
use guardian_rs::{GuardianAgent, GuardianConfig};

// Initialize agent
let config = GuardianConfig::from_file("guardian.yaml").await?;
let agent = GuardianAgent::new(config).await?;

// Validate LLM prompt
let action = serde_json::json!({
    "type": "llm_inference",
    "prompt": user_prompt,
    "model": "gpt-4"
});

let result = agent.validate_action(&action, None, None).await?;
if result.allowed {
    // Make LLM API call
} else {
    // Deny request
}
```

### CI/CD Hook

```bash
#!/bin/bash
# Pre-deploy validation

RESULT=$(curl -s -X POST http://localhost:8080/validate \
  -H "Content-Type: application/json" \
  -d "{
    \"action\": {
      \"type\": \"infrastructure_change\",
      \"resource\": \"$TERRAFORM_PLAN\"
    }
  }")

if echo "$RESULT" | jq -e '.allowed == true' > /dev/null; then
    echo "Deployment approved"
    exit 0
else
    echo "Deployment denied: $(echo $RESULT | jq -r '.reason')"
    exit 1
fi
```

### API Gateway Plugin

```rust
// Middleware example
async fn guardian_middleware(request: Request, next: Next) -> Response {
    let action = extract_action(&request);
    let result = agent.validate_action(&action, None, None).await?;
    
    if !result.allowed {
        return Response::new(StatusCode::FORBIDDEN);
    }
    
    next.run(request).await
}
```

## 📖 Project Structure

```
.
├── Cargo.toml          # Rust project configuration
├── Dockerfile          # Docker build
├── Makefile           # Build automation
├── src/
│   ├── lib.rs         # Library entry point
│   ├── main.rs        # Binary entry point
│   ├── agent.rs       # Main orchestrator
│   ├── policy_validator.rs  # OPA integration
│   ├── logger.rs      # Immutable logging
│   ├── capability_gate.rs   # JWT operations
│   ├── server.rs      # HTTP server
│   ├── metrics.rs     # Metrics collection
│   ├── config.rs      # Configuration
│   └── error.rs       # Error handling
├── policies/          # Policy files (Rego)
│   └── example.rego
└── guardian.yaml      # Configuration file
```

## 🎯 Use Cases

### AI Workflows

- ✅ Validate LLM prompts before execution
- ✅ Block harmful completions
- ✅ Enforce content policies
- ✅ Log all AI interactions

### Infrastructure

- ✅ Validate infrastructure changes
- ✅ Enforce compliance policies
- ✅ Audit infrastructure actions
- ✅ Prevent unauthorized changes

### APIs

- ✅ Validate API requests
- ✅ Enforce rate limits
- ✅ Audit API usage
- ✅ Block malicious requests

### CI/CD

- ✅ Pre-deploy validation
- ✅ Policy compliance checks
- ✅ Security scanning
- ✅ Audit deployment actions

## 🔧 Configuration Reference

### Full Configuration

```yaml
# Policy configuration
policies:
  - "policy rule 1"
  - "policy rule 2"

policy_paths:
  - "./policies/base.rego"

opa_url: "http://localhost:8181"  # Optional

# Audit log path
log_path: "/var/lib/guardian/log.jsonl"

# Signing key: environment variable (hex/base64, 32 bytes), preferred in production
signing_key_env: "GUARDIAN_SIGNING_KEY"

# LLM reasoner
reasoner:
  model: "local:mistral-7b"
  temperature: 0.0
  max_tokens: 512
  base_url: "http://localhost:11434"

# Capabilities
capabilities:
  ttl_seconds: 300
  algorithm: "HS256"

# Structured logging (tracing)
logging:
  level: "info"
  json_format: false

# Cache
cache:
  enabled: true
  ttl_seconds: 300
  max_size: 1000

# Rate limiting
rate_limiting:
  enabled: false
  default_capacity: 100
  default_refill_rate: 10.0
```

## 📊 Performance Tuning

### Optimize for Size

```bash
cargo build --release --features server \
  -- -C opt-level=z -C lto=thin
```

### Optimize for Speed

```bash
RUSTFLAGS="-C target-cpu=native" \
  cargo build --release --features server
```

### Static Binary

```bash
cargo build --release \
  --target x86_64-unknown-linux-musl \
  --features server
```

## 🐳 Docker Build

### Standard Build

```bash
docker build -t guardian:latest .
```

### Multi-Architecture Build

```bash
docker buildx build \
  --platform linux/amd64,linux/arm64 \
  -t guardian:latest \
  --push \
  .
```

## 🚀 Production Deployment

### Recommended Setup

1. **Use static binary** - No dependencies
2. **Enable rate limiting** - Prevent abuse
3. **Back up the state directory** - Legal holds, MFA secrets, the audit journal and runtime-added RBAC users persist in `state_dir`
4. **Set up monitoring** - Scrape `/metrics` (Prometheus format)
5. **Use HTTPS** - Reverse proxy (nginx, Traefik)
6. **Secure keys** - Store signing keys securely
7. **Rotate logs** - Configure log rotation
8. **Backup logs** - Regular backups

### System Requirements

- **CPU**: 1 core (2+ recommended)
- **Memory**: 10MB minimum (50MB recommended)
- **Disk**: 100MB for binary + logs
- **Network**: Any (HTTP/HTTPS)

## 📝 Log Format

Logs are written in JSONL format with cryptographic signatures:

```json
{
  "timestamp": "2024-01-01T12:00:00Z",
  "event_type": "action_validated",
  "action": {
    "type": "file_write",
    "resource": "/tmp/test.txt"
  },
  "verdict": {
    "allowed": true,
    "reason": "Policy evaluation completed",
    "device_id": "abc123"
  },
  "metadata": {},
  "signature": "hmac-sha256-signature"
}
```

## 🔍 Troubleshooting

### Common Issues

1. **Port already in use**
   ```bash
   # Use different port
   PORT=8081 ./target/release/guardian-server
   ```

2. **Policy not found**
   ```bash
   # Check policy paths
   ls -la policies/
   ```

3. **OPA connection failed**
   ```bash
   # Check OPA server
   curl http://localhost:8181/health
   ```

4. **Permission denied**
   ```bash
   # Check file permissions
   chmod +x target/release/guardian-server
   ```

## 🤝 Contributing

Contributions welcome! Please see [CONTRIBUTING.md](CONTRIBUTING.md) for guidelines. To report a security vulnerability, see [SECURITY.md](SECURITY.md).

## 📄 License

MIT License - see [LICENSE](LICENSE) for details.

## 🙏 Acknowledgments

- [Open Policy Agent](https://www.openpolicyagent.org/) - Policy engine
- [Ollama](https://ollama.ai/) - Local LLM runtime
- [Axum](https://github.com/tokio-rs/axum) - HTTP framework
- [Tokio](https://tokio.rs/) - Async runtime

## 📞 Support

- **Documentation**: This README and [docs/](docs/)
- **Issues**: [GitHub Issues](https://github.com/jkershawrh/guardian/issues)
- **Discussions**: [GitHub Discussions](https://github.com/jkershawrh/guardian/discussions)

---

**Guardian Agent** - Safety coprocessor for AI workflows and infrastructure.

**Built with Rust** - Fast, safe, reliable.
