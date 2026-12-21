//! What the installer asks for on Windows, in the real registry of this user.
#![cfg(windows)]

use windows_registry::CURRENT_USER;

/// What an installed NoteBrace has, too: where there is one, this would take it away. So it runs only where
/// `NOTEBRACE_FRESH_COMPUTER` says that the computer is made for this one run, as those of GitHub are.
#[test]
fn the_installer_lists_notebrace_and_takes_it_out_again() {
    if std::env::var_os("NOTEBRACE_FRESH_COMPUTER").is_none() {
        eprintln!("left out: it changes which apps Windows offers, and NOTEBRACE_FRESH_COMPUTER is not set");
        return;
    }
    let menu = || CURRENT_USER.open(r"Software\Classes\*\shell\NoteBrace\command").and_then(|key| key.get_string("")).ok();
    assert_eq!(menu(), None, "NoteBrace is installed here");
    let said = notebrace_kinds::register().unwrap();
    assert!(menu().unwrap().contains(&*std::env::current_exe().unwrap().to_string_lossy()));
    assert_eq!(said, "NoteBrace is listed under Open with.");
    assert_eq!(notebrace_kinds::unregister().unwrap(), "NoteBrace is no longer listed under Open with.");
    assert_eq!(menu(), None);
}
