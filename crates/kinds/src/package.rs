//! What the packages tell each system about the kinds of files. The program `kinds` prints it for
//! the scripts in `packaging`.

use std::collections::BTreeMap;
use std::fmt::Write;

use crate::APP_ID;
use crate::data::{Kind, data};

/// The types every plain text has on a Mac, and what files without an ending are: `.env` is
/// `public.data` there, and a script that can be run an executable.
const MAC_TEXT: [&str; 5] = ["public.text", "public.plain-text", "public.source-code", "public.script", "public.shell-script"];
const MAC_ANY: [&str; 2] = ["public.data", "public.unix-executable"];
const MAC_FOLDER: [&str; 1] = ["public.folder"];

/// The part of the Mac's `Info.plist` about files: what NoteBrace opens, and a type for the endings
/// of each kind that macOS does not know itself. A file of an undeclared type has no Open With menu
/// at all.
///
/// The rank is always "Alternate": NoteBrace is offered and never takes a file by itself.
pub fn info_plist() -> String {
    let known = &data().macos;
    let text: Vec<&str> = MAC_TEXT.into_iter().chain(known.types.iter().map(String::as_str)).collect();
    let mut out = String::from("  <key>CFBundleDocumentTypes</key>\n  <array>\n");
    for (name, types) in [("Text", text.as_slice()), ("File", &MAC_ANY), ("Folder", &MAC_FOLDER)] {
        _ = write!(
            out,
            "    <dict>
      <key>CFBundleTypeName</key>
      <string>{name}</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
{}      </array>
    </dict>
",
            strings(8, types)
        );
    }
    out.push_str("  </array>\n  <key>UTImportedTypeDeclarations</key>\n  <array>\n");
    let newer = |ending: &str| known.newer.iter().find(|(_, endings)| endings.iter().any(|e| e == ending)).map(|(id, _)| id.clone());
    for kind in crate::kinds() {
        let mut types: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for ending in kind.endings.iter().filter(|ending| !known.endings.contains(ending)) {
            types.entry(newer(ending).unwrap_or_else(|| format!("{APP_ID}.{}", kind.id))).or_default().push(ending);
        }
        out.extend(types.iter().map(|(id, endings)| mac_type(id, kind, endings)));
    }
    out.push_str("  </array>\n");
    out
}

fn mac_type(id: &str, kind: &Kind, endings: &[&str]) -> String {
    format!(
        "    <dict>
      <key>UTTypeIdentifier</key>
      <string>{id}</string>
      <key>UTTypeDescription</key>
      <string>{}</string>
      <key>UTTypeConformsTo</key>
      <array>
        <string>{}</string>
      </array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key>
        <array>
{}        </array>
      </dict>
    </dict>
",
        kind.one,
        if kind.code { "public.source-code" } else { "public.plain-text" },
        strings(10, endings)
    )
}

fn strings(indent: usize, items: &[&str]) -> String {
    items.iter().map(|item| format!("{:indent$}<string>{item}</string>\n", "")).collect()
}

/// The Linux desktop entry. It names plain text and what is no kind of it to a desktop: NoteBrace is
/// offered for all the others as well. Naming them would take every file that no other app names from
/// the user's text editor, and there would be no app to give it back to.
pub fn desktop_entry() -> String {
    let types: String = data().linux.types.iter().map(|mime| format!("{mime};")).collect();
    format!(
        "[Desktop Entry]
Type=Application
Version=1.0
Name=NoteBrace
GenericName=Text Editor
Comment=Edit code and text
Exec=notebrace-app %F
Icon={APP_ID}
Terminal=false
StartupNotify=true
StartupWMClass={APP_ID}
Categories=Utility;TextEditor;
Keywords=text;editor;code;programming;notes;
MimeType=text/plain;{types}
Actions=new-window;

[Desktop Action new-window]
Name=New Window
Exec=notebrace-app --new-window
"
    )
}

/// The file for `/usr/share/mime/packages`: a type for each ending Linux has none for. The weight
/// is below the usual 50, so that a type of the system's own wins wherever there is one.
pub fn mime_package() -> String {
    mime_info(data().endings().map(|(ending, _)| ending).filter(|ending| is_packaged(ending)), 40)
}

fn is_packaged(ending: &str) -> bool {
    !data().linux.endings.iter().any(|known| known == ending) && crate::other_meaning(ending).is_none()
}

/// The type NoteBrace declares for an ending without one.
pub(crate) fn own_mime(ending: &str) -> String {
    format!("text/x-notebrace-{ending}")
}

/// Declares [`own_mime`] for each ending, in the form of shared-mime-info. A name such as `.env` or
/// `Dockerfile` goes with the ending it is spelled like.
pub(crate) fn mime_info<'a>(endings: impl Iterator<Item = &'a str>, weight: u32) -> String {
    let mut out =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n");
    for ending in endings {
        let patterns = std::iter::once(format!("*.{ending}")).chain(names_like(ending).map(str::to_owned));
        let globs: String = patterns.map(|pattern| format!("    <glob weight=\"{weight}\" pattern=\"{pattern}\"/>\n")).collect();
        _ = write!(
            out,
            "  <mime-type type=\"{}\">\n    <comment>{}</comment>\n    <sub-class-of type=\"text/plain\"/>\n    <generic-icon name=\"text-x-generic\"/>\n{globs}  </mime-type>\n",
            own_mime(ending),
            described(ending)
        );
    }
    out.push_str("</mime-info>\n");
    out
}

