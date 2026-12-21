//! The pages of the settings window: every setting once, under the words people know it by.

use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::Value;

use crate::{Platform, jsonc};

const TEXT: &str = include_str!("../data/pages.jsonc");

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub id: String,
    pub title: String,
    pub detail: String,
    /// A piece of text stands on top and shows what the settings do.
    #[serde(default)]
    pub sample: bool,
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    /// Empty when the page has no need for one.
    pub title: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// The name in the settings file. Empty for a row that runs a command.
    #[serde(default)]
    pub setting: String,
    /// The command behind the button of a row without a setting.
    #[serde(default)]
    pub run: String,
    #[serde(default)]
    pub button: String,
    pub title: String,
    pub detail: String,
    /// What else people call it, with commas between.
    pub words: String,
    /// The values there are, and what each is called.
    #[serde(default)]
    pub choices: Vec<(Value, String)>,
    /// What one click adds to the number shown.
    #[serde(default = "one")]
    pub step: f64,
    #[serde(default)]
    pub unit: String,
    /// The number in the settings file is the one shown times this.
    #[serde(default = "one")]
    pub scale: f64,
    #[serde(default)]
    pub look: Look,
    /// The setting that has to be on for this one to do anything, or `name=value` for one of its values.
    #[serde(default)]
    pub needs: String,
    /// The kind of system it is for, when not for all.
    #[serde(default)]
    pub only: String,
}

/// A control made for one kind of setting. The others get one by the type of their value.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    #[default]
    Plain,
    Theme,
    Schemes,
    Font,
    Caret,
    Encoding,
    Dictionary,
    Languages,
    Types,
    Commands,
    Keys,
}

fn one() -> f64 {
    1.0
}

impl Row {
    /// Names the row among all others.
    pub fn id(&self) -> &str {
        if self.setting.is_empty() { &self.run } else { &self.setting }
    }

    /// What this one waits for before it does anything: a setting and the value it has to have.
    pub fn needed(&self) -> Option<(&str, Value)> {
        match self.needs.split_once('=') {
            Some((name, value)) => Some((name, value.into())),
            None => (!self.needs.is_empty()).then_some((self.needs.as_str(), Value::Bool(true))),
        }
    }

    /// Whether the system has what the row is about.
    pub fn is_for(&self, platform: Platform) -> bool {
        self.only != "window menu" || platform != Platform::Mac
    }
}

/// Every page, in the order the window lists them.
pub fn pages() -> &'static [Page] {
    static PAGES: LazyLock<Vec<Page>> = LazyLock::new(|| {
        let read = jsonc::read(TEXT).ok().and_then(|file| file.root).and_then(|root| serde_json::from_value(root.to_value()).ok());
        read.unwrap_or_default()
    });
    &PAGES
}

/// The row with this [`Row::id`], and its page.
pub fn find(id: &str) -> Option<(&'static Page, &'static Row)> {
    pages().iter().find_map(|page| page.groups.iter().flat_map(|g| &g.rows).find(|r| r.id() == id).map(|row| (page, row)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;
    use serde_json::json;
    use std::collections::HashSet;

    fn rows() -> impl Iterator<Item = &'static Row> {
        pages().iter().flat_map(|p| &p.groups).flat_map(|g| &g.rows)
    }

    #[test]
    fn every_setting_has_one_row() {
        let there: Vec<&str> = rows().filter(|r| r.run.is_empty()).map(Row::id).collect();
        assert_eq!(there.iter().collect::<HashSet<_>>().len(), there.len(), "one is there twice");
        assert_eq!(there.into_iter().collect::<HashSet<_>>(), Settings::NAMES.iter().copied().collect());
        assert!(rows().all(|r| r.setting.is_empty() != r.run.is_empty() && r.run.is_empty() == r.button.is_empty()));
        let ids: HashSet<&str> = pages().iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids.len(), pages().len());
    }

    /// A row offers what the setting takes, all of it, and nothing else.
    #[test]
    fn rows_fit_their_settings() {
        for row in rows().filter(|r| r.run.is_empty()) {
            let name = row.setting.as_str();
            let usual = Settings::default().get(name).unwrap();
            let takes = |value: Value| Settings::from_layers(&[&json!({name: value})]).1.is_empty();
            let listed = usual.is_array();
            let choices: Vec<&Value> = row.choices.iter().map(|(v, _)| v).collect();
            for choice in &choices {
                assert!(takes(if listed { json!([choice]) } else { (*choice).clone() }), "{name} does not take {choice}");
            }
            // What it says about a wrong word names all the right ones.
            let wrong = Settings::from_layers(&[&json!({name: if listed { json!(["?"]) } else { json!("?") }})]).1.concat();
            if let Some((_, words)) = wrong.split_once("one of ") {
                let words = words.split(", but").next().unwrap().split('"').skip(1).step_by(2);
                words.for_each(|word| assert!(choices.contains(&&json!(word)), "{name} does not offer {word}"));
            }
            if !choices.is_empty() && !listed {
                assert!(choices.contains(&&usual), "{name}: the usual value is not among the choices");
            }
            assert_eq!(Settings::range(name).is_some() || !row.unit.is_empty(), usual.is_number(), "{name}: a number has a range or a unit");
            if let Some((other, value)) = row.needed() {
                let wrong = Settings::from_layers(&[&json!({other: value})]).1;
                assert!(wrong.is_empty() && find(other).is_some(), "{name} needs {}: {wrong:?}", row.needs);
            }
            assert!(row.step > 0.0 && row.scale > 0.0);
        }
    }

    #[test]
    fn rows_read_well() {
        for row in rows() {
            assert!(!row.title.is_empty() && !row.title.ends_with('.'), "{}", row.title);
            assert!(row.detail.ends_with('.') && row.detail.chars().count() <= 130, "{}: {}", row.id(), row.detail);
            assert!(!row.words.is_empty() && !row.words.contains(",,"), "{}", row.id());
        }
        assert!(find("menu_bar").is_some_and(|(_, r)| !r.is_for(Platform::Mac) && r.is_for(Platform::Linux)));
        assert_eq!(find("text_size").map(|(p, _)| p.id.as_str()), Some("text"));
        assert!(find("nothing").is_none());
    }
}
