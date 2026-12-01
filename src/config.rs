use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DexterConfig {
    pub model: String,
    pub max_iterations: usize,
    pub web_search_preferred_provider: Option<String>,
    pub auto_approve: bool,
    pub rules: Vec<String>,
}

impl Default for DexterConfig {
    fn default() -> Self {
        Self {
            model: std::env::var("DEXTER_MODEL").unwrap_or_else(|_| "gpt-4o".into()),
            max_iterations: 15,
            web_search_preferred_provider: None,
            auto_approve: false,
            rules: Vec::new(),
        }
    }
}

pub fn dexter_dir() -> PathBuf {
    if let Ok(p) = std::env::var("DEXTER_HOME") {
        return PathBuf::from(p);
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".dexter")
}

pub fn config_path() -> PathBuf {
    dexter_dir().join("config.json")
}

impl DexterConfig {
    pub fn load() -> Self {
        let p = config_path();
        if p.exists() {
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(cfg) = serde_json::from_str::<DexterConfig>(&raw) {
                    return cfg;
                }
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<()> {
        let p = config_path();
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&p, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}
