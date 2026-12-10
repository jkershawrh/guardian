# Deployment Guide

This guide covers deploying Guardian Agent in production environments.

## Table of Contents

- [Kubernetes Deployment](#kubernetes-deployment)
- [Docker Deployment](#docker-deployment)
- [Systemd Deployment](#systemd-deployment)
- [Cloud-Specific Guides](#cloud-specific-guides)
- [High Availability](#high-availability)
- [Security Considerations](#security-considerations)

## Kubernetes Deployment

### Using Helm (Recommended)

#### Basic Installation

```bash
# Install with default values
helm install guardian-agent ./helm/guardian-agent

# Install with custom values
helm install guardian-agent ./helm/guardian-agent -f my-values.yaml
```

#### Production Configuration

```yaml
# production-values.yaml
replicaCount: 3

resources:
  limits:
    cpu: 1000m
    memory: 512Mi
  requests:
    cpu: 200m
    memory: 128Mi

autoscaling:
  enabled: true
  minReplicas: 3
  maxReplicas: 10
  targetCPUUtilizationPercentage: 80

persistence:
  enabled: true
  size: 50Gi
  storageClass: "fast-ssd"

# Authentication is ON by default (0.3.0). This key has no rbac.users
# entry, so it is validation-only - use it for the application sending
# /validate calls. Add admin users at runtime via POST /rbac/users (they
# persist in the state directory), or extend the chart config.
auth:
  enabled: true
  apiKeys:
    "rotate-me-app-key": "app-validate"

# Chart-config example: the retention block must be complete (the server
# fails fast on schema violations), and encryption needs a usable key
# source - Local (key file on the logs volume) is the implemented one.
config:
  retention:
    enabled: true
    defaultPolicy:
      retentionDays: 180
      archiveAfterDays: 30
      deletionEnabled: true
      legalHoldOverride: true
    cronSchedule: "0 2 * * *"
  encryption:
    enabled: true
    keySource:
      type: "Local"
      path: "/var/lib/guardian/keys/encryption_key"

# A signing key makes device_id (and log verification) stable across
# pod restarts; the chart reads it from GUARDIAN_SIGNING_KEY.
secrets:
  signingKey: "<hex or base64, 32 bytes>"
```

```bash
helm install guardian-agent ./helm/guardian-agent -f production-values.yaml
```

### Using kubectl

```bash
# Apply manifests
kubectl apply -f examples/kubernetes-sidecar.yaml

# Check status
kubectl get pods -n guardian-agent
kubectl logs -n guardian-agent -l app=guardian
```

### Sidecar Pattern

Guardian Agent is designed to run as a sidecar alongside your application containers.
Since 0.3.0 the server authenticates by default: the application container must
send its credential (an `X-API-Key` header, or a Bearer JWT) on every call. The
shipped `examples/kubernetes-sidecar.yaml` demonstrates the full wiring.

```yaml
apiVersion: v1
kind: Pod
metadata:
  name: my-app-with-guardian
spec:
  containers:
  - name: app
    image: my-app:latest
    env:
    - name: GUARDIAN_URL
      value: "http://localhost:8080"
    - name: GUARDIAN_API_KEY
      valueFrom:
        secretKeyRef:
          name: guardian-credentials
          key: api-key
  
  - name: guardian
    image: guardian-agent:latest
    ports:
    - containerPort: 8080
    env:
    - name: GUARDIAN_CONFIG
      value: "/app/guardian.yaml"
    volumeMounts:
    - name: config
      mountPath: /app/guardian.yaml
      subPath: guardian.yaml
  volumes:
  - name: config
    configMap:
      name: guardian-config
```

For a loopback-only sidecar (no Service exposes the Guardian port), you can
instead opt out explicitly in the config with `auth: {enabled: false}` - the
server logs a loud startup warning, so the posture is always visible. See
`examples/mcp-sidecar.yaml` for that pattern.

## Docker Deployment

### Basic Docker Run

```bash
docker run -d \
  --name guardian-agent \
  -p 8080:8080 \
  -v $(pwd)/guardian.yaml:/app/guardian.yaml:ro \
  -v guardian-logs:/var/lib/guardian \
  guardian-agent:latest
```

### Docker Compose

```yaml
version: '3.8'

services:
  guardian:
    image: guardian-agent:latest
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
      test: ["CMD", "wget", "--quiet", "--tries=1", "--spider", "http://localhost:8080/health"]
      interval: 30s
      timeout: 10s
      retries: 3

volumes:
  guardian-logs:
```

```bash
docker-compose up -d
```

## Systemd Deployment

### Create Service File

Create `/etc/systemd/system/guardian.service`:

```ini
[Unit]
Description=Guardian Agent
After=network.target

[Service]
Type=simple
User=guardian
Group=guardian
WorkingDirectory=/opt/guardian
ExecStart=/opt/guardian/guardian
Environment="GUARDIAN_CONFIG=/etc/guardian/guardian.yaml"
Environment="PORT=8080"
Restart=always
RestartSec=5

# Security settings
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
ReadWritePaths=/var/lib/guardian

[Install]
WantedBy=multi-user.target
```

### Setup and Start

```bash
# Create user and directories
sudo useradd -r -s /bin/false guardian
sudo mkdir -p /opt/guardian /etc/guardian /var/lib/guardian
sudo chown -R guardian:guardian /opt/guardian /var/lib/guardian

# Copy binary and config
sudo cp target/release/guardian /opt/guardian/
sudo cp guardian.yaml /etc/guardian/
sudo chmod +x /opt/guardian/guardian

# Enable and start service
sudo systemctl daemon-reload
sudo systemctl enable guardian
sudo systemctl start guardian

# Check status
sudo systemctl status guardian
```

## Cloud-Specific Guides

### AWS (EKS)

```bash
# Install using Helm with EKS-optimized values
helm install guardian-agent ./helm/guardian-agent \
  --set config.encryption.keySource.type=AWSKMS \
  --set config.encryption.keySource.keyId=arn:aws:kms:us-east-1:123456789012:key/abc123 \
  --set persistence.storageClass=gp3
```

### Google Cloud (GKE)

```bash
# Install with GKE storage class
helm install guardian-agent ./helm/guardian-agent \
  --set persistence.storageClass=standard-rwo
```

### Azure (AKS)

```bash
# Install with Azure storage class
helm install guardian-agent ./helm/guardian-agent \
  --set persistence.storageClass=managed-csi
```

## High Availability

### Multiple Replicas

```yaml
# values.yaml
replicaCount: 3

podDisruptionBudget:
  enabled: true
  minAvailable: 2

autoscaling:
  enabled: true
  minReplicas: 3
  maxReplicas: 10
```

### Load Balancing

Use a Kubernetes Service with multiple replicas:

```yaml
apiVersion: v1
kind: Service
metadata:
  name: guardian-agent
spec:
  type: LoadBalancer
  selector:
    app: guardian
  ports:
  - port: 8080
    targetPort: 8080
  sessionAffinity: ClientIP
```

### Shared Storage

For shared log storage across replicas:

```yaml
persistence:
  enabled: true
  storageClass: "shared-storage"  # NFS, EFS, etc.
  accessMode: ReadWriteMany
```

## Security Considerations

### Network Policies

```yaml
networkPolicy:
  enabled: true
  ingress:
    - from:
      - podSelector:
          matchLabels:
            app: my-app
      ports:
        - protocol: TCP
          port: 8080
  egress:
    - to:
      - namespaceSelector:
          matchLabels:
            name: kube-system
      ports:
        - protocol: TCP
          port: 443
```

### Secrets Management

Use Kubernetes secrets for sensitive data:

```bash
# Create secret
kubectl create secret generic guardian-secrets \
  --from-literal=signing-key=$(openssl rand -hex 32) \
  --from-literal=encryption-key=$(openssl rand -hex 32)

# Reference in values.yaml
secrets:
  signingKey: ""  # Will be loaded from secret
  encryptionKey: ""  # Will be loaded from secret
```

### RBAC

Guardian Agent requires minimal RBAC:

```yaml
apiVersion: v1
kind: ServiceAccount
metadata:
  name: guardian-agent

---
apiVersion: rbac.authorization.k8s.io/v1
kind: Role
metadata:
  name: guardian-agent
rules:
- apiGroups: [""]
  resources: ["configmaps", "secrets"]
  verbs: ["get", "list"]

---
apiVersion: rbac.authorization.k8s.io/v1
kind: RoleBinding
metadata:
  name: guardian-agent
subjects:
- kind: ServiceAccount
  name: guardian-agent
roleRef:
  kind: Role
  name: guardian-agent
  apiGroup: rbac.authorization.k8s.io
```

## Monitoring

### Health Checks

Guardian Agent exposes a health endpoint:

```bash
# Kubernetes liveness probe
livenessProbe:
  httpGet:
    path: /health
    port: 8080
  initialDelaySeconds: 30
  periodSeconds: 10

# Kubernetes readiness probe
readinessProbe:
  httpGet:
    path: /health
    port: 8080
  initialDelaySeconds: 5
  periodSeconds: 5
```

### Metrics

Prometheus metrics are available at `/metrics`:

```yaml
# ServiceMonitor for Prometheus Operator
apiVersion: monitoring.coreos.com/v1
kind: ServiceMonitor
metadata:
  name: guardian-agent
spec:
  selector:
    matchLabels:
      app: guardian
  endpoints:
  - port: http
    path: /metrics
    interval: 30s
```

## Troubleshooting

### Check Pod Status

```bash
kubectl get pods -l app.kubernetes.io/name=guardian-agent
kubectl describe pod <pod-name>
```

### View Logs

```bash
kubectl logs -l app.kubernetes.io/name=guardian-agent
kubectl logs -l app.kubernetes.io/name=guardian-agent --previous
```

### Debug Configuration

```bash
kubectl get configmap guardian-agent-config -o yaml
kubectl exec -it <pod-name> -- cat /app/guardian.yaml
```

### Test Connectivity

```bash
kubectl port-forward svc/guardian-agent 8080:8080
curl http://localhost:8080/health
```

## Next Steps

- [Configuration Guide](CONFIGURATION.md)
- [Monitoring Guide](MONITORING.md)
- [Troubleshooting Guide](TROUBLESHOOTING.md)

