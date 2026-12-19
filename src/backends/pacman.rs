//! pacman and the AUR (foreign packages, updated through paru or yay).

use super::{parse_arrow_updates, Backend, Cmd, UpdateGroup};
use crate::desktop::{self, DesktopEntry, DesktopIndex};
use crate::model::{Package, Source};
use crate::util::{parse_size, run, run_any, which};
use std::collections::{HashMap, HashSet};

pub struct Pacman;

fn aur_helper() -> Option<&'static str> {
    ["paru", "yay"].into_iter().find(|h| which(h))
}

/// Map pacman package names to the launchers they own.
pub(crate) fn owners<'a>(desktop: &'a DesktopIndex) -> HashMap<String, Vec<&'a DesktopEntry>> {
    let entries: Vec<&DesktopEntry> = desktop.under("/usr").collect();
    let mut map: HashMap<String, Vec<&DesktopEntry>> = HashMap::new();
    if entries.is_empty() {
        return map;
    }
    let mut args = vec!["-Qo".to_string()];
    args.extend(entries.iter().map(|e| e.path.to_string_lossy().into_owned()));
    let Some(out) = run_any("pacman", &args) else {
        return map;
    };
    // "/usr/share/applications/foo.desktop is owned by foo 1.0-1"
    for line in out.lines() {
        let Some((path, rest)) = line.split_once(" is owned by ") else {
            continue;
        };
        let Some(pkg) = rest.split_whitespace().next() else {
            continue;
        };
        if let Some(e) = entries.iter().find(|e| e.path.as_os_str() == path) {
            map.entry(pkg.to_string()).or_default().push(e);
        }
    }
    map
}

pub(crate) fn parse_qi(text: &str) -> Vec<HashMap<String, String>> {
    text.split("\n\n")
        .filter_map(|block| {
            let mut fields = HashMap::new();
            for line in block.lines() {
                if line.starts_with(' ') {
                    continue;
                }
                if let Some((k, v)) = line.split_once(':') {
                    fields.insert(k.trim().to_string(), v.trim().to_string());
                }
            }
            fields.contains_key("Name").then_some(fields)
        })
        .collect()
}

impl Backend for Pacman {
    fn sources(&self) -> &'static [Source] {
        &[Source::Pacman, Source::Aur]
    }

    fn available(&self) -> bool {
        which("pacman")
    }

    fn list(&self, desktop: &DesktopIndex) -> Vec<Package> {
        let Some(out) = run("pacman", &["-Qi"]) else {
            return vec![];
        };
        let foreign: HashSet<String> = run("pacman", &["-Qqm"])
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect();
        let owners = owners(desktop);
        parse_qi(&out)
            .into_iter()
            .map(|f| {
                let name = f["Name"].clone();
                let source = if foreign.contains(&name) {
                    Source::Aur
                } else {
                    Source::Pacman
                };
                let mut p = Package::new(source, &name);
                p.version = f.get("Version").cloned().unwrap_or_default();
                p.description = f.get("Description").cloned().unwrap_or_default();
                p.size = f.get("Installed Size").and_then(|s| parse_size(s));
                p.explicit = f
                    .get("Install Reason")
                    .is_some_and(|r| r.starts_with("Explicitly"));
                if let Some(entries) = owners.get(&name) {
                    desktop::apply(&mut p, entries);
                }
                p
            })
            .collect()
    }

    fn remove(&self, pkg: &Package) -> Cmd {
        // -n drops config backups, -s takes unneeded dependencies with it.
        Cmd::root(&["pacman", "-Rns", "--noconfirm", &pkg.id])
    }

    fn preview_remove(&self, pkg: &Package) -> Option<Vec<String>> {
        let out = run("pacman", &["-Rns", "--print", "--print-format", "%n", &pkg.id])?;
        Some(
            out.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && *l != pkg.id)
                .map(String::from)
                .collect(),
        )
    }

    fn updates(&self) -> Vec<UpdateGroup> {
        // checkupdates syncs a private copy of the database, so it never causes partial upgrades.
        let (repo_text, note) = if which("checkupdates") {
            (run_any("checkupdates", &["--nocolor"]), None)
        } else {
            (
                run_any("pacman", &["-Qu"]),
                Some("Install pacman-contrib for up-to-date results (uses checkupdates).".into()),
            )
        };
        let helper = aur_helper();
        let mut groups = vec![UpdateGroup {
            source: Source::Pacman,
            items: repo_text.map(|t| parse_arrow_updates(&t)),
            update_all: Some(match helper {
                // The helper upgrades repo packages too and asks for sudo itself.
                Some(h) => Cmd::terminal(&[h, "-Syu"]),
                None => Cmd::terminal(&["sudo", "pacman", "-Syu"]),
            }),
            note,
        }];
        match helper {
            Some(h) => groups.push(UpdateGroup {
                source: Source::Aur,
                items: run_any(h, &["-Qua"]).map(|t| parse_arrow_updates(&t)),
                update_all: Some(Cmd::terminal(&[h, "-Sua"])),
                note: None,
            }),
            None => {
                if run("pacman", &["-Qqm"]).is_some_and(|t| !t.trim().is_empty()) {
                    groups.push(UpdateGroup {
                        source: Source::Aur,
                        items: None,
                        update_all: None,
                        note: Some("Install paru or yay to check AUR packages for updates.".into()),
                    });
                }
            }
        }
        groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qi() {
        let text = "Name            : firefox\nVersion         : 133.0-1\nDescription     : Browser\nDepends On      : gtk3  libxt\n                  nss\nInstalled Size  : 245.67 MiB\nInstall Reason  : Explicitly installed\n\nName            : zlib\nInstall Reason  : Installed as a dependency for another package\n";
        let p = parse_qi(text);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0]["Version"], "133.0-1");
        assert_eq!(parse_size(&p[0]["Installed Size"]), Some(257_603_665));
    }

    #[test]
    fn arrows() {
        let u = parse_arrow_updates("linux 6.12.1-1 -> 6.12.2-1\njunk\n");
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].new, "6.12.2-1");
    }
}
