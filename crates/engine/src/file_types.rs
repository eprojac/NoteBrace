//! Which files a double click opens in NoteBrace, for the settings window. The system is asked on
//! threads of their own: it takes its time, and macOS asks the user as well.

use std::collections::{BTreeMap, HashMap};

use notebrace_kinds::{self as kinds, Ability, Opener, Outcome};

use crate::jobs::Done;
use crate::session::Session;

/// The setting with the endings the user added.
pub const OWN: &str = "own_file_types";
/// Stands before the id of a kind where rows are named.
const KIND: &str = "types:";
/// The row for all kinds that nothing speaks against.
pub const COMMON: &str = "types:common";

/// What the system is asked. Tests put their own answers here, so that nothing really changes.
#[derive(Clone, Copy)]
pub struct System {
    pub ability: fn() -> Ability,
    pub opener: fn(&str) -> Opener,
    pub questions: fn(&[String]) -> usize,
    pub make_default: fn(&[String]) -> Result<Outcome, String>,
    pub give_back: fn(&[String]) -> Result<Outcome, String>,
}

impl Default for System {
    fn default() -> Self {
        Self {
            ability: kinds::ability,
            opener: kinds::opener,
            questions: kinds::types_to_change,
            make_default: kinds::make_default,
            give_back: kinds::give_back,
        }
    }
}

/// What the system said.
#[derive(Debug)]
pub struct Answers {
    ability: Ability,
    openers: HashMap<String, Opener>,
    questions: HashMap<String, usize>,
}

#[derive(Default)]
pub struct FileTypes {
    pub system: System,
    /// Nothing until the system was asked.
    answers: Option<Answers>,
    /// The user's endings when it was asked. Nothing when it has to be asked again.
    asked: Option<Vec<String>>,
    looking: bool,
    /// The row whose files change right now.
    busy: Option<String>,
    /// The row that was changed last and what came of it, and whether that is bad news.
    told: Option<(String, String, bool)>,
}

/// Who opens the files of a row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    pub ours: usize,
    pub all: usize,
    /// The other apps, the one with the most endings first.
    pub others: Vec<String>,
    /// How many times macOS asks before it changes them.
    pub questions: usize,
}

impl FileTypes {
    /// The system is asked again when the rows show the next time.
    pub fn look_again(&mut self) {
        self.asked = None;
        self.told = None;
    }

    pub fn ability(&self) -> Option<&Ability> {
        self.answers.as_ref().map(|a| &a.ability)
    }

    pub fn is_busy(&self, row: &str) -> bool {
        self.busy.as_deref() == Some(row)
    }

    pub fn any_busy(&self) -> bool {
        self.busy.is_some()
    }

    /// What came of the last change, when it was about `row`.
    pub fn told(&self, row: &str) -> Option<(&str, bool)> {
        self.told.as_ref().filter(|(id, ..)| id == row).map(|(_, text, bad)| (text.as_str(), *bad))
    }

    pub(crate) fn answered(&mut self, answers: Answers) {
        self.looking = false;
        self.answers = Some(answers);
    }

    pub(crate) fn changed(&mut self, row: String, result: Result<Outcome, String>, on: bool) {
        self.busy = None;
        self.asked = None;
        self.told = Some(match result {
            Ok(outcome) => {
                let bad = outcome.done.is_empty() && !outcome.refused.is_empty();
                (row, in_words(&outcome, on), bad)
            }
            Err(why) => (row, why, true),
        });
    }
}

