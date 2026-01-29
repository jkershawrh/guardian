//! TOTP-based multi-factor authentication

use crate::GuardianResult;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tokio::sync::RwLock;

#[cfg(feature = "mfa")]
use totp_rs::{Algorithm, Secret, TOTP};

/// Result of MFA setup: secret (base32) and provisioning URI for authenticator apps
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MfaSetupResult {
    pub secret_base32: String,
    pub provisioning_uri: String,
    pub issuer: String,
    pub account_name: String,
}

/// MFA store: per-user TOTP secrets (base32). Used with RBAC user.mfa_enabled.
pub struct MfaStore {
    /// user_id -> base32 secret
    secrets: RwLock<HashMap<String, String>>,
    issuer: String,
}

impl MfaStore {
    pub fn new(issuer: String) -> Self {
        Self {
            secrets: RwLock::new(HashMap::new()),
            issuer,
        }
    }

    /// Generate a new TOTP secret for a user; returns setup result (secret + URI). Does not enable MFA until verify_and_enable is called.
    #[cfg(feature = "mfa")]
    pub fn create_secret(&self, user_id: &str) -> GuardianResult<MfaSetupResult> {
        let secret = Secret::generate_secret();
        let secret_bytes = secret.to_bytes().map_err(|e| {
            crate::GuardianError::InternalError(format!("TOTP secret error: {}", e))
        })?;
        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes,
            Some(self.issuer.clone()),
            user_id.to_string(),
        )
        .map_err(|e| crate::GuardianError::InternalError(format!("TOTP new: {}", e)))?;
        let provisioning_uri = totp.get_url();
        let secret_base32 = secret.to_encoded().to_string();
        Ok(MfaSetupResult {
            secret_base32: secret_base32.clone(),
            provisioning_uri,
            issuer: self.issuer.clone(),
            account_name: user_id.to_string(),
        })
    }

    #[cfg(not(feature = "mfa"))]
    pub fn create_secret(&self, _user_id: &str) -> GuardianResult<MfaSetupResult> {
        Err(crate::GuardianError::InternalError(
            "MFA feature not enabled".to_string(),
        ))
    }

    /// Verify a TOTP code and, if valid, store the secret for this user (enable MFA for this user's secret).
    #[cfg(feature = "mfa")]
    pub async fn verify_and_enable(
        &self,
        user_id: &str,
        secret_base32: &str,
        code: &str,
    ) -> GuardianResult<()> {
        let secret = Secret::Encoded(secret_base32.to_string());
        let secret_bytes = secret
            .to_bytes()
            .map_err(|e| crate::GuardianError::InternalError(format!("TOTP secret: {}", e)))?;
        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes,
            Some(self.issuer.clone()),
            user_id.to_string(),
        )
        .map_err(|e| crate::GuardianError::InternalError(format!("TOTP: {}", e)))?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| crate::GuardianError::InternalError("Time error".to_string()))?
            .as_secs();
        let valid = totp.check(code, now);
        if valid {
            let mut secrets = self.secrets.write().await;
            secrets.insert(user_id.to_string(), secret_base32.to_string());
            Ok(())
        } else {
            Err(crate::GuardianError::InternalError("Invalid MFA code".to_string()))
        }
    }

    #[cfg(not(feature = "mfa"))]
    pub async fn verify_and_enable(
        &self,
        _user_id: &str,
        _secret_base32: &str,
        _code: &str,
    ) -> GuardianResult<()> {
        Err(crate::GuardianError::InternalError(
            "MFA feature not enabled".to_string(),
        ))
    }

    /// Verify a TOTP code for a user who already has MFA enabled (secret stored).
    #[cfg(feature = "mfa")]
    pub async fn verify(&self, user_id: &str, code: &str) -> bool {
        let secret_base32 = {
            let secrets = self.secrets.read().await;
            secrets.get(user_id).cloned()
        };
        let Some(secret_base32) = secret_base32 else {
            return false;
        };
        let secret = Secret::Encoded(secret_base32);
        let Ok(secret_bytes) = secret.to_bytes() else {
            return false;
        };
        let Ok(totp) = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes,
            Some(self.issuer.clone()),
            user_id.to_string(),
        ) else {
            return false;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        totp.check(code, now)
    }

    #[cfg(not(feature = "mfa"))]
    pub async fn verify(&self, _user_id: &str, _code: &str) -> bool {
        false
    }

    /// Remove stored secret for user (disable MFA).
    pub async fn disable(&self, user_id: &str) {
        let mut secrets = self.secrets.write().await;
        secrets.remove(user_id);
    }

    /// Check if we have a stored secret for this user (MFA is enabled in store).
    pub async fn has_mfa(&self, user_id: &str) -> bool {
        let secrets = self.secrets.read().await;
        secrets.contains_key(user_id)
    }
}
