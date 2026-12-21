//! What a program for Windows does differently when it starts.

use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use craft_platform::logs::crash;
use eframe::egui_wgpu::WgpuSetup;
use eframe::wgpu::{Backend, Backends, Dx12Compiler};
use notebrace_files::dirs;
use rfd::{MessageDialog, MessageLevel};

/// Shows `text` in a window when `stream`, where it was printed, leads nowhere: a program with windows
/// has no console.
pub fn show_unread(stream: &impl AsRawHandle, text: &str, level: MessageLevel) {
    let is_read = !stream.as_raw_handle().is_null();
    unread(is_read || crate::in_background(), text, level).map(MessageDialog::show);
}

/// The window for `text`. A script that reads what is printed is not kept waiting by one.
fn unread(is_read: bool, text: &str, level: MessageLevel) -> Option<MessageDialog> {
    (!is_read).then(|| MessageDialog::new().set_level(level).set_title(crate::menu::NAME).set_description(text))
}

/// Leaves the folder the app was started in for the one of `own`, the program. Explorer starts it in the
/// folder of the file that was opened, where a library planted beside the file would be found, and which
/// could not be deleted as long as the app runs. Returns the folder that was left.
pub fn leave_start_folder(settings: &Path, own: io::Result<PathBuf>) -> PathBuf {
    let start = std::env::current_dir().unwrap_or_default();
    // They may have been given relative to the folder that is left.
    dirs::set_root(settings.to_path_buf());
    let moved = own.and_then(|own| own.parent().map_or(Ok(()), std::env::set_current_dir));
    if let Err(e) = moved {
        log::warn!("the app stays in the folder it was started in: {e}");
    }
    start
}

/// Starts the app over with OpenGL when the window could not be opened because of `e`, in the folder
/// `start`, which names in its arguments may be relative to. False when there is nothing more to try.
pub fn start_over(e: &eframe::Error, start: &Path) -> bool {
    restart_with(crate::graphics::with_opengl(e), start)
}

/// Starts `again`, if there is one, in `start`. False when there is none or it does not start.
fn restart_with(again: Option<std::process::Command>, start: &Path) -> bool {
    let Some(mut again) = again else { return false };
    let started = again.current_dir(start).spawn();
    started.inspect_err(|e| log::error!("the app could not be started over: {e}")).is_ok()
}

/// The graphics backend used for the first frame; no fallback to the same backend.
pub struct FirstFrame {
    backend: Backend,
    since: Instant,
}

pub fn first_frame(cc: &eframe::CreationContext<'_>) -> Option<FirstFrame> {
    let info = cc.wgpu_render_state.as_ref()?.adapter.get_info();
    log::info!("graphics: {:?}, {}", info.backend, info.name);
    Some(FirstFrame { backend: info.backend, since: Instant::now() })
}

/// A narrow workaround for a wgpu validation panic during the first presentation, not a handler for
/// arbitrary panics or for a failure later in an editing session. The original crash is still logged.
fn can_retry_surface(message: &str, backend: Backend, elapsed: Duration) -> bool {
    backend == Backend::Dx12
        && elapsed <= Duration::from_secs(15)
        && message.starts_with("wgpu error: Validation Error")
        && message.contains("In Surface::get_current_texture_view")
        && message.contains("Surface is not configured for presentation")
}

/// Recover only from the known initial DirectX presentation panic. Release the profile before
/// spawning, without clearing its files or rebuilding the event loop in this process.
pub fn run_with_recovery<T>(
    only: &mut Option<T>,
    first: &OnceLock<Option<FirstFrame>>,
    start: &Path,
    run: impl FnOnce() -> eframe::Result,
    command: impl FnOnce() -> Option<Command>,
) -> eframe::Result {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        Ok(result) => result,
        Err(payload) => {
            drop(only.take());
            let message = crash::Panicked::of(&*payload).message;
            let retry = first.get().and_then(Option::as_ref).is_some_and(|f| can_retry_surface(&message, f.backend, f.since.elapsed()));
            if retry && restart_with(command(), start) {
                return Ok(());
            }
            std::panic::resume_unwind(payload)
        }
    }
}

