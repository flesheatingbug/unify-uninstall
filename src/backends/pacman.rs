//! pacman and the AUR (foreign packages, updated through paru or yay).

use super::{parse_arrow_updates, Backend, Cmd, UpdateGroup, UsedBy};
use crate::desktop::{self, DesktopEntry, DesktopIndex};
use crate::model::{Package, Source};
use crate::system;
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
            let mut fields: HashMap<String, String> = HashMap::new();
            let mut last = String::new();
            for line in block.lines() {
                if line.starts_with(' ') {
                    // Long lists (Depends On, Required By) wrap onto indented lines.
                    if let Some(v) = fields.get_mut(&last) {
                        v.push_str("  ");
                        v.push_str(line.trim());
                    }
                    continue;
                }
                if let Some((k, v)) = line.split_once(':') {
                    last = k.trim().to_string();
                    fields.insert(last.clone(), v.trim().to_string());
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
                p.installed = crate::util::file_time(std::path::Path::new(&format!(
                    "/var/lib/pacman/local/{}-{}",
                    name, p.version
                )));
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

    fn system_warning(&self, pkg: &Package) -> Vec<String> {
        let mut reasons = Vec::new();
        if system::is_critical(&pkg.id) {
            reasons.push(system::CRITICAL_REASON.to_string());
        }
        let Some(f) = run("pacman", &["-Qi", &pkg.id]).and_then(|t| parse_qi(&t).into_iter().next()) else {
            return reasons;
        };
        let list = |k: &str| -> Vec<String> {
            f.get(k)
                .filter(|v| v.as_str() != "None")
                .map(|v| v.split_whitespace().map(String::from).collect())
                .unwrap_or_default()
        };
        let groups = list("Groups");
        if let Some(g) = groups.iter().find(|g| g.starts_with("base") || g.starts_with("cachyos")) {
            reasons.push(format!("It's part of the \"{g}\" group that makes up the base system."));
        }
        let needed_by = list("Required By");
        if !needed_by.is_empty() {
            reasons.push(system::needed_by(&needed_by));
        }
        reasons
    }

    fn used_by(&self, pkg: &Package) -> Option<UsedBy> {
        let f = run("pacman", &["-Qi", &pkg.id]).and_then(|t| parse_qi(&t).into_iter().next())?;
        let list = |k: &str| -> Vec<String> {
            f.get(k)
                .filter(|v| v.as_str() != "None")
                .map(|v| v.split_whitespace().map(String::from).collect())
                .unwrap_or_default()
        };
        let direct = list("Required By");
        let mut indirect = Vec::new();
        let mut note = None;
        if which("pactree") {
            // Whole reverse tree, one name per line, starting with the package itself.
            let all = run("pactree", &["-r", "-u", "-l", &pkg.id]).unwrap_or_default();
            indirect = all
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|n| !n.is_empty() && *n != pkg.id && !direct.contains(n))
                .collect();
        } else if !direct.is_empty() {
            note = Some("Install pacman-contrib to also see what needs it indirectly.".into());
        }
        let optional: Vec<String> = list("Optional For");
        if direct.is_empty() && indirect.is_empty() && note.is_none() {
            note = Some(if pkg.explicit {
                "You installed this yourself and nothing else needs it.".into()
            } else {
                "Nothing needs this anymore. It was installed as a dependency and can usually be removed.".into()
            });
        }
        Some(UsedBy { direct, indirect, optional, note })
    }

    fn update_one(&self, pkg: &Package) -> Option<Cmd> {
        Some(match pkg.source {
            // Arch doesn't support updating one repo package on its own (partial
            // upgrades break things), so this updates every repo package.
            Source::Pacman => Cmd::root(&["pacman", "-Syu", "--noconfirm"]),
            _ => Cmd::terminal(&[aur_helper()?, "-S", &pkg.id]),
        })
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
            update_all: Some(Cmd::root(&["pacman", "-Syu", "--noconfirm"])),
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
        assert_eq!(p[0]["Depends On"], "gtk3  libxt  nss");
        assert_eq!(parse_size(&p[0]["Installed Size"]), Some(257_603_665));
    }

    #[test]
    fn arrows() {
        let u = parse_arrow_updates("linux 6.12.1-1 -> 6.12.2-1\njunk\n");
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].new, "6.12.2-1");
    }
}
