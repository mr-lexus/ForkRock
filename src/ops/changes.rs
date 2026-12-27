//! Git owns index serialization and canonical content. Changes are computed privately
//! and installed only if the real index is unchanged under Git's index.lock.
use super::*;

#[derive(Debug)]
pub(super) struct Index {
    _tmp: TempDir,
    file: PathBuf,
}
impl Index {
    pub fn from(data: Option<&[u8]>) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("index");
        if let Some(raw) = data {
            fs::write(&file, raw)?;
        }
        Ok(Self { _tmp: dir, file })
    }
    /// Git rechecks the content of entries whose stat time is as recent as
    /// the index. A freshly timestamped copy would make same-tick, same-size
    /// edits look clean (particularly on Git for Windows).
    pub fn copy_from_worktree(root: &Path, data: Option<&[u8]>) -> Result<Self> {
        let index = Self::from(data)?;
        if data.is_some() {
            let modified = fs::metadata(gitpath(root, "index")?)?.modified()?;
            OpenOptions::new()
                .write(true)
                .open(&index.file)?
                .set_modified(modified)?;
        }
        Ok(index)
    }
    pub fn from_head(root: &Path) -> Result<Self> {
        let this = Self::from(None)?;
        let base = head(root)?;
        this.run(
            root,
            &["read-tree", base.as_deref().unwrap_or("--empty")],
            None,
        )?;
        Ok(this)
    }
    pub fn cmd(&self, root: &Path, args: &[&str]) -> Command {
        let mut cmd = command(root, args);
        cmd.env("GIT_INDEX_FILE", &self.file);
        cmd
    }
    pub fn run(&self, root: &Path, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>> {
        check(run(self.cmd(root, args), input)?, args[0])
    }
    /// One NUL-delimited input works for literal paths containing whitespace
    /// and for selections larger than the operating system command line.
    pub fn batch<'a>(
        &self,
        root: &Path,
        args: &[&str],
        paths: impl IntoIterator<Item = &'a str>,
    ) -> Result<()> {
        let mut input = Vec::new();
        for path in paths {
            input.extend_from_slice(path.as_bytes());
            input.push(0);
        }
        if !input.is_empty() {
            let mut opts = args.to_vec();
            opts.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
            self.run(root, &opts, Some(&input))?;
        }
        Ok(())
    }
    pub fn data(&self) -> Result<Vec<u8>> {
        Ok(fs::read(&self.file)?)
    }
    pub fn tree(&self, root: &Path) -> Result<String> {
        string(self.run(root, &["write-tree"], None)?)
    }
    pub fn apply(&self, root: &Path, patch: &[u8], reverse: bool) -> Result<()> {
        let mut opts = vec!["apply", "--cached", "--whitespace=nowarn"];
        if reverse {
            opts.push("-R");
        }
        opts.push("--check");
        self.run(root, &opts, Some(patch))?;
        opts.pop();
        self.run(root, &opts, Some(patch))?;
        Ok(())
    }
    pub fn blob(&self, root: &Path, path: &str) -> Result<Vec<u8>> {
        self.run(root, &["cat-file", "blob", &format!(":{path}")], None)
    }
    pub fn install(
        &self,
        root: &Path,
        original: &Option<Vec<u8>>,
        expected: &Option<String>,
        j: &mut Journal,
    ) -> Result<()> {
        self.install_with(root, original, expected, j, || Ok(()))
    }
    /// Resolution updates the working file only after acquiring Git's real
    /// index lock and checking the snapshot that produced the candidate.
    pub fn install_with(
        &self,
        root: &Path,
        original: &Option<Vec<u8>>,
        expected: &Option<String>,
        j: &mut Journal,
        before_install: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let data = self.data()?;
        if original.as_ref() == Some(&data) {
            return Ok(());
        }
        j.save("next-index", &data)?;
        Self::with_index_lock(
            root,
            original,
            expected,
            expected,
            Some(&data),
            before_install,
        )?;
        j.log("index verified")
    }

    // Worktree-only changes need the same stale-index guard, even when there
    // is no replacement index to install (including an unborn repository).
    pub fn with_index_lock(
        root: &Path,
        original: &Option<Vec<u8>>,
        expected: &Option<String>,
        expected_after: &Option<String>,
        data: Option<&[u8]>,
        before_install: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let index = gitpath(root, "index")?;
        let lock = index.with_file_name("index.lock");
        ensure!(
            index.file_name().and_then(|n| n.to_str()) == Some("index"),
            "Unexpected Git index path"
        );
        let mut f =
            File::create_new(&lock).context("Index busy. Never delete an unfamiliar index.lock")?;
        let result = (|| -> Result<()> {
            ensure!(
                head(root)? == *expected && journal::read_index(root)? == *original,
                "HEAD or index changed, reselect changes"
            );
            let Some(data) = data else {
                drop(f);
                return before_install();
            };
            if original.is_some() {
                f.set_permissions(fs::metadata(&index)?.permissions())?;
            }
            f.write_all(data)?;
            f.sync_all()?;
            drop(f);
            ensure!(
                head(root)? == *expected && journal::read_index(root)? == *original,
                "HEAD or index changed before installation"
            );
            before_install()?;
            fs::rename(&lock, &index).context("Cannot install Git index")?;
            Ok(())
        })();
        if result.is_err() || data.is_none() {
            fs::remove_file(lock).context("Could not release our index.lock")?;
        }
        result?;
        ensure!(
            journal::read_index(root)?.as_deref() == data.or(original.as_deref())
                && head(root)? == *expected_after,
            "Index or HEAD changed after write"
        );
        Ok(())
    }
}

