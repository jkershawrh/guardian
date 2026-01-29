//! Secrets loading from environment and optional Vault/KMS
//! Never store secrets in config files; use env vars or a secrets manager.

use crate::{GuardianError, GuardianResult};
use std::env;

/// Load a 32-byte key from an environment variable (hex or base64)
pub fn load_key_from_env(var_name: &str) -> GuardianResult<[u8; 32]> {
    let value = env::var(var_name).map_err(|_| {
        GuardianError::ConfigError(format!(
            "Secrets: environment variable {} is not set",
            var_name
        ))
    })?;
    let value = value.trim();
    let bytes = if value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit()) {
        hex::decode(value).map_err(|e| {
            GuardianError::ConfigError(format!("Secrets: {} is not valid hex: {}", var_name, e))
        })?
    } else {
        base64_decode(value).map_err(|e| {
            GuardianError::ConfigError(format!("Secrets: {} is not valid base64: {}", var_name, e))
        })?
    };
    if bytes.len() != 32 {
        return Err(GuardianError::ConfigError(format!(
            "Secrets: {} must decode to 32 bytes, got {}",
            var_name,
            bytes.len()
        )));
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    Ok(key)
}

/// Load a string secret from an environment variable
pub fn load_secret_from_env(var_name: &str) -> GuardianResult<String> {
    env::var(var_name).map_err(|_| {
        GuardianError::ConfigError(format!(
            "Secrets: environment variable {} is not set",
            var_name
        ))
    })
}

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(input)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_key_from_env_hex() {
        env::set_var("TEST_KEY_HEX", "a".repeat(64));
        let key = load_key_from_env("TEST_KEY_HEX").unwrap();
        assert_eq!(key.len(), 32);
        env::remove_var("TEST_KEY_HEX");
    }
}
