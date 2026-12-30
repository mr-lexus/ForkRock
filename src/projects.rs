//! User-scoped project bookmarks, independent of Git remotes and local profiles.
use crate::{
    repository::{Repo, clean},
    state_dir,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env,
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub fn help() -> &'static str {
    "project list [QUERY] | init NEW_PATH | clone URL NEW_PATH | add [PATH] | pin KEY | unpin KEY | alias KEY [NAME]
project forget KEY | relocate KEY PATH    KEY = number, exact name or path
project edit [FILE [LINE]] | open-with PROGRAM [ARGS...] | files [DIR] | shell [DIR] | page FILE | copy TEXT
project tmux [new|%PANE] | tools | tool KIND [PROGRAM ARGS...]
Tool kinds: editor, files, shell, pager, clipboard. Use {path} and {line} in arguments."
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    schema: u32,
    next_id: u64,
    entries: Vec<Entry>,
    tools: BTreeMap<String, Vec<String>>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    id: u64,
    #[cfg_attr(unix, serde(with = "native_path"))]
    path: PathBuf,
    #[cfg_attr(unix, serde(with = "native_path"))]
    admin: PathBuf,
    identity: [u64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trust: Option<Trust>,
    alias: String,
    pinned: bool,
}

// A bookmark (including one created by the CLI) is not evidence of consent.
// The admin directory identity is already part of Entry.
#[derive(Serialize, Deserialize, PartialEq)]
struct Trust {
    root: [u64; 2],
    #[cfg_attr(unix, serde(with = "native_path"))]
    common: PathBuf,
    common_id: [u64; 2],
}

impl Trust {
    fn for_repo(repo: &Repo) -> Result<Self> {
        Ok(Self {
            root: identity(&repo.root)?,
            common: repo.common.clone(),
            common_id: identity(&repo.common)?,
        })
    }
}

// Most paths stay human-readable. Unix also permits paths with arbitrary bytes.
#[cfg(unix)]
mod native_path {
    use serde::{Deserialize, Deserializer, Serializer};
    use std::{
        ffi::OsString,
        os::unix::ffi::{OsStrExt, OsStringExt},
        path::{Path, PathBuf},
    };

    pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        match path.to_str() {
            Some(s) => serializer.serialize_str(s),
            None => serializer.serialize_bytes(path.as_os_str().as_bytes()),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Text(String),
            Bytes(Vec<u8>),
        }
        Ok(match Stored::deserialize(deserializer)? {
            Stored::Text(s) => s.into(),
            Stored::Bytes(bytes) => OsString::from_vec(bytes).into(),
        })
    }
}

#[cfg(unix)]
fn identity(path: &Path) -> Result<[u64; 2]> {
    use std::os::unix::fs::MetadataExt;
    let m = path.metadata()?;
    Ok([m.dev(), m.ino()])
}

#[cfg(windows)]
fn identity(path: &Path) -> Result<[u64; 2]> {
    use std::os::windows::fs::MetadataExt;
    let m = path.metadata()?;
    Ok([m.creation_time(), u64::from(m.file_attributes() & 0x400)])
}

impl Entry {
    fn present(&self) -> bool {
        self.path.is_dir() && identity(&self.admin).ok() == Some(self.identity)
    }

    fn matches(&self, key: &str) -> bool {
        if let Ok(number) = key.parse::<u64>() {
            return number == self.id;
        }
        let path = Path::new(key);
        self.alias.eq_ignore_ascii_case(key)
            || self.path == path
            || self.path.file_name() == Some(path.as_os_str())
    }

    fn path_matches(&self, repo: &Repo) -> bool {
        self.path == repo.root
            || self
                .path
                .canonicalize()
                .is_ok_and(|p| repo.root.canonicalize().is_ok_and(|r| r == p))
    }

