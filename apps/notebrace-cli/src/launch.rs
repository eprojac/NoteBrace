//! Finding the app that belongs to this command, and starting it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use notebrace_files::canonical;
use serde_json::Value;

use crate::client::Client;

/// Names another app than the one that would be found.
pub const APP_VARIABLE: &str = "NOTEBRACE_APP";
/// How long a start may take before `notebrace` gives up.
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum App {
    /// A Mac's `NoteBrace.app`.
    Bundle(PathBuf),
    Binary(PathBuf),
}

/// The app for a `notebrace` at `own` (its real place, with links followed): the bundle it is in or
/// beside, the installed one, or the plain binary beside it.
pub fn find(own: &Path, chosen: Option<OsString>, installed: &Path) -> Option<App> {
    let bundle = |p: &Path| p.join("Contents/MacOS/NoteBrace").is_file().then(|| App::Bundle(p.to_path_buf()));
    if let Some(chosen) = chosen.filter(|c| !c.is_empty()).map(PathBuf::from) {
        return bundle(&chosen).or_else(|| chosen.is_file().then_some(App::Binary(chosen)));
    }
    let around = own.ancestors().skip(1).filter(|p| p.extension().is_some_and(|e| e == "app")).find_map(bundle);
    let folder = own.parent();
    let binary = format!("notebrace-app{}", std::env::consts::EXE_SUFFIX);
    around
        .or_else(|| bundle(&folder?.join("NoteBrace.app")))
        .or_else(|| bundle(installed))
        .or_else(|| Some(folder?.join(binary)).filter(|p| p.is_file()).map(App::Binary))
}

/// The app to start for this process.
pub fn own_app() -> Result<App, String> {
    let own = std::env::current_exe().and_then(|p| canonical(&p)).map_err(|e| e.to_string())?;
    find(&own, std::env::var_os(APP_VARIABLE), Path::new("/Applications/NoteBrace.app")).ok_or_else(|| {
        let places = if cfg!(target_os = "macos") { "neither beside this command nor in /Applications" } else { "not in the folder of this command" };
        format!("NoteBrace was not found: it is {places}. {APP_VARIABLE} can name another place.")
    })
}

/// Starts `app` so that it outlives this process, with the settings folder `settings`.
fn start(app: &App, settings: &Path) -> Result<(), String> {
    match app {
        App::Bundle(path) => start_bundle(Path::new("/usr/bin/open"), path, settings),
        App::Binary(path) => start_binary(path, settings),
    }
}

/// Through `open`, the tool of the system, so that the app is its own and not a part of the terminal.
fn start_bundle(open: &Path, path: &Path, settings: &Path) -> Result<(), String> {
    let mut command = Command::new(open);
    let mut home = OsString::from("NOTEBRACE_HOME=");
    home.push(settings);
    // A new one, because one that runs may have other settings. If it has these and is only
    // slow to answer, the new one waits for it and leaves.
    command.arg("-n").arg("-a").arg(path).arg("--env").arg(home);
    let status = command.stdin(Stdio::null()).status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("{} could not be started", path.display())) }
}

#[cfg(not(windows))]
fn start_binary(path: &Path, settings: &Path) -> Result<(), String> {
    let mut command = Command::new(path);
    command.env("NOTEBRACE_HOME", settings).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Keys pressed in this terminal, such as Control-C, are not for the app.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().map(drop).map_err(|e| e.to_string())
}

/// Not through the standard library, which hands every open pipe of this process on: whoever reads
/// what `notebrace` prints would wait until the app is closed. The app gets the environment of this
/// process, where it finds `settings` in the same way; giving it another one is not safe in this
/// version of winsafe, which frees the text too early.
#[cfg(windows)]
fn start_binary(path: &Path, settings: &Path) -> Result<(), String> {
    use winsafe::co::CREATE;
    debug_assert_eq!(settings, notebrace_files::dirs::settings());
    let path = canonical(path).map_err(|e| e.to_string())?;
    let name = path.to_str().ok_or_else(|| format!("{} has a name that cannot be started", path.display()))?;
    // Keys pressed in this terminal, such as Control-C, are not for the app.
    let apart = CREATE::DETACHED_PROCESS | CREATE::NEW_PROCESS_GROUP;
    let started = winsafe::CreateProcess(Some(name), Some(&format!("\"{name}\"")), None, None, false, apart, &[], None, &mut Default::default());
    started.map(drop).map_err(|e| e.to_string())
}

