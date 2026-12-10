use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Clone, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct WanGpConnection {
    pub script: Option<PathBuf>,
    pub python: Option<PathBuf>,
    pub mcp_port: Option<u16>,
}

pub fn parse_mcp_port(input: &str) -> Result<Option<u16>, &'static str> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    let port = input
        .strip_prefix("http://127.0.0.1:")
        .or_else(|| input.strip_prefix("http://localhost:"))
        .and_then(|endpoint| endpoint.trim_end_matches('/').strip_suffix("/mcp"))
        .unwrap_or(input);
    port.parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
        .map(Some)
        .ok_or("Enter a port from 1 to 65535 or a local HTTP endpoint such as http://127.0.0.1:8000/mcp.")
}

#[cfg(test)]
mod tests {
    use super::parse_mcp_port;

    #[test]
    fn accepts_local_mcp_urls_and_saved_port_format() {
        assert_eq!(parse_mcp_port("  "), Ok(None));
        assert_eq!(parse_mcp_port("8000"), Ok(Some(8000)));
        assert_eq!(parse_mcp_port(" http://127.0.0.1:8000/mcp "), Ok(Some(8000)));
        assert_eq!(parse_mcp_port("http://localhost:6543/mcp/"), Ok(Some(6543)));
        for invalid in ["0", "65536", "https://localhost:8000/mcp", "http://127.0.0.1:8000/api", "http://example.com:8000/mcp"] {
            assert!(parse_mcp_port(invalid).is_err(), "accepted {invalid}");
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct StudioPreferences {
    pub assistant: bool,
    pub minimap: bool,
    pub grid: bool,
    pub terminal: bool,
    pub wangp: WanGpConnection,
    pub wangp_auto_connect: bool,
    pub automatic_updates: bool,
}

impl Default for StudioPreferences {
    fn default() -> Self {
        Self {
            assistant: true,
            minimap: true,
            grid: true,
            terminal: true,
            wangp: WanGpConnection::default(),
            wangp_auto_connect: true,
            automatic_updates: false,
        }
    }
}

impl StudioPreferences {
    fn path() -> Option<PathBuf> {
        #[cfg(windows)]
        let base = std::env::var_os("LOCALAPPDATA");
        #[cfg(not(windows))]
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|path| !path.is_empty())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config").into_os_string()));
        base
            .map(PathBuf::from)
            .map(|folder| folder.join("WNGP").join("studio-ui.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = Self::path() else {
            return Ok(());
        };
        let parent = path
            .parent()
            .ok_or("Could not locate the WNGP preferences folder.")?;
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let mut file =
            tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)
            .map_err(|error| error.to_string())?;
        file.persist(path)
            .map_err(|error| error.error.to_string())?;
        Ok(())
    }
}
