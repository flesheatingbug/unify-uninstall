//! When running as an AppImage, register a launcher and icon in the user's home
//! so the app shows its own icon in the taskbar and appears in the app menu.

use crate::util::home;
use std::path::Path;

pub const APP_ID: &str = "io.github.UnifyUninstall";
pub const ICON_SVG: &str = include_str!("../data/io.github.UnifyUninstall.svg");

/// Write `content` to `path` unless it's already there.
fn write_if_changed(path: &Path, content: &str) -> std::io::Result<bool> {
    if std::fs::read_to_string(path).is_ok_and(|c| c == content) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, content)?;
    Ok(true)
}

fn desktop_entry(appimage: &Path) -> String {
    // Quote the path for the Exec key (spaces, quotes and backslashes).
    let p = appimage.to_string_lossy();
    let exec = format!("\"{}\"", p.replace('\\', "\\\\\\\\").replace('"', "\\\\\"").replace('`', "\\\\`").replace('$', "\\\\$"));
    format!(
        "[Desktop Entry]
Type=Application
Name=Unify Uninstall
GenericName=App Uninstaller
Comment=See, uninstall and update apps from every package manager in one place
Exec={exec}
TryExec={p}
Icon={APP_ID}
Terminal=false
Categories=System;Settings;PackageManager;GTK;
Keywords=uninstall;remove;package;flatpak;snap;appimage;aur;pacman;
StartupNotify=true
StartupWMClass={APP_ID}
X-AppImage-Integrated=true
"
    )
}

/// Install the icon and a launcher pointing at the running AppImage.
pub fn appimage() {
    let Some(appimage) = crate::self_update::appimage_path() else {
        return;
    };
    let data = home().join(".local/share");
    let icon = data.join(format!("icons/hicolor/scalable/apps/{APP_ID}.svg"));
    let launcher = data.join(format!("applications/{APP_ID}.desktop"));
    let _ = write_if_changed(&icon, ICON_SVG);
    if let Ok(true) = write_if_changed(&launcher, &desktop_entry(&appimage)) {
        // Let menus and taskbars notice the new launcher (best effort).
        let _ = crate::util::exec("update-desktop-database", &[data.join("applications")]);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn exec_quoting() {
        let e = super::desktop_entry(std::path::Path::new("/home/me/My Apps/uu.AppImage"));
        assert!(e.contains("Exec=\"/home/me/My Apps/uu.AppImage\"\n"));
        assert!(e.contains("TryExec=/home/me/My Apps/uu.AppImage\n"));
    }
}