/// Draws with the DirectX of the system and the compiler that comes with it, instead of looking for a
/// newer one by its name. The variables of wgpu, when one `is_set`, still choose something else.
pub fn choose_graphics(options: &mut eframe::NativeOptions, is_set: fn(&str) -> bool) {
    let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup else { return };
    if !is_set("WGPU_DX12_COMPILER") {
        setup.instance_descriptor.backend_options.dx12.shader_compiler = Dx12Compiler::Fxc;
    }
    if !is_set("WGPU_BACKEND") {
        setup.instance_descriptor.backends = Backends::DX12 | Backends::GL;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directx_presentation_panic_can_retry_only_at_startup() {
        let surface =
            "wgpu error: Validation Error\n\nCaused by:\n  In Surface::get_current_texture_view\n    Surface is not configured for presentation";
        assert!(can_retry_surface(surface, Backend::Dx12, Duration::from_secs(6)));
        assert!(!can_retry_surface(surface, Backend::Gl, Duration::from_secs(1)));
        assert!(!can_retry_surface(surface, Backend::Dx12, Duration::from_secs(16)));
        assert!(!can_retry_surface("out of memory", Backend::Dx12, Duration::ZERO));
        assert!(!can_retry_surface("Surface is not configured for presentation", Backend::Dx12, Duration::ZERO));
    }

    #[test]
    fn only_that_panic_at_startup_starts_the_app_over_and_the_profile_is_let_go_first() {
        use std::cell::Cell;
        use std::rc::Rc;
        const SURFACE: &str =
            "wgpu error: Validation Error\n\nCaused by:\n  In Surface::get_current_texture_view\n    Surface is not configured for presentation";
        let scratch = crate::tests::Home::new();
        let cmd = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap().join("System32").join("cmd.exe");
        for (message, backend, restart, ends_well) in [
            (SURFACE, Some(Backend::Dx12), Some(true), true),
            (SURFACE, Some(Backend::Dx12), Some(false), false),
            (SURFACE, Some(Backend::Dx12), None, false),
            (SURFACE, Some(Backend::Gl), Some(true), false),
            (SURFACE, None, Some(true), false),
            ("out of memory", Some(Backend::Dx12), Some(true), false),
        ] {
            let first = OnceLock::from(backend.map(|backend| FirstFrame { backend, since: Instant::now() }));
            let held = Rc::new(());
            let mut only = Some(Rc::clone(&held));
            let asked = Cell::new(false);
            let command = || {
                assert!(!asked.replace(true), "asked once");
                assert_eq!(Rc::strong_count(&held), 1, "the profile is let go before the app starts over");
                restart.map(|works| {
                    if works {
                        let mut child = Command::new(&cmd);
                        child.args(["/D", "/C", "exit", "0"]);
                        child
                    } else {
                        Command::new(scratch.path().join("missing.exe"))
                    }
                })
            };
            let run = || std::panic::resume_unwind(Box::new(message.to_owned()));
            let came = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_with_recovery(&mut only, &first, scratch.path(), run, command)));
            match came {
                Ok(outcome) => assert!(ends_well && outcome.is_ok(), "{message}"),
                Err(payload) => {
                    assert!(!ends_well, "{message}");
                    assert_eq!(payload.downcast_ref::<String>().map(String::as_str), Some(message), "the same panic goes on");
                }
            }
            assert_eq!(asked.get(), backend == Some(Backend::Dx12) && message == SURFACE);
            assert_eq!(Rc::strong_count(&held), 1);
        }
    }

    #[test]
    fn a_normal_return_keeps_the_profile_and_never_restarts() {
        let mut only = Some(());
        let no_start = || panic!("a normal return never restarts");
        assert!(run_with_recovery(&mut only, &OnceLock::new(), Path::new("."), || Ok(()), no_start).is_ok());
        assert!(only.is_some());
    }

    #[test]
    fn a_message_is_shown_only_to_somebody_who_would_not_see_it() {
        assert!(unread(false, "done", MessageLevel::Info).is_some());
        assert!(unread(true, "done", MessageLevel::Info).is_none());
    }

    #[test]
    fn an_app_that_does_not_know_its_own_folder_stays_where_it_is() {
        let home = crate::tests::Home::new();
        let (before, settings) = (std::env::current_dir().unwrap(), home.path().join("settings"));
        assert_eq!(leave_start_folder(&settings, Err(io::ErrorKind::NotFound.into())), before);
        assert_eq!((std::env::current_dir().unwrap(), dirs::settings()), (before, settings));
    }

    #[test]
    fn directx_comes_with_the_compiler_of_the_system_unless_somebody_chose() {
        let chosen = |is_set| {
            let mut options = eframe::NativeOptions::default();
            choose_graphics(&mut options, is_set);
            let WgpuSetup::CreateNew(setup) = options.wgpu_options.wgpu_setup else { panic!("the app makes its own") };
            let compiler = setup.instance_descriptor.backend_options.dx12.shader_compiler;
            (setup.instance_descriptor.backends, matches!(compiler, Dx12Compiler::Fxc))
        };
        let WgpuSetup::CreateNew(plain) = eframe::NativeOptions::default().wgpu_options.wgpu_setup else { panic!("the app makes its own") };
        assert_eq!(chosen(|_| false), (Backends::DX12 | Backends::GL, true));
        assert_eq!(chosen(|variable| variable == "WGPU_BACKEND"), (plain.instance_descriptor.backends, true));
        assert_eq!(chosen(|variable| variable == "WGPU_DX12_COMPILER").0, Backends::DX12 | Backends::GL);
    }
}
