//! Which files a double click opens here. The answers of the system are made up, so that nothing on this
//! computer is asked or changed.
mod common;

use std::time::{Duration, Instant};

use common::Ed;
use notebrace_engine::Session;
use notebrace_engine::file_types::{COMMON, OWN, Standing, System};
use notebrace_kinds::{Ability, Opener, Outcome};
use serde_json::json;

fn answers() -> System {
    System {
        ability: || Ability::Direct,
        opener: |ending| match ending {
            "rs" | "foo" => Opener::Ours,
            "toml" | "md" => Opener::Other("Notes".into()),
            "json" => Opener::Other("Pages".into()),
            _ => Opener::Nobody,
        },
        questions: |endings| endings.iter().filter(|e| ["toml", "md", "json", "bar"].contains(&e.as_str())).count(),
        make_default: |endings| match endings {
            [one] if one == "env" => Ok(Outcome { refused: vec![("env".into(), "You kept the other app.".into())], ..Outcome::default() }),
            _ => Ok(Outcome { done: endings.to_vec(), ..Outcome::default() }),
        },
        give_back: |_| Err("The system did not answer.".into()),
    }
}

/// A window that has asked, with two endings the user added.
fn asked() -> Ed {
    let mut ed = Ed::empty();
    ed.s.file_types.system = answers();
    ed.set("own_file_types", json!(["foo", "bar"]));
    assert!(ed.s.standing("types:rust").is_none() && ed.s.file_types.ability().is_none(), "the answer comes later");
    ed.wait(|s| s.file_types.ability().is_some());
    ed
}

fn settled(s: &Session) -> bool {
    !s.file_types.any_busy()
}

#[test]
fn every_row_says_who_opens_its_files() {
    let mut ed = asked();
    assert_eq!(ed.s.file_types.ability(), Some(&Ability::Direct));
    assert_eq!(ed.s.standing("types:rust"), Some(Standing { ours: 1, all: 2, others: vec![], questions: 0 }));
    assert_eq!(ed.s.standing(OWN), Some(Standing { ours: 1, all: 2, others: vec![], questions: 1 }));
    let common = ed.s.standing(COMMON).unwrap();
    assert!(common.ours >= 1 && common.all > 10, "{common:?}");
    assert_eq!(common.others.first().map(String::as_str), Some("Notes"), "the app with the most endings first: {common:?}");
    assert!(common.others.contains(&"Pages".into()));
    // Other endings of the user are asked about by themselves, when their row shows the next time.
    ed.set("own_file_types", json!(["rs", "md", "toml"]));
    let start = Instant::now();
    while ed.s.standing(OWN).unwrap().questions != 2 {
        assert!(start.elapsed() < Duration::from_secs(10), "{:?}", ed.s.standing(OWN));
        ed.s.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(ed.s.standing(OWN), Some(Standing { ours: 1, all: 3, others: vec!["Notes".into()], questions: 2 }));
}

#[test]
fn taking_files_tells_what_came_of_it_at_its_row() {
    let mut ed = asked();
    ed.s.take_file_types("types:rust", true);
    assert!(ed.s.file_types.is_busy("types:rust") && !ed.s.file_types.is_busy(OWN));
    // One at a time: the system may be asking the user something.
    ed.s.take_file_types(OWN, true);
    ed.wait(settled);
    assert_eq!(ed.s.file_types.told("types:rust"), Some(("NoteBrace now opens .rs and .ron.", false)));
    assert_eq!(ed.s.file_types.told(OWN), None);
    // Nothing is asked for a row without endings.
    ed.s.take_endings(OWN, vec![], true);
    assert!(settled(&ed.s));
    for (endings, on, told) in [(vec!["env"], true, "Not changed: .env. You kept the other app."), (vec!["foo"], false, "The system did not answer.")]
    {
        ed.s.take_endings(OWN, endings.into_iter().map(str::to_owned).collect(), on);
        ed.wait(settled);
        assert_eq!(ed.s.file_types.told(OWN), Some((told, true)));
    }
    // After a change the system is asked again, and until then the old answer stands.
    assert!(ed.s.standing(OWN).is_some());
    ed.s.file_types.look_again();
    assert_eq!(ed.s.file_types.told(OWN), None);
}
