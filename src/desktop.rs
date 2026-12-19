//! Reads .desktop launchers so packages can show a friendly name and icon,
//! and so we can tell real apps apart from libraries.

use crate::model::Package;
use crate::util::home;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct DesktopEntry {
    pub path: PathBuf,
    /// File name without `.desktop`.
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub comment: Option<String>,
    pub exec: Option<String>,
    pub hidden: bool,
}

#[derive(Default)]
pub struct DesktopIndex {
    pub entries: Vec<DesktopEntry>,
}

pub fn dirs() -> Vec<PathBuf> {
    let home = home();
    let mut dirs = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        home.join(".local/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        home.join(".local/share/flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/snapd/desktop/applications"),
    ];
    dirs.dedup();
    dirs
}

impl DesktopIndex {
    pub fn scan() -> Self {
        let mut entries = Vec::new();
        for dir in dirs() {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in rd.flatten() {
                let path = e.path();
                if path.extension().is_some_and(|x| x == "desktop") {
                    if let Some(entry) = parse(&path) {
                        entries.push(entry);
                    }
                }
            }
        }
        DesktopIndex { entries }
    }

    pub fn under<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = &'a DesktopEntry> + 'a {
        self.entries.iter().filter(move |e| e.path.starts_with(prefix))
    }
}

pub fn parse(path: &Path) -> Option<DesktopEntry> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut in_main = false;
    let mut name = None;
    let mut icon = None;
    let mut comment = None;
    let mut exec = None;
    let mut hidden = false;
    let mut is_app = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim().to_string();
        match k.trim() {
            "Name" => name = Some(v),
            "Icon" => icon = Some(v),
            "Comment" => comment = Some(v),
            "Exec" => exec = Some(v),
            "Type" => is_app = v == "Application",
            "NoDisplay" | "Hidden" if v.eq_ignore_ascii_case("true") => hidden = true,
            _ => {}
        }
    }
    if !is_app {
        return None;
    }
    Some(DesktopEntry {
        id: path.file_stem()?.to_string_lossy().into_owned(),
        path: path.to_path_buf(),
        name: name?,
        icon: icon.filter(|s| !s.is_empty()),
        comment,
        exec,
        hidden,
    })
}

/// Use the first visible launcher to dress up a package as an app.
pub fn apply(pkg: &mut Package, entries: &[&DesktopEntry]) {
    let Some(e) = entries.iter().find(|e| !e.hidden) else {
        return;
    };
    pkg.is_app = true;
    pkg.name = e.name.clone();
    if pkg.exec.is_none() {
        pkg.exec = e.exec.as_deref().and_then(exec_program);
    }
    if pkg.icon.is_none() {
        pkg.icon = e.icon.clone();
    }
    if pkg.description.is_empty() {
        if let Some(c) = &e.comment {
            pkg.description = c.clone();
        }
    }
}

/// The program a launcher runs: `env FOO=1 /usr/bin/app --flag %U` -> `/usr/bin/app`.
pub fn exec_program(exec: &str) -> Option<String> {
    let exec = exec.trim();
    // A quoted program path may contain spaces: "/home/me/My Apps/x.AppImage" %U
    if let Some(rest) = exec.strip_prefix('"') {
        return rest.split_once('"').map(|(p, _)| p.to_string());
    }
    exec.split_whitespace()
        .map(|t| t.trim_matches('"'))
        .find(|t| *t != "env" && !t.contains('=') && !t.starts_with('-'))
        .map(String::from)
}