fn check_file(root: &Path, path: &str) -> Result<()> {
    let f = file_path(root, path)?;
    if let Ok(meta) = f.symlink_metadata() {
        ensure!(!meta.is_dir(), "Select individual files, not a directory");
    }
    Ok(())
}
pub(super) fn check_conversion(root: &Path, path: &str) -> Result<()> {
    check_file(root, path)?;
    let attrs = paths(
        root,
        &[
            "check-attr",
            "-z",
            "filter",
            "working-tree-encoding",
            "ident",
            "--",
            path,
        ],
    )?;
    ensure!(
        attrs.len() == 9
            && attrs
                .as_chunks::<3>()
                .0
                .iter()
                .all(|a| matches!(a[2].as_str(), "unspecified" | "unset")),
        "Custom content conversion: select the entire file"
    );
    Ok(())
}
fn check_text(root: &Path, path: &str) -> Result<()> {
    check_conversion(root, path)?;
    let entry = bytes(root, &["ls-files", "-s", "-z", "--", path])?;
    ensure!(
        (entry.starts_with(b"100644 ") || entry.starts_with(b"100755 "))
            && !entry
                .windows(3)
                .any(|s| matches!(s, b" 1\t" | b" 2\t" | b" 3\t")),
        "Select an ordinary, merged text file"
    );
    Ok(())
}

fn number(bytes: &[u8]) -> Result<usize> {
    Ok(std::str::from_utf8(&bytes[1..])?
        .split(',')
        .next()
        .context("Range")?
        .parse()?)
}

/// Hunk and row ordinals refer to the uncolored, three-context-line view.
/// Unselected removals stay as context when staging. Reverse that rule on unstage.
pub(super) fn patch(
    root: &Path,
    path: &str,
    staged: bool,
    n: usize,
    range: Option<(usize, usize)>,
    reverse: bool,
) -> Result<Vec<u8>> {
    patch_ranges(root, path, staged, n, range.as_slice(), reverse)
}

