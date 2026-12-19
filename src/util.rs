//! Small helpers for running commands, measuring disk usage and formatting sizes.

use std::ffi::OsStr;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// Replace the home directory prefix with `~` for display.
pub fn tilde(path: &Path) -> String {
    let home = home();
    match path.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

fn is_executable(p: &Path) -> bool {
    p.metadata()
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

pub fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default()
}

/// Full path of an executable found in `$PATH`.
pub fn which_path(cmd: &str) -> Option<PathBuf> {
    if cmd.contains('/') {
        let p = PathBuf::from(cmd);
        return is_executable(&p).then_some(p);
    }
    path_dirs()
        .into_iter()
        .map(|d| d.join(cmd))
        .find(|p| is_executable(p))
}

pub fn which(cmd: &str) -> bool {
    which_path(cmd).is_some()
}

pub fn is_root() -> bool {
    std::fs::metadata("/proc/self")
        .map(|m| m.uid() == 0)
        .unwrap_or(false)
}

/// True when the current user can write into `dir`.
pub fn writable(dir: &Path) -> bool {
    exec("test", &[OsStr::new("-w"), dir.as_os_str()])
        .map(|o| o.ok)
        .unwrap_or(false)
}

/// Variables set by the AppImage's launcher for our bundled GTK. Programs we start
/// (pacman, flatpak, a terminal...) must not inherit them.
const APPIMAGE_VARS: &[&str] = &[
    "GTK_DATA_PREFIX", "GTK_THEME", "GTK_EXE_PREFIX", "GTK_PATH", "GDK_PIXBUF_MODULE_FILE",
    "GSETTINGS_SCHEMA_DIR", "GI_TYPELIB_PATH", "APPDIR", "APPIMAGE", "ARGV0", "OWD",
];

/// Give a child process the environment it would have had outside the AppImage.
pub fn clean_env(cmd: &mut Command) {
    let Some(appdir) = std::env::var_os("APPDIR") else {
        return;
    };
    let appdir = appdir.to_string_lossy().into_owned();
    for v in APPIMAGE_VARS {
        cmd.env_remove(v);
    }
    for (k, v) in std::env::vars_os() {
        let val = v.to_string_lossy();
        if !val.contains(&appdir) {
            continue;
        }
        // Path lists: drop only our entries.
        let kept: Vec<&str> = val.split(':').filter(|p| !p.is_empty() && !p.starts_with(&appdir)).collect();
        if kept.is_empty() {
            cmd.env_remove(&k);
        } else {
            cmd.env(&k, kept.join(":"));
        }
    }
    if std::env::var("GDK_BACKEND").as_deref() == Ok("wayland,x11") {
        cmd.env_remove("GDK_BACKEND");
    }
}

/// Start a program in the background with the host's environment and reap it.
fn spawn_detached(program: &str, args: &[&str]) -> bool {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    clean_env(&mut cmd);
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}

fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for b in path.as_os_str().as_encoded_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => uri.push(*b as char),
            _ => uri.push_str(&format!("%{b:02X}")),
        }
    }
    uri
}

/// Show a file or folder in the file manager, selected inside its parent folder
/// when the file manager supports it (Dolphin, Files, Nemo, Thunar...).
pub fn show_in_file_manager(path: &Path) -> Result<(), String> {
    let uri = file_uri(path);
    let shown = exec(
        "dbus-send",
        &[
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.FileManager1",
            "--type=method_call",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
            &format!("array:string:{uri}"),
            "string:",
        ],
    )
    .is_some_and(|o| o.ok);
    if shown || open_uri(&uri) {
        Ok(())
    } else {
        Err(format!("Couldn't open a file manager for {}", tilde(path)))
    }
}

/// Open a link or file with the desktop's default app.
pub fn open_uri(uri: &str) -> bool {
    ["xdg-open", "kde-open", "gio"]
        .iter()
        .any(|p| which(p) && if *p == "gio" { spawn_detached(p, &["open", uri]) } else { spawn_detached(p, &[uri]) })
}

pub struct Output {
    pub ok: bool,
    pub stdout: String,
}

