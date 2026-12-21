//! Settings kept in ~/.config/outlook-native/config.json, overridable by environment variables.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// "organizations" lets any work/school account sign in; a tenant ID or domain pins one company.
pub const DEFAULT_TENANT: &str = "organizations";

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Config {
    /// Application (client) ID of the Entra app registration the app signs in as.
    #[serde(default)]
    pub client_id: String,
    /// Directory (tenant) ID or domain, or "organizations".
    #[serde(default)]
    pub tenant: String,
    /// The signed-in account's address, for display only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

pub fn dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("outlook-native")
}

fn path() -> PathBuf {
    dir().join("config.json")
}

/// The saved settings, with OUTLOOK_CLIENT_ID / OUTLOOK_TENANT taking precedence.
pub fn load() -> Config {
    let mut cfg: Config = std::fs::read(path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if let Ok(id) = std::env::var("OUTLOOK_CLIENT_ID") {
        if !id.trim().is_empty() {
            cfg.client_id = id.trim().to_string();
        }
    }
    if let Ok(t) = std::env::var("OUTLOOK_TENANT") {
        if !t.trim().is_empty() {
            cfg.tenant = t.trim().to_string();
        }
    }
    if cfg.tenant.is_empty() {
        cfg.tenant = DEFAULT_TENANT.to_string();
    }
    cfg
}

pub fn save(cfg: &Config) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let json = serde_json::to_vec_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(path(), json).map_err(|e| e.to_string())
}
