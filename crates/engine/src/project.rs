//! The folders a window works on, and the project file that can describe them.

use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use notebrace_config::{Settings, settings};
use notebrace_files::{SaveOptions, canonical};
use notebrace_tools::build::Recipe;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The ending of project files.
pub const EXTENSION: &str = "notebrace-project";

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Folder {
    pub path: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_files: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_folders: Vec<String>,
}

impl Folder {
    pub fn new(path: PathBuf) -> Self {
        Self { path, ..Self::default() }
    }
    pub fn label(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| self.path.file_name().map_or_else(|| self.path.display().to_string(), |n| n.to_string_lossy().into_owned()))
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    #[serde(skip)]
    pub file: Option<PathBuf>,
    pub folders: Vec<Folder>,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub settings: Map<String, Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub builds: Vec<Recipe>,
    /// The file could not be read, so it is not written over either.
    #[serde(skip)]
    pub broken: bool,
    /// The folders the file had when it was last read or written, to tell what was changed here.
    #[serde(skip)]
    pub known: Vec<PathBuf>,
}

impl Project {
    /// Reads a project file. Relative folders start from where it is.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = notebrace_files::load(path, None).map_err(|e| e.to_string())?.text;
        let value = settings::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut project: Self = serde_json::from_value(value).map_err(|e| format!("{}: {e}", path.display()))?;
        let base = path.parent().unwrap_or(Path::new("/"));
        for f in &mut project.folders {
            let full = base.join(&f.path);
            f.path = canonical(&full).unwrap_or(full);
        }
        project.file = Some(path.to_path_buf());
        project.known = project.roots();
        Ok(project)
    }

    /// What is wrong with the settings in the project file.
    pub fn problem(&self) -> Option<String> {
        let first = Settings::from_layers(&[&Value::Object(self.settings.clone())]).1.into_iter().next()?;
        Some(format!("{}: {first}", self.file.as_ref()?.file_name()?.to_string_lossy()))
    }

    /// `path` as a project file in the folder of `file` writes it: relative when it is below it, and
    /// then with `/`, so that the file works on every system.
    fn written(file: &Path, path: &Path) -> PathBuf {
        let base = file.parent().map(|p| canonical(p).unwrap_or_else(|_| p.to_path_buf())).unwrap_or_default();
        match path.strip_prefix(&base) {
            Ok(rel) if rel.as_os_str().is_empty() => PathBuf::from("."),
            Ok(rel) if cfg!(windows) => slashed(rel).into(),
            Ok(rel) => rel.to_path_buf(),
            Err(_) => path.to_path_buf(),
        }
    }

    /// Writes the project to `path`, with folders below it relative.
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let mut out = self.clone();
        for f in &mut out.folders {
            f.path = Self::written(path, &f.path);
        }
        let mut text = serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?;
        text.push('\n');
        write(path, &text)?;
        (self.file, self.broken, self.known) = (Some(path.to_path_buf()), false, self.roots());
        Ok(())
    }

    /// Writes a change of the folders to the project's file when it has one. The rest of the file
    /// stays as someone wrote it: comments, and folders that were added to it elsewhere.
    pub fn save_again(&mut self) -> Result<(), String> {
        let Some(file) = self.file.clone().filter(|_| !self.broken) else { return Ok(()) };
        let loaded = notebrace_files::load(&file, None).map_err(|e| e.to_string())?;
        let old = loaded.text;
        let list: Vec<Value> = settings::parse(&old)?.get("folders").and_then(Value::as_array).cloned().unwrap_or_default();
        let full = |entry: &Value| {
            let path = file.parent()?.join(entry.get("path")?.as_str()?);
            Some(canonical(&path).unwrap_or(path))
        };
        let there: Vec<Option<PathBuf>> = list.iter().map(full).collect();
        let now = self.roots();
        let mut text = old.clone();
        // From the end, so that the places of the others stay.
        for (i, path) in there.iter().enumerate().rev() {
            if path.as_ref().is_some_and(|p| self.known.contains(p) && !now.contains(p)) {
                text = settings::take_entry(&text, "folders", i)?;
            }
        }
        for folder in self.folders.iter().filter(|f| !there.contains(&Some(f.path.clone()))) {
            let entry = Folder { path: Self::written(&file, &folder.path), ..folder.clone() };
            text = settings::add_entry(&text, "folders", &serde_json::to_value(entry).map_err(|e| e.to_string())?)?;
        }
        if text != old {
            let like_before = SaveOptions { encoding: loaded.encoding, line_ending: loaded.line_ending, expect: Some(loaded.stamp) };
            notebrace_files::save(&file, &text, &like_before).map_err(|e| e.to_string())?;
        }
        self.known = now;
        Ok(())
    }

    pub fn name(&self) -> Option<String> {
        match &self.file {
            Some(file) => file.file_stem().map(|n| n.to_string_lossy().into_owned()),
            None => self.folders.first().map(Folder::label),
        }
    }

    pub fn roots(&self) -> Vec<PathBuf> {
        self.folders.iter().map(|f| f.path.clone()).collect()
    }

    /// `path` as the user thinks of it: from its project folder and with `/`, or from home.
    pub fn relative(&self, path: &Path) -> String {
        for f in &self.folders {
            if let Ok(rel) = path.strip_prefix(&f.path) {
                let rel = slashed(rel);
                return if self.folders.len() > 1 { format!("{}/{rel}", f.label()) } else { rel };
            }
        }
        crate::palette::home(path)
    }
}

/// The text of a relative path with `/` between the folders, also on Windows.
pub(crate) fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace(MAIN_SEPARATOR, "/")
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    notebrace_files::write_bytes(path, text.as_bytes(), None).map(drop).map_err(|e| e.to_string())
}
