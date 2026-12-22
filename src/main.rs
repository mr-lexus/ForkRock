use anyhow::{Context, Result, bail, ensure};
use forkrock::{
    bisect, history,
    repository::{Repo, clean},
};
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::atomic::AtomicBool;

const USAGE: &str = "ForkRock · terminal Git client

Usage: forkrock [PATH]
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

fn check_git() -> Result<String> {
    let output = Command::new("git")
        .arg("--version")
        .output()
        .context("Install Git 2.45 or newer and add it to PATH")?;
    let version = String::from_utf8(output.stdout)?;
    ensure!(
        output.status.success() && supported(version.trim()),
        "Git 2.45 or newer required"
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
    let mut cwd = PathBuf::from(".");
    let mut trusted = false;
    loop {
        match first.as_ref().and_then(|v| v.to_str()) {
            Some("--repo" | "-C") => cwd = args.next().context("--repo requires PATH")?.into(),
            Some("--trust") => trusted = true,
            _ => break,
        }
        first = args.next();
    }
    match first.as_ref().and_then(|s| s.to_str()) {
        Some("--version" | "-V") => println!("forkrock {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => println!("{USAGE}\n\n{HISTORY_HELP}"),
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
                "bisect" => {
                    let repo = Repo::discover(&cwd)?;
                    let result = bisect::execute(&repo.root, &tail, &cancel)?;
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
                _ => bail!("{USAGE}"),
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
