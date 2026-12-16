//! Files on disk: the shareable layout (`config.json`) and the private list of approved
//! phones (`devices.json`), kept apart so sharing a layout never leaks device ids.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    /// `%APPDATA%\StreamDeckMobile` on Windows, the platform config dir elsewhere.
    pub fn default_location() -> Option<Self> {
        Some(Self { root: dirs::config_dir()?.join("StreamDeckMobile") })
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("config.json")
    }
    pub fn devices(&self) -> PathBuf {
        self.root.join("devices.json")
    }
    pub fn certs(&self) -> PathBuf {
        self.root.join("certs")
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
    /// Extracted and custom key icons, served at `/user-icons/<name>.png`.
    pub fn icons(&self) -> PathBuf {
        self.root.join("icons")
    }
}

/// Writes through a temp file + rename so a crash never leaves a half-written config.
pub fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(contents.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedDevice {
    pub node_id: String,
    pub name: String,
    pub os: String,
    pub user: String,
    /// Unix seconds.
    pub approved_at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Devices {
    #[serde(default)]
    pub approved: Vec<ApprovedDevice>,
}

impl Devices {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::error!(error = %e, "devices.json is damaged; starting with no approved phones");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).unwrap_or_default();
        write_atomic(path, &text)
    }

    pub fn is_approved(&self, node_id: &str) -> bool {
        self.approved.iter().any(|d| d.node_id == node_id)
    }
}
