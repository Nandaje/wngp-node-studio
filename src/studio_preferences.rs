use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Clone, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct WanGpConnection {
    pub script: Option<PathBuf>,
    pub python: Option<PathBuf>,
    pub mcp_port: Option<u16>,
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
        }
    }
}

impl StudioPreferences {
    fn path() -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA")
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