    fn open(&self) -> Result<Repo> {
        ensure!(
            self.present(),
            "Missing or replaced project. Use relocate or forget."
        );
        let repo = Repo::discover(&self.path)?;
        ensure!(
            self.path_matches(&repo) && repo.admin.canonicalize()? == self.admin.canonicalize()?,
            "Repository changed. Review the path before using relocate."
        );
        Ok(repo)
    }
}

impl Registry {
    fn read(path: &Path) -> Result<Self> {
        ensure!(!path.is_symlink(), "Refusing a linked project registry");
        let file = match File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    schema: 1,
                    next_id: 1,
                    entries: Vec::new(),
                    tools: BTreeMap::new(),
                });
            }
            Err(e) => return Err(e.into()),
        };
        let registry: Self =
            serde_json::from_reader(file).context("Cannot read project registry")?;
        ensure!(registry.schema == 1, "Unsupported project registry version");
        Ok(registry)
    }

    fn index(&self, key: &str) -> Result<usize> {
        ensure!(!key.is_empty(), "Expected a project key");
        let mut hits = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.matches(key));
        let (index, _) = hits.next().context("No such project. See project list")?;
        ensure!(
            hits.next().is_none(),
            "Ambiguous project name. Use the number or full path."
        );
        Ok(index)
    }

    fn add(&mut self, repo: &Repo, relocate: Option<usize>) -> Result<()> {
        ensure!(repo.unchanged(), "Project moved or changed");
        // Avoid resolving every bookmarked path (including offline mounts)
        // when switching back to a known checkout.
        let existing = self
            .entries
            .iter()
            .position(|e| e.path == repo.root)
            .or_else(|| self.entries.iter().position(|e| e.path_matches(repo)));
        let identity = identity(&repo.admin)?;
        let mut entry = if let Some(i) = relocate {
            ensure!(
                existing.is_none() || existing == Some(i),
                "Destination already registered"
            );
            self.entries.remove(i)
        } else if let Some(i) = existing {
            ensure!(
                self.entries[i].identity == identity,
                "Project replaced. Use relocate after review."
            );
            self.entries.remove(i)
        } else {
            let id = self.next_id;
            self.next_id = id.checked_add(1).context("Project number overflow")?;
            Entry {
                id,
                path: PathBuf::new(),
                admin: PathBuf::new(),
                identity,
                trust: None,
                alias: String::new(),
                pinned: false,
            }
        };
        if relocate.is_some() || entry.path != repo.root || entry.admin != repo.admin {
            entry.trust = None;
        }
        entry.path.clone_from(&repo.root);
        entry.admin.clone_from(&repo.admin);
        entry.identity = identity;
        self.entries.insert(0, entry);
        Ok(())
    }

    fn choices(&self, query: &str) -> Vec<(u64, String)> {
        let term = query.to_lowercase();
        let mut rows = vec![];
        for pinned in [true, false] {
            for e in self.entries.iter().filter(|e| e.pinned == pinned) {
                let path = e.path.to_string_lossy();
                if !path.to_lowercase().contains(&term)
                    && !e.alias.to_lowercase().contains(&term)
                    && e.id.to_string() != query
                {
                    continue;
                }
                let path = if path.chars().any(char::is_control) || e.path.to_str().is_none() {
                    format!("{:?}", e.path)
                } else {
                    path.into_owned()
                };
                let name = if e.alias.is_empty() {
                    path
                } else {
                    format!("{} · {path}", e.alias)
                };
                let pin = if e.pinned { "*" } else { " " };
                let missing = if e.present() {
                    ""
                } else {
                    " [missing or replaced]"
                };
                rows.push((e.id, clean(&format!("{pin} {} · {name}{missing}", e.id))));
            }
        }
        rows
    }

    fn list(&self, query: &str) -> String {
        let rows = self.choices(query);
        if rows.is_empty() {
            "No matching projects".into()
        } else {
            rows.into_iter()
                .map(|(_, label)| label)
                .collect::<Vec<_>>()
                .join("\n")
        }
    }
}