/// Empty ranges select the whole hunk. Combining ranges before building the
/// patch keeps all row numbers relative to the same original diff.
pub(super) fn patch_ranges(
    root: &Path,
    path: &str,
    staged: bool,
    n: usize,
    ranges: &[(usize, usize)],
    reverse: bool,
) -> Result<Vec<u8>> {
    check_text(root, path)?;
    let mut args = vec![
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--full-index",
        "--no-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--unified=3",
        "--inter-hunk-context=0",
    ];
    if staged {
        args.push("--cached");
    }
    args.extend(["--", path]);
    let raw = bytes(root, &args)?;
    ensure!(!raw.contains(&0), "Binary content requires entire file");
    let lines = raw.split_inclusive(|&b| b == b'\n').collect::<Vec<_>>();
    let hunks = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.starts_with(b"@@ "))
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let h = *hunks.get(n).context("Hunk no longer available")?;
    let end = hunks.get(n + 1).copied().unwrap_or(lines.len());
    let headers = &lines[..hunks[0]];
    ensure!(
        !headers.iter().any(|l| l.starts_with(b"old mode")
            || l.starts_with(b"new file")
            || l.starts_with(b"deleted file")),
        "File creation, deletion or mode change needs whole-file staging"
    );
    let mut result = headers.concat();
    if ranges.is_empty() {
        result.extend(lines[h..end].concat());
        return Ok(result);
    }
    ensure!(
        ranges.iter().all(|&(lo, hi)| lo <= hi && hi < end - h - 1),
        "Invalid hunk range"
    );
    let header = lines[h].split(|&x| x == b' ').collect::<Vec<_>>();
    ensure!(header.len() >= 4, "Invalid hunk header");
    let (old, new) = (number(header[1])?, number(header[2])?);
    let mut body = Vec::new();
    let (mut removed, mut added, mut context) = (0, 0, 0);
    let rows = &lines[h + 1..end];
    let mut picked = vec![false; rows.len()];
    for &(lo, hi) in ranges {
        picked[lo..=hi].fill(true);
    }
    // Git lists all removals before the additions. Pair them by position
    // before retaining context so replacing only a in [a,b] yields [A,b].
    // The original indices still identify independently selectable +/- rows.
    let inserted = if reverse { b'-' } else { b'+' };
    let mut end_of_file = false;
    let mut emit = |i: usize| -> Result<()> {
        let line = rows[i];
        let sign = match line[0] {
            b' ' => b' ',
            b'+' | b'-' if picked[i] => line[0],
            b'+' | b'-' if line[0] != inserted => b' ',
            b'+' | b'-' => return Ok(()),
            _ => bail!("Unexpected diff record"),
        };
        match sign {
            b'+' => added += 1,
            b'-' => removed += 1,
            _ => context += 1,
        }
        let marker = rows.get(i + 1).filter(|r| r.starts_with(b"\\"));
        if sign == b' ' || sign == inserted {
            ensure!(
                !end_of_file,
                "Select both sides of the change to the final newline"
            );
            end_of_file = marker.is_some();
        }
        body.push(sign);
        body.extend(&line[1..]);
        if let Some(marker) = marker {
            body.extend(*marker);
        }
        Ok(())
    };
    let mut i = 0;
    while i < rows.len() {
        if rows[i].starts_with(b" ") {
            emit(i)?;
            i += 1;
            continue;
        }
        if rows[i].starts_with(b"\\") {
            i += 1;
            continue;
        }
        let mut sides = [Vec::new(), Vec::new()];
        while i < rows.len() && !rows[i].starts_with(b" ") {
            match rows[i][0] {
                b'-' => sides[0].push(i),
                b'+' => sides[1].push(i),
                b'\\' => (),
                _ => bail!("Unexpected diff record"),
            }
            i += 1;
        }
        for n in 0..sides[0].len().max(sides[1].len()) {
            for side in &sides {
                if let Some(&j) = side.get(n) {
                    emit(j)?;
                }
            }
        }
    }
    ensure!(removed + added > 0, "No changes in selected rows");
    result.extend(
        format!(
            "@@ -{old},{} +{new},{} @@\n",
            context + removed,
            context + added
        )
        .as_bytes(),
    );
    result.extend(body);
    Ok(result)
}

fn disk(root: &Path, path: &str) -> Result<Vec<u8>> {
    let file = file_path(root, path)?;
    ensure!(
        file.symlink_metadata()?.is_file(),
        "Expected a regular file"
    );
    Ok(fs::read(file)?)
}
fn replace(root: &Path, path: &str, old: &[u8], new: &[u8]) -> Result<()> {
    let f = file_path(root, path)?;
    let mut tmp = NamedTempFile::new_in(f.parent().context("Missing parent")?)?;
    tmp.write_all(new)?;
    tmp.as_file()
        .set_permissions(f.symlink_metadata()?.permissions())?;
    tmp.as_file().sync_all()?;
    ensure!(disk(root, path)? == old, "File changed before replacement");
    tmp.persist(&f)?;
    ensure!(disk(root, path)? == new, "File changed after replacement");
    Ok(())
}

