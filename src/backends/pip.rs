use super::{Backend, Cmd, UpdateGroup};
use crate::desktop::DesktopIndex;
use crate::model::{Package, Source, Update};
use crate::util::{dir_size, home, run, run_any, which};
use std::path::PathBuf;

pub struct Pipx;

impl Backend for Pipx {
    fn sources(&self) -> &'static [Source] {
        &[Source::Pipx]
    }

    fn available(&self) -> bool {
        which("pipx")
    }

    fn list(&self, _: &DesktopIndex) -> Vec<Package> {
        let Some(text) = run("pipx", &["list", "--json"]) else {
            return vec![];
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
            return vec![];
        };
        let venv_root = run("pipx", &["environment", "--value", "PIPX_LOCAL_VENVS"])
            .map(|s| PathBuf::from(s.trim()))
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| home().join(".local/share/pipx/venvs"));
        let Some(venvs) = json["venvs"].as_object() else {
            return vec![];
        };
        venvs
            .iter()
            .map(|(name, v)| {
                let main = &v["metadata"]["main_package"];
                let mut p = Package::new(Source::Pipx, name);
                p.version = main["package_version"].as_str().unwrap_or_default().to_string();
                p.description = "Python app (pipx)".into();
                p.size = Some(dir_size(&venv_root.join(name)));
                p.installed = crate::util::file_time(&venv_root.join(name));
                p.exec = Some(home().join(".local/bin").join(name).to_string_lossy().into_owned());
                p.explicit = true;
                p
            })
            .collect()
    }

    fn remove(&self, pkg: &Package) -> Cmd {
        Cmd::user(&["pipx", "uninstall", &pkg.id])
    }

    fn update_one(&self, pkg: &Package) -> Option<Cmd> {
        Some(Cmd::user(&["pipx", "upgrade", &pkg.id]))
    }

    fn updates(&self) -> Vec<UpdateGroup> {
        vec![UpdateGroup {
            source: Source::Pipx,
            items: None,
            update_all: Some(Cmd::user(&["pipx", "upgrade-all"])),
            note: Some("pipx can't list updates without installing them.".into()),
        }]
    }
}

/// Packages installed with `pip install --user`.
pub struct Pip;

fn pip_json(args: &[&str]) -> Option<Vec<serde_json::Value>> {
    let mut full = vec!["-m", "pip"];
    full.extend_from_slice(args);
    let text = run_any("python3", &full)?;
    serde_json::from_str(text.trim()).ok()
}

impl Backend for Pip {
    fn sources(&self) -> &'static [Source] {
        &[Source::Pip]
    }

    fn available(&self) -> bool {
        which("python3")
    }

    fn list(&self, _: &DesktopIndex) -> Vec<Package> {
        let Some(items) = pip_json(&["list", "--user", "--format=json", "--disable-pip-version-check"]) else {
            return vec![];
        };
        items
            .iter()
            .filter_map(|v| {
                let mut p = Package::new(Source::Pip, v["name"].as_str()?);
                p.version = v["version"].as_str().unwrap_or_default().to_string();
                p.description = "Python package (user site)".into();
                p.explicit = true;
                Some(p)
            })
            .collect()
    }

    fn remove(&self, pkg: &Package) -> Cmd {
        Cmd::user(&["python3", "-m", "pip", "uninstall", "-y", "--break-system-packages", &pkg.id])
    }

    fn update_one(&self, pkg: &Package) -> Option<Cmd> {
        Some(Cmd::user(&["python3", "-m", "pip", "install", "--user", "-U", "--break-system-packages", &pkg.id]))
    }

    fn updates(&self) -> Vec<UpdateGroup> {
        if run("python3", &["-m", "pip", "--version"]).is_none() {
            return vec![];
        }
        let items: Option<Vec<Update>> = pip_json(&[
            "list", "--user", "--outdated", "--format=json", "--disable-pip-version-check",
        ])
        .map(|v| {
            v.iter()
                .filter_map(|i| {
                    Some(Update {
                        id: i["name"].as_str()?.to_string(),
                        name: i["name"].as_str()?.to_string(),
                        current: i["version"].as_str().unwrap_or_default().to_string(),
                        new: i["latest_version"].as_str().unwrap_or_default().to_string(),
                    })
                })
                .collect()
        });
        let update_all = items.as_ref().filter(|i| !i.is_empty()).map(|i| {
            let mut argv: Vec<String> = ["python3", "-m", "pip", "install", "--user", "-U", "--break-system-packages"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            argv.extend(i.iter().map(|u| u.name.clone()));
            Cmd::user(&argv)
        });
        vec![UpdateGroup {
            source: Source::Pip,
            items,
            update_all,
            note: None,
        }]
    }
}