fn read() -> Result<Registry> {
    Registry::read(&state_dir()?.join("projects.json"))
}

fn update(change: impl FnOnce(&mut Registry) -> Result<()>) -> Result<()> {
    let dir = state_dir()?;
    let path = dir.join("projects.json");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("projects.lock"))?;
    crate::profile::with_write_lock(lock, "Project registry is busy", || {
        let mut registry = Registry::read(&path)?;
        change(&mut registry)?;
        let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer_pretty(&mut temp, &registry)?;
        temp.flush()?;
        temp.as_file().sync_all()?;
        temp.persist(&path)?;
        Ok(())
    })
}

pub fn remember(repo: &Repo) -> Result<()> {
    // A just-approved or reopened checkout is already first. In particular,
    // don't sync the same registry twice on the first interactive launch.
    if let Some(first) = read()?.entries.first()
        && first.path == repo.root
        && first.admin == repo.admin
        && first.identity == identity(&repo.admin)?
        && repo.unchanged()
    {
        return Ok(());
    }
    update(|r| r.add(repo, None))
}

pub fn trusted(repo: &Repo) -> Result<bool> {
    let registry = read()?;
    let Some(entry) = registry.entries.iter().find(|e| e.path == repo.root) else {
        return Ok(false);
    };
    Ok(entry.admin == repo.admin
        && entry.identity == identity(&repo.admin)?
        && entry.trust.as_ref() == Some(&Trust::for_repo(repo)?)
        && repo.unchanged())
}

/// Only called after explicit approval of this exact worktree in the UI.
pub fn trust(repo: &Repo) -> Result<()> {
    repo.verify()?;
    update(|registry| {
        let existing = registry.entries.iter().position(|e| e.path == repo.root);
        registry.add(repo, existing)?;
        registry.entries[0].trust = Some(Trust::for_repo(repo)?);
        ensure!(repo.unchanged(), "Project changed while granting trust");
        Ok(())
    })
}

pub fn revoke(repo: &Repo) -> Result<()> {
    update(|registry| {
        for entry in &mut registry.entries {
            if entry.path == repo.root {
                entry.trust = None;
            }
        }
        Ok(())
    })
}

pub fn list() -> Result<String> {
    Ok(read()?.list(""))
}

/// Keep the stable registry ID separate from user-controlled aliases and paths.
pub fn choices() -> Result<Vec<(u64, String)>> {
    Ok(read()?.choices(""))
}

pub fn init(path: &Path) -> Result<String> {
    ensure!(
        path.is_absolute() && path.file_name().is_some(),
        "Enter an absolute path for a new project directory"
    );
    // Reserve the directory first: git init on an existing path would reinitialize it.
    std::fs::create_dir(path).context("Choose a new directory under an existing parent")?;
    let result = crate::git::git(path)
        .args(["init", "--quiet"])
        .output()
        .context("Directory created. Check its contents before retrying git init")?;
    ensure!(
        result.status.success(),
        "Git init failed. Inspect the new directory before retrying"
    );
    let repo = Repo::discover(path)?;
    ensure!(
        repo.root.canonicalize()? == path.canonicalize()?,
        "Unexpected project root"
    );
    remember(&repo).context("Project created but could not be added to the registry")?;
    Ok(format!("Project created at {}", repo.root.display()))
}

pub fn resolve(key: &str) -> Result<Repo> {
    let registry = read()?;
    if key.parse::<u64>().is_ok() || registry.entries.iter().any(|e| e.matches(key)) {
        return registry.entries[registry.index(key)?].open();
    }
    let path = Path::new(key);
    ensure!(
        path.is_dir(),
        "Project not found. Use an existing directory or project number."
    );
    Repo::discover(path)
}

