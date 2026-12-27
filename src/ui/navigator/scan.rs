//! Directory hints are cheap. Only the chosen candidate is checked with Git.
use super::*;
use std::fs;

pub(super) struct Folder {
    pub path: PathBuf,
    pub label: String,
    pub git: bool,
    key: String,
}

fn bare(path: &Path) -> bool {
    path.join("HEAD").is_file() && path.join("objects").is_dir() && path.join("refs").is_dir()
}

impl Folder {
    fn new(root: &Path, path: PathBuf, git: bool) -> Self {
        let label = if path == root {
            ".".into()
        } else {
            display(path.strip_prefix(root).unwrap_or(&path))
        };
        Self {
            key: label.to_lowercase(),
            label,
            path,
            git,
        }
    }

    fn rank(&self, query: &str) -> Option<u8> {
        if self.key == query {
            Some(0)
        } else if self.key.starts_with(query) {
            Some(1)
        } else if self.key.contains(query) {
            Some(2)
        } else {
            let mut chars = self.key.chars();
            query.chars().all(|c| chars.any(|x| x == c)).then_some(3)
        }
    }
}

pub(super) fn matches(entries: &[Folder], query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    let mut hits: Vec<_> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| Some((e.rank(&query)?, &e.key, i)))
        .collect();
    hits.sort_unstable();
    hits.into_iter().map(|(_, _, i)| i).collect()
}

fn directory(entry: &fs::DirEntry, recursive: bool) -> std::io::Result<bool> {
    if entry.file_name() == ".git" {
        return Ok(false);
    }
    let kind = entry.file_type()?;
    if kind.is_symlink() {
        return Ok(!recursive && entry.path().is_dir());
    }
    #[cfg(windows)]
    if recursive && kind.is_dir() {
        use std::os::windows::fs::MetadataExt;
        // Junctions, including drive mount points, can lead back to an ancestor.
        if entry.metadata()?.file_attributes() & 0x400 != 0 {
            return Ok(false);
        }
    }
    Ok(kind.is_dir())
}

pub(super) struct Scan {
    pub batches: mpsc::Receiver<Vec<Folder>>,
    pub job: Task<usize>,
}

impl Scan {
    pub fn start(root: PathBuf, recursive: bool) -> Self {
        // One channel per request. Replacing the scan drops its receiver, so a
        // slow directory can never append rows to the next directory's list.
        let (sender, batches) = mpsc::sync_channel(4);
        let job = Task::start(false, move |cancel| {
            let mut pending_dirs = vec![root.clone()];
            let mut skipped = 0;
            let mut pending = Vec::new();
            let mut last = Instant::now();
            let bare_root = bare(&root);
            if bare_root || root.join(".git").exists() {
                pending.push(Folder::new(&root, root.clone(), true));
            }
            // Avoid walking object databases and keep only the pending branches
            // of a depth-first traversal, even when searching a large directory.
            if bare_root && recursive {
                pending_dirs.clear();
            }
            while let Some(dir) = pending_dirs.pop() {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(skipped);
                }
                let children = match fs::read_dir(&dir) {
                    Ok(children) => children,
                    Err(e) if dir == root => return Err(e.into()),
                    Err(_) => {
                        skipped += 1;
                        continue;
                    }
                };
                for child in children {
                    if cancel.load(Ordering::Relaxed) {
                        return Ok(skipped);
                    }
                    if !pending.is_empty() && last.elapsed() >= Duration::from_millis(100) {
                        if sender.send(std::mem::take(&mut pending)).is_err() {
                            return Ok(skipped);
                        }
                        last = Instant::now();
                    }
                    let entry = match child.and_then(|e| Ok((directory(&e, recursive)?, e))) {
                        Ok((true, entry)) => entry,
                        Ok((false, _)) => continue,
                        Err(_) => {
                            skipped += 1;
                            continue;
                        }
                    };
                    let path = entry.path();
                    let is_bare = bare(&path);
                    let git = is_bare || path.join(".git").exists();
                    if recursive && !is_bare {
                        if !git {
                            pending_dirs.push(path);
                            continue;
                        }
                        pending_dirs.push(path.clone());
                    }
                    pending.push(Folder::new(&root, path, git));
                }
            }
            if !pending.is_empty() {
                let _ = sender.send(pending);
            }
            Ok(skipped)
        });
        Self { batches, job }
    }
}

pub(super) fn preview(path: PathBuf) -> Task<Vec<String>> {
    Task::start(false, move |cancel| {
        let mut lines = Vec::new();
        for item in fs::read_dir(path)?.take(48) {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let entry = item?;
            if entry.file_name() != ".git" {
                let name = display(Path::new(&entry.file_name()));
                lines.push(if entry.file_type()?.is_dir() {
                    format!("▸ {name}")
                } else {
                    format!("  {name}")
                });
            }
        }
        lines.sort_by_cached_key(|s| (!s.starts_with('▸'), s.to_lowercase()));
        Ok(lines)
    })
}
