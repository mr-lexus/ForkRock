//! Private evidence for interrupted operations. Never replay a Git command on startup.
use super::*;
use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

fn store(root: &Path) -> Result<PathBuf> {
    let common = PathBuf::from(text(
        root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?)
    .canonicalize()?;
    Ok(crate::state_dir()?
        .join("operations")
        .join(hash(absolute(&common)?.as_bytes())))
}

fn save(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    ensure!(fs::read(path)? == data, "Cannot verify snapshot");
    Ok(())
}

pub(super) fn read_index(root: &Path) -> Result<Option<Vec<u8>>> {
    let i = gitpath(root, "index")?;
    if !i.try_exists()? {
        return Ok(None);
    }
    ensure!(i.symlink_metadata()?.is_file(), "Unsupported index type");
    Ok(Some(fs::read(i)?))
}

pub(super) struct Journal {
    _lock: File,
    dir: PathBuf,
    steps: File,
    next: usize,
}

impl Journal {
    // Non-pruning background fetches serialize with writes in every worktree,
    // without producing an operations snapshot every five minutes.
    pub fn lock(root: &Path) -> Result<(PathBuf, File)> {
        let base = store(root)?;
        fs::create_dir_all(&base)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&base, fs::Permissions::from_mode(0o700))?;
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(base.join("active.lock"))?;
        fs2::FileExt::try_lock_exclusive(&lock)
            .context("Another ForkRock operation is active in this repository")?;
        Ok((base, lock))
    }

    pub fn begin(root: &Path, op: &str) -> Result<Self> {
        no_option(op)?;
        ensure!(
            op.chars().all(|c| c.is_ascii_alphabetic() || c == '-'),
            "Unknown operation"
        );
        let (base, lock) = Self::lock(root)?;
        let dir = base.join(format!(
            "{}-{}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
            std::process::id()
        ));
        fs::create_dir(&dir)?;
        let steps = File::create_new(dir.join("journal.txt"))?;
        let mut j = Self {
            _lock: lock,
            dir,
            steps,
            next: 0,
        };
        j.log(&format!("begin {op} {:?} HEAD={:?}", root, head(root)?))?;
        Ok(j)
    }
    pub fn id(&self) -> &str {
        self.dir.file_name().unwrap().to_str().unwrap()
    }
    pub fn log(&mut self, phase: &str) -> Result<()> {
        writeln!(self.steps, "{phase}")?;
        self.steps.sync_all()?;
        Ok(())
    }
    pub fn save(&mut self, label: &str, data: &[u8]) -> Result<()> {
        let name = format!("{:04}-{label}", self.next);
        self.next += 1;
        save(&self.dir.join(&name), data)?;
        self.log(&format!("{name} {} {}", data.len(), hash(data)))
    }
    pub fn index(&mut self, root: &Path) -> Result<Option<Vec<u8>>> {
        self.log(&format!("snapshot {:?} HEAD={:?}", root, head(root)?))?;
        let before = read_index(root)?;
        if let Some(data) = &before {
            self.save("index", data)?;
        } else {
            self.log("no index")?;
        }
        let staged = bytes(root, &["ls-files", "--stage", "-z"])?;
        self.save("entries", &staged)?;
        // A raw index alone is insufficient if an unreachable staged blob is later pruned.
        let changed = paths(
            root,
            &["diff", "--cached", "--name-only", "--no-renames", "-z"],
        )?
        .into_iter()
        .collect::<BTreeSet<_>>();
        let mut seen = BTreeSet::new();
        for row in staged.split(|&x| x == 0).filter(|r| !r.is_empty()) {
            let at = row
                .iter()
                .position(|&x| x == b'\t')
                .context("Invalid index entry")?;
            let metadata = std::str::from_utf8(&row[..at])?;
            let p = std::str::from_utf8(&row[at + 1..]).context("Non-UTF-8 index path")?;
            let mut fields = metadata.split_whitespace();
            let mode = fields.next().context("Index mode")?;
            let oid = fields.next().context("Index OID")?;
            let stage = fields.next().context("Index stage")?;
            if mode != "160000" && (stage != "0" || changed.contains(p)) && seen.insert(oid) {
                self.save(
                    &format!("blob-{oid}"),
                    &bytes(root, &["cat-file", "blob", oid])?,
                )?;
            }
        }
        ensure!(read_index(root)? == before, "Index changed during snapshot");
        Ok(before)
    }
    pub fn file(&mut self, root: &Path, path: &str) -> Result<()> {
        self.snapshot_file(root, path, None)
    }
    // A bulk discard must preserve exactly the version the user reviewed,
    // including files that change temporarily during the backup itself.
    pub fn snapshot_file(&mut self, root: &Path, path: &str, expected: Option<&str>) -> Result<()> {
        let f = file_path(root, path)?;
        let m = match fs::symlink_metadata(&f) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                ensure!(
                    expected.is_none_or(|stamp| stamp == "absent"),
                    "File disappeared during backup: {path:?}"
                );
                return self.log(&format!("absent {path:?}"));
            }
            Err(e) => return Err(e.into()),
        };
        if m.is_symlink() {
            let target = fs::read_link(f)?;
            ensure!(
                expected.is_none_or(|stamp| stamp == format!("link {target:?}")),
                "Link changed during backup: {path:?}"
            );
            return self.log(&format!("link {path:?} -> {target:?}"));
        }
        ensure!(
            m.is_file(),
            "Cannot safely replace a directory, submodule or device: {path:?}"
        );
        #[cfg(unix)]
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            m.permissions().mode()
        };
        #[cfg(not(unix))]
        let mode = u32::from(m.permissions().readonly());
        self.log(&format!("disk {path:?} mode={mode:o}"))?;
        self.save("file", &fs::read(&f)?)?;
        let saved = self.dir.join(format!("{:04}-file", self.next - 1));
        fs::set_permissions(&saved, m.permissions())?;
        if let Some(stamp) = expected {
            ensure!(
                selection::file_fingerprint(&saved)? == stamp,
                "File changed during backup: {path:?}"
            );
        }
        Ok(())
    }
    pub fn dirty(&mut self, root: &Path) -> Result<Option<Vec<u8>>> {
        let index = self.index(root)?;
        let mut files = BTreeSet::new();
        for args in [
            &["diff", "--no-ext-diff", "--no-renames", "--name-only", "-z"][..],
            &[
                "diff",
                "--cached",
                "--no-ext-diff",
                "--no-renames",
                "--name-only",
                "-z",
            ],
            &["ls-files", "--others", "--exclude-standard", "-z"],
        ] {
            files.extend(paths(root, args)?);
        }
        for f in files {
            self.file(root, &f)?;
        }
        Ok(index)
    }
    pub fn rescue(&mut self, root: &Path, oid: &str, label: &str) -> Result<()> {
        let target = format!("refs/forkrock/rescue/{}/{label}", self.id());
        bytes(root, &["update-ref", &target, oid, ""])?;
        self.log(&format!("saved {target} {oid}"))
    }
    pub fn finish(&mut self, root: &Path, result: Result<String>) -> Result<String> {
        let tip = head(root).ok().flatten();
        let phase = if result.is_ok() { "done" } else { "stopped" };
        self.log(&format!("{phase} HEAD={tip:?}")).context(
            "Operation attempted, journal incomplete. Inspect recovery before repeating",
        )?;
        result.with_context(|| format!("Stopped; HEAD={tip:?}. Inspect recovery {}", self.id()))
    }
}