// Resolve bare names from absolute PATH entries only. Never let a checkout
// provide a replacement executable via the launcher's current directory.
pub(crate) fn program(repo: &Repo, name: &str) -> Result<PathBuf> {
    let path = Path::new(name);
    let absolute = path.is_absolute();
    ensure!(
        absolute || (path.file_name() == Some(path.as_os_str()) && !name.is_empty()),
        "Use an absolute program path or a bare executable name"
    );
    let mut candidates = if absolute {
        vec![path.to_owned()]
    } else {
        env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(path))
            .collect()
    };
    #[cfg(windows)]
    for exe in &mut candidates {
        if exe.extension().is_none() {
            exe.set_extension("exe");
        }
        ensure!(
            exe.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("exe")),
            "Use a native .exe program"
        );
    }
    let root = repo.root.canonicalize()?;
    for exe in candidates.drain(..) {
        if !exe.is_file() || exe.canonicalize()?.starts_with(&root) {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if exe.metadata()?.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }
        return Ok(exe);
    }
    bail!("Tool not found outside the worktree. Check project tools or set an absolute path.")
}

pub(crate) fn command(repo: &Repo, name: &str) -> Result<Command> {
    let mut cmd = Command::new(program(repo, name)?);
    cmd.current_dir(&repo.root);
    for key in [
        "OPENAI_API_KEY",
        "ANTHROPIC_API_KEY",
        "FORKROCK_AI_KEY",
        "CODEX_API_KEY",
        "CODEX_ACCESS_TOKEN",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_CONFIG",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
    ] {
        cmd.env_remove(key);
    }
    Ok(cmd)
}

fn default_tool(kind: &str) -> Result<Vec<String>> {
    let tool = match kind {
        "editor" => env::var("VISUAL")
            .or_else(|_| env::var("EDITOR"))
            .unwrap_or_else(|_| if cfg!(windows) { "notepad" } else { "vi" }.into()),
        "files" if cfg!(windows) => "explorer".into(),
        "files" if cfg!(target_os = "macos") => "open".into(),
        "files" => "xdg-open".into(),
        "shell" if cfg!(windows) => env::var("COMSPEC").unwrap_or_else(|_| "cmd".into()),
        "shell" => env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into()),
        "pager" => {
            env::var("PAGER").unwrap_or_else(|_| if cfg!(windows) { "more" } else { "less" }.into())
        }
        "clipboard" if cfg!(windows) || env::var_os("WSL_DISTRO_NAME").is_some() => {
            "clip.exe".into()
        }
        "clipboard" if cfg!(target_os = "macos") => "pbcopy".into(),
        "clipboard" if env::var_os("WAYLAND_DISPLAY").is_some() => "wl-copy".into(),
        "clipboard" if env::var_os("DISPLAY").is_some() => {
            return Ok(vec![
                "xclip".into(),
                "-selection".into(),
                "clipboard".into(),
            ]);
        }
        _ => bail!("No clipboard available. Configure project tool clipboard PROGRAM"),
    };
    if matches!(kind, "editor" | "pager") && !Path::new(&tool).is_file() {
        return Ok(shell_words::split(&tool)?);
    }
    Ok(vec![tool])
}

fn checked_path(repo: &Repo, name: &str, directory: bool) -> Result<PathBuf> {
    let path = repo.root.join(name);
    let real = path
        .canonicalize()
        .with_context(|| format!("Cannot open {path:?}"))?;
    ensure!(
        real.starts_with(repo.root.canonicalize()?)
            && !real.starts_with(repo.admin.canonicalize()?)
            && !real.starts_with(repo.common.canonicalize()?)
            && !path.is_symlink()
            && path
                .components()
                .all(|c| c != std::path::Component::ParentDir
                    && !c.as_os_str().eq_ignore_ascii_case(".git")),
        "Expected a path inside the selected worktree, outside Git metadata"
    );
    ensure!(
        if directory {
            real.is_dir()
        } else {
            real.is_file()
        },
        "Wrong path type"
    );
    Ok(path)
}

