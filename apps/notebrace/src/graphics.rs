//! The graphics the windows are drawn with.

use eframe::egui_wgpu::WgpuSetup;
use eframe::wgpu;

/// Chooses the graphics chip.
pub fn choose(options: &mut eframe::NativeOptions) {
    let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup else { return };
    if let Some(preference) = default_power_preference(cfg!(windows), |name| std::env::var_os(name).is_some()) {
        setup.power_preference = preference;
    }
    let flags = &mut setup.instance_descriptor.flags;
    *flags = without_slow_checks(*flags, cfg!(all(target_os = "macos", target_arch = "x86_64")));
}

/// Change only an ordinary Windows launch; explicit settings keep their previous behavior.
fn default_power_preference(windows: bool, is_set: impl Fn(&str) -> bool) -> Option<wgpu::PowerPreference> {
    if is_set("WGPU_POWER_PREF") {
        return None;
    }
    // A preference, not a requirement: wgpu can still select another compatible adapter.
    Some(if windows && !is_set("WGPU_BACKEND") && !is_set("WGPU_ADAPTER_NAME") {
        wgpu::PowerPreference::HighPerformance
    } else {
        wgpu::PowerPreference::LowPower
    })
}

/// One of the checks of wgpu costs a long start on the graphics of Intel Macs.
fn without_slow_checks(flags: wgpu::InstanceFlags, intel_mac: bool) -> wgpu::InstanceFlags {
    if intel_mac { flags - wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL } else { flags }
}

/// Starts the app over with OpenGL when the window could not be opened because of `e`. It stays the same
/// process, whose hold on the settings folder ends. Comes back when there is nothing more to try.
#[cfg(target_os = "linux")]
pub fn start_over(e: &eframe::Error) {
    if let Some(mut again) = with_opengl(e) {
        let error = std::os::unix::process::CommandExt::exec(&mut again);
        log::error!("the app could not be started over: {error}");
    }
}

/// What starts this app again, but with OpenGL: the driver that failed with `e` was most likely one for
/// Vulkan or DirectX. `None` when it was not the driver, or when somebody has chosen what to draw with.
#[cfg(any(target_os = "linux", windows))]
pub fn with_opengl(e: &eframe::Error) -> Option<std::process::Command> {
    if !matches!(e, eframe::Error::Wgpu(_)) {
        return None;
    }
    opengl_retry()
}

#[cfg(any(target_os = "linux", windows))]
pub fn opengl_retry() -> Option<std::process::Command> {
    const AGAIN: &str = "NOTEBRACE_RETRY";
    const BACKEND: &str = "WGPU_BACKEND";
    let was_chosen = [AGAIN, BACKEND].into_iter().any(|name| std::env::var_os(name).is_some());
    if was_chosen {
        return None;
    }
    log::warn!("trying again with OpenGL");
    let mut again = std::process::Command::new(std::env::current_exe().ok()?);
    again.args(std::env::args_os().skip(1)).env(BACKEND, "gl").env(AGAIN, "1");
    Some(again)
}

/// Says what helps against `e`. Someone who started the app from a menu does not see its messages, and
/// gets a dialog or else a notice of the desktop.
#[cfg(target_os = "linux")]
pub fn advise(e: &eframe::Error) {
    use std::io::{IsTerminal, Write};
    if !matches!(e, eframe::Error::Wgpu(_)) {
        return;
    }
    let advice = "It needs a driver for Vulkan or OpenGL. On Ubuntu and Debian, try: sudo apt install mesa-vulkan-drivers";
    let mut errors = std::io::stderr();
    let _ = writeln!(errors, "{advice}");
    if errors.is_terminal() || crate::in_background() {
        return;
    }
    let text = format!("NoteBrace could not open its window.\n\n{advice}");
    let shows = |program: &str, args: &[&str]| std::process::Command::new(program).args(args).status().is_ok();
    if !shows("zenity", &["--error", "--no-markup", "--title=NoteBrace", &format!("--text={text}")]) {
        shows("notify-send", &["NoteBrace could not open its window", advice]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_ordinary_windows_launch_prefers_high_performance() {
        for windows in [false, true] {
            let expected = if windows { wgpu::PowerPreference::HighPerformance } else { wgpu::PowerPreference::LowPower };
            assert_eq!(default_power_preference(windows, |_| false), Some(expected));
            for explicit in ["WGPU_BACKEND", "WGPU_ADAPTER_NAME"] {
                assert_eq!(default_power_preference(windows, |name| name == explicit), Some(wgpu::PowerPreference::LowPower));
            }
            assert_eq!(default_power_preference(windows, |name| name == "WGPU_POWER_PREF"), None);
            assert_eq!(default_power_preference(windows, |_| true), None);
        }
    }

    #[test]
    fn only_an_intel_mac_goes_without_the_check_that_is_slow_there() {
        let all = wgpu::InstanceFlags::all();
        assert_eq!(without_slow_checks(all, false), all);
        assert_eq!(all - without_slow_checks(all, true), wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL);
    }
}
