//! [`walk`](crate::index::walk) over the files of a web page, which are in memory: the same files are
//! found and left out as on a disk, one after the other.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use ignore::gitignore::{Gitignore, GitignoreBuilder};

use crate::index::{BATCH, Exclude, FileEntry, Found, Passed, ScanOptions, relative};

pub(crate) fn walk(
    roots: &[PathBuf],
    options: &ScanOptions,
    stop: &AtomicBool,
    passed: &(dyn Fn(Passed) + Sync),
    sink: &(dyn Fn(Vec<Found>) -> bool + Sync),
) {
    let exclude = Exclude::new(options);
    for (number, root) in roots.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        // The list first: what is handed over may read the files again.
        let (files, ignores) = {
            let memory = notebrace_memory::shared();
            let files = if memory.is_file(root) { vec![root.clone()] } else { memory.files_below(root) };
            let ignores = if options.use_gitignore { gitignores(&memory, root, &files) } else { HashMap::new() };
            (files, ignores)
        };
        let mut batch = Vec::new();
        for path in files {
            let rel = relative(root, &path);
            if path != *root {
                let in_left_out_folder = rel.match_indices('/').any(|(at, _)| rel.get(..at).is_some_and(|folder| exclude.folder(folder)));
                if in_left_out_folder || rel == ".git" || rel.ends_with("/.git") || ignored(&ignores, &path) {
                    continue;
                }
                if exclude.file(&rel) {
                    passed(Passed::Excluded(FileEntry { path, root: number, rel }));
                    continue;
                }
            }
            batch.push(Found { file: FileEntry { path, root: number, rel }, link: false });
            if batch.len() >= BATCH && !sink(std::mem::take(&mut batch)) {
                return;
            }
        }
        if !batch.is_empty() && !sink(batch) {
            return;
        }
    }
}

/// The `.gitignore` files of the folders of `files` and of those above `root`, by folder.
fn gitignores(memory: &notebrace_memory::Memory, root: &Path, files: &[PathBuf]) -> HashMap<PathBuf, Gitignore> {
    let mut folders: Vec<&Path> = root.ancestors().collect();
    folders.extend(files.iter().filter_map(|file| file.parent()));
    let mut found = HashMap::new();
    for folder in folders {
        if found.contains_key(folder) {
            continue;
        }
        let Ok((bytes, _)) = memory.read(&folder.join(".gitignore")) else { continue };
        let mut builder = GitignoreBuilder::new(folder);
        for line in String::from_utf8_lossy(&bytes).lines() {
            // A line it cannot read is left out, as git does.
            let _ = builder.add_line(None, line);
        }
        if let Ok(gitignore) = builder.build() {
            found.insert(folder.to_path_buf(), gitignore);
        }
    }
    found
}

/// Whether the nearest `.gitignore` that says something about `path` or a folder it is in leaves it out.
fn ignored(ignores: &HashMap<PathBuf, Gitignore>, path: &Path) -> bool {
    for folder in path.ancestors().skip(1) {
        if let Some(gitignore) = ignores.get(folder) {
            let said = gitignore.matched_path_or_any_parents(path, false);
            if said.is_ignore() {
                return true;
            }
            if said.is_whitelist() {
                return false;
            }
        }
    }
    false
}
