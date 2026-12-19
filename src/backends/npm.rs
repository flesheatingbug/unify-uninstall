use super::{Backend, Cmd, UpdateGroup};
use crate::desktop::DesktopIndex;
use crate::model::{Package, Source, Update};
use crate::util::{dir_size, run, run_any, which, writable};
use std::path::PathBuf;

pub struct Npm;

fn global_root() -> Option<PathBuf> {
    run("npm", &["root", "-g"]).map(|s| PathBuf::from(s.trim()))
}

fn needs_root() -> bool {
    global_root().is_some_and(|r| !writable(&r))
}

fn cmd(argv: &[&str]) -> Cmd {
    if needs_root() {
        Cmd::root(argv)
    } else {
        Cmd::user(argv)
    }
}

impl Backend for Npm {
    fn sources(&self) -> &'static [Source] {
        &[Source::Npm]
    }

    fn available(&self) -> bool {
        which("npm")
    }

    fn list(&self, _: &DesktopIndex) -> Vec<Package> {
        let Some(text) = run_any("npm", &["ls", "-g", "--depth=0", "--json"]) else {
            return vec![];
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
            return vec![];
        };
        let root = global_root();
        let Some(deps) = json["dependencies"].as_object() else {
            return vec![];
        };
        deps.iter()
            .map(|(name, v)| {
                let mut p = Package::new(Source::Npm, name);
                p.version = v["version"].as_str().unwrap_or_default().to_string();
                p.description = "Node.js package (global)".into();
                // Linked packages (npm link) are symlinks; measure what they point to.
                p.size = root
                    .as_ref()
                    .map(|r| r.join(name))
                    .map(|d| dir_size(&std::fs::canonicalize(&d).unwrap_or(d)));
                p.installed = root.as_ref().and_then(|r| crate::util::file_time(&r.join(name)));
                p.explicit = true;
                p
            })
            .collect()
    }

    fn remove(&self, pkg: &Package) -> Cmd {
        cmd(&["npm", "uninstall", "-g", &pkg.id])
    }

    fn update_one(&self, pkg: &Package) -> Option<Cmd> {
        Some(cmd(&["npm", "install", "-g", &format!("{}@latest", pkg.id)]))
    }

    fn updates(&self) -> Vec<UpdateGroup> {
        // `npm outdated` exits 1 when it finds something.
        let items = run_any("npm", &["outdated", "-g", "--json"]).map(|text| {
            serde_json::from_str::<serde_json::Value>(text.trim())
                .ok()
                .and_then(|j| j.as_object().cloned())
                .map(|o| {
                    o.iter()
                        .map(|(name, v)| Update {
                            id: name.clone(),
                            name: name.clone(),
                            current: v["current"].as_str().unwrap_or_default().to_string(),
                            new: v["latest"].as_str().unwrap_or_default().to_string(),
                        })
                        .collect()
                })
                .unwrap_or_default()
        });
        vec![UpdateGroup {
            source: Source::Npm,
            items,
            update_all: Some(cmd(&["npm", "update", "-g"])),
            note: None,
        }]
    }
}