/// How long an app on its way out may still take requests it does not answer.
const ENDING: Duration = Duration::from_secs(5);

/// Has the app open files, and returns the connection for more.
pub fn open(settings: &Path, params: &Value) -> Result<Client, String> {
    let asked = Instant::now();
    let mut app = connect(settings)?;
    let mut answer = app.call("open", params.clone());
    if answer.is_err() && app.is_gone() && asked.elapsed() < ENDING {
        // It was about to end.
        app = connect(settings)?;
        answer = app.call("open", params.clone());
    }
    answer.map(|_| app)
}

/// The running app, started first when there is none.
pub fn connect(settings: &Path) -> Result<Client, String> {
    if let Some(client) = Client::connect(settings) {
        return Ok(client);
    }
    start(&own_app()?, settings)?;
    wait(settings, PATIENCE).ok_or_else(|| "NoteBrace was started but does not answer".into())
}

/// Waits for the app with this settings folder to answer.
pub fn wait(settings: &Path, patience: Duration) -> Option<Client> {
    let end = Instant::now() + patience;
    loop {
        if let Some(client) = Client::connect(settings) {
            return Some(client);
        }
        if Instant::now() >= end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundle(at: PathBuf) -> PathBuf {
        std::fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
        std::fs::create_dir_all(at.join("Contents/Resources/bin")).unwrap();
        std::fs::write(at.join("Contents/MacOS/NoteBrace"), "").unwrap();
        at
    }

    #[test]
    fn the_nearest_app_is_the_one_to_start() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (nowhere, plain) = (root.join("none"), root.join("bin/notebrace"));
        std::fs::create_dir_all(root.join("bin")).unwrap();
        assert_eq!(find(&plain, None, &nowhere), None);
        let binary = root.join(format!("bin/notebrace-app{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&binary, "").unwrap();
        assert_eq!(find(&plain, None, &nowhere), Some(App::Binary(binary.clone())));
        let installed = bundle(root.join("Applications/NoteBrace.app"));
        assert_eq!(find(&plain, None, &installed), Some(App::Bundle(installed.clone())));
        assert_eq!(find(&installed.join("Contents/Resources/bin/notebrace"), None, &nowhere), Some(App::Bundle(installed.clone())));
        let beside = bundle(root.join("bin/NoteBrace.app"));
        assert_eq!(find(&plain, None, &installed), Some(App::Bundle(beside)));
        assert_eq!(find(&plain, Some(binary.clone().into()), &installed), Some(App::Binary(binary)));
        assert_eq!(find(&plain, Some("/nowhere/at/all".into()), &installed), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_bundle_is_started_by_the_system_with_the_settings_folder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let open = dir.path().join("open");
        // It takes every app but the one with this name.
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.asked\"\ntest \"$3\" != /no/NoteBrace.app\n";
        std::fs::write(&open, script).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
        let start = |app: &str| start_bundle(&open, Path::new(app), Path::new("/a b/settings"));
        assert_eq!(start("/Applications/NoteBrace.app"), Ok(()));
        let asked = std::fs::read_to_string(dir.path().join("open.asked")).unwrap();
        assert_eq!(asked.lines().collect::<Vec<_>>(), ["-n", "-a", "/Applications/NoteBrace.app", "--env", "NOTEBRACE_HOME=/a b/settings"]);
        assert_eq!(start("/no/NoteBrace.app"), Err("/no/NoteBrace.app could not be started".into()));
    }
}
