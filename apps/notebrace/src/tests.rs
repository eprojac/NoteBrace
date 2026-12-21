//! What the tests inside the program share.

use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};

use notebrace_files::dirs;

/// A settings folder for one test. The whole process has only one at a time, so the next test waits
/// until this one is done.
pub struct Home {
    dir: tempfile::TempDir,
    _turn: MutexGuard<'static, ()>,
}

impl Home {
    pub fn new() -> Home {
        static TURN: Mutex<()> = Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        dirs::set_root(dir.path().to_path_buf());
        dirs::create().unwrap();
        Home { dir, _turn: turn }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }
}

#[test]
fn the_installer_learns_whether_it_worked() {
    assert_eq!(crate::to_the_installer(Ok("done".into())), ExitCode::SUCCESS);
    assert_eq!(crate::to_the_installer(Err("the registry is locked".into())), ExitCode::from(1));
}

#[test]
fn news_of_the_system_wake_the_app_as_soon_as_there_is_one() {
    let (app, (send, woken)) = (Arc::default(), mpsc::channel());
    let wake = crate::waker(&app);
    wake.wake();
    let ctx = egui::Context::default();
    ctx.set_request_repaint_callback(move |asked| send.send(asked.viewport_id).unwrap());
    app.set(ctx).unwrap();
    assert!(woken.try_recv().is_err(), "there was no app yet");
    wake.wake();
    assert_eq!(woken.try_recv(), Ok(egui::ViewportId::ROOT));
}
