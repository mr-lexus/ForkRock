use anyhow::{Context, Result, ensure};
use forkrock::{
    projects::{execute, list, remember, resolve},
    repository::Repo,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn isolated(name: &str, check: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    if env::var("FR_PROJECT_CASE").as_deref() == Ok(name) {
        return check(&env::current_dir()?);
    }
    let tmp = tempfile::tempdir()?;
    let mut child = Command::new(env::current_exe()?);
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().to_uppercase().starts_with("GIT_") {
            child.env_remove(key);
        }
    }
    let status = child
        .current_dir(tmp.path())
        .env("FR_PROJECT_CASE", name)
        .env("FORKROCK_STATE_DIR", tmp.path().join("profile"))
        .env("HOME", tmp.path())
        .env("USERPROFILE", tmp.path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env_remove("TMUX")
        .args(["--exact", name, "--nocapture"])
        .status()?;
    ensure!(status.success(), "Fixture {name} failed");
    Ok(())
}

fn init(path: &Path) -> Result<Repo> {
    fs::create_dir_all(path)?;
    let status = Command::new("git")
        .current_dir(path)
        .args(["init", "-q", "--template="])
        .status()?;
    ensure!(status.success(), "git init failed");
    Repo::discover(path)
}

fn action(repo: &Repo, args: &[&str]) -> Result<String> {
    execute(
        repo,
        &args.iter().copied().map(String::from).collect::<Vec<_>>(),
    )
}

#[test]
fn same_basename_move_and_forget() -> Result<()> {
    isolated("same_basename_move_and_forget", |root| {
        let first = init(&root.join("primary/app"))?;
        let second = init(&root.join("second/app"))?;
        remember(&first)?;
        action(&first, &["add", "second/app"])?;
        assert_eq!(list()?.lines().count(), 2);
        assert!(resolve("app").is_err());
        assert_eq!(resolve("1")?, first);
        assert_eq!(resolve("2")?, second);
        assert_eq!(resolve(first.root.to_str().unwrap())?, first);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&second.root, root.join("link"))?;
            action(&first, &["add", "link"])?;
            assert_eq!(list()?.lines().count(), 2);
        }
        action(&first, &["alias", "1", "My App"])?;
        assert!(action(&second, &["alias", "2", "my app"]).is_err());
        assert!(action(&second, &["alias", "2", "1"]).is_err());
        assert_eq!(resolve("my app")?, first);
        remember(&second)?;
        action(&first, &["pin", "My App"])?;
        assert!(list()?.starts_with("* 1 · My App"));
        assert!(action(&first, &["list", "PRIMARY"])?.contains("My App"));
        assert!(!action(&first, &["list", "primary"])?.contains("second"));
        fs::rename(&first.root, root.join("renamed app"))?;
        assert!(resolve("my app").is_err());
        assert!(list()?.contains("[missing"));
        assert!(action(&second, &["relocate", "1", "second/app"]).is_err());
        action(&second, &["relocate", "1", "renamed app"])?;
        let moved = resolve("My App")?;
        assert!(moved.root.ends_with("renamed app"));
        action(&second, &["forget", "1"])?;
        assert!(moved.root.join(".git").is_dir());
        assert!(resolve("1").is_err());
        remember(&moved)?;
        assert_eq!(resolve("3")?, moved);
        assert_eq!(resolve("2")?, second);
        #[cfg(unix)]
        {
            use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
            // APFS rejects invalid UTF-8 before Git gets a chance to see it.
            // Keep the byte-preserving registry test independent of the filesystem.
            let name = if cfg!(target_os = "macos") {
                OsStr::new("сырой путь")
            } else {
                OsStr::from_bytes(b"raw-\xff")
            };
            let raw = init(&root.join(name))?;
            remember(&raw)?;
            assert_eq!(resolve("4")?, raw);
            let registry = forkrock::state_dir()?.join("projects.json");
            let mut stored: serde_json::Value = serde_json::from_slice(&fs::read(&registry)?)?;
            let bytes = serde_json::json!([114, 97, 119, 45, 255]);
            stored["entries"][0]["path"] = bytes.clone();
            fs::write(&registry, serde_json::to_vec(&stored)?)?;
            action(&raw, &["pin", "4"])?;
            let saved: serde_json::Value = serde_json::from_slice(&fs::read(registry)?)?;
            assert_eq!(saved["entries"][0]["path"], bytes);
        }
        Ok(())
    })
}

