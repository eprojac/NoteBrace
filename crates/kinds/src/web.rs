//! In a browser page: the page, not NoteBrace, decides which files it opens.

use crate::{Ability, Opener, Outcome};

const WHY: &str = "A web page cannot change which app opens files: install NoteBrace for that.";

pub(crate) fn opener(_ending: &str) -> Opener {
    Opener::Unknown
}

pub(crate) fn types_to_change(_endings: &[String]) -> usize {
    0
}

pub(crate) fn ability() -> Ability {
    Ability::No(WHY.to_owned())
}

pub(crate) fn make_default(_endings: &[String]) -> Result<Outcome, String> {
    Err(WHY.to_owned())
}

pub(crate) fn give_back(_endings: &[String]) -> Result<Outcome, String> {
    Err(WHY.to_owned())
}