const TOOLS: [&str; 5] = ["editor", "files", "shell", "pager", "clipboard"];

pub fn clipboard_preview(text: &str) -> Result<String> {
    let registry = read()?;
    let program = registry
        .tools
        .get("clipboard")
        .and_then(|spec| spec.first());
    let label = program.map_or("system default", String::as_str);
    Ok(format!("Clipboard tool · {label}\n\n{text}"))
}

fn configure(repo: &Repo, name: &str, args: &[String]) -> Result<String> {
    ensure!(TOOLS.contains(&name), "Unknown tool kind");
    let mut spec = args.to_owned();
    if let Some(first) = spec.first_mut() {
        let exe = program(repo, first)?;
        *first = exe.to_str().context("Unsupported program path")?.to_owned();
    }
    update(|registry| {
        if spec.is_empty() {
            registry.tools.remove(name);
        } else {
            registry.tools.insert(name.to_owned(), spec);
        }
        Ok(())
    })?;
    Ok(format!("Updated {name}"))
}

fn run_tool(
    repo: &Repo,
    kind: &str,
    path: Option<&Path>,
    line: Option<&str>,
    text: Option<&str>,
) -> Result<String> {
    let mut tools = read()?.tools;
    let mut spec = match tools.remove(kind) {
        Some(args) => args,
        None => default_tool(kind)?,
    };
    let number = line
        .unwrap_or("1")
        .parse::<u32>()
        .context("Expected a line number")?;
    ensure!(number > 0, "Line numbers start at 1");
    let name = spec.first().context("No program configured")?;
    let mut cmd = command(repo, name)?;
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if let Some(path) = path.filter(|_| kind != "shell") {
        let path = path.to_str().context("Unsupported file path")?;
        if line.is_some() && !spec.iter().any(|a| a.contains("{line}")) {
            match stem.as_str() {
                "vi" | "vim" | "nvim" | "nano" | "emacs" | "emacsclient" | "less" => {
                    spec.push("+{line}".into())
                }
                "code" | "code-insiders" | "codium" => {
                    spec.extend(["--goto".into(), "{path}:{line}".into()])
                }
                "hx" | "subl" => spec.push("{path}:{line}".into()),
                _ => bail!(
                    "Configure line support with project tool editor PROGRAM ... {{line}} ... {{path}}"
                ),
            }
        }
        if !spec[1..].iter().any(|a| a.contains("{path}")) {
            spec.push("{path}".into());
        }
        for arg in &spec[1..] {
            cmd.arg(
                arg.replace("{line}", &number.to_string())
                    .replace("{path}", path),
            );
        }
    } else {
        cmd.args(&spec[1..]);
    }
    if kind == "pager" {
        cmd.env("LESSSECURE", "1");
    }
    if matches!(kind, "shell" | "files")
        && let Some(path) = path
    {
        cmd.current_dir(path);
    }
    let result = if let Some(text) = text {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Cannot start clipboard tool")?;
        let mut input = child.stdin.take().context("Clipboard stdin unavailable")?;
        let sent = if stem == "clip" {
            let utf16 = text
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            input.write_all(&utf16)
        } else {
            input.write_all(text.as_bytes())
        };
        drop(input);
        let status = child.wait()?;
        sent?;
        status
    } else {
        cmd.status()
            .with_context(|| format!("Cannot start {kind}"))?
    };
    ensure!(result.success(), "{kind} failed ({result})");
    Ok(format!("Completed {kind}"))
}

