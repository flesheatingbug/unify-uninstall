use super::{Backend, Cmd, UpdateGroup};
use crate::desktop::DesktopIndex;
use crate::model::{Package, Source, Update};
use crate::util::{home, run, run_any, which};
use std::path::PathBuf;

pub struct Cargo;

fn cargo_home() -> PathBuf {
    std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cargo"))
}

/// Parse `cargo install --list`:
/// ```text
/// ripgrep v14.1.0:
///     rg
/// ```
pub(crate) fn parse_list(text: &str) -> Vec<(String, String, Vec<String>)> {
    let mut out: Vec<(String, String, Vec<String>)> = Vec::new();
    for line in text.lines() {
        if line.starts_with(char::is_whitespace) {
            if let Some(last) = out.last_mut() {
                last.2.push(line.trim().to_string());
            }
        } else {
            let mut parts = line.trim_end_matches(':').split_whitespace();
            if let (Some(name), Some(ver)) = (parts.next(), parts.next()) {
                out.push((name.into(), ver.trim_start_matches('v').into(), vec![]));
            }
        }
    }
    out
}

impl Backend for Cargo {
    fn sources(&self) -> &'static [Source] {
        &[Source::Cargo]
    }

    fn available(&self) -> bool {
        which("cargo")
    }

    fn list(&self, _: &DesktopIndex) -> Vec<Package> {
        let Some(text) = run("cargo", &["install", "--list"]) else {
            return vec![];
        };
        let bin = cargo_home().join("bin");
        parse_list(&text)
            .into_iter()
            .map(|(name, ver, bins)| {
                let mut p = Package::new(Source::Cargo, name);
                p.version = ver;
                p.description = format!("Rust crate · {}", bins.join(", "));
                p.size = Some(
                    bins.iter()
                        .filter_map(|b| std::fs::metadata(bin.join(b)).ok())
                        .map(|m| m.len())
                        .sum(),
                );
                p.explicit = true;
                if let Some(b) = bins.first() {
                    p.installed = crate::util::modified(&bin.join(b));
                    p.exec = Some(bin.join(b).to_string_lossy().into_owned());
                }
                p
            })
            .collect()
    }

    fn remove(&self, pkg: &Package) -> Cmd {
        Cmd::user(&["cargo", "uninstall", &pkg.id])
    }

    fn update_one(&self, pkg: &Package) -> Option<Cmd> {
        Some(Cmd::user(&["cargo", "install", &pkg.id]))
    }

    fn updates(&self) -> Vec<UpdateGroup> {
        if !which("cargo-install-update") {
            return vec![UpdateGroup {
                source: Source::Cargo,
                items: None,
                update_all: None,
                note: Some("Install cargo-update (`cargo install cargo-update`) to check crates for updates.".into()),
            }];
        }
        // Table rows: "Package  Installed  Latest  Needs update"
        let items = run_any("cargo", &["install-update", "--list"]).map(|text| {
            text.lines()
                .filter_map(|l| {
                    let c: Vec<&str> = l.split_whitespace().collect();
                    (c.len() >= 4 && c[3] == "Yes").then(|| Update {
                        id: c[0].to_string(),
                        name: c[0].to_string(),
                        current: c[1].trim_start_matches('v').to_string(),
                        new: c[2].trim_start_matches('v').to_string(),
                    })
                })
                .collect()
        });
        vec![UpdateGroup {
            source: Source::Cargo,
            items,
            update_all: Some(Cmd::user(&["cargo", "install-update", "--all"])),
            note: None,
        }]
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn list() {
        let l = super::parse_list("ripgrep v14.1.0:\n    rg\nfoo v0.1.0 (/src/foo):\n    a\n    b\n");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].1, "14.1.0");
        assert_eq!(l[1].2, vec!["a", "b"]);
    }
}
