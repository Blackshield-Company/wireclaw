//! Configuration loading from TOML files.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub listen_addr: String,
    pub data_dir: PathBuf,
    pub session: SessionConfig,
    pub proxy: ProxyConfig,
    pub replay: ReplayConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionConfig {
    pub auto_create: bool,
    pub default_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub listen_addr: String,
    pub timeout_secs: u64,
    pub max_body_size: usize,
    pub capture_headers: bool,
    pub capture_bodies: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayConfig {
    pub delay_ms: u64,
    pub follow_redirects: bool,
    pub max_redirects: u32,
}

impl Default for Config {
    fn default() -> Self {
        let data_dir = std::env::var_os("WIRECLAW_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::data_dir()
                    .unwrap_or_else(|| PathBuf::from("~/.local/share"))
                    .join("wireclaw")
            });

        Self {
            listen_addr: "127.0.0.1:8080".to_string(),
            data_dir,
            session: SessionConfig {
                auto_create: true,
                default_name: "default".to_string(),
            },
            proxy: ProxyConfig {
                listen_addr: "127.0.0.1:8080".to_string(),
                timeout_secs: 30,
                max_body_size: 10 * 1024 * 1024,
                capture_headers: true,
                capture_bodies: true,
            },
            replay: ReplayConfig {
                delay_ms: 0,
                follow_redirects: true,
                max_redirects: 10,
            },
        }
    }
}

pub fn load_config(path: &str) -> Result<Config> {
    let expanded = shellexpand(path);
    let config_path = PathBuf::from(expanded);

    if !config_path.exists() {
        return Ok(Config::default());
    }

    let contents = std::fs::read_to_string(&config_path)?;
    let config: Config = toml::from_str(&contents)?;
    Ok(config)
}

fn shellexpand(path: &str) -> String {
    if path.starts_with("~/")
        && let Some(home) = dirs::home_dir()
    {
        return format!("{}{}", home.display(), &path[1..]);
    }
    path.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_uses_default_configuration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing.toml");

        let config = load_config(path.to_str().unwrap()).unwrap();

        assert_eq!(config.listen_addr, "127.0.0.1:8080");
        assert_eq!(config.session.default_name, "default");
        assert!(config.session.auto_create);
        assert_eq!(config.proxy.timeout_secs, 30);
        assert_eq!(config.proxy.max_body_size, 10 * 1024 * 1024);
        assert!(config.proxy.capture_headers);
        assert!(config.proxy.capture_bodies);
        assert_eq!(config.replay.delay_ms, 0);
        assert!(config.replay.follow_redirects);
        assert_eq!(config.replay.max_redirects, 10);
    }

    #[test]
    fn loads_all_values_from_complete_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            r#"
listen_addr = "0.0.0.0:9000"
data_dir = "test-data"

[session]
auto_create = false
default_name = "integration"

[proxy]
listen_addr = "127.0.0.1:9001"
timeout_secs = 7
max_body_size = 4096
capture_headers = false
capture_bodies = false

[replay]
delay_ms = 125
follow_redirects = false
max_redirects = 3
"#,
        )
        .unwrap();

        let config = load_config(path.to_str().unwrap()).unwrap();

        assert_eq!(config.listen_addr, "0.0.0.0:9000");
        assert_eq!(config.data_dir, PathBuf::from("test-data"));
        assert!(!config.session.auto_create);
        assert_eq!(config.session.default_name, "integration");
        assert_eq!(config.proxy.listen_addr, "127.0.0.1:9001");
        assert_eq!(config.proxy.timeout_secs, 7);
        assert_eq!(config.proxy.max_body_size, 4096);
        assert!(!config.proxy.capture_headers);
        assert!(!config.proxy.capture_bodies);
        assert_eq!(config.replay.delay_ms, 125);
        assert!(!config.replay.follow_redirects);
        assert_eq!(config.replay.max_redirects, 3);
    }

    #[test]
    fn incomplete_toml_reports_the_missing_section() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("incomplete.toml");
        std::fs::write(
            &path,
            "listen_addr = \"127.0.0.1:9000\"\ndata_dir = \"test-data\"\n",
        )
        .unwrap();

        let error = load_config(path.to_str().unwrap()).unwrap_err();

        assert!(error.to_string().contains("missing field `session`"));
    }
}
