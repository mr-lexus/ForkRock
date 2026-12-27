use crate::git::git;
use anyhow::{Context, Result, bail, ensure};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub root: PathBuf,
    pub common: PathBuf,
    pub admin: PathBuf,
    pub bare: bool,
    identity: [(u64, u64); 3],
}

#[cfg(unix)]
fn identity(path: &Path) -> Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::metadata(path)?;
    Ok((m.dev(), m.ino()))
}
#[cfg(windows)]
fn identity(path: &Path) -> Result<(u64, u64)> {
    use std::os::windows::fs::MetadataExt;
    let m = fs::metadata(path)?;
    Ok((m.creation_time(), m.file_attributes() as u64 & 0x400))
}

pub fn clean(text: &str) -> String {
    let mut chars = text.chars().peekable();
    let mut safe = String::with_capacity(text.len());
    while let Some(c) = chars.next() {
        safe.push(match c {
            '\r' if chars.peek() == Some(&'\n') => continue,
            '\n' | '\t' => c,
            c if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') => {
                '�'
            }
            c => c,
        });
    }
    safe
}

pub fn output(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = git(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .output()?;
    ensure!(
        out.status.success(),
        "git {} failed: {}",
        args.first().unwrap_or(&""),
        clean(&String::from_utf8_lossy(&out.stderr)).trim()
    );
    Ok(out.stdout)
}

#[cfg(unix)]
fn native(bytes: &[u8]) -> Result<OsString> {
    use std::os::unix::ffi::OsStringExt;
    Ok(OsString::from_vec(bytes.to_vec()))
}
#[cfg(windows)]
fn native(bytes: &[u8]) -> Result<OsString> {
    Ok(OsString::from(std::str::from_utf8(bytes)?))
}

fn field(path: &Path, flag: &str) -> Result<PathBuf> {
    let out = output(path, &["rev-parse", "--path-format=absolute", flag])?;
    let value = out.strip_suffix(b"\n").unwrap_or(&out);
    let p = PathBuf::from(native(value)?);
    ensure!(p.is_absolute(), "Expected an absolute repository path");
    Ok(p)
}

impl Repo {
    /// Only fall back to the project picker for a genuinely unversioned cwd.
    /// Git also exits 128 for damaged repositories and unsafe ownership.
    pub fn from_current_dir() -> Result<Option<Self>> {
        let cwd = std::env::current_dir()?;
        match Self::discover(&cwd) {
            Ok(repo) => Ok(Some(repo)),
            Err(error) => {
                if cwd
                    .ancestors()
                    .any(|p| p.join(".git").try_exists().unwrap_or(true))
                {
                    return Err(error);
                }
                let result = git(&cwd).args(["rev-parse", "--git-dir"]).output()?;
                if !result.status.success()
                    && (result.stderr.starts_with(
                        b"fatal: not a git repository (or any of the parent directories): .git",
                    ) || result.stderr.starts_with(
                        b"fatal: not a git repository (or any parent up to mount point ",
                    ))
                {
                    return Ok(None);
                }
                Err(error)
            }
        }
    }

    /// Discovery must not read the index or start project-defined filters.
    pub fn discover(path: &Path) -> Result<Self> {
        // Most checkouts can be identified with one process. Keep the field-by-field
        // route for bare repositories and paths containing literal newlines.
        if let Ok(data) = output(
            path,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--absolute-git-dir",
                "--git-common-dir",
                "--is-bare-repository",
                "--show-toplevel",
            ],
        ) && let [admin, common, b"false", root, b""] =
            data.split(|b| *b == b'\n').collect::<Vec<_>>().as_slice()
        {
            let (admin, common, root) = (
                PathBuf::from(native(admin)?),
                PathBuf::from(native(common)?),
                PathBuf::from(native(root)?),
            );
            if admin.is_absolute() && common.is_absolute() && root.is_absolute() {
                return Self::from_paths(root, admin, common, false);
            }
        }
        let admin = field(path, "--absolute-git-dir")?;
        let common = field(path, "--git-common-dir")?;
        let bare = output(path, &["rev-parse", "--is-bare-repository"])? == b"true\n";
        let root = if bare {
            admin.clone()
        } else {
            field(path, "--show-toplevel")?
        };
        Self::from_paths(root, admin, common, bare)
    }

    fn from_paths(root: PathBuf, admin: PathBuf, common: PathBuf, bare: bool) -> Result<Self> {
        let identity = [identity(&root)?, identity(&admin)?, identity(&common)?];
        Ok(Self {
            root,
            common,
            admin,
            bare,
            identity,
        })
    }

    pub fn verify(&self) -> Result<()> {
        ensure!(
            self == &Self::discover(&self.root)?,
            "Worktree replaced or moved. Reopen it before continuing."
        );
        Ok(())
    }

    pub fn unchanged(&self) -> bool {
        [&self.root, &self.admin, &self.common]
            .iter()
            .zip(self.identity)
            .all(|(p, old)| identity(p).ok() == Some(old))
    }

    pub fn operation(&self) -> Option<&'static str> {
        [
            ("rebase-merge", "rebase"),
            ("rebase-apply", "rebase/am"),
            ("MERGE_HEAD", "merge"),
            ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("REVERT_HEAD", "revert"),
            ("BISECT_LOG", "bisect"),
            ("sequencer", "sequence"),
        ]
        .into_iter()
        .find_map(|(name, label)| self.admin.join(name).exists().then_some(label))
    }

    pub fn worktrees(&self) -> Result<Vec<Worktree>> {
        let bytes = output(&self.root, &["worktree", "list", "--porcelain", "-z"])?;
        let mut list = Vec::new();
        let mut cur = Worktree::default();
        for field in records(&bytes)? {
            if field.is_empty() {
                ensure!(!cur.path.as_os_str().is_empty(), "Missing worktree path");
                list.push(std::mem::take(&mut cur));
            } else if let Some(p) = field.strip_prefix(b"worktree ") {
                cur.path = PathBuf::from(native(p)?);
            } else if let Some(oid) = field.strip_prefix(b"HEAD ") {
                cur.oid = String::from_utf8(oid.to_vec())?;
            } else if let Some(branch) = field.strip_prefix(b"branch refs/heads/") {
                cur.branch = String::from_utf8_lossy(branch).into_owned();
            } else if field == b"bare" {
                cur.bare = true;
            } else if field == b"detached" {
                cur.branch = "detached".into();
            } else if field == b"locked" || field.starts_with(b"locked ") {
                cur.lock = Some(String::from_utf8_lossy(field).into_owned());
            } else if field.starts_with(b"prunable") {
                cur.stale = true;
            }
        }
        ensure!(
            cur.path.as_os_str().is_empty() && !list.is_empty(),
            "Truncated worktree list"
        );
        Ok(list)
    }

    /// Requires explicit trust. Even status may invoke a clean filter.
    pub fn status(&self) -> Result<Status> {
        ensure!(
            !self.bare,
            "Bare repository: open or create a working tree first"
        );
        ensure!(self.unchanged(), "Worktree unavailable");
        let bytes = output(
            &self.root,
            &[
                "status",
                "--porcelain=v2",
                "-z",
                "--branch",
                "--untracked-files=all",
            ],
        )?;
        parse_status(&bytes)
    }

    pub fn diff(&self, change: &Change, layer: Layer) -> Result<String> {
        ensure!(self.unchanged(), "Worktree unavailable");
        let path = &change.path;
        if change.xy == "??" {
            use std::io::Read;
            let file = self.root.join(path);
            let meta = fs::symlink_metadata(&file)?;
            if !meta.is_file() {
                return Ok("Untracked link or special file · preview disabled".into());
            }
            let mut bytes = Vec::new();
            fs::File::open(file)?
                .take(1_048_576)
                .read_to_end(&mut bytes)?;
            if bytes.contains(&0) {
                return Ok(format!("Binary · {} bytes", meta.len()));
            }
            let note = if meta.len() > bytes.len() as u64 {
                " · first MiB only"
            } else {
                ""
            };
            return Ok(format!(
                "Untracked{note}\n{}",
                String::from_utf8_lossy(&bytes)
            ));
        }
        let mut cmd = git(&self.root);
        cmd.args(["--literal-pathspecs", "diff"]);
        match layer {
            Layer::Index => {
                cmd.arg("--cached");
            }
            Layer::Total => {
                if !self.status()?.oid.is_empty() {
                    cmd.arg("HEAD");
                } else {
                    return Ok("No HEAD yet · inspect Index and Disk separately".to_string());
                }
            }
            Layer::Disk => {}
        }
        cmd.args([
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--full-index",
            "--no-renames",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--unified=3",
            "--inter-hunk-context=0",
            "--",
        ])
        .arg(path);
        if let Some(old) = &change.old {
            cmd.arg(old);
        }
        let out = cmd.output()?;
        ensure!(out.status.success(), "Cannot load diff");
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub oid: String,
    pub branch: String,
    pub bare: bool,
    pub lock: Option<String>,
    pub stale: bool,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub oid: String,
    pub branch: String,
    pub upstream: String,
    pub delta: String,
    pub changes: Vec<Change>,
}
impl Status {
    pub fn counts(&self) -> (usize, usize, usize) {
        self.changes
            .iter()
            .fold((0, 0, 0), |(staged, disk, new), c| {
                (
                    staged + usize::from(c.staged()),
                    disk + usize::from(c.unstaged()),
                    new + usize::from(c.xy == "??"),
                )
            })
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub xy: String,
    pub path: PathBuf,
    pub old: Option<PathBuf>,
    pub submodule: String,
}
impl Change {
    pub fn staged(&self) -> bool {
        !self.xy.starts_with(['.', '?'])
    }
    pub fn unstaged(&self) -> bool {
        !self.xy.ends_with(['.', '?'])
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    #[default]
    Disk,
    Index,
    Total,
}

fn records(bytes: &[u8]) -> Result<impl Iterator<Item = &[u8]>> {
    Ok(bytes
        .strip_suffix(b"\0")
        .context("Truncated Git output")?
        .split(|&b| b == 0))
}

pub fn parse_status(bytes: &[u8]) -> Result<Status> {
    let mut status = Status::default();
    let mut fields = records(bytes)?;
    while let Some(row) = fields.next() {
        if row.starts_with(b"# ") {
            let text = String::from_utf8_lossy(row);
            if let Some((key, value)) = text[2..].split_once(' ') {
                match key {
                    "branch.oid" if value != "(initial)" => status.oid = value.into(),
                    "branch.head" => status.branch = value.into(),
                    "branch.upstream" => status.upstream = value.into(),
                    "branch.ab" => status.delta = value.into(),
                    _ => {}
                }
            }
            continue;
        }
        let n = match row.first() {
            Some(b'1') => 9,
            Some(b'2') => 10,
            Some(b'u') => 11,
            Some(b'?') => 2,
            _ => bail!("Unknown Git status record"),
        };
        let parts: Vec<_> = row.splitn(n, |&b| b == b' ').collect();
        ensure!(
            parts.len() == n && !parts[n - 1].is_empty(),
            "Malformed status"
        );
        let xy = if n == 2 {
            "??"
        } else {
            std::str::from_utf8(parts[1])?
        };
        ensure!(xy.len() == 2 && xy.is_ascii(), "Invalid status");
        let old = if n == 10 {
            Some(PathBuf::from(native(
                fields.next().context("Missing rename source")?,
            )?))
        } else {
            None
        };
        let submodule = if n == 2 {
            String::new()
        } else {
            String::from_utf8_lossy(parts[2]).into_owned()
        };
        status.changes.push(Change {
            xy: xy.into(),
            path: PathBuf::from(native(parts[n - 1])?),
            old,
            submodule,
        });
    }
    ensure!(!status.branch.is_empty(), "Missing branch metadata");
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalize_display_newlines_only() {
        assert_eq!(clean("метка\r\nline\nnext\r\n"), "метка\nline\nnext\n");
        assert_eq!(clean("a\r\r\nb\r\x1b[2J\u{202e}"), "a�\nb��[2J�");
    }
    #[test]
    fn nul_framing() {
        let bytes=b"# branch.head main\0# future metadata\x002 R. N... 1 1 1 a b R100 new name\0old\tname\0? other file\0";
        let s = parse_status(bytes).unwrap();
        assert_eq!(s.counts(), (1, 0, 1));
        assert_eq!(s.changes[0].old.as_deref(), Some(Path::new("old\tname")));
        assert!(parse_status(&bytes[..bytes.len() - 1]).is_err());
    }
}
