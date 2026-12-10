# Guardian Agent: Compliance Configuration Guide
## Complete Guide to Configuring Enterprise Compliance Features

---

## 📋 Table of Contents

1. [Overview](#overview)
2. [Phase 1: Critical Compliance Features](#phase-1-critical-compliance-features)
3. [Phase 2: Important Compliance Features](#phase-2-important-compliance-features)
4. [Phase 3: Advanced Compliance Features](#phase-3-advanced-compliance-features)
5. [Framework-Specific Configurations](#framework-specific-configurations)
6. [Best Practices](#best-practices)
7. [Troubleshooting](#troubleshooting)

---

## 🎯 Overview

This guide covers configuration of all compliance features in Guardian Agent. Each feature can be enabled independently based on your compliance requirements.

> **Authentication note (0.3.0+):** the server authenticates by default, so every API
> endpoint below requires a credential (`X-API-Key` header or Bearer JWT) unless
> you explicitly opt out in `auth`. Endpoints that manage compliance state
> (retention, legal holds, encryption, RBAC) additionally require the
> corresponding permission when `rbac.enabled` is set — see the README's
> enforcement matrix.

### **Configuration File Structure**

```yaml
# Core configuration
log_path: "/var/lib/guardian/log.jsonl"
policies: [...]

# Phase 1: Critical compliance
retention: {...}
pii: {...}
encryption: {...}
rbac: {...}

# Phase 2: Important compliance
# (configured programmatically or via API)

# Phase 3: Advanced compliance
# (configured programmatically or via API)
```

---

## 🔴 Phase 1: Critical Compliance Features

### **1. Data Retention Policies**

**Purpose:** Automatically archive and delete logs based on retention policies, complying with GDPR "right to erasure" and HIPAA retention requirements.

#### **Configuration**

```yaml
retention:
  enabled: true
  
  # Default retention policy
  default_policy:
    retention_days: 90          # Delete after 90 days
    archive_after_days: 30      # Archive after 30 days
    archive_location: "s3://my-bucket/archive"  # S3, Azure Blob, or local path
    deletion_enabled: true      # Allow deletion
    # Note: deletion is skipped for any file on the legal-hold list (that is
    # what enforces holds). The `legal_hold_override` field is parsed but not
    # yet consulted by the retention job.
  
  # Per-event-type retention policies (optional)
  per_event_policies:
    "critical_action":
      retention_days: 365       # Keep critical actions for 1 year
      archive_after_days: 90
      deletion_enabled: false   # Never delete critical actions
  
  # Cron schedule for retention job
  cron_schedule: "0 2 * * *"    # Daily at 2am (cron format)
```

#### **Compliance Frameworks**

- **SOC 2:** ✅ Log retention (CC6.1)
- **HIPAA:** ✅ 6-year retention minimum (45 CFR 164.312)
- **GDPR:** ✅ Right to erasure (Article 17)
- **PCI-DSS:** ✅ 1-year retention minimum (Req 10.5)

#### **API Endpoints**

```bash
# Get retention policies
GET /retention/policies

# Update retention policies
POST /retention/policies
{
  "retention": {
    "enabled": true,
    "default_policy": {...}
  }
}

# Manually trigger retention processing
POST /retention/process

# Get retention statistics
GET /retention/stats
```

---

### **2. PII Detection & Redaction**

**Purpose:** Automatically detect and redact PII from logs to comply with HIPAA (PHI), GDPR (PII), and PCI-DSS (PAN) requirements.

#### **Configuration**

```yaml
pii:
  enabled: true
  
  # Default redaction method
  default_method: "Hash"        # Options: Mask, Hash, Remove, Replace
  
  # Per-type redaction methods
  per_type_methods:
    SSN: "Mask"                 # Mask last 4 digits
    Email: "Hash"               # SHA256 hash
    CreditCard: "Mask"          # Mask last 4 digits
    PhoneNumber: "Mask"         # Mask last 4 digits
    IPAddress: "Hash"           # SHA256 hash
  
  # Fields to never redact (whitelist)
  whitelist:
    - "device_id"
    - "user_id"                 # If user_id is not PII
  
  # Fields to always redact (blacklist)
  blacklist:
    - "password"
    - "secret"
    - "token"
    - "*.ssn"                   # Wildcard support
    - "*.credit_card"
```

#### **Redaction Methods**

- **Mask:** `123-45-6789` → `123-****789` (shows first/last 4)
- **Hash:** `test@example.com` → `sha256:a1b2c3d4...` (SHA256 hash)
- **Remove:** Field is removed entirely
- **Replace:** Field replaced with fixed value

#### **Compliance Frameworks**

- **HIPAA:** ✅ PHI redaction (45 CFR 164.502)
- **GDPR:** ✅ PII protection (Article 32)
- **PCI-DSS:** ✅ PAN masking (Req 3.4)

#### **API Endpoints**

```bash
# Get PII patterns
GET /pii/patterns

# Test PII detection
POST /pii/test
{
  "data": {
    "email": "test@example.com",
    "ssn": "123-45-6789"
  }
}
```

---

### **3. Encryption at Rest**

**Purpose:** Encrypt logs at rest to comply with HIPAA (45 CFR 164.312) and PCI-DSS (Req 3.4) encryption requirements.

#### **Configuration**

```yaml
encryption:
  enabled: true
  
  # Encryption algorithm
  algorithm: "Aes256Gcm"        # Options: Aes256Gcm, ChaCha20Poly1305
  
  # Key source (choose one)
  key_source:
    # Option 1: Local key file
    Local:
      path: "/var/lib/guardian/keys/encryption_key"
    
    # Option 2: AWS KMS
    AWSKMS:
      key_id: "arn:aws:kms:us-east-1:123456789012:key/abc123"
      region: "us-east-1"
    
    # Option 3: Azure Key Vault
    AzureKeyVault:
      vault_url: "https://my-vault.vault.azure.net"
      key_name: "guardian-encryption-key"
    
    # Option 4: HashiCorp Vault
    HashiCorpVault:
      vault_url: "https://vault.example.com:8200"
      key_path: "secret/data/guardian/encryption-key"
  
  # Key rotation interval (days)
  key_rotation_days: 90
  
  # Encrypt archived logs
  encrypt_archived: true
  
  # Encrypt rotated logs
  encrypt_rotated: true
```

#### **Key Management Best Practices**

**Production:**
- Use KMS (AWS KMS, Azure Key Vault, HashiCorp Vault)
- Enable automatic key rotation
- Use separate keys per environment

**Development:**
- Local keys with restrictive permissions (0600)
- Never commit keys to git
- Rotate keys regularly

#### **Compliance Frameworks**

- **HIPAA:** ✅ Encryption at rest (45 CFR 164.312)
- **PCI-DSS:** ✅ Encryption at rest (Req 3.4)
- **SOC 2:** ✅ Encryption (CC6.7)

#### **API Endpoints**

```bash
# Get encryption keys
GET /encryption/keys

# Rotate encryption key
POST /encryption/rotate
```

---

### **4. RBAC for Log Access**

**Purpose:** Control who can access logs with role-based permissions, complying with access control requirements (SOC 2, HIPAA, PCI-DSS).

#### **Configuration**

```yaml
rbac:
  enabled: true
  
  # Audit access attempts
  audit_access: true
  
  # Users
  users:
    admin:
      user_id: "admin"
      roles: ["Admin"]
      permissions: []           # Explicit permissions (in addition to roles)
      mfa_enabled: true
      metadata:
        email: "admin@example.com"
        department: "IT"
    
    auditor:
      user_id: "auditor"
      roles: ["Auditor"]
      permissions: []
      mfa_enabled: false
      metadata: {}
    
    compliance:
      user_id: "compliance"
      roles: ["Compliance"]
      permissions: []
      mfa_enabled: true
      metadata: {}
  
  # Role permissions (predefined)
  role_permissions:
    Admin:
      - "ReadLogs"
      - "ReadLogsFiltered"
      - "WriteLogs"
      - "DeleteLogs"
      - "ExportLogs"
      - "ManagePolicies"
      - "ManageRetention"
      - "ManageEncryption"
      - "ManageRBAC"
    
    Auditor:
      - "ReadLogs"
      - "ReadLogsFiltered"
      - "ExportLogs"
    
    Compliance:
      - "ReadLogsFiltered"
      - "ExportLogs"
    
    Operator:
      - "ReadLogsFiltered"
    
    Viewer:
      - "ReadLogsFiltered"
```

#### **Roles**

- **Admin:** Full access (read, write, delete, manage)
- **Auditor:** Read-only access to all logs
- **Compliance:** Read filtered logs, export reports
- **Operator:** Read filtered logs only
- **Viewer:** Read filtered logs only (most restricted)

#### **Compliance Frameworks**

- **SOC 2:** ✅ Access controls (CC6.2, CC6.6)
- **HIPAA:** ✅ Access controls (45 CFR 164.308)
- **PCI-DSS:** ✅ Access controls (Req 7)
- **GDPR:** ✅ Access controls (Article 32)

#### **API Endpoints**

```bash
# Get users
GET /rbac/users

# Add user
POST /rbac/users
{
  "user": {
    "user_id": "new_user",
    "roles": ["Auditor"],
    "mfa_enabled": false
  }
}

# Update user
PUT /rbac/users/{id}

# Delete user
DELETE /rbac/users/{id}

# Get access log
GET /rbac/access-log
```

---

## 🟡 Phase 2: Important Compliance Features

### **1. Compliance Reporting**

**Purpose:** Generate automated compliance reports for SOC 2, HIPAA, GDPR, PCI-DSS, and ISO 27001 audits.

#### **API Endpoints**

```bash
# Get available frameworks
GET /compliance/frameworks

# Generate compliance report
POST /compliance/reports
{
  "framework": "HIPAA",
  "start": "2024-01-01T00:00:00Z",
  "end": "2024-12-31T23:59:59Z"
}

# Get framework requirements
GET /compliance/requirements/{framework}
```

#### **Supported Frameworks**

- **SOC 2 Type II**
- **HIPAA**
- **GDPR**
- **PCI-DSS**
- **ISO 27001**

---

### **2. Legal Hold**

**Purpose:** Preserve logs for litigation, preventing deletion even after retention period expires.

#### **API Endpoints**

```bash
# Get legal holds
GET /legal-hold/holds

# Add legal hold
POST /legal-hold/holds
{
  "case_id": "CASE-2024-001",
  "case_name": "Litigation Case",
  "file_path": "/var/lib/guardian/log.jsonl",
  "preserve_forever": false
}

# Remove legal hold
DELETE /legal-hold/holds/{id}
```

---

### **3. Forensic Capabilities**

**Purpose:** Query and analyze logs for incident response and forensic investigation.

#### **API Endpoints**

```bash
# Query logs
POST /forensics/query
{
  "filters": [
    {"ByEventType": ["action_validated"]},
    {"ByUserIds": ["user123"]}
  ],
  "date_range": {
    "start": "2024-01-01T00:00:00Z",
    "end": "2024-12-31T23:59:59Z"
  },
  "sort": "Ascending",
  "limit": 100
}

# Get timeline
POST /forensics/timeline
{
  "filters": [...],
  "date_range": {...}
}

# Correlate events
GET /forensics/correlate/{entry_id}
```

---

### **4. Multi-Tenancy Isolation**

**Purpose:** Isolate logs, policies, and encryption keys per tenant for SaaS deployments.

#### **API Endpoints**

```bash
# List tenants
GET /tenants

# Create tenant
POST /tenants
{
  "tenant_id": "tenant-001",
  "tenant_name": "Customer ABC",
  "retention_policy": {...},
  "pii_config": {...}
}

# Get tenant
GET /tenants/{id}

# Update tenant
PUT /tenants/{id}

# Delete tenant
DELETE /tenants/{id}
```

---

## 🟢 Phase 3: Advanced Compliance Features

### **1. Chain of Custody**

**Purpose:** RFC 3161 timestamping for tamper-proof evidence in legal proceedings.

#### **API Endpoints**

```bash
# Get chain of custody
GET /chain-of-custody/{entry_id}
```

---

### **2. Regulatory Framework Mappings**

**Purpose:** Map Guardian features to compliance requirements and identify gaps.

#### **API Endpoints**

```bash
# Get regulatory mappings
GET /regulatory/mappings/{framework}

# Analyze gaps
POST /regulatory/gap-analysis/{framework}
```

---

### **3. Advanced Analytics**

**Purpose:** Anomaly detection and compliance risk scoring.

#### **API Endpoints**

```bash
# Detect anomalies
GET /analytics/anomalies

# Get risk score
GET /analytics/risk-score/{framework}
```

---

## 📊 Framework-Specific Configurations

### **SOC 2 Type II**

```yaml
retention:
  enabled: true
  default_policy:
    retention_days: 365  # 12 months

encryption:
  enabled: true

rbac:
  enabled: true
  audit_access: true
```

### **HIPAA**

```yaml
retention:
  enabled: true
  default_policy:
    retention_days: 2190  # 6 years minimum

pii:
  enabled: true
  per_type_methods:
    SSN: "Mask"
    Email: "Hash"

encryption:
  enabled: true
  key_source:
    AWSKMS: {...}  # Use KMS for production

rbac:
  enabled: true
  audit_access: true
```

### **GDPR**

```yaml
retention:
  enabled: true
  default_policy:
    retention_days: 90
    deletion_enabled: true  # Right to erasure

pii:
  enabled: true
  default_method: "Hash"

rbac:
  enabled: true
  audit_access: true
```

### **PCI-DSS**

```yaml
retention:
  enabled: true
  default_policy:
    retention_days: 365  # 1 year minimum

pii:
  enabled: true
  per_type_methods:
    CreditCard: "Mask"

encryption:
  enabled: true
  algorithm: "Aes256Gcm"

rbac:
  enabled: true
  audit_access: true
```

---

## ✅ Best Practices

### **1. Start with Phase 1**

Enable Phase 1 features first (retention, PII, encryption, RBAC) as they're blocking for most compliance frameworks.

### **2. Configure Retention Per Framework**

Match retention periods to framework requirements:
- SOC 2: 6-12 months
- HIPAA: 6 years minimum
- GDPR: Based on purpose
- PCI-DSS: 1 year minimum

### **3. Use KMS in Production**

Never use local keys in production. Use AWS KMS, Azure Key Vault, or HashiCorp Vault.

### **4. Enable PII Detection**

Enable PII detection in all environments where logs may contain sensitive data.

### **5. Use RBAC**

Always enable RBAC in production to control log access.

### **6. Test Compliance Reports**

Generate compliance reports regularly to identify gaps before audits.

---

## 🐛 Troubleshooting

### **Retention Not Working**

```bash
# Check if retention is enabled
curl http://localhost:8080/retention/policies | jq .enabled

# Manually trigger retention
curl -X POST http://localhost:8080/retention/process

# Check for errors
docker logs guardian | grep retention
```

### **PII Not Redacting**

```bash
# Test PII detection
curl -X POST http://localhost:8080/pii/test \
  -H "Content-Type: application/json" \
  -d '{"data": {"email": "test@example.com"}}'

# Check PII config
curl http://localhost:8080/pii/patterns
```

### **Encryption Errors**

```bash
# Check encryption config
curl http://localhost:8080/encryption/keys

# Check key permissions
ls -la /var/lib/guardian/keys/

# Test encryption (if using AWS KMS)
aws kms describe-key --key-id <key-id>
```

### **RBAC Access Denied**

```bash
# Check user permissions
curl http://localhost:8080/rbac/users

# Check access log
curl http://localhost:8080/rbac/access-log

# Verify user has required role
curl http://localhost:8080/rbac/users/{user_id}
```

---

*Compliance configuration guide for Guardian Agent.*
*Configure once, comply everywhere.*

