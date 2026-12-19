//! Finds config, data and cache folders that no installed app seems to own.

use crate::desktop::DesktopIndex;
use crate::model::{Package, Source};
use crate::util::{dir_size, home, normalize, path_dirs};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Leftover {
    pub path: PathBuf,
    pub size: u64,
    /// High confidence (e.g. Flatpak data for an app that is gone).
    pub likely: bool,
    pub reason: String,
}

pub fn roots() -> Vec<PathBuf> {
    let h = home();
    vec![
        h.join(".config"),
        h.join(".local/share"),
        h.join(".local/state"),
        h.join(".cache"),
    ]
}

/// Folders that belong to the desktop or to the system rather than to one app.
const IGNORE: &[&str] = &[
    "applications", "autostart", "systemd", "environmentd", "fontconfig", "fonts", "dconf",
    "pulse", "pipewire", "wireplumber", "menus", "icons", "mime", "themes", "trash", "keyrings",
    "gnupg", "sounds", "color", "colord", "locale", "doc", "help", "man", "thumbnails", "session",
    "sessions", "xorg", "flatpak", "containers", "dbus", "vulkan", "ibus", "fcitx", "fcitx5",
    "gvfsmetadata", "tracker3", "baloo", "akonadi", "kwalletd", "kscreen", "kwin", "kded5",
    "kded6", "kactivitymanagerd", "kxmlgui5", "kxmlgui6", "knewstuff3", "kservices5",
    "kservicesmenu", "klipper", "kio", "kiod", "evolution", "nvidia", "fontconfig", "pki",
    "recentlyusedxbel", "userplaces", "desktopdirectories", "directories", "glib20", "gstreamer10",
    "mozilla", "chromium", "javafonts", "icedtea", "nautilus", "nemo", "gnome", "kde",
    "user-dirs", "userdirs", "selinux", "cachyos", "nvim", "vim", "go", "rustup",
];

const IGNORE_PREFIX: &[&str] = &["kde", "plasma", "kf5", "kf6", "qt", "gtk", "gnome", "xdg", "mesa", "nv", "org.kde", "pulse"];

fn ignored(name: &str) -> bool {
    let norm = normalize(name);
    let lower = name.to_lowercase();
    lower.starts_with('.') && lower.len() < 3
        || IGNORE.contains(&norm.as_str())
        || IGNORE_PREFIX.iter().any(|p| lower.starts_with(p) || norm.starts_with(&normalize(p)))
}

/// Everything installed that a folder could be named after.
fn known_tokens(packages: &[Package], desktop: &DesktopIndex) -> HashSet<String> {
    let mut t = HashSet::new();
    let mut add = |s: &str| {
        let n = normalize(s);
        if n.len() >= 2 {
            t.insert(n);
        }
        // Reverse-DNS ids: also index the last part (org.mozilla.firefox -> firefox).
        if s.matches('.').count() >= 2 {
            if let Some(last) = s.rsplit('.').next() {
                let n = normalize(last);
                if n.len() >= 3 {
                    t.insert(n);
                }
            }
        }
    };
    for p in packages.iter().filter(|p| !p.removed) {
        add(&p.id);
        add(&p.name);
        // "python-foo" -> "foo", "foo-git" -> "foo", "foo-bin" -> "foo"
        let stripped = p
            .id
            .trim_end_matches("-git")
            .trim_end_matches("-bin")
            .trim_end_matches("-appimage");
        add(stripped);
        if let Some(rest) = stripped.split_once('-').map(|(_, r)| r) {
            if p.id.starts_with("python-") || p.id.starts_with("lib") {
                add(rest);
            }
        }
    }
    for e in &desktop.entries {
        add(&e.id);
        add(&e.name);
    }
    for dir in path_dirs() {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                add(&e.file_name().to_string_lossy());
            }
        }
    }
    t
}

