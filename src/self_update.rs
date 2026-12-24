//! Checks GitHub Releases for a newer version and, when running as an AppImage,
//! replaces the AppImage file in place.

use crate::util::{self, run};
use std::path::PathBuf;

pub const REPO: &str = "flesheatingbug/unify-uninstall";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub page: String,
    /// Download link of the AppImage for this CPU, if the release has one.
    pub appimage: Option<String>,
}

/// The AppImage file we're running from, if any.
pub fn appimage_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file())
}

fn parse_version(v: &str) -> Vec<u64> {
    v.trim_start_matches(['v', 'V'])
        .split(['.', '-', '+'])
        .map_while(|p| p.parse().ok())
        .collect()
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    parse_version(candidate) > parse_version(current)
}

/// Latest published release, or `None` when offline or the repository isn't public.
pub fn latest() -> Option<Release> {
    if !util::which("curl") {
        return None;
    }
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let text = run(
        "curl",
        &["-fsSL", "--max-time", "15", "-H", "Accept: application/vnd.github+json", &url],
    )?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let tag = json["tag_name"].as_str()?;
    let arch = std::env::consts::ARCH;
    let appimage = json["assets"].as_array().and_then(|assets| {
        assets.iter().find_map(|a| {
            let name = a["name"].as_str()?;
            (name.ends_with(&format!("{arch}.AppImage")))
                .then(|| a["browser_download_url"].as_str().map(String::from))
                .flatten()
        })
    });
    Some(Release {
        version: tag.trim_start_matches('v').to_string(),
        page: json["html_url"].as_str().unwrap_or_default().to_string(),
        appimage,
    })
}

/// A newer release than this build, if there is one.
pub fn check() -> Option<Release> {
    latest().filter(|r| is_newer(&r.version, VERSION))
}

/// Download the new AppImage next to the current one and swap it in.
pub fn install(release: &Release) -> Result<PathBuf, String> {
    let target = appimage_path().ok_or("Not running as an AppImage.")?;
    let url = release.appimage.as_deref().ok_or("This release has no AppImage for your computer.")?;
    let dir = target.parent().ok_or("Can't tell where the AppImage lives.")?;
    if !util::writable(dir) {
        return Err(format!("Can't write to {}. Move the AppImage somewhere in your home folder.", util::tilde(dir)));
    }
    let tmp = target.with_extension("download");
    crate::log::line(format!("Downloading Unify Uninstall {} from {url}", release.version));
    let out = util::exec(
        "curl",
        &["-fL", "--max-time", "600", "-o", &tmp.to_string_lossy(), url],
    )
    .ok_or("curl is not installed.")?;
    if !out.ok {
        let _ = std::fs::remove_file(&tmp);
        return Err("Download failed. Check your connection and try again.".into());
    }
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    // rename() replaces the file atomically, even while the old one is running.
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    crate::log::line(format!("✓ Updated {} to {}. Restart to use it.", util::tilde(&target), release.version));
    crate::log::line("");
    Ok(target)
}

/// Start the (new) AppImage. The caller should quit afterwards.
pub fn relaunch(path: &PathBuf) -> std::io::Result<()> {
    // Wait a moment so this instance has quit and released its D-Bus name;
    // otherwise the new process would just hand over to us and exit.
    let mut cmd = std::process::Command::new("sh");
    cmd.args(["-c", "sleep 1; exec \"$0\""]).arg(path);
    util::clean_env(&mut cmd);
    cmd.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn versions() {
        assert!(is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("0.10.0", "0.9.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
    }
}
