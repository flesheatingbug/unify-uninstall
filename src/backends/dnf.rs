//! Fedora and friends. Not used on CachyOS, but here for when the app is published.

use super::{Backend, Cmd, UpdateGroup, UsedBy};
use crate::desktop::{self, DesktopEntry, DesktopIndex};
use crate::model::{Package, Source, Update};
use crate::util::{run, run_any, which};
use std::collections::{HashMap, HashSet};

pub struct Dnf;

impl Backend for Dnf {
    fn sources(&self) -> &'static [Source] {
        &[Source::Dnf]
    }

    fn available(&self) -> bool {
        which("rpm") && which("dnf")
    }

    fn list(&self, desktop: &DesktopIndex) -> Vec<Package> {
        let Some(text) = run(
            "rpm",
            &["-qa", "--qf", "%{NAME}\t%{VERSION}-%{RELEASE}\t%{SIZE}\t%{INSTALLTIME}\t%{SUMMARY}\n"],
        ) else {
            return vec![];
        };
        let user_installed: Option<HashSet<String>> =
            run("dnf", &["repoquery", "--userinstalled", "--qf", "%{name}\n"])
                .map(|t| t.lines().map(|l| l.trim().to_string()).collect());

        let entries: Vec<&DesktopEntry> = desktop.under("/usr").collect();
        let mut owners: HashMap<String, Vec<&DesktopEntry>> = HashMap::new();
        if !entries.is_empty() {
            let mut args = vec!["-qf".to_string(), "--qf".into(), "%{NAME}\n".into()];
            args.extend(entries.iter().map(|e| e.path.to_string_lossy().into_owned()));
            // One line per path, in order.
            let out = run_any("rpm", &args).unwrap_or_default();
            for (line, e) in out.lines().zip(entries.iter()) {
                if !line.contains(' ') {
                    owners.entry(line.to_string()).or_default().push(e);
                }
            }
        }

        text.lines()
            .filter_map(|l| {
                let c: Vec<&str> = l.split('\t').collect();
                if c.len() < 5 || c[0].starts_with("gpg-pubkey") {
                    return None;
                }
                let mut p = Package::new(Source::Dnf, c[0]);
                p.version = c[1].to_string();
                p.size = c[2].parse().ok();
                p.installed = c[3]
                    .parse::<u64>()
                    .ok()
                    .map(|s| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s));
                p.description = c[4].to_string();
                if let Some(e) = owners.get(c[0]) {
                    desktop::apply(&mut p, e);
                }
                p.explicit = match &user_installed {
                    Some(set) => set.contains(c[0]),
                    None => p.is_app,
                };
                Some(p)
            })
            .collect()
    }

    fn remove(&self, pkg: &Package) -> Cmd {
        Cmd::root(&["dnf", "remove", "-y", &pkg.id])
    }

    fn system_warning(&self, pkg: &Package) -> Vec<String> {
        let mut reasons = Vec::new();
        if crate::system::is_critical(&pkg.id) {
            reasons.push(crate::system::CRITICAL_REASON.to_string());
        }
        let rdeps: Vec<String> = run("rpm", &["-q", "--whatrequires", &pkg.id])
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.contains(' '))
            .map(String::from)
            .collect();
        if !rdeps.is_empty() {
            reasons.push(crate::system::needed_by(&rdeps));
        }
        reasons
    }

    fn used_by(&self, pkg: &Package) -> Option<UsedBy> {
        let direct: Vec<String> = run("rpm", &["-q", "--whatrequires", "--qf", "%{NAME}\n", &pkg.id])
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.contains(' ') && !l.is_empty() && *l != pkg.id)
            .map(String::from)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let note = direct.is_empty().then(|| "Nothing else installed depends on it.".to_string());
        Some(UsedBy { direct, note, ..Default::default() })
    }

    fn update_one(&self, pkg: &Package) -> Option<Cmd> {
        Some(Cmd::root(&["dnf", "upgrade", "-y", &pkg.id]))
    }

    fn updates(&self) -> Vec<UpdateGroup> {
        // "name.arch  version  repo"; exit code 100 means updates are available.
        let items = run_any("dnf", &["check-update", "-q"]).map(|t| {
            t.lines()
                .filter_map(|l| {
                    let c: Vec<&str> = l.split_whitespace().collect();
                    if c.len() != 3 {
                        return None;
                    }
                    let name = c[0].rsplit_once('.').map(|(n, _)| n).unwrap_or(c[0]);
                    Some(Update {
                        id: name.to_string(),
                        name: name.to_string(),
                        current: String::new(),
                        new: c[1].to_string(),
                    })
                })
                .collect()
        });
        vec![UpdateGroup {
            source: Source::Dnf,
            items,
            update_all: Some(Cmd::terminal(&["sudo", "dnf", "upgrade"])),
            note: None,
        }]
    }
}
