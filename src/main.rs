mod ui;
use anyhow::{Context, Result, ensure};
use forkrock::{
    ai, bisect, history, links, ops, projects,
    repository::{Repo, clean},
};
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::atomic::AtomicBool;

const USAGE: &str = "ForkRock · terminal Git client

Usage: forkrock [PATH]
       forkrock [--repo PATH] --trust project ACTION [ARGS...]
       forkrock [--repo PATH] --trust [--yes] link REMOTE ACTION [ARGS...]
       forkrock [--repo PATH] --trust [--yes] image PATH [:disk|:index|REV]
       forkrock [--repo PATH] --trust ai PROFILE [OPTIONS]
       forkrock [--repo PATH] --trust --yes ai --approve HASH PROFILE [OPTIONS]
       forkrock ai login|logout|status chatgpt
       forkrock [--repo PATH] --trust [--yes] op ACTION [ARGS...]
       forkrock --yes init PATH
       forkrock --trust --yes clone URL PATH
       forkrock [--repo PATH] --trust search QUERY
       forkrock [--repo PATH] worktrees
       forkrock [--repo PATH] --trust status
       forkrock [--repo PATH] bisect start GOOD BAD
       forkrock [--repo PATH] bisect status|good|bad|skip|log|resume|recover|reset|cleanup
       forkrock [--repo PATH] bisect test|run [--timeout SECONDS] PROGRAM [ARG...]
       forkrock --diagnose
       forkrock --version

Only run tests in trusted repositories. A linked checkout shares user permissions.
Run maps 0 to good, 1 to bad, 125 to skip. Any other exit pauses the session.";

const HISTORY_HELP: &str = "History · --trust COMMAND [ARGS...]
  log [QUERY]   graph [QUERY]   search QUERY   show OID   file PATH [REV]
  blame PATH [REV] [--first-parent]   versions PATH [REV]
  lines PATH FIRST LAST [REV]   compare A B [PATH_A PATH_B]
  compare-base A B   contains OID   equivalent OID TARGET
  series A..B C..D   origin REF BASE";
fn history_command(args: &[String]) -> bool {
    args.first().is_some_and(|s| {
        matches!(
            s.as_str(),
            "show"
                | "search"
                | "graph"
                | "log"
                | "file"
                | "blame"
                | "versions"
                | "lines"
                | "compare"
                | "compare-base"
                | "contains"
                | "equivalent"
                | "series"
                | "origin"
        )
    })
}

fn read_op(name: &str) -> bool {
    matches!(
        name,
        "why"
            | "compare"
            | "features"
            | "recovery"
            | "remote-list"
            | "stash-list"
            | "conflict"
            | "reflog"
            | "wt-prune"
    )
}

fn open_preview(repo: &Repo) -> String {
    format!(
        "Open and trust {} and its linked worktrees?\nGit filters and hooks can run with your permissions. ForkRock will remember this checkout.\nGit directory: {}",
        repo.root.display(),
        repo.admin.display()
    )
}
fn preview(repo: &Repo, args: &[String]) -> Result<String> {
    if args[0] == "link" {
        return links::preview(repo, &args[1..]);
    }
    if args[0] == "project" {
        if let [verb, text] = &args[1..]
            && verb == "copy"
        {
            return projects::clipboard_preview(text);
        }
        if args.get(1).is_some_and(|s| s == "clone") {
            projects::validate_clone(&args[2..])?;
            return Ok(format!(
                "Clone a trusted repository into a new directory.\nSource: {}\nDestination: {}\nGit filters can execute programs during checkout.",
                args[2], args[3]
            ));
        }
        return Ok(format!(
            "Project settings and external tools\n{}\n{}\n{}",
            repo.root.display(),
            shell_words::join(args),
            projects::execute(repo, &["tools".into()])?
        ));
    }
    if args[0] == "ai" {
        return ai::preview(&repo.root, &args[1..]);
    }
    if args[0] != "bisect" {
        return ops::preview(&repo.root, args);
    }
    let action = args.get(1).context("Expected a bisect action")?;
    let state = if action == "start" {
        ensure!(args.len() == 4, "Use bisect start GOOD BAD");
        format!(
            "Create a linked checkout for testing.\nGood {}\nBad {}",
            args[2], args[3]
        )
    } else {
        bisect::execute(&repo.root, &["status".into()], &AtomicBool::new(false))?
    };
    let risk = match action.as_str() {
        "run" | "test" => {
            "Execute trusted code with your permissions in the linked checkout. This is not a sandbox.\nRun maps 0 to good, 1 to bad, 125 to skip. Other exits pause."
        }
        "cleanup" => "Remove the verified clean test checkout.",
        _ => "Only continue in a trusted repository. Git can run filters and hooks.",
    };
    Ok(format!(
        "{}\n{}\n\n{state}\n\n{risk}",
        repo.root.display(),
        shell_words::join(args)
    ))
}