/// `.env` and `.env.*` for "env", `Dockerfile` for "dockerfile".
fn names_like(ending: &str) -> impl Iterator<Item = &'static str> {
    let base = |name: &str| name.trim_end_matches(".*").trim_start_matches('.').to_ascii_lowercase();
    crate::kinds().iter().flat_map(|kind| &kind.names).map(String::as_str).filter(move |name| base(name) == ending)
}

/// What a file manager calls such a file.
fn described(ending: &str) -> String {
    let kind = data().endings().find(|(known, _)| *known == ending);
    kind.map_or_else(|| format!("{} file", ending.to_ascii_uppercase()), |(_, kind)| kind.one.clone())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The texts of the `<string>`s below each `key`.
    fn strings_of<'a>(plist: &'a str, key: &str) -> Vec<Vec<&'a str>> {
        let string = |line: &'a str| line.trim().strip_prefix("<string>")?.strip_suffix("</string>");
        let below = |rest: &'a str| rest.lines().skip(1).filter(|line| line.trim() != "<array>").map_while(string).collect();
        plist.split(&format!("<key>{key}</key>")).skip(1).map(below).collect()
    }

    #[test]
    fn a_mac_is_told_about_every_ending_it_does_not_know() {
        let plist = info_plist();
        let ids = strings_of(&plist, "UTTypeIdentifier").concat();
        assert_eq!(ids.len(), ids.iter().collect::<BTreeSet<_>>().len(), "every id once");
        assert!(ids.contains(&"com.eprojac.notebrace.settings") && ids.contains(&"com.eprojac.notebrace.rust"));
        let endings = strings_of(&plist, "public.filename-extension").concat();
        assert!(endings.contains(&"env") && endings.contains(&"rs"));
        assert!(!endings.contains(&"ts") && !endings.contains(&"py"), "macOS has types for these");
        let markdown = plist.split("<string>net.daringfireball.markdown</string>").nth(1).unwrap();
        assert_eq!(strings_of(markdown, "public.filename-extension")[0], ["md", "markdown"], "only newer versions know it");
        assert_eq!(endings.len() + data().macos.endings.len(), data().endings().count());
    }

    #[test]
    fn a_mac_offers_notebrace_and_never_takes_a_file_for_it() {
        let plist = info_plist();
        assert_eq!(strings_of(&plist, "LSHandlerRank").concat(), ["Alternate"; 3]);
        let offered = strings_of(&plist, "LSItemContentTypes").concat();
        for kind in ["public.text", "public.data", "public.unix-executable", "public.folder", "com.apple.property-list"] {
            assert!(offered.contains(&kind), "{kind}");
        }
        assert_eq!(plist.matches("<dict>").count(), plist.matches("</dict>").count());
    }

    #[test]
    fn the_desktop_entry_takes_no_file_from_another_editor() {
        let entry = desktop_entry();
        let types = entry.lines().find_map(|line| line.strip_prefix("MimeType=")).unwrap();
        assert_eq!(types, "text/plain;text/x-ocaml;text/x-qml;text/vnd.graphviz;");
        let xml = mime_package();
        assert_eq!(xml.matches("<mime-type ").count(), xml.matches("<sub-class-of type=\"text/plain\"/>").count(), "offered for all the same");
    }

    #[test]
    fn linux_is_told_about_the_endings_without_a_type() {
        let xml = mime_package();
        assert!(xml.contains("<glob weight=\"40\" pattern=\"*.svelte\"/>"));
        assert!(!xml.contains("pattern=\"*.rs\"") && !xml.contains("pattern=\"*.ts\""));
        for name in ["*.env", ".env", ".env.*", "Dockerfile", "Dockerfile.*", ".gitignore"] {
            assert!(xml.contains(&format!("pattern=\"{name}\"")), "{name}");
        }
        assert_eq!(xml.matches("<mime-type ").count(), xml.matches("</mime-type>").count());
    }

    #[test]
    fn software_centres_are_told_what_the_desktop_entry_says() {
        let metainfo = include_str!("../../../packaging/linux/com.eprojac.notebrace.metainfo.xml");
        let entry = desktop_entry();
        let field = |name: &str| entry.lines().find_map(|line| line.strip_prefix(name)).unwrap();
        let inside = |tag: &str| metainfo.split(&format!("<{tag}>")).skip(1).map(|rest| rest.split('<').next().unwrap()).collect::<Vec<_>>();
        let categories: String = inside("category").iter().map(|category| format!("{category};")).collect();
        assert_eq!(categories, field("Categories="));
        assert_eq!(inside("summary"), [field("Comment=")]);
        assert!(metainfo.contains(&format!("<launchable type=\"desktop-id\">{APP_ID}.desktop</launchable>")));
        assert!(metainfo.contains(r#"<release version="@VERSION@" date="@DATE@"/>"#), "package.sh fills both in");
    }
}
