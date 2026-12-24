//! One password per session: the first command that needs root starts a small
//! root shell through pkexec, and every later root command in this session goes
//! through it. It only runs package manager programs and exits with the app.

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

/// Reads requests on stdin: a line with the argument count, then one base64
/// line per argument. Answers with "L <base64>" per output line as it happens,
/// then "E <exit code>".
const SCRIPT: &str = r#"allowed=" pacman flatpak snap apt-get dnf npm rm "
echo ready
while IFS= read -r n; do
  args=()
  for ((i = 0; i < n; i++)); do IFS= read -r a; args+=("$(printf '%s' "$a" | base64 -d)"); done
  case "$allowed" in
    *" $(basename -- "${args[0]}") "*)
      LC_ALL=C "${args[@]}" </dev/null 2>&1 | while IFS= read -r l || [ -n "$l" ]; do
        printf 'L %s\n' "$(printf '%s' "$l" | base64 -w0)"
      done
      code=${PIPESTATUS[0]} ;;
    *) printf 'L %s\n' "$(printf 'unify-uninstall: %s is not allowed to run as root' "${args[0]}" | base64 -w0)"; code=126 ;;
  esac
  printf 'E %s\n' "$code"
done"#;

struct Helper {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

static HELPER: Mutex<Option<Helper>> = Mutex::new(None);

fn start() -> Result<Helper, String> {
    start_with(Some("pkexec"))
}

fn start_with(elevate: Option<&str>) -> Result<Helper, String> {
    let bash = crate::util::which_path("bash").ok_or("bash is not installed")?;
    let mut cmd = match elevate {
        Some(e) => {
            let mut c = Command::new(e);
            c.arg(bash);
            c
        }
        None => Command::new(bash),
    };
    cmd.args(["-c", SCRIPT])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::util::clean_env(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("Could not start pkexec: {e}"))?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let mut stdout = BufReader::new(child.stdout.take().ok_or("no stdout")?);
    let mut line = String::new();
    // Blocks while the password dialog is open.
    let _ = stdout.read_line(&mut line);
    if line.trim() != "ready" {
        let code = child.wait().ok().and_then(|s| s.code());
        return Err(match code {
            Some(126) => "Authentication was cancelled.".into(),
            Some(127) => "You are not authorized to do this.".into(),
            _ => "Couldn't get administrator rights.".into(),
        });
    }
    Ok(Helper { child, stdin, stdout })
}

fn request(h: &mut Helper, argv: &[String]) -> std::io::Result<(i32, String)> {
    let mut msg = format!("{}\n", argv.len());
    for a in argv {
        msg.push_str(&B64.encode(a));
        msg.push('\n');
    }
    h.stdin.write_all(msg.as_bytes())?;
    h.stdin.flush()?;
    let mut output = String::new();
    loop {
        let mut line = String::new();
        if h.stdout.read_line(&mut line)? == 0 {
            return Err(std::io::Error::other("root helper exited"));
        }
        let line = line.trim_end();
        if let Some(code) = line.strip_prefix("E ") {
            return Ok((code.trim().parse().unwrap_or(1), output));
        }
        if let Some(b64) = line.strip_prefix("L ") {
            let text = String::from_utf8_lossy(&B64.decode(b64.trim()).unwrap_or_default()).into_owned();
            crate::log::line(text.clone());
            output.push_str(&text);
            output.push('\n');
        }
    }
}

/// Run `argv` as root. Returns the exit code and combined output.
pub fn run(argv: &[String]) -> Result<(i32, String), String> {
    let mut guard = HELPER.lock().unwrap_or_else(|e| e.into_inner());
    for attempt in 0..2 {
        if guard.is_none() {
            *guard = Some(start()?);
        }
        let h = guard.as_mut().expect("just started");
        match request(h, argv) {
            Ok(r) => return Ok(r),
            Err(e) => {
                // The helper died (killed, or the session ended); start a new one once.
                if let Some(mut h) = guard.take() {
                    let _ = h.child.kill();
                }
                if attempt == 1 {
                    return Err(format!("Lost administrator session: {e}"));
                }
            }
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol() {
        let mut h = start_with(None).expect("helper starts");
        let argv = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Not on the allow list.
        let (code, out) = request(&mut h, &argv(&["echo", "hi"])).unwrap();
        assert_eq!(code, 126, "{out}");
        // Allowed program, arguments with spaces and newlines survive intact.
        let dir = std::env::temp_dir().join("uu root test\nx");
        std::fs::create_dir_all(&dir).unwrap();
        let (code, _) = request(&mut h, &argv(&["rm", "-r", "--", &dir.to_string_lossy()])).unwrap();
        assert_eq!(code, 0);
        assert!(!dir.exists());
        let (code, out) = request(&mut h, &argv(&["rm", "/nonexistent/file"])).unwrap();
        assert_eq!(code, 1);
        assert!(out.contains("No such file"), "{out}");
    }
}