pub(super) fn retry_data(root: &Path, id: &str) -> Result<Vec<u8>> {
    ensure!(
        !id.is_empty() && id.chars().all(|c| c.is_ascii_digit() || c == '-'),
        "Invalid recovery ID"
    );
    let dir = store(root)?.join(id);
    ensure!(
        dir.symlink_metadata()?.is_dir(),
        "Expected a recovery directory"
    );
    let log = fs::read_to_string(dir.join("journal.txt"))?;
    let line = log
        .lines()
        .rev()
        .find(|line| {
            line.split_whitespace()
                .next()
                .is_some_and(|s| s.ends_with("-retry.json"))
        })
        .context("No retry checkpoint")?;
    let mut fields = line.split_whitespace();
    let name = fields.next().context("Missing checkpoint")?;
    ensure!(
        name.strip_suffix("-retry.json")
            .is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit())),
        "Invalid checkpoint"
    );
    let bytes = fs::read(dir.join(name))?;
    ensure!(
        fields.nth(1) == Some(hash(&bytes).as_str()),
        "Checkpoint corrupted"
    );
    Ok(bytes)
}

pub(super) fn recovery(root: &Path, op: &str, a: &[String]) -> Result<String> {
    let base = store(root)?;
    if a.is_empty() && op == "recovery" {
        if !base.try_exists()? {
            return Ok("No recorded operations".to_owned());
        }
        let mut list = Vec::new();
        for entry in fs::read_dir(&base)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let notes = fs::read_to_string(entry.path().join("journal.txt")).unwrap_or_default();
            list.push(format!(
                "{}  {}  {}",
                entry.file_name().to_string_lossy(),
                notes.lines().next().unwrap_or("incomplete"),
                notes.lines().last().unwrap_or("unknown")
            ));
        }
        list.sort_unstable_by(|a, b| b.cmp(a));
        return Ok(list.join("\n"));
    }
    let id = arg(a, 0)?;
    ensure!(
        id.chars().all(|c| c.is_ascii_digit() || c == '-'),
        "Invalid recovery ID"
    );
    let dir = base.join(id);
    ensure!(dir.symlink_metadata()?.is_dir(), "Not a recovery directory");
    let log = fs::read_to_string(dir.join("journal.txt"))?;
    if op == "recovery" {
        return Ok(format!(
            "{log}\nCurrent HEAD {:?}\nCurrent index {}\nextract {id} DEST",
            head(root)?,
            read_index(root)?
                .map(|b| hash(&b))
                .as_deref()
                .unwrap_or("absent")
        ));
    }
    let dest = root.join(arg(a, 1)?);
    let parent = dest.parent().context("Missing parent")?.canonicalize()?;
    ensure!(
        !parent.starts_with(base.canonicalize()?)
            && !parent.starts_with(gitpath(root, ".")?.canonicalize()?),
        "Choose a directory outside Git metadata"
    );
    fs::create_dir(&dest).context("Use a new empty destination")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o700))?;
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        ensure!(entry.file_type()?.is_file(), "Unexpected snapshot entry");
        let to = dest.join(entry.file_name());
        save(&to, &fs::read(entry.path())?)?;
        fs::set_permissions(to, entry.metadata()?.permissions())?;
    }
    Ok(format!(
        "Extracted to {}. Read journal.txt before restoring individual files.",
        dest.display()
    ))
}
