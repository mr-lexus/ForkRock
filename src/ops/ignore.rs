//! Edits are bound to one exact revision of one ignore file.
use super::{changes::Index, *};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Project,
    Local,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Self::Project => ".gitignore",
            Self::Local => "info/exclude",
        }
    }
    fn parse(name: &str) -> Result<Self> {
        match name {
            ".gitignore" => Ok(Self::Project),
            "info/exclude" => Ok(Self::Local),
            _ => bail!("Unknown ignore file"),
        }
    }

    fn path(self, root: &Path) -> Result<PathBuf> {
        if self == Self::Project {
            return file_path(root, self.name());
        }
        let path = gitpath(root, "info/exclude")?;
        let info = path.parent().context("Missing info directory")?;
        let common = PathBuf::from(text(
            root,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?);
        ensure!(
            info.parent()
                .context("Invalid Git directory")?
                .canonicalize()?
                == common.canonicalize()?
                && info.file_name().is_some_and(|s| s == "info"),
            "Unexpected exclude path"
        );
        match info.symlink_metadata() {
            Ok(m) => ensure!(
                m.is_dir() && info.canonicalize()?.starts_with(common.canonicalize()?),
                "Unsafe info directory"
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        Ok(path)
    }
}

fn read(path: &Path) -> Result<Option<String>> {
    match path.symlink_metadata() {
        Ok(m) => ensure!(m.is_file(), "Expected a regular ignore file"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let text = fs::read_to_string(path).context("Ignore file must be UTF-8")?;
    ensure!(!text.contains('\0'), "Binary ignore file");
    Ok(Some(text))
}

pub fn stop_args(root: &Path, name: &str) -> Result<Vec<String>> {
    let state = rules(root, Scope::Project)?;
    Ok(vec![
        "stop-ignore".into(),
        Scope::Project.name().into(),
        state.stamp,
        name.into(),
        selection::fingerprint(root, name)?,
    ])
}

pub struct Rules {
    pub scope: Scope,
    pub stamp: String,
    pub rows: Vec<(usize, String)>,
}

pub fn rules(root: &Path, scope: Scope) -> Result<Rules> {
    let path = scope.path(&verified_root(root)?)?;
    let old = read(&path)?;
    let rows = old
        .as_deref()
        .unwrap_or("")
        .trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
        .filter(|(_, s)| !s.trim().is_empty() && !s.starts_with('#'))
        .map(|(i, s)| (i + 1, s.to_string()))
        .collect();
    Ok(Rules {
        scope,
        stamp: stamp(old.as_deref()),
        rows,
    })
}

fn stamp(text: Option<&str>) -> String {
    text.map(|s| hash(s.as_bytes()))
        .unwrap_or_else(|| "absent".into())
}

/// Match the literal path, including metacharacters and spaces at the end.
pub fn literal(path: &str) -> Result<String> {
    ensure!(
        !path.is_empty() && !path.chars().any(char::is_control),
        "Unsupported path for an ignore rule"
    );
    let mut rule = String::from("/");
    for c in path.chars() {
        if matches!(c, '[' | ']' | '?' | '*' | '\\' | ' ') {
            rule.push('\\');
        }
        rule.push(c);
    }
    Ok(rule)
}

struct Edit {
    path: PathBuf,
    old: Option<String>,
    new: String,
    review: String,
}

fn pattern(rule: &str) -> Result<()> {
    ensure!(
        !rule.trim().is_empty() && !rule.starts_with('#') && !rule.chars().any(char::is_control),
        "Enter one non-comment pattern per line"
    );
    Ok(())
}

fn append(text: &mut String, rules: &[String]) -> Result<()> {
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    if !text.is_empty() && !text.ends_with('\n') {
        text.push_str(end);
    }
    for rule in rules {
        pattern(rule)?;
        text.push_str(rule);
        text.push_str(end);
    }
    Ok(())
}

fn edit(root: &Path, op: &str, a: &[String]) -> Result<Edit> {
    let scope = Scope::parse(&a[0])?;
    let path = scope.path(root)?;
    let old = read(&path)?;
    ensure!(
        stamp(old.as_deref()) == a[1],
        "Ignore rules changed. Reopen the list"
    );
    let mut new = old.clone().unwrap_or_default();
    let mut review = format!("{}\n{}\n\n", scope.name(), path.display());
    if op == "stop-ignore" {
        let name = &a[2];
        ensure!(
            scope == Scope::Project && file_path(root, name)? != path,
            "Choose a tracked file other than .gitignore"
        );
        let file = file_path(root, name)?;
        ensure!(
            file.symlink_metadata()?.is_file()
                && file.canonicalize()? != path.canonicalize().unwrap_or_else(|_| path.clone()),
            "Expected a regular tracked file"
        );
        ensure!(
            selection::fingerprint(root, name)? == a[3],
            "Working file changed"
        );
        ensure!(
            !bytes(root, &["ls-files", "--", name])?.is_empty(),
            "File is no longer tracked"
        );
        let rule = literal(name)?;
        append(&mut new, std::slice::from_ref(&rule))?;
        review += &format!(
            "Stop tracking {name:?} and keep the file on disk.\nGit will stage its removal if committed previously.\nCommitting that removal affects everyone using the repository.\n\n+ {rule}"
        );
    } else {
        match a[2].as_str() {
            "add" => {
                append(&mut new, &a[3..])?;
                review += "Add rules · other matching paths may also be ignored.\nTracked files remain tracked.\n\n";
                for rule in &a[3..] {
                    review += &format!("+ {rule}\n");
                }
            }
            "edit" | "remove" => {
                let replace = a[2] == "edit";
                ensure!(a.len() == if replace { 5 } else { 4 }, "Invalid rule edit");
                let line: usize = a[3].parse()?;
                let bom = if new.starts_with('\u{feff}') { 3 } else { 0 };
                let mut start = bom;
                let mut rows = new[bom..].split_inclusive('\n');
                ensure!(line > 0, "Invalid rule number");
                for row in rows.by_ref().take(line - 1) {
                    start += row.len();
                }
                let row = rows.next().context("Rule missing")?;
                let body = row.trim_end_matches(['\n', '\r']);
                pattern(body)?;
                review += &format!("Line {line}\n- {body}\n");
                if replace {
                    pattern(&a[4])?;
                    review += &format!("+ {}", a[4]);
                    new.replace_range(start..start + body.len(), &a[4]);
                } else {
                    new.replace_range(start..start + row.len(), "");
                }
            }
            _ => bail!("Choose add, edit or remove"),
        }
    }
    Ok(Edit {
        path,
        old,
        new,
        review,
    })
}

pub(super) fn preview(root: &Path, op: &str, a: &[String]) -> Result<String> {
    Ok(edit(root, op, a)?.review)
}

fn replace(path: &Path, old: Option<&str>, new: Option<&str>) -> Result<()> {
    let parent = path.parent().context("Missing parent")?;
    if !parent.try_exists()? {
        fs::create_dir(parent)?;
    }
    ensure!(read(path)?.as_deref() == old, "Ignore file changed");
    let Some(text) = new else {
        fs::remove_file(path)?;
        return Ok(());
    };
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(text.as_bytes())?;
    if old.is_some() {
        temp.as_file()
            .set_permissions(path.symlink_metadata()?.permissions())?;
    }
    temp.as_file().sync_all()?;
    ensure!(
        read(path)?.as_deref() == old,
        "Ignore file changed during write"
    );
    if old.is_some() {
        temp.persist(path)?;
    } else {
        temp.persist_noclobber(path)?;
    }
    Ok(())
}

pub(super) fn execute(root: &Path, op: &str, a: &[String], j: &mut Journal) -> Result<String> {
    let scope = Scope::parse(&a[0])?;
    let plan = edit(root, op, a)?;
    j.log(&format!("ignore file {:?}", plan.path))?;
    if let Some(old) = &plan.old {
        j.save("rules", old.as_bytes())?;
    } else {
        j.log("ignore file absent")?;
    }
    let write = || {
        ensure!(scope.path(root)? == plan.path, "Ignore file moved");
        replace(&plan.path, plan.old.as_deref(), Some(&plan.new))
    };
    if op == "stop-ignore" {
        no_sequence(root)?;
        let name = &a[2];
        let h = head(root)?;
        let before = j.index(root)?;
        j.snapshot_file(root, name, Some(&a[3]))?;
        let index = Index::copy_from_worktree(root, before.as_deref())?;
        // Never force removal when the index holds a third, unique version.
        index
            .run(root, &["rm", "--cached", "--", name], None)
            .context("Cannot stop tracking safely. Check staged changes")?;
        let mut wrote = false;
        let result = index.install_with(root, &before, &h, j, || {
            ensure!(
                selection::fingerprint(root, name)? == a[3],
                "Working file changed"
            );
            write()?;
            wrote = true;
            Ok(())
        });
        if let Err(e) = result {
            if wrote && journal::read_index(root)? == before {
                replace(&plan.path, Some(&plan.new), plan.old.as_deref())
                    .context("Rollback blocked. Check the recovery copy")?;
            }
            return Err(e);
        }
        return Ok(format!(
            "Stopped tracking {name:?}. Working file retained.\nUpdated .gitignore · recovery {}",
            j.id()
        ));
    }
    write()?;
    Ok(format!(
        "Updated {} · recovery {}",
        plan.path.display(),
        j.id()
    ))
}
