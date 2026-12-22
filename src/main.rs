use anyhow::{Context, Result, ensure};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

const USAGE: &str = "ForkRock · terminal Git client

Usage: forkrock [PATH]
       forkrock --diagnose
       forkrock --version";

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
    let first = args.next();
    match first.as_ref().and_then(|s| s.to_str()) {
        Some("--version" | "-V") => println!("forkrock {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => println!("{USAGE}"),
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
            let path = first
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            ensure!(path.is_dir(), "Directory not found");
            println!("{USAGE}");
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("forkrock: {err:#}");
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
