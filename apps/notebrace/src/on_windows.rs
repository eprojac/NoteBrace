//! What a program for Windows does differently when it starts.

use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use eframe::egui_wgpu::WgpuSetup;
use eframe::wgpu::{Backends, Dx12Compiler};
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
    let Some(mut again) = crate::graphics::with_opengl(e) else { return false };
    let started = again.current_dir(start).spawn();
    started.inspect_err(|e| log::error!("the app could not be started over: {e}")).is_ok()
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
