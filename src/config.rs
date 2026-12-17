use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Device { pub sn: String, pub name: String, #[serde(default)] pub hidden: bool }

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Config {
    #[serde(default)] pub access_key: String,
    #[serde(default)] pub secret_key: String,
    #[serde(default)] pub host: Option<String>,
    #[serde(default)] pub devices: Vec<Device>,
    #[serde(default)] pub app_email: String,
    /// DPAPI-protected, base64
    #[serde(default)] pub app_password: String,
    #[serde(default)] pub strip: bool,
    #[serde(default)] pub pos: Option<(f32, f32)>,
    /// tray icon style: "simple" (number + bolt), "tiles" (variant F)
    #[serde(default)] pub tray_style: String,
    /// "uk", "en" or "" (follow the system language)
    #[serde(default)] pub lang: String,
    /// top-left of the big panel (overview/details/outage/settings), logical px
    #[serde(default)] pub panel_pos: Option<(f32, f32)>,
}

pub fn dir() -> PathBuf { crate::platform::data_dir() }
pub fn path() -> PathBuf { dir().join("config.json") }

impl Config {
    pub fn load() -> Config {
        std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let _ = std::fs::write(path(), serde_json::to_string_pretty(self).unwrap_or_default());
    }
    pub fn host(&self) -> String { self.host.clone().unwrap_or_else(|| "https://api-e.ecoflow.com".into()) }
    pub fn has_keys(&self) -> bool { !self.access_key.is_empty() && !self.secret_key.is_empty() }
    pub fn has_account(&self) -> bool { !self.app_email.is_empty() && !self.app_password.is_empty() }
    pub fn configured(&self) -> bool { (self.has_keys() || self.has_account()) && self.devices.iter().any(|d| !d.hidden) }
    pub fn password(&self) -> Option<String> { if self.app_password.is_empty() { None } else { dpapi::unprotect(&self.app_password) } }
}

pub use crate::platform::{autostart, dpapi};
