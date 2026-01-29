# Guardian Agent Helm Chart

This Helm chart deploys Guardian Agent, a lightweight safety coprocessor for AI workflows and infrastructure.

## Prerequisites

- Kubernetes 1.19+
- Helm 3.0+
- Persistent volume support (optional, for log storage)

## Installation

### Quick Start

```bash
# Add the repository (when available)
helm repo add guardian-agent https://charts.guardian-agent.io
helm repo update

# Install with default values
helm install guardian-agent guardian-agent/guardian-agent

# Install with custom values
helm install guardian-agent guardian-agent/guardian-agent -f my-values.yaml
```

### From Local Chart

```bash
# Install from local chart directory
helm install guardian-agent ./helm/guardian-agent

# Install with custom values
helm install guardian-agent ./helm/guardian-agent -f my-values.yaml
```

## Configuration

The following table lists the configurable parameters and their default values:

| Parameter | Description | Default |
|-----------|-------------|---------|
| `image.repository` | Image repository | `ghcr.io/yourusername/guardian-agent` |
| `image.tag` | Image tag | `0.2.0` |
| `image.pullPolicy` | Image pull policy | `IfNotPresent` |
| `replicaCount` | Number of replicas | `1` |
| `service.type` | Service type | `ClusterIP` |
| `service.port` | Service port | `8080` |
| `resources.limits.cpu` | CPU limit | `500m` |
| `resources.limits.memory` | Memory limit | `256Mi` |
| `resources.requests.cpu` | CPU request | `100m` |
| `resources.requests.memory` | Memory request | `64Mi` |
| `persistence.enabled` | Enable persistent volume | `true` |
| `persistence.size` | Persistent volume size | `10Gi` |
| `config.retention.enabled` | Enable retention policies | `true` |
| `config.pii.enabled` | Enable PII detection | `true` |
| `config.encryption.enabled` | Enable encryption | `false` |
| `config.rbac.enabled` | Enable RBAC | `true` |
| `config.mcp.enabled` | Enable MCP monitoring | `false` |

## Examples

### Basic Installation

```bash
helm install guardian-agent ./helm/guardian-agent
```

### With Custom Configuration

```yaml
# custom-values.yaml
config:
  retention:
    enabled: true
    defaultPolicy:
      retentionDays: 180
  pii:
    enabled: true
  encryption:
    enabled: true
    keySource:
      type: "AWSKMS"
      keyId: "arn:aws:kms:us-east-1:123456789012:key/abc123"

resources:
  limits:
    memory: 512Mi
    cpu: 1000m
  requests:
    memory: 128Mi
    cpu: 200m

persistence:
  enabled: true
  size: 50Gi
```

```bash
helm install guardian-agent ./helm/guardian-agent -f custom-values.yaml
```

### Sidecar Mode

To deploy Guardian Agent as a sidecar alongside your application, you can use the sidecar configuration in your application's Helm chart or manually add the Guardian Agent container to your pod spec.

## Upgrading

```bash
# Upgrade with new values
helm upgrade guardian-agent ./helm/guardian-agent -f my-values.yaml

# Upgrade to a specific version
helm upgrade guardian-agent ./helm/guardian-agent --set image.tag=0.3.0
```

## Uninstalling

```bash
helm uninstall guardian-agent
```

## Troubleshooting

### Check Pod Status

```bash
kubectl get pods -l app.kubernetes.io/name=guardian-agent
```

### View Logs

```bash
kubectl logs -l app.kubernetes.io/name=guardian-agent
```

### Check Configuration

```bash
kubectl get configmap guardian-agent-config -o yaml
```

### Test Health Endpoint

```bash
kubectl port-forward svc/guardian-agent 8080:8080
curl http://localhost:8080/health
```

## Support

For issues and questions, please open an issue on GitHub: https://github.com/yourusername/GuardianAgent

