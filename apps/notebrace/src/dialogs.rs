//! File dialogs on Linux: those of craft-dialogs, except for saving. There it shows `main` for
//! `main.rs`, because it puts the ending back from the file type that was picked. An editor has no list
//! of types to pick from, so the dialog for saving is asked for here, with the whole name. It is shown
//! by the desktop portal, which also asks before another file is replaced.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use craft_dialogs::{Answer, FileDialog, Kind, Wake};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};

/// Nobody closes a dialog so soon after it was asked for: it was never shown.
const TOO_QUICK: Duration = Duration::from_millis(300);

/// Used like [`craft_dialogs::Dialogs`], which the other systems use as it is.
pub struct Dialogs<T> {
    others: craft_dialogs::Dialogs<T>,
    saves: VecDeque<(FileDialog, T)>,
    /// The dialog for saving that is on screen.
    open: Option<(T, Receiver<Answer>)>,
    wake: Wake,
}

impl<T> Dialogs<T> {
    pub fn new(wake: Wake) -> Self {
        Self { others: craft_dialogs::Dialogs::new(wake.clone()), saves: VecDeque::new(), open: None, wake }
    }

    pub fn ask(&mut self, dialog: FileDialog, then: T) {
        if dialog.kind == Kind::Save {
            self.saves.push_back((dialog, then));
            self.wake.wake();
        } else {
            self.others.ask(dialog, then);
        }
    }

    /// Shows the next dialog, one at a time.
    pub fn show_pending<W: HasWindowHandle + HasDisplayHandle>(&mut self, parent: Option<&W>) {
        if self.open.is_some() {
            return;
        }
        if !self.others.is_open()
            && let Some((dialog, then)) = self.saves.pop_front()
        {
            let dialog = native(dialog);
            let attached = parent.map(|window| dialog.clone().set_parent(window));
            let (send, answer) = mpsc::channel();
            let wake = self.wake.clone();
            std::thread::spawn(move || {
                // Some portals refuse one that hangs on a window.
                let _ = send.send(save(attached.into_iter().chain([dialog]).map(|dialog| || dialog.save_file())));
                wake.wake();
            });
            self.open = Some((then, answer));
            return;
        }
        self.others.show_pending(parent);
    }

    pub fn take_answers(&mut self) -> Vec<(T, Answer)> {
        let mut answers = self.others.take_answers();
        let answer = match self.open.as_ref().map(|(_, answer)| answer.try_recv()) {
            Some(Ok(answer)) => answer,
            Some(Err(TryRecvError::Disconnected)) => Answer::Unavailable("it stopped without an answer".into()),
            Some(Err(TryRecvError::Empty)) | None => return answers,
        };
        answers.extend(self.open.take().map(|(then, _)| (then, answer)));
        answers
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some() || self.others.is_open()
    }
}

fn native(dialog: FileDialog) -> rfd::FileDialog {
    let native = rfd::FileDialog::new().set_title(dialog.title.unwrap_or_default()).set_file_name(dialog.file_name.unwrap_or_default());
    match dialog.directory {
        Some(folder) => native.set_directory(folder),
        None => native,
    }
}

/// Shows the first of `dialogs` that can be shown, and waits until it is closed.
fn save(dialogs: impl Iterator<Item = impl FnOnce() -> Option<PathBuf>>) -> Answer {
    for show in dialogs {
        let asked = Instant::now();
        match show() {
            Some(path) => return Answer::Saved { path, filter: None },
            None if asked.elapsed() < TOO_QUICK => {}
            None => return Answer::Cancelled,
        }
    }
    Answer::Unavailable("neither the desktop portal nor zenity could show one".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    impl<T> Dialogs<T> {
        /// One is on the screen for `then`, until the test sends its answer.
        pub fn pretend(then: T) -> (mpsc::Sender<Answer>, Self) {
            let (send, answer) = mpsc::channel();
            (send, Self { open: Some((then, answer)), ..Self::new(Wake::new(|| {})) })
        }
    }

    #[test]
    fn a_dialog_that_was_never_on_the_screen_is_not_taken_for_a_no() {
        type Show = fn() -> Option<PathBuf>;
        let fails: Show = || None;
        let declined: Show = || {
            std::thread::sleep(TOO_QUICK);
            None
        };
        let chosen: Show = || Some("/work/a.txt".into());
        let shown = |dialogs: [Show; 2]| save(dialogs.into_iter());
        assert_eq!(shown([fails, chosen]), Answer::Saved { path: "/work/a.txt".into(), filter: None });
        assert_eq!(shown([declined, chosen]), Answer::Cancelled);
        assert!(matches!(shown([fails, fails]), Answer::Unavailable(_)));
    }

    #[test]
    fn a_dialog_that_fails_is_not_waited_for_for_ever() {
        let (send, mut dialogs) = Dialogs::pretend("the text");
        assert!(dialogs.take_answers().is_empty() && dialogs.is_open());
        drop(send);
        assert_eq!(dialogs.take_answers(), [("the text", Answer::Unavailable("it stopped without an answer".into()))]);
        assert!(!dialogs.is_open());
    }
}