fn tmux(repo: &Repo, arg: Option<&str>) -> Result<String> {
    ensure!(env::var_os("TMUX").is_some(), "No active tmux session");
    let mut cmd = command(repo, "tmux")?;
    if arg == Some("new") {
        let path = repo.root.to_str().context("Unsupported tmux path")?;
        ensure!(
            !path.contains(['#', ';', '\n', '\r']),
            "Unsupported tmux metacharacter in path"
        );
        cmd.args(["new-window", "-c", path]);
    } else {
        let format = if arg.is_some() {
            "#{pane_id}"
        } else {
            "#{pane_id}  #{pane_current_path}"
        };
        let result = command(repo, "tmux")?
            .args(["list-panes", "-s", "-F", format])
            .output()?;
        ensure!(result.status.success(), "Cannot list tmux panes");
        let ids = std::str::from_utf8(&result.stdout)?;
        let Some(pane) = arg else {
            return Ok(format!("Use tmux %PANE or tmux new\n{}", clean(ids)));
        };
        ensure!(
            pane.starts_with('%')
                && pane[1..].parse::<u32>().is_ok()
                && ids.lines().any(|id| id == pane),
            "Choose a pane in the current session"
        );
        let dir = command(repo, "tmux")?
            .args(["display-message", "-p", "-t", pane, "#{pane_current_path}"])
            .output()?;
        ensure!(dir.status.success(), "Cannot resolve tmux pane directory");
        let path = std::str::from_utf8(&dir.stdout)?
            .strip_suffix('\n')
            .context("Missing tmux path")?;
        ensure!(
            Path::new(path).is_absolute()
                && Path::new(path).canonicalize()? == repo.root.canonicalize()?,
            "Pane directory differs from the selected worktree"
        );
        cmd.args(["switch-client", "-E", "-Z", "-t", pane]);
    }
    ensure!(cmd.status()?.success(), "tmux failed");
    Ok("tmux opened".into())
}

/// External programs run synchronously. A TUI caller must suspend its screen first.
/// Read only on a user-initiated Paste in an active text field.
pub fn clipboard_text(repo: &Repo) -> Result<String> {
    let (name, args): (&str, &[&str]) = if cfg!(windows) || env::var_os("WSL_DISTRO_NAME").is_some()
    {
        (
            "powershell.exe",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Console]::OutputEncoding=[Text.Encoding]::UTF8; [Console]::Write((Get-Clipboard -Raw))",
            ],
        )
    } else if cfg!(target_os = "macos") {
        ("pbpaste", &[])
    } else if env::var_os("WAYLAND_DISPLAY").is_some() {
        ("wl-paste", &["--no-newline"])
    } else {
        ("xclip", &["-selection", "clipboard", "-out"])
    };
    let result = command(repo, name)?
        .args(args)
        .output()
        .context("Use terminal paste instead")?;
    ensure!(
        result.status.success(),
        "Clipboard unavailable · use terminal paste"
    );
    ensure!(result.stdout.len() <= 4_000_000, "Clipboard text too large");
    Ok(String::from_utf8(result.stdout)?
        .trim_start_matches('\u{feff}')
        .to_owned())
}

pub fn validate_clone(args: &[String]) -> Result<()> {
    let [url, destination] = args else {
        bail!("Use project clone URL ABSOLUTE_NEW_PATH");
    };
    crate::ops::validate_remote(url)?;
    ensure!(!url.starts_with("http://"), "Use HTTPS or SSH to clone");
    let path = Path::new(destination);
    ensure!(
        path.is_absolute() && path.file_name().is_some(),
        "Use project clone URL ABSOLUTE_NEW_PATH"
    );
    ensure!(!path.try_exists()?, "Choose a new directory");
    Ok(())
}

fn clone_project(repo: &Repo, args: &[String]) -> Result<String> {
    validate_clone(args)?;
    let url = &args[0];
    let path = Path::new(&args[1]);
    let parent = path.parent().context("Specify a new directory")?;
    repo.verify()?;
    std::fs::create_dir(path).context("Choose a new directory under an existing parent")?;
    let status = crate::git::git(parent)
        .env("GIT_ALLOW_PROTOCOL", "https:ssh:file:git")
        .args(["clone", "--", url])
        .arg(path)
        .output()?
        .status;
    ensure!(
        status.success(),
        "Clone failed · inspect the destination before retrying"
    );
    let cloned = Repo::discover(path)?;
    ensure!(
        cloned.root.canonicalize()? == path.canonicalize()?,
        "Unexpected clone destination"
    );
    remember(&cloned)?;
    Ok(format!("Cloned {}", cloned.root.display()))
}