#[test]
fn corrupt_registry_and_replaced_paths() -> Result<()> {
    isolated("corrupt_registry_and_replaced_paths", |root| {
        let repo = init(&root.join("app"))?;
        action(&repo, &["add"])?;
        fs::rename(repo.root.join(".git"), repo.root.join("saved admin"))?;
        std::thread::sleep(std::time::Duration::from_millis(25));
        let next = init(&repo.root)?;
        assert!(resolve("1").is_err());
        assert!(remember(&next).is_err());
        action(&next, &["relocate", "1", "app"])?;
        assert_eq!(resolve("1")?, next);
        let dir = forkrock::state_dir()?;
        let guard = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join("projects.lock"))?;
        fs2::FileExt::try_lock_exclusive(&guard)?;
        assert!(action(&next, &["forget", "1"]).is_err());
        drop(guard);
        let registry = dir.join("projects.json");
        fs::write(&registry, b"{")?;
        assert!(remember(&next).is_err());
        assert_eq!(fs::read(&registry)?, b"{");
        Ok(())
    })
}

// Reuse this test executable as the external editor, shell and clipboard.
// Extra filters after -- are recorded exactly as passed by Command.
#[test]
fn tool_fixture() -> Result<()> {
    if env::var("FR_PROJECT_CASE").as_deref() != Ok("exact_tool_arguments") {
        return Ok(());
    }
    let args = env::args()
        .skip_while(|a| a != "--")
        .skip(1)
        .collect::<Vec<_>>();
    let dir = forkrock::state_dir()?;
    fs::write(
        dir.join("args.json"),
        serde_json::to_vec(&(env::current_dir()?, &args))?,
    )?;
    match args.first().map(String::as_str) {
        Some("edit") => {
            ensure!(args.len() == 3 && args[1] == "+19", "Unexpected arguments");
            fs::write(&args[2], b"edited")?;
        }
        Some("copy") => fs::write(
            dir.join("clipboard"),
            std::io::read_to_string(std::io::stdin())?,
        )?,
        _ => {}
    }
    Ok(())
}

#[test]
fn exact_tool_arguments() -> Result<()> {
    isolated("exact_tool_arguments", |root| {
        let repo = init(&root.join("project with spaces"))?;
        let dir = forkrock::state_dir()?;
        let record = || -> Result<(PathBuf, Vec<String>)> {
            Ok(serde_json::from_slice(&fs::read(dir.join("args.json"))?)?)
        };
        let exe = env::current_exe()?;
        let tool = exe.to_str().context("Unsupported test executable path")?;
        let name = "-danger ; & {line} с пробелами.txt";
        fs::write(repo.root.join(name), b"original")?;
        fs::create_dir(repo.root.join("nested dir"))?;
        action(
            &repo,
            &[
                "tool",
                "editor",
                tool,
                "--exact",
                "tool_fixture",
                "--",
                "edit",
                "+{line}",
                "{path}",
            ],
        )?;
        action(&repo, &["edit", name, "19"])?;
        let (cwd, args) = record()?;
        assert_eq!(cwd.canonicalize()?, repo.root.canonicalize()?);
        assert_eq!(fs::read(repo.root.join(name))?, b"edited");
        assert_eq!(Path::new(&args[2]), repo.root.join(name));
        assert!(action(&repo, &["edit", name, "0"]).is_err());
        assert!(action(&repo, &["edit", ".git/config"]).is_err());
        fs::write(root.join("outside"), b"private")?;
        assert!(action(&repo, &["edit", "../outside"]).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("outside"), repo.root.join("escape"))?;
            assert!(action(&repo, &["edit", "escape"]).is_err());
        }
        action(
            &repo,
            &[
                "tool",
                "shell",
                tool,
                "--exact",
                "tool_fixture",
                "--",
                "shell",
            ],
        )?;
        action(&repo, &["shell", "nested dir"])?;
        let (cwd, args) = record()?;
        assert_eq!(
            cwd.canonicalize()?,
            repo.root.join("nested dir").canonicalize()?
        );
        assert_eq!(args, ["shell"]);
        action(
            &repo,
            &[
                "tool",
                "clipboard",
                tool,
                "--exact",
                "tool_fixture",
                "--",
                "copy",
            ],
        )?;
        action(&repo, &["copy", "первая строка\nsecond line"])?;
        assert_eq!(
            fs::read_to_string(dir.join("clipboard"))?,
            "первая строка\nsecond line"
        );
        let local = repo.root.join("local.exe");
        fs::copy(&exe, &local)?;
        assert!(action(&repo, &["tool", "editor", local.to_str().unwrap()]).is_err());
        assert!(action(&repo, &["tmux", "new"]).is_err());
        assert!(action(&repo, &["tools"])?.contains("editor"));
        action(&repo, &["tool", "editor"])?;
        assert!(action(&repo, &["tools"])?.contains("editor: \"system default\""));
        Ok(())
    })
}
