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
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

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
    /// Command that updates just this package.
    fn update_one(&self, _pkg: &Package) -> Option<Cmd> {
        None
    }
    /// Which installed packages need this one. `None` when the source can't tell.
    fn used_by(&self, _pkg: &Package) -> Option<UsedBy> {
        Some(UsedBy {
            note: Some("This was installed on its own. Nothing else depends on it.".into()),
            ..Default::default()
        })
    }
    /// Reasons why removing this package could break the system. Empty when it looks safe.
    fn system_warning(&self, _pkg: &Package) -> Vec<String> {
        vec![]
    }
}

/// Package ids (of the same source) that depend on a package.
#[derive(Clone, Debug, Default)]
pub struct UsedBy {
    /// Need it directly.
    pub direct: Vec<String>,
    /// Need it through something else.
    pub indirect: Vec<String>,
    /// Work better with it but don't require it.
    pub optional: Vec<String>,
    pub note: Option<String>,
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
        let mut pkgs: Vec<Package> = handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect();
        fill_last_used(&mut pkgs);
        pkgs
    })
}

/// Newest modification time of a folder and the things directly inside it.
fn newest(dir: &Path, depth: u32) -> Option<SystemTime> {
    let mut best = util::modified(dir);
    if depth > 0 {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let t = if e.file_type().is_ok_and(|t| t.is_dir()) {
                    newest(&e.path(), depth - 1)
                } else {
                    e.metadata().ok().and_then(|m| m.modified().ok())
                };
                best = best.max(t);
            }
        }
    }
    best
}

/// Guess when each app was last used. Apps write to their config, cache and data
/// folders when they run, so the newest change there is a good signal. Access
/// times on the program itself help too, unless the disk is mounted `noatime`.
fn fill_last_used(pkgs: &mut [Package]) {
    let home = util::home();
    let mut by_name: HashMap<String, SystemTime> = HashMap::new();
    let mut roots: Vec<PathBuf> = crate::leftovers::roots();
    roots.push(home.join("snap"));
    for root in roots {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(t) = newest(&e.path(), 1) {
                for key in [util::normalize(&name), util::normalize(name.rsplit('.').next().unwrap_or(&name))] {
                    if key.len() >= 3 {
                        let slot = by_name.entry(key).or_insert(t);
                        *slot = (*slot).max(t);
                    }
                }
            }
        }
    }
    for p in pkgs.iter_mut() {
        let mut best: Option<SystemTime> = None;
        if p.source == Source::Flatpak && p.is_app {
            best = newest(&home.join(".var/app").join(&p.id), 2);
        } else {
            let exec_name = p
                .exec
                .as_deref()
                .and_then(|e| e.rsplit('/').next())
                .map(String::from);
            for key in [Some(p.id.clone()), Some(p.name.clone()), exec_name].into_iter().flatten() {
                best = best.max(by_name.get(&util::normalize(&key)).copied());
            }
        }
        if let Some(exec) = p.exec.as_deref() {
            let path = util::which_path(exec);
            if let Some(m) = path.and_then(|p| std::fs::metadata(p).ok()) {
                if let (Ok(a), Ok(md)) = (m.accessed(), m.modified()) {
                    // Only trust atime when it moved on after the file was written.
                    if a > md + Duration::from_secs(60) {
                        best = best.max(Some(a));
                    }
                }
            }
        }
        p.last_used = best;
    }
}

pub fn updates_all(backends: &[Box<dyn Backend>]) -> Vec<UpdateGroup> {
    crate::log::line("Checking for updates…");
    let groups: Vec<UpdateGroup> = std::thread::scope(|s| {
        let handles: Vec<_> = backends
            .iter()
            .filter(|b| b.available())
            .map(|b| s.spawn(move || b.updates()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    for g in &groups {
        crate::log::line(match &g.items {
            Some(items) if items.is_empty() => format!("  {}: up to date", g.source.label()),
            Some(items) => {
                let names: Vec<String> = items.iter().take(6).map(|u| format!("{} {}", u.name, u.new)).collect();
                let more = items.len().saturating_sub(names.len());
                format!(
                    "  {}: {} update(s): {}{}",
                    g.source.label(),
                    items.len(),
                    names.join(", "),
                    if more > 0 { format!(" and {more} more") } else { String::new() }
                )
            }
            None => format!("  {}: {}", g.source.label(), g.note.as_deref().unwrap_or("can't list updates")),
        });
    }
    crate::log::line("");
    groups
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
            format!("{s}  (as administrator)")
        } else {
            s
        }
    }

    pub fn execute(&self) -> Result<Outcome, String> {
        crate::log::command(&self.display());
        if self.terminal {
            let r = open_terminal(&self.argv).map(|_| Outcome::OpenedInTerminal);
            crate::log::line(match &r {
                Ok(_) => "(running in a terminal window)".to_string(),
                Err(e) => e.clone(),
            });
            return r;
        }
        let mut argv = self.argv.clone();
        if let Some(full) = which_path(&argv[0]) {
            argv[0] = full.to_string_lossy().into_owned();
        }
        let (code, output) = if self.root && !util::is_root() {
            crate::root::run(&argv)?
        } else {
            run_streaming(&argv)?
        };
        crate::log::line(if code == 0 { "✓ done".to_string() } else { format!("✗ failed (exit code {code})") });
        crate::log::line("");
        if code == 0 {
            return Ok(Outcome::Done);
        }
        let mut text = format!("{}\n\n{}", self.display(), output.trim());
        if text.len() > 6000 {
            let cut = text.len() - 6000;
            let cut = (cut..text.len()).find(|i| text.is_char_boundary(*i)).unwrap_or(cut);
            text = format!("…{}", &text[cut..]);
        }
        Err(text)
    }
}

/// Run a command, sending each output line to the console as it arrives.
fn run_streaming(argv: &[String]) -> Result<(i32, String), String> {
    use std::io::{BufRead, BufReader, Read};
    use std::sync::{Arc, Mutex};
    let mut command = Command::new(&argv[0]);
    command
        .args(&argv[1..])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    util::clean_env(&mut command);
    let mut child = command
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", argv[0]))?;
    let collected = Arc::new(Mutex::new(String::new()));
    let pump = |stream: Box<dyn Read + Send>| {
        let collected = collected.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&line).into_owned();
                crate::log::line(line.clone());
                let mut c = collected.lock().unwrap_or_else(|e| e.into_inner());
                c.push_str(&line);
                c.push('\n');
            }
        })
    };
    let out = pump(Box::new(child.stdout.take().expect("piped stdout")));
    let err = pump(Box::new(child.stderr.take().expect("piped stderr")));
    let status = child.wait().map_err(|e| e.to_string())?;
    let _ = out.join();
    let _ = err.join();
    let text = collected.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Ok((status.code().unwrap_or(1), text))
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
        let mut command = Command::new(&term);
        command
            .args(args)
            .args(["bash", "-c", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        util::clean_env(&mut command);
        let spawned = command.spawn();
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
                    id: name.to_string(),
                    name: name.to_string(),
                    current: cur.to_string(),
                    new: new.to_string(),
                }),
                _ => None,
            }
        })
        .collect()
}
