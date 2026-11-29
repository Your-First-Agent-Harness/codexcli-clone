//! Offline-friendly configuration loading for the model provider.

use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, fs, path::Path};

#[derive(Debug)]
pub enum ConfigError {
    Io(std::io::Error),
    Toml(toml::de::Error),
    MissingField(&'static str),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "could not read config: {error}"),
            Self::Toml(error) => write!(f, "invalid TOML config: {error}"),
            Self::MissingField(field) => write!(f, "missing provider field: {field}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl From<std::io::Error> for ConfigError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<toml::de::Error> for ConfigError {
    fn from(error: toml::de::Error) -> Self {
        Self::Toml(error)
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub provider: ProviderConfig,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub model: String,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            base_url: "https://api.openai.com/v1".into(),
            api_key: None,
            model: String::new(),
        }
    }
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("provider", &self.provider)
            .finish()
    }
}

impl fmt::Debug for ProviderConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "[redacted]"))
            .field("model", &self.model)
            .finish()
    }
}

impl Config {
    /// Load TOML and then apply `HARNESS_*` environment overrides.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let contents = fs::read_to_string(path)?;
        let mut config = Self::from_toml(&contents)?;
        config.apply_env(std::env::vars());
        config.validate()?;
        Ok(config)
    }

    pub fn from_toml(contents: &str) -> Result<Self, ConfigError> {
        Ok(toml::from_str(contents)?)
    }

    pub fn from_env() -> Result<Self, ConfigError> {
        let mut config = Self::default();
        config.apply_env(std::env::vars());
        config.validate()?;
        Ok(config)
    }

    /// Apply only known variables; unknown `HARNESS_*` variables are ignored.
    pub fn apply_env<I, K, V>(&mut self, variables: I)
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        let variables: BTreeMap<_, _> = variables
            .into_iter()
            .map(|(key, value)| (key.as_ref().to_owned(), value.as_ref().to_owned()))
            .collect();
        if let Some(value) = variables.get("HARNESS_BASE_URL") {
            self.provider.base_url = value.clone();
        }
        if let Some(value) = variables.get("HARNESS_API_KEY") {
            self.provider.api_key = Some(value.clone());
        }
        if let Some(value) = variables.get("HARNESS_MODEL") {
            self.provider.model = value.clone();
        }
    }

    fn validate(&self) -> Result<(), ConfigError> {
        if self.provider.base_url.trim().is_empty() {
            return Err(ConfigError::MissingField("provider.base_url"));
        }
        if self.provider.model.trim().is_empty() {
            return Err(ConfigError::MissingField("provider.model"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOML: &str = r#"
        [provider]
        base_url = "https://config.example/v1"
        api_key = "file-secret"
        model = "file-model"
    "#;

    #[test]
    fn parses_toml_without_environment() {
        let config = Config::from_toml(TOML).unwrap();
        assert_eq!(config.provider.base_url, "https://config.example/v1");
        assert_eq!(config.provider.api_key.as_deref(), Some("file-secret"));
        assert_eq!(config.provider.model, "file-model");
    }

    #[test]
    fn environment_overrides_are_deterministic() {
        let mut config = Config::from_toml(TOML).unwrap();
        config.apply_env([
            ("HARNESS_MODEL", "env-model"),
            ("HARNESS_API_KEY", "env-secret"),
            ("UNRELATED", "ignored"),
        ]);
        assert_eq!(config.provider.model, "env-model");
        assert_eq!(config.provider.api_key.as_deref(), Some("env-secret"));
        assert_eq!(config.provider.base_url, "https://config.example/v1");
    }

    #[test]
    fn debug_redacts_api_key() {
        let config = Config::from_toml(TOML).unwrap();
        let debug = format!("{config:?}");
        assert!(!debug.contains("file-secret"));
        assert!(debug.contains("[redacted]"));
    }

    #[test]
    fn validation_reports_missing_model() {
        let mut config = Config::default();
        config.provider.model.clear();
        assert!(matches!(
            config.validate(),
            Err(ConfigError::MissingField("provider.model"))
        ));
    }
}