/// Run a command with a C locale so output is parseable. `None` if it could not start.
pub fn exec<S: AsRef<OsStr>>(program: &str, args: &[S]) -> Option<Output> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env("LC_ALL", "C")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null());
    clean_env(&mut cmd);
    let out = cmd.output().ok()?;
    Some(Output {
        ok: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
    })
}

/// Stdout of a command that exited successfully.
pub fn run<S: AsRef<OsStr>>(program: &str, args: &[S]) -> Option<String> {
    exec(program, args).filter(|o| o.ok).map(|o| o.stdout)
}

/// Stdout of a command regardless of its exit code (some tools exit 1 to mean "found something").
pub fn run_any<S: AsRef<OsStr>>(program: &str, args: &[S]) -> Option<String> {
    exec(program, args).map(|o| o.stdout)
}

/// Total size in bytes of a file or directory tree. Symlinks are not followed.
pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(p) = stack.pop() {
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&p) {
                stack.extend(rd.flatten().map(|e| e.path()));
            }
        } else {
            // Allocated size is closer to what the user actually gets back.
            total += (meta.blocks() * 512).max(meta.len().min(4096));
        }
    }
    total
}

/// Creation time where the filesystem records it, otherwise last modification.
pub fn file_time(path: &Path) -> Option<std::time::SystemTime> {
    let m = std::fs::symlink_metadata(path).ok()?;
    m.created().or_else(|_| m.modified()).ok()
}

pub fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::symlink_metadata(path).ok()?.modified().ok()
}

/// "today", "3 days ago", "5 months ago"...
pub fn ago(t: std::time::SystemTime) -> String {
    let days = std::time::SystemTime::now()
        .duration_since(t)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0);
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        2..=13 => format!("{days} days ago"),
        14..=59 => format!("{} weeks ago", days / 7),
        60..=729 => format!("{} months ago", days / 30),
        _ => format!("{} years ago", days / 365),
    }
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1000.0 && i < UNITS.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else if v < 10.0 {
        format!("{v:.1} {}", UNITS[i])
    } else {
        format!("{v:.0} {}", UNITS[i])
    }
}

/// Parse sizes like "12.34 MiB", "1.2 GB", "55MB", "512 kB".
pub fn parse_size(s: &str) -> Option<u64> {
    let s = s.trim().replace(',', ".");
    let split = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let num: f64 = num.parse().ok()?;
    let mult: f64 = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "b" | "bytes" => 1.0,
        "k" | "kb" => 1e3,
        "kib" => 1024.0,
        "m" | "mb" => 1e6,
        "mib" => 1024.0 * 1024.0,
        "g" | "gb" => 1e9,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" => 1e12,
        "tib" => 1024f64.powi(4),
        _ => return None,
    };
    Some((num * mult) as u64)
}

/// Quote arguments for `sh -c`.
pub fn shell_join(argv: &[String]) -> String {
    argv.iter()
        .map(|a| {
            if !a.is_empty()
                && a
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_./=:+@".contains(c))
            {
                a.clone()
            } else {
                format!("'{}'", a.replace('\'', r"'\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lowercase and drop everything but letters and digits, for fuzzy name matching.
pub fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(parse_size("1.5 KiB"), Some(1536));
        assert_eq!(parse_size("55MB"), Some(55_000_000));
        assert_eq!(parse_size("2,0 GB"), Some(2_000_000_000));
        assert_eq!(parse_size("nope"), None);
        assert_eq!(human_size(999), "999 B");
        assert_eq!(human_size(1_500_000), "1.5 MB");
        assert_eq!(human_size(250_000_000), "250 MB");
    }

    #[test]
    fn quoting() {
        let argv = vec!["rm".to_string(), "-f".into(), "/a b/it's".into()];
        assert_eq!(shell_join(&argv), r"rm -f '/a b/it'\''s'");
    }

    #[test]
    fn norm() {
        assert_eq!(normalize("Visual-Studio_Code"), "visualstudiocode");
    }
}

#[cfg(test)]
mod uri_tests {
    #[test]
    fn file_uris() {
        let p = std::path::Path::new("/home/me/.config/My App#1");
        assert_eq!(super::file_uri(p), "file:///home/me/.config/My%20App%231");
    }
}
