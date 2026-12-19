//! AppImages are single files, so "installed" means "found in the usual folders".

use super::{Backend, Cmd, UpdateGroup};
use crate::desktop::{self, DesktopIndex};
use crate::model::{Package, Source};
use crate::util::{home, writable};
use std::io::Read;
use std::path::{Path, PathBuf};

pub struct AppImage;

/// Folders where AppImages usually live, with how deep to look. Files here are
/// checked by content, so AppImages without the extension are found too.
fn search_dirs() -> Vec<(PathBuf, u32)> {
    let h = home();
    vec![
        (h.clone(), 0),
        (h.join("Applications"), 3),
        (h.join("AppImages"), 3),
        (h.join("AppImage"), 3),
        (h.join(".local/share/AppImage"), 2),
        (h.join(".local/bin"), 0),
        (h.join("bin"), 1),
        (h.join("Downloads"), 2),
        (h.join("Desktop"), 2),
        (PathBuf::from("/opt"), 2),
        (PathBuf::from("/usr/local/bin"), 0),
    ]
}

/// Folders not worth walking when searching the whole home folder by name.
const SKIP: &[&str] = &["node_modules", "target", "venv", "__pycache__", "snap", "go", "vendor", "site-packages"];

fn has_appimage_ext(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage"))
}

/// Walk the home folder (not hidden folders) looking for *.AppImage files.
fn walk_by_name(dir: &Path, depth: u32, budget: &mut u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        let p = e.path();
        if ft.is_dir() {
            if depth > 0 && !SKIP.contains(&name.as_ref()) {
                walk_by_name(&p, depth - 1, budget, out);
            }
        } else if ft.is_file() && has_appimage_ext(&p) {
            out.push(p);
        }
    }
}

/// Every AppImage we can find: usual folders, whatever launchers point at, the
/// rest of the home folder by name, and this app itself.
fn discover(desktop: &DesktopIndex) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for (d, depth) in search_dirs() {
        find(&d, depth, &mut files);
    }
    for e in &desktop.entries {
        if let Some(prog) = e.exec.as_deref().and_then(crate::desktop::exec_program) {
            let p = PathBuf::from(prog);
            if p.is_absolute() && is_appimage(&p) {
                files.push(p);
            }
        }
    }
    let mut budget = 300_000;
    walk_by_name(&home(), 6, &mut budget, &mut files);
    if let Some(me) = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()) {
        files.push(me);
    }
    let mut seen = std::collections::HashSet::new();
    files.retain(|p| seen.insert(std::fs::canonicalize(p).unwrap_or_else(|_| p.clone())));
    files.sort();
    files
}

/// AppImages carry "AI" + type byte at offset 8 of the ELF header.
fn is_appimage(path: &Path) -> bool {
    if has_appimage_ext(path) {
        return path.is_file();
    }
    let mut buf = [0u8; 11];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut buf))
        .map(|_| &buf[1..4] == b"ELF" && &buf[8..10] == b"AI" && (buf[10] == 1 || buf[10] == 2))
        .unwrap_or(false)
}

/// "Obsidian-1.7.7-x86_64" -> ("Obsidian", "1.7.7")
fn split_name(stem: &str) -> (String, String) {
    let parts: Vec<&str> = stem.split(['-', '_']).collect();
    let is_ver = |s: &str| {
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        s.chars().next().is_some_and(|c| c.is_ascii_digit()) && s.contains('.')
    };
    match parts.iter().position(|p| is_ver(p)) {
        Some(i) if i > 0 => (parts[..i].join(" "), parts[i].trim_start_matches(['v', 'V']).into()),
        _ => {
            let name = parts
                .iter()
                .filter(|p| !matches!(p.to_ascii_lowercase().as_str(), "x86" | "64" | "x86_64" | "amd64" | "aarch64" | "linux"))
                .copied()
                .collect::<Vec<_>>()
                .join(" ");
            (if name.is_empty() { stem.to_string() } else { name }, String::new())
        }
    }
}

fn find(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() && depth > 0 && !e.file_name().to_string_lossy().starts_with('.') {
            find(&p, depth - 1, out);
        } else if ft.is_file() && is_appimage(&p) {
            out.push(p);
        } else if ft.is_symlink() {
            // e.g. ~/.local/bin/app -> ~/Applications/App.AppImage
            if let Ok(target) = std::fs::canonicalize(&p) {
                if target.is_file() && is_appimage(&target) {
                    out.push(target);
                }
            }
        }
    }
}

impl Backend for AppImage {
    fn sources(&self) -> &'static [Source] {
        &[Source::AppImage]
    }

    fn available(&self) -> bool {
        true
    }

    fn list(&self, desktop: &DesktopIndex) -> Vec<Package> {
        discover(desktop)
            .into_iter()
            .map(|path| {
                let path_str = path.to_string_lossy().into_owned();
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                let (name, version) = split_name(&stem);
                let mut p = Package::new(Source::AppImage, &path_str);
                p.name = name;
                p.version = version;
                p.size = std::fs::metadata(&path).ok().map(|m| m.len());
                p.extra = path_str.clone();
                p.installed = crate::util::file_time(&path);
                p.exec = Some(path_str.clone());
                p.explicit = true;
                // Launchers made by AppImageLauncher, Gear Lever or by hand point at the file.
                let entries: Vec<_> = desktop
                    .entries
                    .iter()
                    .filter(|e| e.exec.as_deref().is_some_and(|x| x.contains(&path_str)))
                    .collect();
                p.launchers = entries
                    .iter()
                    .filter(|e| e.path.starts_with(home()))
                    .map(|e| e.path.clone())
                    .collect();
                desktop::apply(&mut p, &entries);
                p.is_app = true;
                p.description = format!("{}", crate::util::tilde(&path));
                p
            })
            .collect()
    }

    fn remove(&self, pkg: &Package) -> Cmd {
        let path = PathBuf::from(&pkg.extra);
        let mut argv = vec!["rm".to_string(), "-f".into(), "--".into(), pkg.extra.clone()];
        argv.extend(pkg.launchers.iter().map(|l| l.to_string_lossy().into_owned()));
        let needs_root = path.parent().is_some_and(|d| !writable(d));
        if needs_root {
            Cmd::root(&argv)
        } else {
            Cmd::user(&argv)
        }
    }

    fn updates(&self) -> Vec<UpdateGroup> {
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::split_name;

    #[test]
    fn names() {
        assert_eq!(split_name("Obsidian-1.7.7-x86_64"), ("Obsidian".into(), "1.7.7".into()));
        assert_eq!(split_name("LM_Studio-v0.3.5"), ("LM Studio".into(), "0.3.5".into()));
        assert_eq!(split_name("cool-app-x86_64"), ("cool app".into(), "".into()));
    }
}
