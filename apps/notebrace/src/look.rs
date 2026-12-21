//! Whether the desktop is in dark mode. The window library tells on a Mac and on Windows; on Linux the
//! desktop portal is asked.

#[cfg(target_os = "linux")]
use craft_platform::appearance::{Theme, Watcher};

pub struct Look {
    #[cfg(target_os = "linux")]
    watcher: Option<Watcher>,
}

impl Look {
    /// Starts to ask, and runs `wake` whenever the answer changes.
    pub fn start(wake: craft_host::Wake) -> Look {
        #[cfg(target_os = "linux")]
        let look = Look { watcher: Watcher::start(move || wake.wake()) };
        #[cfg(not(target_os = "linux"))]
        let look = {
            drop(wake);
            Look {}
        };
        look
    }

    /// Gives the portal a moment for its first answer: a dark desktop should not see a light window
    /// first.
    pub fn wait(&self) {
        #[cfg(target_os = "linux")]
        if let Some(watcher) = &self.watcher {
            watcher.wait_first(std::time::Duration::from_millis(250));
        }
    }

    /// `None` where the window library knows. A light desktop says that it has no preference, and one
    /// without a portal says nothing, so on Linux no answer means light.
    pub fn is_dark(&self) -> Option<bool> {
        #[cfg(target_os = "linux")]
        let dark = Some(self.watcher.as_ref().and_then(Watcher::current) == Some(Theme::Dark));
        #[cfg(not(target_os = "linux"))]
        let dark = None;
        dark
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Look {
        /// On a desktop that tells nothing.
        pub fn unknown() -> Look {
            Look {
                #[cfg(target_os = "linux")]
                watcher: None,
            }
        }
    }

    #[test]
    fn a_desktop_that_tells_nothing_is_light_on_linux_and_left_to_the_window_library_elsewhere() {
        assert_eq!(Look::unknown().is_dark(), cfg!(target_os = "linux").then_some(false));
    }
}