pub fn execute(repo: &Repo, args: &[String]) -> Result<String> {
    let (verb, args) = args.split_first().context(help())?;
    match (verb.as_str(), args) {
        ("list", []) => list(),
        ("list", [term]) => Ok(read()?.list(term)),
        ("init", [path]) => init(Path::new(path)),
        ("clone", args) => clone_project(repo, args),
        ("add", [] | [_]) => {
            if let Some(path) = args.first() {
                remember(&Repo::discover(Path::new(path))?)?;
            } else {
                remember(repo)?;
            }
            list()
        }
        ("pin" | "unpin" | "forget", [key]) | ("alias", [key] | [key, _]) => {
            update(|r| {
                let i = r.index(key)?;
                match verb.as_str() {
                    "forget" => {
                        r.entries.remove(i);
                    }
                    "alias" => {
                        let name = args.get(1).map_or("", String::as_str);
                        ensure!(
                            name.trim() == name
                                && name.len() <= 100
                                && !name.contains(['/', '\\', '\n', '\t'])
                                && clean(name) == name
                                && name.parse::<u64>().is_err()
                                && !matches!(name, "." | ".."),
                            "Use a short non-numeric name without path separators"
                        );
                        ensure!(
                            name.is_empty()
                                || !r
                                    .entries
                                    .iter()
                                    .enumerate()
                                    .any(|(j, e)| i != j && e.matches(name)),
                            "Alias already in use"
                        );
                        r.entries[i].alias = name.to_owned();
                    }
                    _ => r.entries[i].pinned = verb == "pin",
                }
                Ok(())
            })?;
            list()
        }
        ("relocate", [key, path]) => {
            let new = Repo::discover(Path::new(path))?;
            update(|r| r.add(&new, Some(r.index(key)?)))?;
            list()
        }
        ("tools", []) => {
            let registry = read()?;
            let mut rows = vec![];
            for tool in TOOLS {
                let value = registry
                    .tools
                    .get(tool)
                    .and_then(|v| v.first())
                    .map_or("system default", String::as_str);
                rows.push(format!("{tool}: {value:?}"));
            }
            Ok(clean(&rows.join("\n")))
        }
        ("tool", [kind, rest @ ..]) => configure(repo, kind, rest),
        _ => {
            repo.verify()?;
            ensure!(!repo.bare, "Open a worktree before launching tools");
            match (verb.as_str(), args) {
                ("edit", []) => run_tool(repo, "editor", Some(&repo.root), None, None),
                ("open-with", [name, params @ ..]) => {
                    let result = command(repo, name)?.args(params).arg(&repo.root).status()?;
                    ensure!(result.success(), "Editor failed ({result})");
                    Ok("Opened project".into())
                }
                ("edit", [file] | [file, _]) => run_tool(
                    repo,
                    "editor",
                    Some(&checked_path(repo, file, false)?),
                    args.get(1).map(String::as_str),
                    None,
                ),
                ("page", [file]) => run_tool(
                    repo,
                    "pager",
                    Some(&checked_path(repo, file, false)?),
                    None,
                    None,
                ),
                ("shell" | "files", [] | [_]) => {
                    let dir = match args.first() {
                        Some(path) => checked_path(repo, path, true)?,
                        None => repo.root.clone(),
                    };
                    run_tool(repo, verb, Some(&dir), None, None)
                }
                ("copy", [text]) => run_tool(repo, "clipboard", None, None, Some(text)),
                ("tmux", [] | [_]) => tmux(repo, args.first().map(String::as_str)),
                _ => bail!(help()),
            }
        }
    }
}
