# Guardian Agent: Sidecar Integration Guide
## Complete Guide for Kubernetes, Docker, and Systemd Deployments

> **Authentication (0.3.0+):** the server authenticates by default. Sidecar
> consumers must send a credential (an `X-API-Key` header, conveniently
> delivered via the `GUARDIAN_API_KEY` env var) unless the deployment explicitly
> opts out with `auth: {enabled: false}` in the config — which the server loudly
> warns about at startup. The examples below show both patterns; see
> `examples/kubernetes-sidecar.yaml` (authenticated) and
> `examples/mcp-sidecar.yaml` (loopback opt-out) for tested wiring.

---

## 📋 Table of Contents

1. [Overview](#overview)
2. [Kubernetes Sidecar Pattern](#kubernetes-sidecar-pattern)
3. [Docker Compose Sidecar](#docker-compose-sidecar)
4. [Systemd Service](#systemd-service)
5. [Configuration Examples](#configuration-examples)
6. [Best Practices](#best-practices)
7. [Troubleshooting](#troubleshooting)

---

## 🎯 Overview

Guardian Agent is designed as a **sidecar** that runs alongside your application, providing policy validation, compliance features, and immutable audit logging. This guide covers integration patterns for the three main deployment targets.

### **Architecture Pattern**

```
┌─────────────────────────────┐
│ Your Application Container  │
│  ┌──────────────────────┐   │
│  │ App Logic           │   │
│  │                     │   │
│  │ HTTP → localhost    │   │
│  │ :8080/guardian      │   │
│  └──────────┬──────────┘   │
│             │              │
│  ┌──────────▼──────────┐   │
│  │ Guardian Sidecar    │   │
│  │ - Validation        │   │
│  │ - Logging           │   │
│  │ - Compliance        │   │
│  └─────────────────────┘   │
└─────────────────────────────┘
```

---

## 🚀 Kubernetes Sidecar Pattern

### **Prerequisites**

- Kubernetes cluster (1.19+)
- kubectl configured
- PersistentVolume provisioner (for logs)

### **Quick Start**

```bash
# Apply all manifests
kubectl apply -f examples/kubernetes-sidecar.yaml

# Check deployment
kubectl get pods -n guardian-agent

# View logs
kubectl logs -n guardian-agent -l app=guardian -f
```

### **Key Components**

#### **1. ConfigMap (Configuration)**

```yaml
apiVersion: v1
kind: ConfigMap
metadata:
  name: guardian-config
data:
  guardian.yaml: |
    # Your configuration here
    retention:
      enabled: true
      default_policy:
        retention_days: 90
    # ... etc
```

#### **2. ConfigMap (Policies)**

```yaml
apiVersion: v1
kind: ConfigMap
metadata:
  name: guardian-policies
data:
  base.rego: |
    package guardian
    # Your Rego policies here
```

#### **3. Secret (Keys)**

```yaml
apiVersion: v1
kind: Secret
metadata:
  name: guardian-secrets
type: Opaque
stringData:
  signing_key: ""  # Auto-generated if empty
```

#### **4. PersistentVolumeClaim (Logs)**

```yaml
apiVersion: v1
kind: PersistentVolumeClaim
metadata:
  name: guardian-logs
spec:
  accessModes:
    - ReadWriteOnce
  resources:
    requests:
      storage: 10Gi
```

#### **5. Deployment (Sidecar)**

```yaml
apiVersion: apps/v1
kind: Deployment
metadata:
  name: guardian-agent
spec:
  template:
    spec:
      containers:
      # Your app
      - name: app
        image: your-app:latest
        env:
        - name: GUARDIAN_URL
          value: "http://localhost:8081"
      
      # Guardian sidecar
      - name: guardian
        image: guardian:latest
        ports:
        - containerPort: 8081
        volumeMounts:
        - name: config
          mountPath: /app/guardian.yaml
          subPath: guardian.yaml
        - name: logs
          mountPath: /var/lib/guardian
```

### **Integration in Your App**

```rust
// In your application code
use reqwest::Client;

async fn validate_action(action: &serde_json::Value) -> Result<bool, Box<dyn std::error::Error>> {
    let client = Client::new();
    let response = client
        .post("http://localhost:8081/validate")
        .json(&serde_json::json!({
            "action": action,
            "context": {}
        }))
        .send()
        .await?;
    
    let result: serde_json::Value = response.json().await?;
    Ok(result["allowed"].as_bool().unwrap_or(false))
}
```

### **Service Account & RBAC**

Guardian needs permissions to:
- Read ConfigMaps (configuration)
- Read Secrets (keys)
- Mount volumes (logs)

```yaml
apiVersion: v1
kind: ServiceAccount
metadata:
  name: guardian-sa

---
apiVersion: rbac.authorization.k8s.io/v1
kind: Role
metadata:
  name: guardian-role
rules:
- apiGroups: [""]
  resources: ["configmaps", "secrets"]
  verbs: ["get", "list"]

---
apiVersion: rbac.authorization.k8s.io/v1
kind: RoleBinding
metadata:
  name: guardian-rolebinding
subjects:
- kind: ServiceAccount
  name: guardian-sa
roleRef:
  kind: Role
  name: guardian-role
  apiGroup: rbac.authorization.k8s.io
```

### **Network Policy (Optional)**

```yaml
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: guardian-network-policy
spec:
  podSelector:
    matchLabels:
      app: guardian
  policyTypes:
  - Ingress
  ingress:
  - from:
    - podSelector:
        matchLabels:
          app: your-app  # Only allow from your app
    ports:
    - protocol: TCP
      port: 8081
```

### **Health Checks**

```yaml
containers:
- name: guardian
  livenessProbe:
    httpGet:
      path: /health
      port: 8081
    initialDelaySeconds: 30
    periodSeconds: 10
  readinessProbe:
    httpGet:
      path: /health
      port: 8081
    initialDelaySeconds: 5
    periodSeconds: 5
```

---

## 🐳 Docker Compose Sidecar

### **Quick Start**

```bash
# Start services
docker-compose -f examples/docker-compose-compliant.yml up -d

# View logs
docker-compose -f examples/docker-compose-compliant.yml logs -f guardian

# Stop services
docker-compose -f examples/docker-compose-compliant.yml down
```

### **Configuration**

See `examples/docker-compose-compliant.yml` for full example with:
- Volume mounts for logs and keys
- Environment variables
- Health checks
- Resource limits
- Network isolation

### **Integration**

```bash
# In your application container
export GUARDIAN_URL=http://guardian:8080

# Call Guardian API
curl -X POST http://guardian:8080/validate \
  -H "Content-Type: application/json" \
  -d '{"action": {"type": "file_write", "resource": "/tmp/test.txt"}}'
```

### **Volumes**

```yaml
volumes:
  guardian-logs:
    driver: local
    driver_opts:
      type: none
      o: bind
      device: ${PWD}/data/logs
  
  guardian-keys:
    driver: local
    driver_opts:
      type: none
      o: bind
      device: ${PWD}/data/keys
      mode: '0600'  # Restrictive permissions
```

---

## 🖥️ Systemd Service

### **Installation**

```bash
# Copy service files
sudo cp examples/systemd/guardian.service /etc/systemd/system/
sudo cp examples/systemd/guardian-retention.service /etc/systemd/system/
sudo cp examples/systemd/guardian-retention.timer /etc/systemd/system/

# Create user and directories
sudo useradd -r -s /bin/false guardian
sudo mkdir -p /opt/guardian /etc/guardian /var/lib/guardian
sudo chown guardian:guardian /var/lib/guardian

# Copy binary and config
sudo cp target/release/guardian /opt/guardian/
sudo cp guardian.yaml /etc/guardian/

# Enable and start
sudo systemctl daemon-reload
sudo systemctl enable guardian.service
sudo systemctl enable guardian-retention.timer
sudo systemctl start guardian.service
sudo systemctl start guardian-retention.timer

# Check status
sudo systemctl status guardian
```

### **Service File**

```ini
[Unit]
Description=Guardian Agent
After=network.target

[Service]
Type=simple
User=guardian
WorkingDirectory=/opt/guardian
ExecStart=/opt/guardian/guardian
Environment="GUARDIAN_CONFIG=/etc/guardian/guardian.yaml"
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
```

### **Retention Timer**

```ini
[Unit]
Description=Guardian Retention Job Timer

[Timer]
OnCalendar=daily
OnCalendar=*-*-* 02:00:00
AccuracySec=1h

[Install]
WantedBy=timers.target
```

---

## ⚙️ Configuration Examples

### **Minimal Configuration**

```yaml
# Minimal sidecar config
log_path: "/var/lib/guardian/log.jsonl"
policies:
  - "allow_all"
```

### **With Retention**

```yaml
retention:
  enabled: true
  default_policy:
    retention_days: 90
    archive_after_days: 30
    archive_location: "s3://my-bucket/archive"
  cron_schedule: "0 2 * * *"
```

### **With PII Redaction**

```yaml
pii:
  enabled: true
  default_method: "Hash"
  per_type_methods:
    SSN: "Mask"
    Email: "Hash"
    CreditCard: "Mask"
```

### **With Encryption**

```yaml
encryption:
  enabled: true
  key_source:
    AWSKMS:
      key_id: "arn:aws:kms:us-east-1:123456789012:key/abc123"
      region: "us-east-1"
```

### **With RBAC**

```yaml
rbac:
  enabled: true
  audit_access: true
  users:
    admin:
      user_id: "admin"
      roles: ["Admin"]
      mfa_enabled: true
```

### **Full Enterprise Configuration**

See `guardian.yaml` for complete example with all features enabled.

---

## ✅ Best Practices

### **1. Resource Limits**

Always set resource limits:

```yaml
resources:
  requests:
    memory: "64Mi"
    cpu: "100m"
  limits:
    memory: "256Mi"
    cpu: "500m"
```

### **2. Health Checks**

Enable health checks for all deployments:

```yaml
livenessProbe:
  httpGet:
    path: /health
    port: 8081
  initialDelaySeconds: 30
  periodSeconds: 10
```

### **3. Log Retention**

Configure retention based on compliance requirements:

- **SOC 2:** 6-12 months
- **HIPAA:** 6 years minimum
- **GDPR:** Based on purpose
- **PCI-DSS:** 1 year minimum

### **4. Encryption Keys**

- **Production:** Use KMS (AWS KMS, Azure Key Vault, HashiCorp Vault)
- **Development:** Local keys with restrictive permissions (0600)
- **Never:** Commit keys to git

### **5. PII Redaction**

Enable PII detection in production:

```yaml
pii:
  enabled: true
  blacklist: ["ssn", "credit_card", "password"]
```

### **6. RBAC**

Use RBAC for log access:

```yaml
rbac:
  enabled: true
  users:
    auditor:
      roles: ["Auditor"]  # Read-only
```

### **7. Network Security**

- Use NetworkPolicy in Kubernetes
- Use Docker networks for isolation
- Use firewall rules for systemd

### **8. Monitoring**

Monitor Guardian metrics:

```bash
# Prometheus metrics
curl http://localhost:8080/metrics

# Health check
curl http://localhost:8080/health
```

---

## 🐛 Troubleshooting

### **Guardian Won't Start**

```bash
# Check logs
kubectl logs -n guardian-agent -l app=guardian
docker-compose logs guardian
journalctl -u guardian -f

# Check configuration
kubectl get configmap guardian-config -n guardian-agent -o yaml
cat /etc/guardian/guardian.yaml

# Check permissions
ls -la /var/lib/guardian
```

### **Validation Requests Failing**

```bash
# Test Guardian API directly
curl -X POST http://localhost:8081/validate \
  -H "Content-Type: application/json" \
  -d '{"action": {"type": "test"}}'

# Check network connectivity
kubectl exec -it <pod> -- curl http://localhost:8081/health
```

### **Retention Not Working**

```bash
# Manually trigger retention
curl -X POST http://localhost:8080/retention/process

# Check retention config
curl http://localhost:8080/retention/policies

# Check legal holds
curl http://localhost:8080/legal-hold/holds
```

### **Encryption Errors**

```bash
# Check encryption config
curl http://localhost:8080/encryption/keys

# Check key permissions
ls -la /var/lib/guardian/keys

# Check KMS access (if using AWS)
aws kms describe-key --key-id <key-id>
```

### **RBAC Issues**

```bash
# Check users
curl http://localhost:8080/rbac/users

# Check access log
curl http://localhost:8080/rbac/access-log

# Test permission
curl -X POST http://localhost:8080/rbac/check \
  -d '{"user_id": "test", "permission": "ReadLogs"}'
```

### **Performance Issues**

```bash
# Check metrics
curl http://localhost:8080/metrics

# Check cache hit rate
curl http://localhost:8080/metrics | grep cache

# Check latency
curl http://localhost:8080/health | jq .metrics
```

---

## 📚 Additional Resources

- [README.md](../README.md) - Main documentation
- [COMPLIANCE_ROADMAP.md](COMPLIANCE_ROADMAP.md) - Compliance features
- [COMPLIANCE_AND_GOVERNANCE_ANALYSIS.md](../COMPLIANCE_AND_GOVERNANCE_ANALYSIS.md) - Compliance analysis
- [INTEGRATION_ANALYSIS.md](../INTEGRATION_ANALYSIS.md) - Integration patterns

---

*Sidecar integration guide for Guardian Agent.*
*Optimized for Kubernetes, Docker Compose, and Systemd.*

