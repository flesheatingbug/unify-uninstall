//! Every package source is a `Backend`. Adding a new source means writing one
//! file in this folder and listing it in `all()`.

mod appimage;
mod apt;
mod cargo;
mod dnf;
mod flatpak;
mod npm;
mod pacman;
mod pip;
mod snap;

use crate::desktop::DesktopIndex;
use crate::model::{Package, Source, Update};
use crate::util::{self, shell_join, which_path};
use std::process::{Command, Stdio};

pub trait Backend: Send + Sync {
    /// Sources this backend lists and removes.
    fn sources(&self) -> &'static [Source];
    /// Whether the tool is installed on this machine.
    fn available(&self) -> bool;
    fn list(&self, desktop: &DesktopIndex) -> Vec<Package>;
    fn remove(&self, pkg: &Package) -> Cmd;
    /// Other packages that would be removed along with this one, if the source can tell.
    fn preview_remove(&self, _pkg: &Package) -> Option<Vec<String>> {
        None
    }
    fn updates(&self) -> Vec<UpdateGroup>;
}

pub struct UpdateGroup {
    pub source: Source,
    /// `None` when the source can't list pending updates.
    pub items: Option<Vec<Update>>,
    pub update_all: Option<Cmd>,
    pub note: Option<String>,
}

pub fn all() -> Vec<Box<dyn Backend>> {
    vec![
        Box::new(pacman::Pacman),
        Box::new(flatpak::Flatpak),
        Box::new(snap::Snap),
        Box::new(appimage::AppImage),
        Box::new(pip::Pipx),
        Box::new(pip::Pip),
        Box::new(npm::Npm),
        Box::new(cargo::Cargo),
        Box::new(apt::Apt),
        Box::new(dnf::Dnf),
    ]
}

pub fn backend_for(backends: &[Box<dyn Backend>], source: Source) -> Option<&dyn Backend> {
    backends
        .iter()
        .find(|b| b.sources().contains(&source))
        .map(|b| b.as_ref())
}

/// List everything from every available backend, in parallel.
pub fn list_all(backends: &[Box<dyn Backend>]) -> Vec<Package> {
    let desktop = DesktopIndex::scan();
    let desktop = &desktop;
    std::thread::scope(|s| {
        let handles: Vec<_> = backends
            .iter()
            .filter(|b| b.available())
            .map(|b| s.spawn(move || b.list(desktop)))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    })
}

pub fn updates_all(backends: &[Box<dyn Backend>]) -> Vec<UpdateGroup> {
    std::thread::scope(|s| {
        let handles: Vec<_> = backends
            .iter()
            .filter(|b| b.available())
            .map(|b| s.spawn(move || b.updates()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    })
}

/// A command to run, either as the user, through polkit (`pkexec`), or in a
/// terminal window when it may need to ask questions.
#[derive(Clone, Debug)]
pub struct Cmd {
    pub argv: Vec<String>,
    pub root: bool,
    pub terminal: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    OpenedInTerminal,
}

impl Cmd {
    fn new<S: AsRef<str>>(argv: &[S], root: bool, terminal: bool) -> Self {
        Cmd {
            argv: argv.iter().map(|s| s.as_ref().to_string()).collect(),
            root,
            terminal,
        }
    }
    pub fn user<S: AsRef<str>>(argv: &[S]) -> Self {
        Self::new(argv, false, false)
    }
    pub fn root<S: AsRef<str>>(argv: &[S]) -> Self {
        Self::new(argv, true, false)
    }
    pub fn terminal<S: AsRef<str>>(argv: &[S]) -> Self {
        Self::new(argv, false, true)
    }

    pub fn display(&self) -> String {
        let s = shell_join(&self.argv);
        if self.root {
            format!("pkexec {s}")
        } else {
            s
        }
    }

    pub fn execute(&self) -> Result<Outcome, String> {
        if self.terminal {
            return open_terminal(&self.argv).map(|_| Outcome::OpenedInTerminal);
        }
        let mut argv = self.argv.clone();
        // pkexec wants an absolute path and resets PATH.
        if let Some(full) = which_path(&argv[0]) {
            argv[0] = full.to_string_lossy().into_owned();
        }
        if self.root && !util::is_root() {
            argv.insert(0, "pkexec".into());
        }
        let out = Command::new(&argv[0])
            .args(&argv[1..])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("Could not start {}: {e}", argv[0]))?;
        if out.status.success() {
            return Ok(Outcome::Done);
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        if self.root {
            match out.status.code() {
                Some(126) => return Err("Authentication was cancelled.".into()),
                Some(127) if stderr.contains("Not authorized") => {
                    return Err("You are not authorized to do this.".into())
                }
                _ => {}
            }
        }
        let mut text = format!("{}\n\n{}{}", self.display(), stderr.trim(), stdout.trim());
        if text.len() > 6000 {
            text = format!("…{}", &text[text.len() - 6000..]);
        }
        Err(text)
    }
}

fn open_terminal(argv: &[String]) -> Result<(), String> {
    let script = format!(
        "{}; echo; read -r -p 'Finished. Press Enter to close this window…' _",
        shell_join(argv)
    );
    let mut candidates: Vec<(String, Vec<&str>)> = Vec::new();
    if let Ok(t) = std::env::var("TERMINAL") {
        candidates.push((t, vec!["-e"]));
    }
    for (t, args) in [
        ("konsole", vec!["-e"]),
        ("ptyxis", vec!["--"]),
        ("kgx", vec!["--"]),
        ("gnome-terminal", vec!["--"]),
        ("alacritty", vec!["-e"]),
        ("kitty", vec![]),
        ("foot", vec![]),
        ("wezterm", vec!["start", "--"]),
        ("xfce4-terminal", vec!["-x"]),
        ("xterm", vec!["-e"]),
    ] {
        candidates.push((t.to_string(), args));
    }
    for (term, args) in candidates {
        if !util::which(&term) {
            continue;
        }
        let spawned = Command::new(&term)
            .args(args)
            .args(["bash", "-c", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if spawned.is_ok() {
            return Ok(());
        }
    }
    Err(format!(
        "No terminal emulator found. Run this yourself:\n\n{}",
        shell_join(argv)
    ))
}

/// Parse the common "name old -> new" format used by pacman, checkupdates, paru and yay.
pub(crate) fn parse_arrow_updates(text: &str) -> Vec<Update> {
    text.lines()
        .filter_map(|l| {
            let parts: Vec<&str> = l.split_whitespace().collect();
            match parts.as_slice() {
                [name, cur, "->", new, ..] => Some(Update {
                    name: name.to_string(),
                    current: cur.to_string(),
                    new: new.to_string(),
                }),
                _ => None,
            }
        })
        .collect()
}
