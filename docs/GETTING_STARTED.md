# Getting Started with Guardian Agent

This guide will help you get Guardian Agent up and running in 5 minutes.

## Prerequisites

- **Rust** 1.75+ - [Install Rust](https://rustup.rs/)
- **OPA** (Optional) - [Install OPA](https://www.openpolicyagent.org/docs/latest/#running-opa)
- **Ollama** (Optional, for LLM reasoning) - [Install Ollama](https://ollama.ai)

## Quick Start

### 1. Clone and Build

```bash
# Clone the repository
git clone https://github.com/jkershawrh/guardian.git
cd GuardianAgent

# Build (takes ~1 minute first time)
cargo build --release --features server

# Binary is ready: target/release/guardian (or .exe on Windows)
```

### 2. Create Configuration

Create a `guardian.yaml` file:

```yaml
# Policy rules
policies:
  - "allow file writes to /tmp"
  - "deny file writes to /etc"

# No Rego policy files in this quick start (the rules above are prompts for
# the optional LLM reasoner). Note: policy_paths, cache and rate_limiting
# are required top-level keys - the server fails fast with a clear error if
# they are missing.
policy_paths: []

# Log configuration
log_path: "./guardian.log.jsonl"

# Authentication is on by default since 0.3.0. Give yourself a key - the
# curl examples below send it as an X-API-Key header. (Without a
# credential configured, every non-health route answers 401.)
auth:
  enabled: true
  jwt_secret: null
  api_keys:
    "dev-quick-start-key": "admin"

cache:
  enabled: false
  ttl_seconds: 300
  max_size: 100

rate_limiting:
  enabled: false
  default_capacity: 100
  default_refill_rate: 10.0
```

### 3. Run Guardian Agent

```bash
GUARDIAN_CONFIG=guardian.yaml PORT=8080 ./target/release/guardian-server
```

(Running with no config file at all uses built-in defaults - which since
0.3.0 means authentication on with no credentials, so only the health
endpoints answer.)

### 4. Test It

```bash
# Health check (public, no credential needed)
curl http://localhost:8080/health

# Validate an action (sends the API key)
curl -X POST http://localhost:8080/validate \
  -H "X-API-Key: dev-quick-start-key" \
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

The verdict comes back `allowed: false` with a reason mentioning LLM
reasoning: with no OPA server and no reachable reasoner, deny-by-default
is the designed fail-closed behavior - wire an OPA server (`opa_url`) for
real policy evaluation.

## Docker Quick Start

```bash
# Build Docker image
docker build -f Dockerfile.distroless -t guardian-agent:latest .

# Run container
docker run -p 8080:8080 \
  -v $(pwd)/guardian.yaml:/app/guardian.yaml:ro \
  -v guardian-logs:/var/lib/guardian \
  guardian-agent:latest
```

## Kubernetes Quick Start

### Using Helm

```bash
# Install with Helm
helm install guardian-agent ./helm/guardian-agent

# Check status
kubectl get pods -l app.kubernetes.io/name=guardian-agent

# Port forward to test
kubectl port-forward svc/guardian-agent 8080:8080
```

### Using kubectl

```bash
# Apply Kubernetes manifests
kubectl apply -f examples/kubernetes-sidecar.yaml

# Check status
kubectl get pods -n guardian-agent
```

## Next Steps

- [Configuration Guide](CONFIGURATION.md) - Learn about all configuration options
- [Policy Writing Guide](POLICIES.md) - Write custom policies
- [Deployment Guide](DEPLOYMENT.md) - Production deployment
- [API Reference](API.md) - Complete API documentation

## Troubleshooting

### Server Won't Start

```bash
# Check if port is in use
netstat -an | grep 8080  # Linux/macOS
netstat -an | findstr 8080  # Windows

# Check logs
RUST_LOG=debug ./target/release/guardian
```

### OPA Not Found

Guardian Agent works without OPA, but policies won't be evaluated. To use OPA:

```bash
# Install OPA
# See: https://www.openpolicyagent.org/docs/latest/#running-opa

# Or use OPA server mode
# In guardian.yaml:
opa_url: "http://localhost:8181"
```

### Permission Denied

```bash
# Make binary executable (Linux/macOS)
chmod +x target/release/guardian

# Or run with appropriate permissions
sudo ./target/release/guardian
```

## Examples

See the `examples/` directory for:
- Docker Compose setups
- Kubernetes sidecar deployments
- Systemd service files
- MCP monitoring configurations

## Need Help?

- **Documentation**: See `docs/` directory
- **Issues**: [GitHub Issues](https://github.com/jkershawrh/guardian/issues)
- **Discussions**: [GitHub Discussions](https://github.com/jkershawrh/guardian/discussions)