// The file is never edited by a filter here. Git converts content in memory and
// we require a byte-for-byte round trip before the caller can replace anything.
fn canonical(root: &Path, path: &str, raw: &[u8]) -> Result<Vec<u8>> {
    check_text(root, path)?;
    let oid = string(check(
        run(
            command(
                root,
                &["hash-object", "-w", "--stdin", &format!("--path={path}")],
            ),
            Some(raw),
        )?,
        "hash-object",
    )?)?;
    let view = bytes(
        root,
        &["cat-file", "--filters", &format!("--path={path}"), &oid],
    )?;
    ensure!(
        view == raw,
        "Non-reversible checkout conversion, choose a whole file"
    );
    let content = bytes(root, &["cat-file", "blob", &oid])?;
    ensure!(!content.contains(&0), "Binary file");
    Ok(content)
}
fn rendered(root: &Path, path: &str, content: &[u8]) -> Result<Vec<u8>> {
    let oid = string(check(
        run(
            command(root, &["hash-object", "-w", "--stdin"]),
            Some(content),
        )?,
        "hash-object",
    )?)?;
    let raw = bytes(
        root,
        &["cat-file", "--filters", &format!("--path={path}"), &oid],
    )?;
    ensure!(
        canonical(root, path, &raw)? == content,
        "Cannot preserve working tree bytes"
    );
    Ok(raw)
}

