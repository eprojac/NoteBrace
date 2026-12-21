//! NoteBrace, the app: one process with one or more windows. See "The window" in `docs/architecture.md`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod control;
#[cfg(target_os = "linux")]
mod dialogs;
mod graphics;
mod hooks;
mod instance;
mod look;
mod menu;
#[cfg(windows)]
mod on_windows;
#[cfg(any(windows, test))]
mod path;
mod state;
#[cfg(test)]
mod tests;
mod window;
mod windows;

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use craft_host::Wake;
use craft_platform::clipboard::{Clipboard, SystemClipboard};
use craft_platform::logs::{self, LogNames, crash};
use craft_platform::open::FileIntake;
#[cfg(target_os = "macos")]
use craft_platform::open::apple_events;
use instance::Turn;
use notebrace_cli::args::{self, Args, Program};
use notebrace_files::dirs;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = "\
NoteBrace, an editor for code and text

Usage: notebrace-app [options] [file[:line[:column]] | folder]...

  -n, --new-window   open them in a window of their own
  -a, --add          add folders to the window in front
  --                 everything after it is a name, even when it starts with a dash
  --version          print the version
  -h, --help         print this

The command notebrace does more: it waits until files are closed, reads standard input and runs commands.
";

/// Set to keep the app behind the others, for tests and scripts that should not disturb anyone.
pub fn in_background() -> bool {
    args::is_on(std::env::var_os("NOTEBRACE_BACKGROUND").as_deref())
}

fn main() -> ExitCode {
    let logger = logs::install(LogNames::new("notebrace"));
    crash::install(menu::NAME, VERSION, None);
    if let Some(done) = for_the_installer() {
        return to_the_installer(done);
    }
    let args = match args::parse(args::of_process(), Program::App) {
        Ok(args) => args,
        Err(e) => return fail(&e, 2),
    };
    if args.help || args.version {
        let text = if args.help { HELP.to_owned() } else { format!("{} {VERSION}\n", menu::NAME) };
        let _ = std::io::stdout().write_all(text.as_bytes());
        #[cfg(windows)]
        on_windows::show_unread(&std::io::stdout(), &text, rfd::MessageLevel::Info);
        return ExitCode::SUCCESS;
    }
    if let Err(e) = dirs::create() {
        // Without its folder it still edits; nothing is kept for the next start.
        log::error!("the settings folder cannot be made: {e}");
    }
    let settings = dirs::settings();
    notebrace_kinds::remember_in(settings.join("file-kinds.json"));
    let only = match instance::take_turn(&args, &settings, instance::PATIENCE) {
        Turn::Run(only) => only,
        Turn::HandedOver(result) => return result.map_or_else(|e| fail(&e, 1), |()| ExitCode::SUCCESS),
    };
    let folder = settings.join("Logs");
    match logger.ok_or_else(|| "a library has the log".to_owned()).and_then(|logger| logger.attach_dir(&folder)) {
        Ok(_) => crash::install(menu::NAME, VERSION, Some(folder)),
        Err(e) => log::warn!("no log file: {e}"),
    }
    if only.is_some() {
        control::forget_old_keys(&settings);
    }
    let args = args.absolute();
    #[cfg(windows)]
    let start = on_windows::leave_start_folder(&settings, std::env::current_exe());
    #[cfg(not(windows))]
    let outcome = run(args, &settings);
    #[cfg(windows)]
    let outcome = {
        let first = Arc::new(OnceLock::new());
        let startup = first.clone();
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(args, &settings, startup))) {
            Ok(result) => result,
            Err(payload) => {
                // The failed event loop is gone. Let a new process claim the same profile; do not
                // delete or reset anything on disk, or try to build another window in this process.
                drop(only);
                let panic = crash::Panicked::of(&*payload);
                if on_windows::retry_surface(&panic.message, first.get(), &start) {
                    return ExitCode::SUCCESS;
                }
                std::panic::resume_unwind(payload);
            }
        }
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log::error!("the window could not be opened: {e}");
            // The next start does not have to wait until the advice is read.
            drop(only);
            #[cfg(target_os = "linux")]
            graphics::start_over(&e);
            #[cfg(windows)]
            if on_windows::start_over(&e, &start) {
                return ExitCode::SUCCESS;
            }
            let code = fail(&format!("the window could not be opened: {e}"), 1);
            #[cfg(target_os = "linux")]
            graphics::advise(&e);
            code
        }
    }
}