/// `.rs`, `.toml` and `.md`, but no more than a few of them.
fn list(endings: &[String]) -> String {
    const SHOWN: usize = 6;
    let mut names: Vec<String> = endings.iter().take(SHOWN).map(|e| format!(".{e}")).collect();
    if endings.len() > SHOWN {
        names.push(format!("{} more", endings.len() - SHOWN));
    }
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

/// What came of a change, in sentences.
fn in_words(outcome: &Outcome, on: bool) -> String {
    let mut say = Vec::new();
    if !outcome.done.is_empty() {
        let files = list(&outcome.done);
        say.push(if on { format!("NoteBrace now opens {files}.") } else { format!("NoteBrace no longer opens {files} by itself.") });
    }
    if !outcome.also.is_empty() {
        say.push(format!("Your system counts {} as the same type, so that changed too.", list(&outcome.also)));
    }
    // The same reason is said once for all endings it is about.
    let mut reasons: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (ending, why) in &outcome.refused {
        reasons.entry(why).or_default().push(ending.clone());
    }
    say.extend(reasons.iter().map(|(why, endings)| format!("Not changed: {}. {why}", list(endings))));
    say.extend(outcome.next_step.clone());
    say.join(" ")
}

/// The endings a row of the settings window is about.
pub fn endings(row: &str, own: &[String]) -> Vec<String> {
    if row == OWN {
        return own.to_vec();
    }
    let wanted = |k: &&kinds::Kind| if row == COMMON { k.recommended } else { row.strip_prefix(KIND) == Some(k.id.as_str()) };
    kinds::kinds().iter().filter(wanted).flat_map(|k| k.endings.clone()).collect()
}

/// How the row of a kind is called.
pub fn row_of(kind: &kinds::Kind) -> String {
    format!("{KIND}{}", kind.id)
}

impl Session {
    /// Who opens the files of `row`. The first time this asks the system, and the answer comes later.
    pub fn standing(&mut self, row: &str) -> Option<Standing> {
        let own = &self.prefs.settings.own_file_types;
        if self.file_types.asked.as_ref() != Some(own) && !self.file_types.looking && self.file_types.busy.is_none() {
            self.ask_the_system(own.clone());
        }
        let own = &self.prefs.settings.own_file_types;
        let answers = self.file_types.answers.as_ref()?;
        let endings = endings(row, own);
        let mut apps: HashMap<&str, usize> = HashMap::new();
        let mut standing = Standing { all: endings.len(), questions: answers.questions.get(row).copied().unwrap_or_default(), ..Standing::default() };
        for ending in &endings {
            match answers.openers.get(ending) {
                Some(Opener::Ours) => standing.ours += 1,
                Some(Opener::Other(app)) => *apps.entry(app).or_default() += 1,
                _ => {}
            }
        }
        let mut apps: Vec<_> = apps.into_iter().collect();
        apps.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        standing.others = apps.into_iter().map(|(app, _)| app.to_owned()).collect();
        Some(standing)
    }

    fn ask_the_system(&mut self, own: Vec<String>) {
        self.file_types.looking = true;
        self.file_types.asked = Some(own.clone());
        let system = self.file_types.system;
        self.off_the_window("file types", move || {
            let rows: Vec<String> = kinds::kinds().iter().map(row_of).chain([OWN.to_owned()]).collect();
            let lists = rows.into_iter().map(|row| (endings(&row, &own), row)).collect::<Vec<_>>();
            Done::FileTypes(Answers {
                ability: (system.ability)(),
                openers: lists.iter().flat_map(|(list, _)| list).map(|e| (e.clone(), (system.opener)(e))).collect(),
                questions: lists.iter().map(|(list, row)| (row.clone(), (system.questions)(list))).collect(),
            })
        });
    }

    /// Makes NoteBrace the app that opens the files of `row`, or gives them back to the ones before.
    pub fn take_file_types(&mut self, row: &str, on: bool) {
        let endings = endings(row, &self.prefs.settings.own_file_types);
        self.take_endings(row, endings, on);
    }

    /// The same for some endings. What comes of it is told at `row`.
    pub fn take_endings(&mut self, row: &str, endings: Vec<String>, on: bool) {
        if self.file_types.busy.is_some() || endings.is_empty() {
            return;
        }
        (self.file_types.busy, self.file_types.told) = (Some(row.to_owned()), None);
        let (system, row) = (self.file_types.system, row.to_owned());
        self.off_the_window("file types", move || {
            let result = if on { (system.make_default)(&endings) } else { (system.give_back)(&endings) };
            Done::TookFileTypes { row, result, on }
        });
    }

    fn off_the_window(&self, name: &str, work: impl FnOnce() -> Done + Send + 'static) {
        let (tx, wake) = (self.done.0.clone(), self.wake.clone());
        let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
            let _ = tx.send(work());
            wake();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(list: &[&str]) -> Vec<String> {
        list.iter().map(|e| (*e).to_owned()).collect()
    }

    #[test]
    fn rows_have_their_endings() {
        assert!(endings("types:rust", &[]).contains(&"rs".to_owned()));
        assert_eq!(endings(OWN, &all(&["foo"])), ["foo"]);
        assert!(endings("types:nothing", &all(&["foo"])).is_empty());
        let common = endings(COMMON, &[]);
        assert!(common.contains(&"toml".to_owned()) && !common.contains(&"html".to_owned()));
    }

    #[test]
    fn what_came_of_it_is_said_in_sentences() {
        let outcome = Outcome {
            done: all(&["toml", "ini"]),
            also: all(&["conf"]),
            refused: vec![("env".into(), "You kept the other app.".into()), ("cfg".into(), "You kept the other app.".into())],
            next_step: Some("Right-click others.".into()),
        };
        assert_eq!(
            in_words(&outcome, true),
            "NoteBrace now opens .toml and .ini. Your system counts .conf as the same type, so that changed too. \
             Not changed: .env and .cfg. You kept the other app. Right-click others."
        );
        let many = Outcome { done: all(&["a", "b", "c", "d", "e", "f", "g", "h"]), ..Outcome::default() };
        assert_eq!(in_words(&many, false), "NoteBrace no longer opens .a, .b, .c, .d, .e, .f and 2 more by itself.");
    }
}