pub(super) fn preview(root: &Path, op: &str, a: &[String]) -> Result<String> {
    let path = arg(a, 0)?;
    let staged = op.starts_with("unstage");
    if op.ends_with("-hunk") || op.ends_with("-lines") {
        let rows = if op.ends_with("-lines") {
            Some((a[2].parse()?, a[3].parse()?))
        } else {
            None
        };
        let data = patch(root, path, staged, a[1].parse()?, rows, staged)?;
        return Ok(format!(
            "{a:?}\n{}\n{}",
            hash(&data),
            String::from_utf8_lossy(&data)
        ));
    }
    let mut details = Vec::new();
    for name in a {
        check_file(root, name)?;
        let f = file_path(root, name)?;
        let version = match f.symlink_metadata() {
            Ok(m) if m.is_symlink() => format!("link {:?}", fs::read_link(f)?),
            Ok(m) if m.is_file() => format!("{} bytes {}", m.len(), hash(&fs::read(f)?)),
            Ok(_) => bail!("Unsupported file type"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "absent".into(),
            Err(e) => return Err(e.into()),
        };
        details.push(format!("{name:?} {version}"));
    }
    if op == "ignore" {
        details.push(inspect(root, "why", a)?);
    } else {
        let mut opts = vec![
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--stat",
        ];
        if staged {
            opts.push("--cached");
        }
        opts.push("--");
        // Unlike add/restore, git diff takes its pathspec only as arguments.
        // Bound each display-only batch, allowing for Windows quoting.
        let fixed = opts.len();
        let mut length = 0;
        for name in a {
            if opts.len() > fixed && length + name.len() + 3 > 15_000 {
                details.push(String::from_utf8_lossy(&bytes(root, &opts)?).into_owned());
                opts.truncate(fixed);
                length = 0;
            }
            length += name.len() + 3;
            opts.push(name);
        }
        details.push(String::from_utf8_lossy(&bytes(root, &opts)?).into_owned());
    }
    Ok(details.join("\n"))
}

pub(super) fn edit(root: &Path, op: &str, a: &[String], j: &mut Journal) -> Result<String> {
    let p = arg(a, 0)?;
    check_file(root, p)?;
    let h = head(root)?;
    if op == "ignore" {
        ensure!(
            a.len() == 1 && !p.contains(['\r', '\n', '\\']) && !p.ends_with(' '),
            "Unrepresentable ignore rule"
        );
        ensure!(
            bytes(root, &["ls-files", "--", p])?.is_empty(),
            "File already tracked"
        );
        let target = root.join(".gitignore");
        j.file(root, ".gitignore")?;
        let existed = target.try_exists()?;
        let old = if existed {
            disk(root, ".gitignore")?
        } else {
            Vec::new()
        };
        let mut new = old.clone();
        if !new.is_empty() && !new.ends_with(b"\n") {
            new.push(b'\n');
        }
        new.push(b'/');
        for b in p.as_bytes() {
            if matches!(b, b'[' | b']' | b'*' | b'?') {
                new.push(b'\\');
            }
            new.push(*b);
        }
        new.push(b'\n');
        if existed {
            replace(root, ".gitignore", &old, &new)?;
        } else {
            File::create_new(&target)?.write_all(&new)?;
        }
        return Ok("Updated .gitignore".into());
    }
    let before = j.index(root)?;
    let idx = Index::copy_from_worktree(root, before.as_deref())?;
    match op {
        "stage" | "stage-ignored" | "unstage" => {
            let opts: &[&str] = match op {
                "stage" => &["add"],
                "stage-ignored" => &["add", "-f"],
                _ if h.is_some() => &["restore", "--staged"],
                _ => &["rm", "--cached"],
            };
            for path in a {
                check_file(root, path)?;
            }
            idx.batch(root, opts, a.iter().map(String::as_str))?;
        }
        "discard" => {
            ensure!(
                a.len() == 1 && !bytes(root, &["ls-files", "--", p])?.is_empty(),
                "Discard requires one tracked path"
            );
            j.file(root, p)?;
            ensure!(
                journal::read_index(root)? == before && head(root)? == h,
                "Stale index"
            );
            bytes(root, &["restore", "--worktree", "--", p])?;
            ensure!(
                bytes(root, &["diff", "--no-ext-diff", "--name-only", "--", p])?.is_empty(),
                "File differs from index after restore"
            );
            return Ok(format!("Restored {p:?}; recovery {}", j.id()));
        }
        _ => {
            let n = arg(a, 1)?.parse()?;
            let unstage = op.starts_with("unstage");
            let range = if op.ends_with("-lines") {
                ensure!(a.len() == 4, "Expected PATH HUNK FIRST LAST");
                Some((arg(a, 2)?.parse()?, arg(a, 3)?.parse()?))
            } else {
                ensure!(a.len() == 2, "Expected PATH HUNK");
                None
            };
            let delta = patch(root, p, unstage, n, range, unstage)?;
            if op == "discard-hunk" {
                j.file(root, p)?;
                let was = disk(root, p)?;
                let old = canonical(root, p, &was)?;
                let source = idx.blob(root, p)?;
                idx.apply(root, &delta, false)?;
                let new = merge(root, &old, &idx.blob(root, p)?, &source)?;
                let raw = rendered(root, p, &new)?;
                ensure!(
                    journal::read_index(root)? == before && head(root)? == h,
                    "Stale selection"
                );
                replace(root, p, &was, &raw)?;
                return Ok(format!("Discarded hunk; recovery {}", j.id()));
            }
            idx.apply(root, &delta, unstage)?;
            ensure!(
                patch(root, p, unstage, n, range, unstage)? == delta,
                "Diff changed, reselect"
            );
        }
    }
    idx.install(root, &before, &h, j)?;
    Ok(format!("Index updated; recovery {}", j.id()))
}

pub(super) fn merge(root: &Path, ours: &[u8], base: &[u8], theirs: &[u8]) -> Result<Vec<u8>> {
    if ours == base {
        return Ok(theirs.into());
    }
    if theirs == base {
        return Ok(ours.into());
    }
    let tmp = tempfile::tempdir()?;
    let names = ["current", "base", "incoming"].map(|s| tmp.path().join(s));
    for (p, data) in names.iter().zip([ours, base, theirs]) {
        fs::write(p, data)?;
    }
    let mut cmd = command(
        root,
        &[
            "merge-file",
            "-p",
            "--diff3",
            "-L",
            "current",
            "-L",
            "base",
            "-L",
            "incoming",
            "--",
        ],
    );
    cmd.args(names);
    let out = run(cmd, None)?;
    if out.status.code().is_some_and(|c| (1..=127).contains(&c)) {
        bail!(
            "Overlapping edits; no files written\n{}",
            String::from_utf8_lossy(&out.stdout[..out.stdout.len().min(4096)])
        );
    }
    check(out, "merge-file")
}

pub(super) fn put(idx: &Index, root: &Path, path: &str, data: &[u8]) -> Result<()> {
    let hash = string(check(
        run(command(root, &["hash-object", "-w", "--stdin"]), Some(data))?,
        "hash-object",
    )?)?;
    let entry = idx.run(root, &["ls-files", "-s", "-z", "--", path], None)?;
    let mode = std::str::from_utf8(
        entry
            .split(|&x| x == b' ')
            .next()
            .context("Missing file mode")?,
    )?;
    ensure!(
        matches!(mode, "100644" | "100755"),
        "Not a regular indexed file"
    );
    idx.run(
        root,
        &["update-index", "--cacheinfo", mode, &hash, path],
        None,
    )?;
    ensure!(idx.blob(root, path)? == data, "Unexpected blob");
    Ok(())
}

fn peer(root: &Path, path: &str) -> Result<PathBuf> {
    let target = verified_root(&root.join(path))?;
    ensure!(
        root != target
            && text(
                root,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"]
            )? == text(
                &target,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"]
            )?,
        "Expected a different worktree of this repository"
    );
    Ok(target)
}

pub(super) fn inspect(root: &Path, op: &str, a: &[String]) -> Result<String> {
    if op == "features" {
        let shallow = text(root, &["rev-parse", "--is-shallow-repository"])?;
        let sparse = opt(root, &["config", "--bool", "--get", "core.sparseCheckout"])?
            .unwrap_or_else(|| "false".into());
        let promisor = opt(
            root,
            &[
                "config",
                "--name-only",
                "--get-regexp",
                r"^remote\..*\.promisor$",
            ],
        )?
        .unwrap_or_default();
        let mut lines = vec![format!(
            "shallow={shallow} sparse={sparse} promisor={promisor:?}"
        )];
        if let Some(p) = a.first() {
            let f = file_path(root, p)?;
            let stage = text(root, &["ls-files", "-ts", "--", p])?;
            lines.push(stage.clone());
            if stage.starts_with("S ") {
                lines.push("skip-worktree".into());
            }
            if stage.contains(" 160000 ") && f.join(".git").try_exists()? {
                verified_root(&f)?;
                lines.push(format!(
                    "submodule HEAD={:?}\n{}",
                    head(&f)?,
                    text(&f, &["status", "--short"])?
                ));
            }
            if f.symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() < 1024)
            {
                let data = fs::read(f)?;
                if data.starts_with(b"version https://git-lfs.github.com/spec/v1\n") {
                    lines.extend(
                        String::from_utf8_lossy(&data)
                            .lines()
                            .filter(|s| s.starts_with("oid sha256:") || s.starts_with("size "))
                            .map(str::to_owned),
                    );
                }
            }
        }
        return Ok(lines.join("\n"));
    }
    if op == "why" {
        let p = arg(a, 0)?;
        file_path(root, p)?;
        let tracked = text(root, &["ls-files", "-t", "--", p])?;
        // check-ignore rejects --literal-pathspecs. A ./ prefix prevents a
        // leading colon or dash from being interpreted as special syntax.
        let mut cmd = git(root);
        cmd.args(["check-ignore", "-v", "--no-index", "--", &format!("./{p}")]);
        let out = run(cmd, None)?;
        let rule = if out.status.code() == Some(1) {
            "No matching rule".into()
        } else {
            string(check(out, "check-ignore")?)?
        };
        return Ok(format!(
            "{}\n{rule}",
            if tracked.is_empty() {
                "Untracked"
            } else {
                &tracked
            }
        ));
    }
    let target = peer(root, arg(a, 0)?)?;
    let p = arg(a, 1)?;
    let mut rows = Vec::new();
    for dir in [root, &target] {
        let t = head(dir)?
            .map(|oid| text(dir, &["ls-tree", &oid, "--", p]))
            .transpose()?
            .unwrap_or_default();
        let i = text(dir, &["ls-files", "-s", "--", p])?;
        let d = file_path(dir, p)?;
        let raw = if d.try_exists()? {
            hash(&disk(dir, p)?)
        } else {
            "absent".to_owned()
        };
        rows.push(format!(
            "{}\nHEAD {t}\nindex {i}\ndisk sha256 {raw}",
            dir.display()
        ));
    }
    if let (Some(left), Some(right)) = (head(root)?, head(&target)?) {
        let base = opt(root, &["merge-base", &left, &right])?;
        if let Some(base) = base {
            let outcome = run(
                command(root, &["merge-tree", "--write-tree", &left, &right]),
                None,
            )?;
            let forecast = match outcome.status.code() {
                Some(0) => "clean",
                Some(1) => "conflicts",
                _ => "unknown",
            };
            rows.push(format!("Merge base {base}; committed changes: {forecast}"));
        } else {
            rows.push("No common base found".into());
        }
    }
    Ok(rows.join("\n"))
}