/// What the Windows installer runs. These options are for it alone, so `--help` leaves them out.
fn for_the_installer() -> Option<Result<String, String>> {
    match args::of_process().next()?.to_str()? {
        "--register-file-kinds" => Some(notebrace_kinds::register()),
        "--unregister-file-kinds" => Some(notebrace_kinds::unregister()),
        #[cfg(windows)]
        option => path::for_the_installer(option),
        #[cfg(not(windows))]
        _ => None,
    }
}

/// The installer reads from the exit code whether it worked.
fn to_the_installer(done: Result<String, String>) -> ExitCode {
    match done {
        Ok(text) => {
            let _ = writeln!(std::io::stdout(), "{text}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e, 1),
    }
}

fn fail(why: &str, code: u8) -> ExitCode {
    // Unlike `eprintln!`, no panic when nobody reads it.
    let _ = writeln!(std::io::stderr(), "notebrace: {why}");
    #[cfg(windows)]
    on_windows::show_unread(&std::io::stderr(), why, rfd::MessageLevel::Error);
    ExitCode::from(code)
}

fn run(args: Args, settings: &Path, #[cfg(windows)] first_frame: Arc<OnceLock<on_windows::FirstFrame>>) -> eframe::Result {
    let past = state::read();
    let hooks = Arc::new(hooks::Hooks::default());
    let first = past.windows.first().and_then(|(entry, _)| entry.place);
    let mut options =
        eframe::NativeOptions { viewport: window::builder(first, menu::NAME), viewport_hooks: Some(hooks.clone()), ..Default::default() };
    #[cfg(windows)]
    on_windows::choose_graphics(&mut options, |variable| std::env::var_os(variable).is_some());
    // A Mac takes the icon from the bundle, in every size; only the plain program has to set one.
    options.viewport = options.viewport.with_icon(if is_in_bundle() { egui::IconData::default() } else { icon() });
    if in_background() {
        options.viewport = options.viewport.with_active(false);
        stay_behind(&mut options);
    }
    graphics::choose(&mut options);

    // Before the event loop: the file that started the app arrives with its first event.
    let woken = Arc::default();
    let wake = waker(&woken);
    let look = look::Look::start(wake.clone());
    let (intake, sender) = FileIntake::new(wake);
    #[cfg(target_os = "macos")]
    let _events = apple_events::install(sender);
    #[cfg(not(target_os = "macos"))]
    drop(sender);

    let start = app::Start {
        args,
        hooks,
        intake,
        look,
        clipboard: Clipboard::new(SystemClipboard::new()),
        control: true,
        past,
        settings: settings.to_path_buf(),
        background: in_background(),
        wayland: cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some(),
        end,
    };
    let create: eframe::AppCreator<'static> = Box::new(move |cc| {
        #[cfg(windows)]
        if let Some(first) = on_windows::first_frame(cc) {
            let _ = first_frame.set(first);
        }
        let _ = woken.set(cc.egui_ctx.clone());
        Ok(Box::new(app::App::new(&cc.egui_ctx, start)))
    });
    eframe::run_native(menu::NAME, options, create)
}

/// Wakes the app that will be `woken`. What comes before there is one, it finds when it starts.
fn waker(woken: &Arc<OnceLock<egui::Context>>) -> Wake {
    let woken = woken.clone();
    Wake::new(move || {
        if let Some(ctx) = woken.get() {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    })
}

/// How long the system, or a program the app has started, may take to end once it was asked to.
const GOODBYE: Duration = Duration::from_secs(1);

/// Asks the system to end the app. False when its window has to be closed for that.
fn end() -> bool {
    // AppKit does not quit while a dialog hangs on a window, and stops telling the app anything.
    // Nothing is left to lose by then.
    std::thread::spawn(|| {
        std::thread::sleep(GOODBYE);
        std::process::exit(0);
    });
    craft_quit::quit()
}

fn is_in_bundle() -> bool {
    cfg!(target_os = "macos") && std::env::current_exe().is_ok_and(|p| p.ancestors().any(|a| a.extension().is_some_and(|e| e == "app")))
}

fn icon() -> egui::IconData {
    let png: &[u8] = include_bytes!("../../../assets/app-icon/icon-512.png");
    eframe::icon_data::from_png_bytes(png).map_err(|e| log::warn!("the icon cannot be read: {e}")).unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn stay_behind(options: &mut eframe::NativeOptions) {
    use winit::platform::macos::EventLoopBuilderExtMacOS;
    options.event_loop_builder = Some(Box::new(|builder| {
        builder.with_activate_ignoring_other_apps(false);
    }));
}

#[cfg(not(target_os = "macos"))]
fn stay_behind(_options: &mut eframe::NativeOptions) {}
