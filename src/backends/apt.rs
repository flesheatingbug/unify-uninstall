//! Debian / Ubuntu. Not used on CachyOS, but here for when the app is published.

use super::{Backend, Cmd, UpdateGroup, UsedBy};
use crate::desktop::{self, DesktopEntry, DesktopIndex};
use crate::model::{Package, Source, Update};
use crate::util::{run, run_any, which};
use std::collections::{HashMap, HashSet};

pub struct Apt;

impl Backend for Apt {
    fn sources(&self) -> &'static [Source] {
        &[Source::Apt]
    }

    fn available(&self) -> bool {
        which("dpkg-query") && which("apt-get")
    }

    fn list(&self, desktop: &DesktopIndex) -> Vec<Package> {
        let Some(text) = run(
            "dpkg-query",
            &["-W", "-f=${db:Status-Abbrev}\t${Package}\t${Version}\t${Installed-Size}\t${binary:Summary}\n"],
        ) else {
            return vec![];
        };
        let manual: HashSet<String> = run("apt-mark", &["showmanual"])
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect();

        let entries: Vec<&DesktopEntry> = desktop.under("/usr").collect();
        let mut owners: HashMap<String, Vec<&DesktopEntry>> = HashMap::new();
        if !entries.is_empty() {
            let mut args = vec!["-S".to_string()];
            args.extend(entries.iter().map(|e| e.path.to_string_lossy().into_owned()));
            // "pkg1, pkg2:amd64: /usr/share/applications/x.desktop"
            for line in run_any("dpkg", &args).unwrap_or_default().lines() {
                let Some((pkgs, path)) = line.rsplit_once(": ") else { continue };
                let Some(e) = entries.iter().find(|e| e.path.as_os_str() == path.trim()) else { continue };
                for p in pkgs.split(", ") {
                    let name = p.split(':').next().unwrap_or(p).to_string();
                    owners.entry(name).or_default().push(e);
                }
            }
        }

        text.lines()
            .filter_map(|l| {
                let c: Vec<&str> = l.split('\t').collect();
                if c.len() < 5 || !c[0].starts_with("ii") {
                    return None;
                }
                let mut p = Package::new(Source::Apt, c[1]);
                p.version = c[2].to_string();
                p.size = c[3].trim().parse::<u64>().ok().map(|k| k * 1024);
                p.description = c[4].to_string();
                p.explicit = manual.contains(c[1]);
                let info = std::path::Path::new("/var/lib/dpkg/info");
                p.installed = crate::util::modified(&info.join(format!("{}.list", c[1])))
                    .or_else(|| crate::util::modified(&info.join(format!("{}:{}.list", c[1], std::env::consts::ARCH.replace("x86_64", "amd64").replace("aarch64", "arm64")))));
                if let Some(e) = owners.get(c[1]) {
                    desktop::apply(&mut p, e);
                }
                Some(p)
            })
            .collect()
    }

    fn remove(&self, pkg: &Package) -> Cmd {
        Cmd::root(&["apt-get", "remove", "-y", &pkg.id])
    }

    fn system_warning(&self, pkg: &Package) -> Vec<String> {
        let mut reasons = Vec::new();
        if crate::system::is_critical(&pkg.id) {
            reasons.push(crate::system::CRITICAL_REASON.to_string());
        }
        let prio = run("dpkg-query", &["-W", "-f=${Priority}", &pkg.id]).unwrap_or_default();
        if matches!(prio.trim(), "required" | "important") {
            reasons.push(format!("Debian marks it as \"{}\" for a working system.", prio.trim()));
        }
        let rdeps = rdepends(&pkg.id);
        if !rdeps.is_empty() {
            reasons.push(crate::system::needed_by(&rdeps));
        }
        reasons
    }

    fn used_by(&self, pkg: &Package) -> Option<UsedBy> {
        let direct = rdepends(&pkg.id);
        let note = direct.is_empty().then(|| "Nothing else installed depends on it.".to_string());
        Some(UsedBy { direct, note, ..Default::default() })
    }

    fn update_one(&self, pkg: &Package) -> Option<Cmd> {
        Some(Cmd::root(&["apt-get", "install", "--only-upgrade", "-y", &pkg.id]))
    }

    fn updates(&self) -> Vec<UpdateGroup> {
        // "name/suite 1.2.3 amd64 [upgradable from: 1.2.2]"
        let items = run_any("apt", &["list", "--upgradable"]).map(|t| {
            t.lines()
                .filter_map(|l| {
                    let c: Vec<&str> = l.split_whitespace().collect();
                    let (name, _) = c.first()?.split_once('/')?;
                    Some(Update {
                        id: name.to_string(),
                        name: name.to_string(),
                        current: c.last()?.trim_end_matches(']').to_string(),
                        new: c.get(1)?.to_string(),
                    })
                })
                .collect()
        });
        vec![UpdateGroup {
            source: Source::Apt,
            items,
            update_all: Some(Cmd::terminal(&["sudo", "sh", "-c", "apt update && apt upgrade"])),
            note: Some("Shows what apt knew at its last refresh.".into()),
        }]
    }
}

/// Installed packages that depend on `id`.
fn rdepends(id: &str) -> Vec<String> {
    run("apt-cache", &["rdepends", "--installed", "--no-recommends", "--no-suggests", id])
        .unwrap_or_default()
        .lines()
        .skip(2)
        .map(|l| l.trim().trim_start_matches('|').to_string())
        .filter(|l| !l.is_empty() && l != id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}
