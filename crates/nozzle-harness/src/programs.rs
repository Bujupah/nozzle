use std::env;
use std::fs;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

const SHELL_LIMIT: Duration = Duration::from_secs(5);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PATH_MARK: &str = "nozzle-path:";
/// What a program is called on Windows, in the order Windows itself tries them.
const WINDOWS_ENDINGS: [&str; 3] = ["exe", "cmd", "bat"];

/// A command that opens no console window. Windows would flash one for every program started.
pub fn command(program: impl AsRef<Path>) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new(program.as_ref());
    #[cfg(windows)]
    {
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Ends a program. On Windows its own children outlive it unless they are ended too.
pub fn end(child: &mut Child) {
    if cfg!(windows) {
        let _ = command("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

pub fn find(name: &str) -> Option<PathBuf> {
    env::split_paths(search_path())
        .flat_map(|dir| candidates(&dir, name, cfg!(windows)))
        .find(|path| path.is_file())
}

/// The first `node` that actually runs; a broken install can sit ahead of a good one.
pub fn find_node() -> Option<PathBuf> {
    static NODE: OnceLock<Option<PathBuf>> = OnceLock::new();
    NODE.get_or_init(|| {
        env::split_paths(search_path())
            .flat_map(|dir| candidates(&dir, "node", cfg!(windows)))
            .find(|path| {
                path.is_file()
                    && command(path)
                        .arg("--version")
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                        .is_ok_and(|s| s.success())
            })
    })
    .clone()
}

/// Next to `npm.cmd` lies an `npm` for other systems, so Windows names always need an ending.
fn candidates(dir: &Path, name: &str, windows: bool) -> Vec<PathBuf> {
    if windows {
        WINDOWS_ENDINGS.iter().map(|ending| dir.join(format!("{name}.{ending}"))).collect()
    } else {
        vec![dir.join(name)]
    }
}

/// The program that a `.cmd` file from npm starts. Node cannot start such a file
/// itself, so an adapter has to be given what is behind it.
pub fn behind_shim(path: &Path) -> PathBuf {
    let is_shim = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let (true, Some(dir)) = (is_shim, path.parent()) else {
        return path.to_path_buf();
    };
    let text = fs::read_to_string(path).unwrap_or_default();
    let targets = text.split('"').filter_map(|quoted| {
        let inside = quoted.strip_prefix("%dp0%").or_else(|| quoted.strip_prefix("%~dp0"))?;
        let parts = inside.split(['\\', '/']).filter(|part| !part.is_empty());
        Some(parts.fold(dir.to_path_buf(), |path, part| path.join(part)))
    });
    let is_node = |target: &Path| {
        target.file_stem().is_some_and(|stem| stem.eq_ignore_ascii_case("node"))
    };
    targets
        .filter(|target| !is_node(target) && target.is_file())
        .last()
        .unwrap_or_else(|| path.to_path_buf())
}

/// The search path with the folder of `program` in front.
pub fn path_with(program: &Path) -> String {
    let dir = program.parent().map(Path::to_path_buf);
    let dirs = dir.into_iter().chain(env::split_paths(search_path()));
    env::join_paths(dirs).map_or_else(
        |_| search_path().to_string(),
        |joined| joined.to_string_lossy().into_owned(),
    )
}

/// Apps opened from the Dock get a bare `PATH`, so the user's shell is asked for theirs.
pub fn search_path() -> &'static str {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(|| {
        let own = env::var("PATH").unwrap_or_default();
        let lists = [shell_path().unwrap_or_default(), own];
        let mut dirs: Vec<PathBuf> = Vec::new();
        let listed = lists.iter().flat_map(|list| env::split_paths(list)).chain(usual_dirs());
        for dir in listed.filter(|d| d.is_absolute()) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        env::join_paths(dirs)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    })
}

/// Where installers put programs, for when `PATH` does not say so yet.
fn usual_dirs() -> Vec<PathBuf> {
    let under = |variable: &str, rest: &[&str]| {
        let base = PathBuf::from(env::var_os(variable)?);
        Some(rest.iter().fold(base, |path, part| path.join(part)))
    };
    let dirs = if cfg!(windows) {
        vec![
            under("USERPROFILE", &[".local", "bin"]),
            under("APPDATA", &["npm"]),
            under("LOCALAPPDATA", &["cursor-agent"]),
            under("ProgramFiles", &["nodejs"]),
        ]
    } else {
        vec![
            under("HOME", &[".local", "bin"]),
            Some("/opt/homebrew/bin".into()),
            Some("/usr/local/bin".into()),
            Some("/usr/bin".into()),
            Some("/bin".into()),
        ]
    };
    dirs.into_iter().flatten().collect()
}

fn shell_path() -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let shell = env::var("SHELL").ok()?;
    let mut child = Command::new(shell)
        .args(["-ilc", &format!("printf '\\n{PATH_MARK}%s\\n' \"$PATH\"")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    // A shell profile that waits for input would otherwise hang the app.
    while child.try_wait().ok()?.is_none() {
        if started.elapsed() > SHELL_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().ok()?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix(PATH_MARK).map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_programs_are_found_by_their_endings() {
        let dir = Path::new("tools");
        assert_eq!(candidates(dir, "npm", false), [dir.join("npm")]);
        assert_eq!(
            candidates(dir, "npm", true),
            [dir.join("npm.exe"), dir.join("npm.cmd"), dir.join("npm.bat")]
        );
    }

    #[test]
    fn an_npm_shim_leads_to_the_program_behind_it() {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path().join("node_modules").join("agent");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("cli.js"), "").unwrap();
        fs::write(dir.path().join("node.exe"), "").unwrap();
        let shim = dir.path().join("agent.cmd");
        fs::write(
            &shim,
            "@ECHO off\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n)\r\n\
             \"%_prog%\"  \"%dp0%\\node_modules\\agent\\cli.js\" %*\r\n",
        )
        .unwrap();
        assert_eq!(behind_shim(&shim), package.join("cli.js"));
    }

    #[test]
    fn other_programs_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("agent.exe");
        assert_eq!(behind_shim(&program), program);
        let shim = dir.path().join("agent.cmd");
        fs::write(&shim, "@powershell -File agent.ps1\r\n").unwrap();
        assert_eq!(behind_shim(&shim), shim);
    }
}
