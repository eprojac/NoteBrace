//! What each system calls its own things.

/// Showing a file in the program that manages files.
pub const REVEAL: &str = if cfg!(target_os = "macos") {
    "Show in Finder"
} else if cfg!(windows) {
    "Show in File Explorer"
} else {
    "Show in File Manager"
};

/// Where deleted files go.
pub const TRASH: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };
pub const MOVE_TO_TRASH: &str = if cfg!(windows) { "Move to Recycle Bin" } else { "Move to Trash" };
