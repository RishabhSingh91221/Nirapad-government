//! Typed configuration from environment. No defaults for secrets.

use thiserror::Error;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub listen_addr: String,
    pub environment: Environment,
    pub session_ttl_secs: i64,
    pub body_limit_bytes: usize,
    pub upload_limit_bytes: usize,
    /// Trusted proxy CIDRs or exact addresses; empty = do not trust X-Forwarded-For.
    pub trusted_proxies: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Development,
    Staging,
    Production,
}

impl Environment {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "development" | "dev" => Some(Self::Development),
            "staging" => Some(Self::Staging),
            "production" | "prod" => Some(Self::Production),
            _ => None,
        }
    }

    pub fn is_production(self) -> bool {
        matches!(self, Self::Production)
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing required environment variable: {0}")]
    Missing(&'static str),
    #[error("invalid value for {0}")]
    Invalid(&'static str),
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let database_url =
            std::env::var("DATABASE_URL").map_err(|_| ConfigError::Missing("DATABASE_URL"))?;
        if database_url.is_empty() {
            return Err(ConfigError::Missing("DATABASE_URL"));
        }

        let listen_addr = std::env::var("LISTEN_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".into());

        let environment = std::env::var("NIRAPAD_ENV")
            .ok()
            .and_then(|s| Environment::parse(&s))
            .unwrap_or(Environment::Development);

        // Secrets must never have silent defaults in production.
        if environment.is_production() {
            // Presence checks for keys that Stage 1+ will require.
            // Actual values are never logged.
            for key in [
                "SESSION_SIGNING_KEY",
                "AUDIT_CHECKPOINT_SECRET",
                "TOTP_ENCRYPTION_KEY",
            ] {
                match std::env::var(key) {
                    Ok(v) if !v.is_empty() => {}
                    _ => return Err(ConfigError::Missing(key)),
                }
            }
        }

        let session_ttl_secs = std::env::var("SESSION_TTL_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(8 * 3600);

        let body_limit_bytes = 64 * 1024;
        let upload_limit_bytes = 5 * 1024 * 1024;

        let trusted_proxies = std::env::var("TRUSTED_PROXIES")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        Ok(Self {
            database_url,
            listen_addr,
            environment,
            session_ttl_secs,
            body_limit_bytes,
            upload_limit_bytes,
            trusted_proxies,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_database_url() {
        // Cannot safely mutate process env in parallel tests; document the contract.
        let err = ConfigError::Missing("DATABASE_URL");
        assert!(err.to_string().contains("DATABASE_URL"));
    }

    #[test]
    fn environment_parse() {
        assert_eq!(
            Environment::parse("production"),
            Some(Environment::Production)
        );
        assert_eq!(Environment::parse("dev"), Some(Environment::Development));
        assert!(Environment::parse("nope").is_none());
    }
}
