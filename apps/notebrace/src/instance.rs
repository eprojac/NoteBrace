//! One app for one settings folder: a second start hands its files to the first.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use notebrace_cli::args::Args;
use notebrace_cli::client::Client;

/// Held for as long as the app runs.
pub struct Only {
    _lock: File,
}

/// `None` when another app has the folder.
pub fn claim(settings: &Path) -> Result<Option<Only>, String> {
    let file = File::options().create(true).truncate(false).write(true).open(settings.join("running.lock")).map_err(|e| e.to_string())?;
    let locked = file.try_lock();
    held(file, locked)
}

/// What came of locking `file`. Some network drives cannot tell.
fn held(file: File, locked: Result<(), TryLockError>) -> Result<Option<Only>, String> {
    match locked {
        Ok(()) => Ok(Some(Only { _lock: file })),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e.to_string()),
    }
}

/// What a start leads to.
pub enum Turn {
    /// This is the app, which has the folder if that could be found out.
    Run(Option<Only>),
    /// The app that runs already was asked to open the files.
    HandedOver(Result<(), String>),
}

/// How long the app that runs may take to answer, or to end.
pub const PATIENCE: Duration = Duration::from_secs(20);

/// Takes the folder, or has the app that has it open what `args` asks for.
pub fn take_turn(args: &Args, settings: &Path, patience: Duration) -> Turn {
    let end = Instant::now() + patience;
    loop {
        match claim(settings) {
            Ok(Some(only)) => return Turn::Run(Some(only)),
            Ok(None) => {}
            Err(e) => {
                log::warn!("cannot tell whether NoteBrace runs already: {e}");
                return Turn::Run(None);
            }
        }
        // It may have only just started, or be on its way out: then the folder is free soon.
        if let Some(mut app) = Client::connect(settings) {
            let answer = app.call("open", args.clone().absolute().open_params(None)).map(drop);
            if !app.is_gone() {
                return Turn::HandedOver(answer);
            }
        }
        if Instant::now() >= end {
            return Turn::HandedOver(Err("NoteBrace runs already but does not answer".into()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_gets_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let first = claim(dir.path()).unwrap();
        assert!(first.is_some());
        assert!(claim(dir.path()).unwrap().is_none());
        drop(first);
        assert!(claim(dir.path()).unwrap().is_some());
    }

    #[test]
    fn a_folder_that_cannot_be_held_does_not_keep_the_app_from_running() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(take_turn(&Args::default(), &dir.path().join("missing"), PATIENCE), Turn::Run(None)));
        let file = File::create(dir.path().join("running.lock")).unwrap();
        let refused = held(file, Err(TryLockError::Error(std::io::ErrorKind::Unsupported.into())));
        assert_eq!(refused.err().as_deref(), Some("unsupported"));
    }

    #[test]
    fn an_app_that_does_not_answer_is_not_waited_for_for_ever() {
        let dir = tempfile::tempdir().unwrap();
        let _running = claim(dir.path()).unwrap();
        let Turn::HandedOver(Err(why)) = take_turn(&Args::default(), dir.path(), Duration::ZERO) else { panic!("it does not have the folder") };
        assert_eq!(why, "NoteBrace runs already but does not answer");
    }

    #[test]
    fn an_app_that_ends_while_it_is_asked_is_not_handed_the_files() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::{Ipv4Addr, TcpListener};

        let dir = tempfile::tempdir().unwrap();
        let _running = claim(dir.path()).unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let token = notebrace_files::control_key::new_token();
        notebrace_files::control_key::write(&notebrace_files::control_key::key_path(dir.path(), port), &token).unwrap();
        // It takes the key, and ends before it answers what comes next.
        let app = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            lines.read_line(&mut line).unwrap();
            (&stream).write_all(b"{\"id\": 1, \"ok\": true}\n").unwrap();
            line.clear();
            lines.read_line(&mut line).unwrap();
            line
        });
        let Turn::HandedOver(Err(why)) = take_turn(&Args::default(), dir.path(), Duration::ZERO) else { panic!("it was not handed over") };
        assert_eq!(why, "NoteBrace runs already but does not answer");
        assert!(app.join().unwrap().contains(r#""method":"open""#));
    }

    #[test]
    fn a_start_while_the_last_app_ends_becomes_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let ending = claim(dir.path()).unwrap();
        let end = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(ending);
        });
        assert!(matches!(take_turn(&Args::default(), dir.path(), PATIENCE), Turn::Run(Some(_))));
        end.join().unwrap();
    }
}