fn matches_known(name: &str, known: &HashSet<String>) -> bool {
    let norm = normalize(name);
    if norm.is_empty() || known.contains(&norm) {
        return true;
    }
    if name.matches('.').count() >= 2 {
        if let Some(last) = name.rsplit('.').next() {
            if known.contains(&normalize(last)) {
                return true;
            }
        }
    }
    // Prefix matches catch "JetBrains" vs "jetbrains-toolbox", "Code" vs "code-oss" etc.
    norm.len() >= 4
        && known
            .iter()
            .any(|k| k.len() >= 4 && (k.starts_with(&norm) || norm.starts_with(k.as_str())))
}

fn child_dirs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}

fn flatpak_ids(packages: &[Package]) -> HashSet<String> {
    packages
        .iter()
        .filter(|p| p.source == Source::Flatpak && !p.removed)
        .map(|p| p.id.split("//").next().unwrap_or(&p.id).to_string())
        .collect()
}

/// Scan the whole home directory for orphaned app folders.
pub fn scan(packages: &[Package]) -> Vec<Leftover> {
    let desktop = DesktopIndex::scan();
    let known = known_tokens(packages, &desktop);
    let flatpaks = flatpak_ids(packages);
    let mut out = Vec::new();

    // Flatpak keeps each app's data in ~/.var/app/<id>; if the id is gone, so is the app.
    let flatpak_available = crate::util::which("flatpak");
    if flatpak_available {
        for d in child_dirs(&home().join(".var/app")) {
            let id = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if !flatpaks.contains(&id) {
                out.push(Leftover {
                    size: dir_size(&d),
                    path: d,
                    likely: true,
                    reason: "Flatpak app is no longer installed".into(),
                });
            }
        }
    }

    for root in roots() {
        for d in child_dirs(&root) {
            let name = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if ignored(&name) || matches_known(&name, &known) {
                continue;
            }
            out.push(Leftover {
                size: dir_size(&d),
                path: d,
                likely: false,
                reason: "No installed app matches this name".into(),
            });
        }
    }
    out.retain(|l| l.size > 0 || l.likely);
    out.sort_by(|a, b| b.likely.cmp(&a.likely).then(b.size.cmp(&a.size)));
    out
}

/// Folders that clearly belong to a package that was just removed.
pub fn for_package(pkg: &Package, remaining: &[Package]) -> Vec<Leftover> {
    let mut out = Vec::new();
    let flatpak_id = pkg.id.split("//").next().unwrap_or(&pkg.id).to_string();
    if pkg.source == Source::Flatpak {
        let d = home().join(".var/app").join(&flatpak_id);
        if d.is_dir() && !flatpak_ids(remaining).contains(&flatpak_id) {
            out.push(Leftover {
                size: dir_size(&d),
                path: d,
                likely: true,
                reason: "App data".into(),
            });
        }
    }

    let mut names: HashSet<String> = [normalize(&pkg.id), normalize(&pkg.name)].into();
    if pkg.source == Source::Flatpak {
        if let Some(last) = flatpak_id.rsplit('.').next() {
            names.insert(normalize(last));
        }
    }
    let base = pkg.id.trim_end_matches("-git").trim_end_matches("-bin");
    names.insert(normalize(base));
    names.retain(|n| n.len() >= 3);

    // Don't offer folders that another installed package also explains.
    let others: HashSet<String> = remaining
        .iter()
        .filter(|p| !p.removed && p.id != pkg.id)
        .flat_map(|p| [normalize(&p.id), normalize(&p.name)])
        .collect();

    for root in roots() {
        for d in child_dirs(&root) {
            let name = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let norm = normalize(&name);
            let last = normalize(name.rsplit('.').next().unwrap_or(&name));
            if (names.contains(&norm) || names.contains(&last)) && !others.contains(&norm) && !ignored(&name) {
                out.push(Leftover {
                    size: dir_size(&d),
                    path: d,
                    likely: true,
                    reason: "Settings or cache".into(),
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching() {
        let known: HashSet<String> = ["firefox", "jetbrainstoolbox", "code"].iter().map(|s| s.to_string()).collect();
        assert!(matches_known("org.mozilla.firefox", &known));
        assert!(matches_known("JetBrains", &known));
        assert!(matches_known("Code", &known));
        assert!(!matches_known("spotify", &known));
        assert!(ignored("plasma-workspace"));
        assert!(ignored("kdeglobals"));
        assert!(!ignored("discord"));
    }
}
