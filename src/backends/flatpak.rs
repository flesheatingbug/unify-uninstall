use super::{Backend, Cmd, UpdateGroup, UsedBy};
use crate::desktop::{self, DesktopIndex};
use crate::model::{Package, Source, Update};
use crate::util::{parse_size, run, run_any, which};

pub struct Flatpak;

impl Backend for Flatpak {
    fn sources(&self) -> &'static [Source] {
        &[Source::Flatpak]
    }

    fn available(&self) -> bool {
        which("flatpak")
    }

    fn list(&self, desktop: &DesktopIndex) -> Vec<Package> {
        let mut out = Vec::new();
        for (flag, is_app) in [("--app", true), ("--runtime", false)] {
            let Some(text) = run(
                "flatpak",
                &["list", flag, "--columns=application,name,version,size,installation,branch"],
            ) else {
                continue;
            };
            for line in text.lines() {
                let cols: Vec<&str> = line.split('\t').collect();
                if cols.len() < 5 || cols[0].is_empty() {
                    continue;
                }
                let mut p = Package::new(Source::Flatpak, cols[0]);
                p.name = if cols[1].is_empty() { cols[0] } else { cols[1] }.to_string();
                p.version = if cols[2].is_empty() {
                    cols.get(5).copied().unwrap_or_default()
                } else {
                    cols[2]
                }
                .to_string();
                p.size = parse_size(cols[3]);
                p.extra = cols[4].to_string(); // "user" or "system"
                let base = if p.extra == "user" {
                    crate::util::home().join(".local/share/flatpak")
                } else {
                    std::path::PathBuf::from("/var/lib/flatpak")
                };
                let kind = if is_app { "app" } else { "runtime" };
                p.installed = crate::util::file_time(&base.join(kind).join(cols[0]));
                p.explicit = is_app;
                if is_app {
                    p.icon = Some(cols[0].to_string());
                    let entries: Vec<_> = desktop
                        .entries
                        .iter()
                        .filter(|e| e.id == cols[0])
                        .collect();
                    desktop::apply(&mut p, &entries);
                    p.is_app = true;
                } else {
                    // Runtimes share an id across branches; keep them distinct.
                    if let Some(branch) = cols.get(5).filter(|b| !b.is_empty()) {
                        p.id = format!("{}//{branch}", cols[0]);
                    }
                }
                out.push(p);
            }
        }
        out
    }

    fn remove(&self, pkg: &Package) -> Cmd {
        if pkg.extra == "system" {
            Cmd::root(&["flatpak", "uninstall", "-y", "--noninteractive", "--system", &pkg.id])
        } else {
            Cmd::user(&["flatpak", "uninstall", "-y", "--noninteractive", "--user", &pkg.id])
        }
    }

    fn system_warning(&self, pkg: &Package) -> Vec<String> {
        if pkg.is_app {
            return vec![];
        }
        vec!["This is a runtime or extension. Flatpak apps that use it will stop working; \
              `flatpak uninstall --unused` removes only the ones nothing needs."
            .into()]
    }

    fn used_by(&self, pkg: &Package) -> Option<UsedBy> {
        if pkg.is_app {
            return Some(UsedBy {
                note: Some("Flatpak apps don't depend on each other.".into()),
                ..Default::default()
            });
        }
        // Runtime ids look like "org.gnome.Platform//46"; apps list theirs as
        // "org.gnome.Platform/x86_64/46".
        let (name, branch) = pkg.id.split_once("//").unwrap_or((&pkg.id, ""));
        let text = run("flatpak", &["list", "--app", "--columns=application,runtime"])?;
        let direct: Vec<String> = text
            .lines()
            .filter_map(|l| {
                let (app, runtime) = l.split_once('\t')?;
                let parts: Vec<&str> = runtime.split('/').collect();
                (parts.first() == Some(&name) && (branch.is_empty() || parts.get(2) == Some(&branch)))
                    .then(|| app.to_string())
            })
            .collect();
        let note = direct.is_empty().then(|| {
            if name.matches('.').count() > 2 {
                "This is an extension (drivers, themes, codecs). Flatpak loads it for apps automatically, so it can't tell which ones use it.".to_string()
            } else {
                "No installed app uses this runtime. `flatpak uninstall --unused` would remove it.".to_string()
            }
        });
        Some(UsedBy { direct, note, ..Default::default() })
    }

    fn update_one(&self, pkg: &Package) -> Option<Cmd> {
        let scope = format!("--{}", if pkg.extra == "system" { "system" } else { "user" });
        Some(Cmd::user(&["flatpak", "update", "-y", "--noninteractive", &scope, &pkg.id]))
    }

    fn updates(&self) -> Vec<UpdateGroup> {
        let items = run_any(
            "flatpak",
            &["remote-ls", "--updates", "--columns=application,name,version"],
        )
        .map(|text| {
            text.lines()
                .filter_map(|l| {
                    let c: Vec<&str> = l.split('\t').collect();
                    (!c[0].is_empty()).then(|| Update {
                        id: c[0].to_string(),
                        name: c.get(1).filter(|s| !s.is_empty()).unwrap_or(&c[0]).to_string(),
                        current: String::new(),
                        new: c.get(2).copied().unwrap_or_default().to_string(),
                    })
                })
                .collect()
        });
        vec![UpdateGroup {
            source: Source::Flatpak,
            items,
            update_all: Some(Cmd::user(&["flatpak", "update", "-y", "--noninteractive"])),
            note: None,
        }]
    }
}
