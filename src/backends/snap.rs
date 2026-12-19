use super::{Backend, Cmd, UpdateGroup, UsedBy};
use crate::desktop::{self, DesktopIndex};
use crate::model::{Package, Source, Update};
use crate::util::{run, run_any, which};

pub struct Snap;

impl Backend for Snap {
    fn sources(&self) -> &'static [Source] {
        &[Source::Snap]
    }

    fn available(&self) -> bool {
        which("snap")
    }

    fn list(&self, desktop: &DesktopIndex) -> Vec<Package> {
        let Some(text) = run("snap", &["list"]) else {
            return vec![];
        };
        // Name  Version  Rev  Tracking  Publisher  Notes
        text.lines()
            .skip(1)
            .filter_map(|l| {
                let c: Vec<&str> = l.split_whitespace().collect();
                if c.len() < 3 {
                    return None;
                }
                let mut p = Package::new(Source::Snap, c[0]);
                p.version = c[1].to_string();
                let notes = c.get(5).copied().unwrap_or("-");
                let system = ["base", "core", "snapd", "gadget", "kernel"]
                    .iter()
                    .any(|n| notes.contains(n));
                p.explicit = !system;
                let file = format!("/var/lib/snapd/snaps/{}_{}.snap", c[0], c[2]);
                p.size = std::fs::metadata(&file).ok().map(|m| m.len());
                p.installed = crate::util::modified(std::path::Path::new(&file));
                let prefix = format!("{}_", c[0]);
                let entries: Vec<_> = desktop
                    .under("/var/lib/snapd")
                    .filter(|e| e.id.starts_with(&prefix))
                    .collect();
                desktop::apply(&mut p, &entries);
                Some(p)
            })
            .collect()
    }

    fn remove(&self, pkg: &Package) -> Cmd {
        Cmd::root(&["snap", "remove", &pkg.id])
    }

    fn system_warning(&self, pkg: &Package) -> Vec<String> {
        if pkg.explicit {
            return vec![];
        }
        vec!["This is a base or system snap that other snaps rely on.".into()]
    }

    fn used_by(&self, pkg: &Package) -> Option<UsedBy> {
        if !pkg.explicit {
            return None;
        }
        Some(UsedBy {
            note: Some("Snaps are self-contained; other snaps don't depend on this one.".into()),
            ..Default::default()
        })
    }

    fn update_one(&self, pkg: &Package) -> Option<Cmd> {
        Some(Cmd::root(&["snap", "refresh", &pkg.id]))
    }

    fn updates(&self) -> Vec<UpdateGroup> {
        let items = run_any("snap", &["refresh", "--list"]).map(|text| {
            text.lines()
                .skip(1)
                .filter_map(|l| {
                    let c: Vec<&str> = l.split_whitespace().collect();
                    (c.len() >= 2).then(|| Update {
                        id: c[0].to_string(),
                        name: c[0].to_string(),
                        current: String::new(),
                        new: c[1].to_string(),
                    })
                })
                .collect()
        });
        vec![UpdateGroup {
            source: Source::Snap,
            items,
            update_all: Some(Cmd::root(&["snap", "refresh"])),
            note: None,
        }]
    }
}