pub(super) fn transfer(
    root: &Path,
    a: &[String],
    moving: bool,
    journal: Option<&mut Journal>,
) -> Result<String> {
    ensure!(
        (4..=5).contains(&a.len()),
        "Expected DEST PATH staged|unstaged INDEX [disk|both|keep]"
    );
    let b = peer(root, arg(a, 0)?)?;
    let p = arg(a, 1)?;
    let staged = match arg(a, 2)? {
        "staged" => true,
        "unstaged" => false,
        _ => bail!("Expected staged or unstaged"),
    };
    let n = arg(a, 3)?.parse()?;
    let mode = a.get(4).map(String::as_str).unwrap_or("disk");
    ensure!(
        matches!(mode, "disk" | "both" | "keep"),
        "Expected disk, both or keep"
    );
    let to_index = mode == "both" || (mode == "keep" && staged);
    let (ha, hb) = (head(root)?, head(&b)?);
    let (ia, ib) = (journal::read_index(root)?, journal::read_index(&b)?);
    let (old_a, old_b) = (disk(root, p)?, disk(&b, p)?);
    let (da, db) = (canonical(root, p, &old_a)?, canonical(&b, p, &old_b)?);
    let source = if staged {
        Index::from_head(root)?
    } else {
        Index::from(ia.as_deref())?
    };
    let base = source.blob(root, p)?;
    let delta = patch(root, p, staged, n, None, false)?;
    source.apply(root, &delta, false)?;
    let incoming = source.blob(root, p)?;
    let next_b = merge(root, &db, &base, &incoming)?;
    ensure!(next_b != db, "Destination already has the selected change");
    let out_b = rendered(&b, p, &next_b)?;
    let target = Index::from(ib.as_deref())?;
    if to_index {
        let old = target.blob(&b, p)?;
        put(&target, &b, p, &merge(&b, &old, &base, &incoming)?)?;
    }
    let cleanup = Index::from(ia.as_deref())?;
    let out_a = if moving {
        if staged {
            cleanup.apply(root, &patch(root, p, true, n, None, true)?, true)?;
        }
        let new = merge(root, &da, &incoming, &base)?;
        ensure!(
            new != da && merge(root, &new, &base, &incoming)? == da,
            "Could not verify source remainder"
        );
        rendered(root, p, &new)?
    } else {
        Vec::new()
    };
    let preview = format!(
        "{} {p:?} → {} ({mode})\n{} → {}\n{}\nSource {}\n{}",
        if moving { "Move" } else { "Copy" },
        b.display(),
        hash(&old_b),
        hash(&out_b),
        repo_version(&b)?,
        hash(&old_a),
        String::from_utf8_lossy(&delta)
    );
    let Some(j) = journal else {
        return Ok(preview);
    };
    let valid_source = || -> Result<bool> {
        Ok(head(root)? == ha && journal::read_index(root)? == ia && disk(root, p)? == old_a)
    };
    ensure!(j.index(&b)? == ib, "Destination index changed");
    j.file(&b, p)?;
    if moving {
        ensure!(j.index(root)? == ia, "Source index changed");
        j.file(root, p)?;
    }
    ensure!(
        valid_source()?
            && disk(&b, p)? == old_b
            && head(&b)? == hb
            && journal::read_index(&b)? == ib,
        "Source or destination changed"
    );
    if to_index {
        target.install(&b, &ib, &hb, j)?;
    }
    let expected = if to_index { Some(target.data()?) } else { ib };
    ensure!(
        head(&b)? == hb && journal::read_index(&b)? == expected,
        "Destination changed before disk update"
    );
    replace(&b, p, &old_b, &out_b)?;
    let valid_b = || -> Result<bool> {
        Ok(head(&b)? == hb && journal::read_index(&b)? == expected && disk(&b, p)? == out_b)
    };
    ensure!(valid_b()?, "Destination changed, source preserved");
    j.log("B_verified")?;
    if moving {
        ensure!(
            valid_source()? && valid_b()?,
            "Copy verified, changed source or destination. Cleanup cancelled"
        );
        if staged {
            cleanup.install(root, &ia, &ha, j)?;
        }
        ensure!(
            head(root)? == ha && valid_b()?,
            "Source cleanup interrupted, inspect both copies"
        );
        replace(root, p, &old_a, &out_a)?;
        j.log("A_verified")?;
    }
    Ok(format!("{preview}\nVerified. recovery {}", j.id()))
}
