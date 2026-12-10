use semver::Version;
use serde::Deserialize;
#[cfg(windows)]
use std::path::PathBuf;
use std::process::Command;

pub const RELEASES_URL: &str = "https://github.com/Nandaje/wngp-node-studio/releases";
const LATEST_URL: &str = "https://api.github.com/repos/Nandaje/wngp-node-studio/releases/latest";

#[derive(Clone)]
pub struct Update {
    pub version: Version,
    #[cfg(windows)]
    asset: Option<Asset>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[cfg(windows)]
    assets: Vec<Asset>,
}

#[cfg(windows)]
#[derive(Clone, Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
    size: u64,
}

fn curl() -> Command {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let mut command = Command::new(PathBuf::from(root).join("System32/curl.exe"));
        command.creation_flags(0x08000000);
        command
    };
    #[cfg(not(windows))]
    let mut command = Command::new("curl");
    command.args([
        "--disable",
        "--fail",
        "--silent",
        "--show-error",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "10",
        "--user-agent",
        concat!("WNGP-Node-Studio/", env!("CARGO_PKG_VERSION")),
    ]);
    command
}

fn select_update(release: Release, installed: &Version) -> Result<Option<Update>, String> {
    let version = Version::parse(release.tag_name.trim_start_matches('v'))
        .map_err(|_| "GitHub returned an invalid release version.")?;
    if release.draft || release.prerelease || !version.pre.is_empty() || version <= *installed {
        return Ok(None);
    }
    Ok(Some(Update {
        #[cfg(windows)]
        asset: release.assets.into_iter().find(|asset| {
            asset.name == format!("WNGP-Node-Studio-{version}-windows-x64-setup.exe")
                && asset.size > 0
                && asset.size <= 512 * 1024 * 1024
                && asset.digest.as_deref().is_some_and(|digest| {
                    digest.strip_prefix("sha256:").is_some_and(|hash| {
                        hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
                    })
                })
        }),
        version,
    }))
}

pub fn check() -> Result<Option<Update>, String> {
    let response = curl()
        .args([
            "--max-time",
            "30",
            "--max-filesize",
            "2097152",
            "--header",
            "Accept: application/vnd.github+json",
            LATEST_URL,
        ])
        .output()
        .map_err(|error| format!("Could not start the GitHub update check. {error}"))?;
    if !response.status.success() {
        return Err(format!(
            "GitHub update check failed. {}",
            String::from_utf8_lossy(&response.stderr).trim()
        ));
    }
    let release = serde_json::from_slice(&response.stdout)
        .map_err(|error| format!("Could not read the latest GitHub release. {error}"))?;
    select_update(release, &Version::parse(env!("CARGO_PKG_VERSION")).unwrap())
}

pub struct PendingUpdate {
    #[cfg(windows)]
    installer: tempfile::TempPath,
    #[cfg(windows)]
    install_dir: PathBuf,
}

#[cfg(windows)]
fn install_dir() -> Option<PathBuf> {
    use winreg::{
        enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WOW64_64KEY},
        RegKey,
    };
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\WNGPNodeStudio",
            KEY_READ | KEY_WOW64_64KEY,
        )
        .ok()?;
    let folder = PathBuf::from(key.get_value::<String, _>("InstallLocation").ok()?);
    let executable = std::env::current_exe().ok()?.canonicalize().ok()?;
    (folder.join("wngp-node-studio.exe").canonicalize().ok()? == executable).then_some(folder)
}

pub fn can_install(update: &Update) -> bool {
    #[cfg(windows)]
    return matches!(std::env::consts::ARCH, "x86_64")
        && update.asset.is_some()
        && install_dir().is_some();
    #[cfg(not(windows))]
    {
        let _ = update;
        false
    }
}

pub fn download(update: &Update) -> Result<PendingUpdate, String> {
    #[cfg(windows)]
    {
        use sha2::{Digest, Sha256};
        let install_dir =
            install_dir().ok_or("Use the installer from GitHub to update this copy.")?;
        let asset = update
            .asset
            .as_ref()
            .ok_or("This release has no verified Windows installer.")?;
        let installer = tempfile::Builder::new()
            .prefix("wngp-update-")
            .suffix(".exe")
            .tempfile()
            .map_err(|error| error.to_string())?
            .into_temp_path();
        let url = format!("{RELEASES_URL}/download/v{}/{}", update.version, asset.name);
        let response = curl()
            .args([
                "--location",
                "--max-redirs",
                "4",
                "--max-time",
                "180",
                "--max-filesize",
            ])
            .arg(asset.size.to_string())
            .arg("--output")
            .arg(&installer)
            .arg(url)
            .output()
            .map_err(|error| error.to_string())?;
        if !response.status.success() {
            return Err(format!(
                "Installer download failed. {}",
                String::from_utf8_lossy(&response.stderr).trim()
            ));
        }
        let mut file = std::fs::File::open(&installer).map_err(|error| error.to_string())?;
        let mut hasher = Sha256::new();
        let size = std::io::copy(&mut file, &mut hasher).map_err(|error| error.to_string())?;
        let digest = format!("sha256:{:x}", hasher.finalize());
        if size != asset.size
            || !asset
                .digest
                .as_deref()
                .is_some_and(|expected| expected.eq_ignore_ascii_case(&digest))
        {
            return Err(
                "The downloaded installer did not match the GitHub release checksum.".into(),
            );
        }
        Ok(PendingUpdate {
            installer,
            install_dir,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = update;
        Err("Install the package for your platform from GitHub.".into())
    }
}

impl PendingUpdate {
    pub fn launch(self) -> Result<(), String> {
        #[cfg(windows)]
        {
            use std::{ffi::OsString, os::windows::process::CommandExt};
            let mut destination = OsString::from("/D=");
            destination.push(&self.install_dir);
            let installer = self.installer.keep().map_err(|error| error.to_string())?;
            let result = Command::new(&installer)
                .arg("/S")
                .arg(format!("/WAITPID={}", std::process::id()))
                .raw_arg(destination)
                .spawn();
            if let Err(error) = result {
                let _ = std::fs::remove_file(&installer);
                return Err(error.to_string());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selects_only_newer_stable_github_releases() {
        let installed = Version::new(1, 2, 9);
        let parse = |tag, prerelease| {
            let release = serde_json::from_value(json!({
                "tag_name": tag, "draft": false, "prerelease": prerelease, "assets": []
            }))
            .unwrap();
            select_update(release, &installed).unwrap()
        };
        assert!(parse("v1.2.8", false).is_none());
        assert!(parse("v1.2.9", false).is_none());
        assert!(parse("v1.3.0-beta.1", true).is_none());
        assert_eq!(
            parse("v1.2.10", false).unwrap().version,
            Version::new(1, 2, 10)
        );
    }
}
