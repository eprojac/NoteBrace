//! The folder for the settings as a link to another one, as people have it who keep them in a repository.
#![cfg(unix)]
mod common;

use common::{Ed, home};
use notebrace_engine::files::dirs;
use notebrace_engine::prefs;
use serde_json::json;

#[test]
fn settings_behind_a_link_are_followed_like_others() {
    let home = home();
    // The folder itself is a link, or the one it stands in.
    for (root, link) in [("own", "own/User"), ("linked", "linked")] {
        let kept = home.join(format!("kept for {root}"));
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::create_dir_all(home.join(link).parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&kept, home.join(link)).unwrap();
        dirs::set_root(home.join(root));
        dirs::create().unwrap();
        let mut ed = Ed::empty();
        ed.s.watch();
        // Another program writes to them, and then they are changed here.
        std::fs::write(prefs::settings_file(), "{\"indent_width\": 7}").unwrap();
        ed.wait(|s| s.settings().indent_width == 7);
        ed.run("file.open", json!({"path": prefs::settings_file()})).cmd("select.all");
        ed.run("edit.paste", json!({"text": "{\"indent_width\": 3}"})).cmd("file.save");
        assert_eq!(ed.s.settings().indent_width, 3, "{link}");
        assert!(home.join(link).is_symlink() && std::fs::read_dir(&kept).unwrap().next().is_some());
    }
}