fn check_git() -> Result<String> {
    let output = Command::new("git")
        .arg("--version")
        .output()
        .context("Install Git 2.45 or newer and add it to PATH")?;
    let version = String::from_utf8(output.stdout)?;
    ensure!(
        output.status.success() && supported(version.trim()),
        "Git 2.45 or newer required. Detected {}",
        version.trim()
    );
    Ok(version.trim().to_owned())
}

fn supported(version: &str) -> bool {
    let Some(s) = version.strip_prefix("git version ") else {
        return false;
    };
    let mut parts = s.split('.');
    let pair = parts
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .zip(parts.next().and_then(|v| v.parse::<u32>().ok()));
    pair.is_some_and(|v| v >= (2, 45))
}

fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut first = args.next();
    let interactive = first.is_none();
    let mut cwd = PathBuf::from(".");
    let mut trusted = false;
    let mut confirmed = false;
    loop {
        match first.as_ref().and_then(|v| v.to_str()) {
            Some("--repo" | "-C") => cwd = args.next().context("--repo requires PATH")?.into(),
            Some("--trust") => trusted = true,
            Some("--yes") => confirmed = true,
            _ => break,
        }
        first = args.next();
    }
    match first.as_ref().and_then(|s| s.to_str()) {
        Some("--version" | "-V") => println!("forkrock {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => println!(
            "{USAGE}\n\n{HISTORY_HELP}\n\nOperations · --trust op ACTION [ARGS...]\nFor writes preview first, then repeat with --yes before op.\n{}\n\nAI · {}\n\n{}\n\n{}",
            ops::help(),
            ai::help(),
            projects::help(),
            links::help()
        ),
        Some("--diagnose") => {
            use std::io::IsTerminal;
            println!(
                "forkrock {} · {}-{} · TTY {}\n{}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH,
                std::io::stdout().is_terminal(),
                check_git()?
            );
        }
        _ => {
            check_git()?;
            let verb = first.as_ref().and_then(|s| s.to_str()).unwrap_or("");
            let tail = args
                .map(|arg| {
                    arg.into_string()
                        .map_err(|_| anyhow::anyhow!("Expected UTF-8 argument"))
                })
                .collect::<Result<Vec<_>>>()?;
            let cancel = AtomicBool::new(false);
            match verb {
                "init" | "clone" => {
                    let dest = tail.last().context("Specify a new project directory")?;
                    ensure!(confirmed, "Specify --yes to create a new project");
                    ensure!(!cwd.join(dest).try_exists()?, "Choose a new directory");
                    let mut cmd = forkrock::git::git(&cwd);
                    if verb == "clone" {
                        ensure!(
                            tail.len() == 2 && trusted,
                            "Use --trust --yes clone URL PATH with a trusted source"
                        );
                        ensure!(
                            !tail[0].starts_with('-') && !tail[0].contains("::"),
                            "Unsupported clone source"
                        );
                        cmd.env("GIT_ALLOW_PROTOCOL", "https:ssh:file:git")
                            .args(["clone", "--", &tail[0], dest]);
                    } else {
                        ensure!(tail.len() == 1, "Use init PATH");
                        cmd.args(["init", "--", dest]);
                    }
                    ensure!(
                        cmd.status()?.success(),
                        "Git failed · inspect the destination before retrying"
                    );
                    println!("Opened {:?}", Repo::discover(&cwd.join(dest))?.root);
                }
                "ai" if tail
                    .first()
                    .is_some_and(|s| matches!(s.as_str(), "login" | "logout" | "status")) =>
                {
                    ensure!(
                        tail.len() == 2 && tail[1] == "chatgpt",
                        "Use ai login|logout|status chatgpt"
                    );
                    println!("{}", clean(&ai::account(&tail[0])?));
                }
                "ai" => {
                    ensure!(trusted, "Review the repository before using --trust");
                    let repo = Repo::discover(&cwd)?;
                    if confirmed {
                        ensure!(
                            tail.len() > 2 && tail[0] == "--approve",
                            "Use --yes ai --approve HASH PROFILE ... after reviewing the request"
                        );
                        let args = &tail[2..];
                        let preview = ai::preview(&repo.root, args)?;
                        ensure!(
                            forkrock::profile::hash(preview.as_bytes()) == tail[1],
                            "AI request changed. Review a new preview."
                        );
                        println!(
                            "{}",
                            clean(&ai::generate(&repo.root, args, &preview, &cancel)?)
                        );
                    } else {
                        let preview = ai::preview(&repo.root, &tail)?;
                        println!(
                            "Preview · no request sent\n{preview}\nAfter review, use --yes ai --approve {} followed by the same arguments.",
                            forkrock::profile::hash(preview.as_bytes())
                        );
                    }
                }
                "image" => {
                    ensure!(trusted, "Review the repository before using --trust");
                    let repo = Repo::discover(&cwd)?;
                    let info = forkrock::media::preview(&repo, &tail)?;
                    if confirmed {
                        println!("{}", clean(&forkrock::media::display(&repo, &tail, &info)?));
                    } else {
                        println!("{info}\nRepeat with --yes before image to open the viewer.")
                    }
                }
                "link" => {
                    ensure!(trusted, "Review the repository before using --trust");
                    let repo = Repo::discover(&cwd)?;
                    let url = links::preview(&repo, &tail)?;
                    if confirmed {
                        println!("{}", clean(&links::execute(&repo, &tail, &url)?));
                    } else {
                        println!("{url}\nRepeat with --yes before link to open in your browser.")
                    }
                }
                "project" => {
                    ensure!(trusted, "Review the repository before using --trust");
                    if tail
                        .first()
                        .is_some_and(|s| matches!(s.as_str(), "init" | "clone" | "open-with"))
                    {
                        ensure!(
                            confirmed,
                            "Specify --yes to proceed with this project action"
                        );
                    }
                    let repo = Repo::discover(&cwd)?;
                    println!("{}", clean(&projects::execute(&repo, &tail)?));
                }
                "op" => {
                    ensure!(trusted, "Review the repository before using --trust");
                    let repo = Repo::discover(&cwd)?;
                    let name = tail.first().context("Expected an operation")?;
                    if read_op(name) {
                        println!("{}", clean(&ops::execute(&repo.root, &tail)?));
                    } else {
                        let before = ops::preview(&repo.root, &tail)?;
                        if !confirmed {
                            println!(
                                "Preview · no changes\n{}\nRepeat with --yes before op to apply.",
                                clean(&before)
                            );
                        } else {
                            repo.verify()?;
                            ensure!(
                                before == ops::preview(&repo.root, &tail)?,
                                "State changed. Review again."
                            );
                            println!("{}", clean(&ops::execute(&repo.root, &tail)?));
                        }
                    }
                }
                "bisect" => {
                    let repo = Repo::discover(&cwd)?;
                    let result =
                        bisect::execute_with_progress(&repo.root, &tail, &cancel, |n, id| {
                            eprintln!("Testing #{n} · {id}")
                        })?;
                    println!("{}", clean(&result));
                }
                "worktrees" => {
                    for w in Repo::discover(&cwd)?.worktrees()? {
                        println!("{}  {}  {:?}", clean(&w.oid), clean(&w.branch), w.path);
                    }
                }
                "status" => {
                    ensure!(
                        trusted,
                        "Git status can execute repository filters. Pass --trust for this repository."
                    );
                    let repo = Repo::discover(&cwd)?;
                    let status = repo.status()?;
                    println!(
                        "{} {} · {}",
                        clean(&status.branch),
                        status.oid,
                        repo.operation().unwrap_or("idle")
                    );
                    for c in status.changes {
                        println!("{} {:?}", c.xy, c.path)
                    }
                }
                name if history_command(&[name.into()]) => {
                    ensure!(trusted, "Pass --trust to inspect this repository");
                    let repo = Repo::discover(&cwd)?;
                    let mut action = vec![name.into()];
                    action.extend(tail);
                    println!(
                        "{}",
                        clean(&history::execute(&repo.root, &action, &cancel)?)
                    );
                }
                _ => {
                    ensure!(tail.is_empty(), "{USAGE}");
                    let path = first.as_ref().map(|p| cwd.join(p)).unwrap_or(cwd);
                    ensure!(
                        path.is_dir(),
                        "Expected a repository directory. Use --help for commands."
                    );
                    let repo = if interactive {
                        Repo::from_current_dir()?
                    } else {
                        Some(Repo::discover(&path)?)
                    };
                    ui::run(repo, trusted)?;
                }
            }
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("forkrock: {}", clean(&format!("{err:#}")));
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        for value in [
            "git version 2.45.0.windows.1",
            "git version 2.55.1 (Apple Git-123)",
            "git version 3.0.0",
        ] {
            assert!(super::supported(value));
        }
        for value in [
            "git version 2.44.9",
            "git version 2.bad",
            "git version 1.99",
            "not git",
        ] {
            assert!(!super::supported(value));
        }
    }
}
