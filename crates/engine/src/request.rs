//! What the engine asks of the front end.

use std::path::PathBuf;

use crate::view::ViewId;

/// What the overlay at the top of the window lists.
#[derive(Clone, PartialEq, Debug)]
pub enum PaletteKind {
    Commands,
    /// Files, symbols, lines and words, with the text already typed.
    ByName(String),
    ProjectSymbols,
    /// Places to choose from, found already.
    Places {
        title: String,
        places: Vec<crate::symbols::Place>,
    },
    Language,
    Theme,
    KeyScheme,
    Encoding {
        save: bool,
    },
    Builds,
    Snippets,
    ClipboardHistory,
    Recent,
}

/// The panel at the bottom of the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    Find,
    Replace,
    Files,
    Live,
    Output,
}

impl Panel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Find => "find",
            Self::Replace => "replace",
            Self::Files => "files",
            Self::Live => "live",
            Self::Output => "output",
        }
    }
    pub fn by_name(name: &str) -> Option<Self> {
        [Self::Find, Self::Replace, Self::Files, Self::Live, Self::Output].into_iter().find(|p| p.name() == name)
    }
}

/// A tab on its way to a window of its own.
#[derive(Clone, Debug)]
pub struct Moved(pub std::sync::Arc<crate::unsaved::Saved>);

impl PartialEq for Moved {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Request {
    /// Put this on the system clipboard.
    SetClipboard(String),
    OpenFiles,
    OpenFolder {
        add: bool,
    },
    SaveAs(ViewId),
    SaveProjectAs,
    OpenProject,
    /// Ask about unsaved text, then close with `force`.
    ConfirmClose {
        views: Vec<ViewId>,
        then: AfterClose,
    },
    /// Ask whether to delete.
    ConfirmDelete(PathBuf),
    /// The file is not what this text came from: ask before writing over it.
    ConfirmOverwrite(ViewId),
    /// Saving loses what could not be read. `file.save` goes on once the document is not `lossy`.
    ConfirmLossy(ViewId),
    /// Ask before Replace in Files writes.
    ConfirmReplace {
        matches: usize,
        files: usize,
        /// There are so many matches that the search ended before the last file.
        more: bool,
    },
    /// Put the keyboard in the open panel's first field and select its text.
    FocusPanel,
    /// Type into a one-line prompt; the text comes back as `param` of `command`, and `file` as `path`. That
    /// is the file it is about: another tab may be in front by the time it is answered.
    Prompt {
        title: String,
        value: String,
        command: &'static str,
        param: &'static str,
        file: Option<PathBuf>,
    },
    FocusEditor,
    /// Back to what had the keyboard before a question or a list came up.
    FocusBack,
    FocusSideBar,
    /// Scroll the side bar to this file. Its folders are open already.
    RevealInSideBar(PathBuf),
    FullScreen,
    NewWindow,
    /// Open a window with this tab. Its text has left the window that asks.
    TabToNewWindow(Moved),
    CloseWindow,
    Quit,
    About,
    /// Shown for a while in the status bar; failures stay longer.
    Message {
        text: String,
        bad: bool,
    },
    /// Show `path` in Finder.
    Reveal(PathBuf),
    /// Colours, fonts or keys may be different now.
    SettingsChanged,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AfterClose {
    Nothing,
    CloseWindow,
    Quit,
}
