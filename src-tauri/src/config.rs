//! config.json: same file name, location and keys as the C#/Python versions.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const DEFAULT_UPLOAD_DIR: &str = r"C:\RSC\New";
pub const DEFAULT_HTTP_PORT: u16 = 5050;
pub const DEFAULT_UDP_PORT: u16 = 41235;
const DEFAULT_DISCOVER_MESSAGE: &str = "TAGPOINT_DISCOVER";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub pc_name: Option<String>,
    pub upload_dir: String,
    pub http_port: u16,
    pub udp_port: u16,
    pub discover_message: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pc_name: Some(machine_name()),
            upload_dir: DEFAULT_UPLOAD_DIR.into(),
            http_port: DEFAULT_HTTP_PORT,
            udp_port: DEFAULT_UDP_PORT,
            discover_message: DEFAULT_DISCOVER_MESSAGE.into(),
        }
    }
}

pub fn machine_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "TAGPOINT-PC".into())
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join("config.json")
}

impl Config {
    pub fn name(&self) -> String {
        match self.pc_name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => machine_name(),
        }
    }

    /// Reads config.json without ever writing to disk (the Control Panel runs
    /// as a standard user). A missing file means defaults.
    pub fn load(dir: &Path) -> Result<Self> {
        let path = path(dir);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e).with_context(|| format!("Couldn't read {}", path.display())),
        };
        // Notepad may have saved it with a byte-order mark.
        let mut cfg: Self = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .with_context(|| format!("{} isn't valid", path.display()))?;
        cfg.normalize();
        Ok(cfg)
    }

    /// Service-side load: also creates or repairs the file.
    pub fn load_or_create(dir: &Path) -> Result<Self> {
        let cfg = Self::load(dir)?;
        let on_disk = std::fs::read_to_string(path(dir)).unwrap_or_default();
        if on_disk != cfg.to_json() {
            cfg.save(dir)?;
        }
        Ok(cfg)
    }

    fn normalize(&mut self) {
        // Older versions could save LocalSystem's own hidden Downloads folder
        // here when nobody was signed in yet. Nobody can see files in there.
        let hidden = self
            .upload_dir
            .to_lowercase()
            .contains(r"config\systemprofile");
        if self.upload_dir.trim().is_empty() || hidden {
            self.upload_dir = DEFAULT_UPLOAD_DIR.into();
        }
        self.pc_name = Some(self.name());
        if self.http_port == 0 {
            self.http_port = DEFAULT_HTTP_PORT;
        }
        if self.udp_port == 0 {
            self.udp_port = DEFAULT_UDP_PORT;
        }
        if self.discover_message.trim().is_empty() {
            self.discover_message = DEFAULT_DISCOVER_MESSAGE.into();
        }
    }

    fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("config always serializes")
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let path = path(dir);
        let tmp = dir.join("config.json.tmp");
        std::fs::write(&tmp, self.to_json())
            .and_then(|_| std::fs::rename(&tmp, &path))
            .with_context(|| format!("Couldn't save {}", path.display()))
    }

    /// Rejects settings the service could never run with. The message is shown as is.
    pub fn validate(&self) -> Result<()> {
        let dir = Path::new(self.upload_dir.trim());
        if self.upload_dir.trim().is_empty() {
            anyhow::bail!("Choose a folder to save received files to.");
        }
        if !dir.is_absolute() {
            anyhow::bail!(r"The save folder needs a full path, such as C:\RSC\New.");
        }
        if self.http_port == 0 || self.udp_port == 0 {
            anyhow::bail!("Ports must be between 1 and 65535.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tagpoint-cfg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn fresh_install_defaults_to_rsc_new() {
        let dir = tmp("fresh");
        let cfg = Config::load_or_create(&dir).unwrap();
        assert_eq!(cfg.upload_dir, r"C:\RSC\New");
        assert_eq!((cfg.http_port, cfg.udp_port), (5050, 41235));
        assert_eq!(cfg.name(), machine_name());
        assert_eq!(Config::load(&dir).unwrap(), cfg);
    }

    #[test]
    fn reads_csharp_config_with_bom_and_null_name() {
        let dir = tmp("bom");
        let json = "\u{feff}{\"pc_name\": null, \"upload_dir\": \"D:\\\\In\", \"http_port\": 6000}";
        std::fs::write(path(&dir), json).unwrap();
        let cfg = Config::load(&dir).unwrap();
        assert_eq!(cfg.upload_dir, r"D:\In");
        assert_eq!(cfg.http_port, 6000);
        assert_eq!(cfg.udp_port, 41235);
        assert_eq!(cfg.name(), machine_name());
    }

    #[test]
    fn hidden_system_profile_folder_is_replaced() {
        let dir = tmp("heal");
        let json = r#"{"upload_dir":"C:\\Windows\\System32\\config\\systemprofile\\Downloads"}"#;
        std::fs::write(path(&dir), json).unwrap();
        assert_eq!(Config::load(&dir).unwrap().upload_dir, DEFAULT_UPLOAD_DIR);
    }

    #[test]
    fn broken_file_is_an_error_and_left_alone() {
        let dir = tmp("broken");
        std::fs::write(path(&dir), "{oops").unwrap();
        assert!(Config::load_or_create(&dir).is_err());
        assert_eq!(std::fs::read_to_string(path(&dir)).unwrap(), "{oops");
    }
}
