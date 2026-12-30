//! Construct a browser destination from an approved HTTPS host and a local ref.
//! Git's fetch URL can contain credentials. Never include it in diagnostics.
use crate::{git::git, projects, repository::Repo};
use anyhow::{Context, Result, bail, ensure};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use reqwest::Url;
use std::process::Stdio;

pub fn help() -> &'static str {
    "link [--host HOST[:HTTPS_PORT] github|gitlab] REMOTE ACTION\n\
     repo · issue · compare [BRANCH [BASE]] · branch [BRANCH] · commit [REV] · pr [BRANCH [BASE]] · mr [BRANCH [BASE]]\n\
     Defaults: current branch or HEAD commit. Preview before opening the HTTPS link.\n\
     GitHub.com and GitLab.com are built in. Other hosts require an exact --host match."
}

const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

fn encode(value: &str) -> String {
    utf8_percent_encode(value, SEGMENT).to_string()
}

fn authority(value: &str) -> Result<Url> {
    ensure!(
        !value.is_empty()
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b)),
        "Expected an exact host with optional port"
    );
    let url = Url::parse(&format!("https://{value}/")).context("Invalid HTTPS host")?;
    let host = url.host_str().context("Missing host")?;
    let port = url.port_or_known_default().context("Invalid port")?;
    ensure!(
        port != 0
            && (value.eq_ignore_ascii_case(host)
                || value.eq_ignore_ascii_case(&format!("{host}:{port}"))),
        "Use an unambiguous host name and port"
    );
    Ok(url)
}

fn destination(remote: &str, template: Option<(&str, &str)>) -> Result<(String, bool)> {
    ensure!(
        !remote.chars().any(|c| c.is_control() || c == '\\'),
        "Unsupported remote URL"
    );
    let (https, host, path) = if let Some((scheme, rest)) = remote.split_once("://") {
        ensure!(
            matches!(scheme, "https" | "ssh" | "git"),
            "Expected HTTPS or SSH remote"
        );
        let (address, path) = rest.split_once('/').context("Missing repository path")?;
        ensure!(!address.contains(['?', '#']), "Invalid remote authority");
        (
            scheme == "https",
            address.rsplit('@').next().unwrap_or_default(),
            path.split(['?', '#']).next().unwrap_or_default(),
        )
    } else {
        let (address, path) = remote
            .split_once(':')
            .context("No web template for local paths")?;
        ensure!(
            !address.contains('/') && !path.starts_with(['/', ':']),
            "Invalid SSH address"
        );
        (false, address.rsplit('@').next().unwrap_or_default(), path)
    };
    let source = authority(host)?;
    let server = source.host_str().context("Missing host")?;
    let (origin, provider) = match template {
        Some((host, provider)) => (authority(host)?, provider),
        None if server == "github.com" => (authority("github.com")?, "github"),
        None if server == "gitlab.com" => (authority("gitlab.com")?, "gitlab"),
        None => {
            bail!("Unknown web host. Supply --host HOST github|gitlab to allow it for this link.")
        }
    };
    ensure!(
        origin.host_str() == Some(server) && (!https || source.port() == origin.port()),
        "Remote does not match the approved HTTPS host and port"
    );
    ensure!(
        matches!(provider, "github" | "gitlab"),
        "Use a github or gitlab template"
    );
    let path = path.strip_suffix('/').unwrap_or(path);
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut segments = Vec::new();
    for raw in path.split('/') {
        let name = percent_decode_str(raw)
            .decode_utf8()
            .context("Invalid repository path")?;
        ensure!(
            !matches!(name.as_ref(), "" | "." | ".." | "-")
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_.+~ ".contains(c)),
            "Unsupported repository path component"
        );
        segments.push(encode(&name));
    }
    ensure!(
        segments.len() >= 2 && (provider == "gitlab" || segments.len() == 2),
        "Expected a namespace and repository name"
    );
    Ok((
        format!("{}{}", origin.as_str(), segments.join("/")),
        provider == "gitlab",
    ))
}

fn read(repo: &Repo, args: &[&str]) -> Result<String> {
    let output = git(&repo.root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .output()?;
    ensure!(
        output.status.success() && !output.stderr.windows(9).any(|s| s == b"ambiguous"),
        "Check the selected remote, branch or revision"
    );
    let bytes = output.stdout.strip_suffix(b"\n").unwrap_or(&output.stdout);
    let result = std::str::from_utf8(bytes).context("Expected UTF-8 Git data")?;
    ensure!(
        !result.chars().any(char::is_control),
        "Multiple or malformed Git results"
    );
    Ok(result.to_owned())
}

fn branch(repo: &Repo, name: Option<&String>) -> Result<String> {
    let name = match name {
        Some(input) => input.to_owned(),
        None => read(repo, &["symbolic-ref", "--quiet", "HEAD"])?
            .strip_prefix("refs/heads/")
            .context("Specify a branch in detached HEAD")?
            .to_owned(),
    };
    ensure!(
        !name.starts_with('-') && !name.starts_with("refs/"),
        "Use a short branch name"
    );
    read(repo, &["check-ref-format", &format!("refs/heads/{name}")])?;
    Ok(encode(&name))
}

pub fn preview(repo: &Repo, args: &[String]) -> Result<String> {
    ensure!(repo.unchanged(), "Worktree unavailable");
    let (template, args) = match args {
        [flag, host, provider, rest @ ..] if flag == "--host" => {
            (Some((host.as_str(), provider.as_str())), rest)
        }
        _ => (None, args),
    };
    let [remote, action, params @ ..] = args else {
        bail!("{}", help())
    };
    ensure!(
        !remote.is_empty()
            && !remote.starts_with('-')
            && remote
                .chars()
                .all(|c| c.is_alphanumeric() || "-_.".contains(c)),
        "Specify a named remote"
    );
    let address = read(repo, &["remote", "get-url", "--all", remote])?;
    let (root, gitlab) = destination(&address, template)?;
    let base = if gitlab {
        format!("{root}/-")
    } else {
        root.clone()
    };
    match action.as_str() {
        "repo" if params.is_empty() => Ok(root),
        "issue" if params.is_empty() => Ok(format!("{base}/issues/new")),
        "commit" if params.len() <= 1 => {
            let rev = params.first().map_or("HEAD", String::as_str);
            ensure!(
                !rev.is_empty() && !rev.starts_with('-') && !rev.contains([':', '\n', '\r', '\0']),
                "Invalid revision"
            );
            let oid = read(
                repo,
                &[
                    "rev-parse",
                    "--verify",
                    "--end-of-options",
                    &format!("{rev}^{{commit}}"),
                ],
            )?;
            ensure!(
                matches!(oid.len(), 40 | 64) && oid.bytes().all(|b| b.is_ascii_hexdigit()),
                "Invalid commit ID"
            );
            Ok(format!("{base}/commit/{oid}"))
        }
        "branch" if params.len() <= 1 => {
            Ok(format!("{base}/tree/{}", branch(repo, params.first())?))
        }
        "pr" | "compare" if !gitlab && params.len() <= 2 => {
            let head = branch(repo, params.first())?;
            let target = match params.get(1) {
                Some(name) => branch(repo, Some(name))?,
                None => "HEAD".into(),
            };
            let suffix = if action == "pr" { "?quick_pull=1" } else { "" };
            Ok(format!("{base}/compare/{target}...{head}{suffix}"))
        }
        "mr" if gitlab && params.len() <= 2 => {
            let head = branch(repo, params.first())?;
            let mut url =
                format!("{base}/merge_requests/new?merge_request%5Bsource_branch%5D={head}");
            if let Some(name) = params.get(1) {
                url += &format!(
                    "&merge_request%5Btarget_branch%5D={}",
                    branch(repo, Some(name))?
                );
            }
            Ok(url)
        }
        _ => bail!("Use pr for GitHub or mr for GitLab.\n{}", help()),
    }
}

pub fn execute(repo: &Repo, args: &[String], approved: &str) -> Result<String> {
    let url = preview(repo, args)?;
    ensure!(
        url == approved,
        "Destination changed. Preview the link again."
    );
    open_browser(repo, &url)?;
    Ok(format!("Requested browser navigation to {url}"))
}

pub(crate) fn open_browser(repo: &Repo, url: &str) -> Result<()> {
    let launcher = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut cmd = if cfg!(target_os = "linux") && std::env::var_os("WSL_DISTRO_NAME").is_some() {
        projects::command(repo, "wslview").or_else(|_| projects::command(repo, launcher))?
    } else {
        projects::command(repo, launcher)?
    };
    let mut child = cmd
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("Could not launch the browser")?;
    // Some desktop openers remain attached until the user closes the browser.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_ascii_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn only_approved_hosts_and_unambiguous_repository_paths() -> Result<()> {
        assert_eq!(
            destination("git@github.com:owner/repo.git", None)?,
            ("https://github.com/owner/repo".to_owned(), false)
        );
        assert_eq!(
            destination(
                "https://user:test-private-value@gitlab.com/group/name%20space/repo.git?token=hidden#frag",
                None
            )?,
            (
                "https://gitlab.com/group/name%20space/repo".to_owned(),
                true
            )
        );
        for remote in [
            "https://github.com.attacker.invalid/a/b",
            "https://github.com@attacker.invalid/a/b",
            "https://github.com:8181/a/b",
            "file:///tmp/worktree",
            "ext::hidden",
            "https://github.com/a/%2e%2e/b",
            "https://gitlab.com/a/%2F/b",
            "https://gitlab.com/a/%00/b",
            "https://github.com/a/b\\c",
            "ssh://git@bad.invalid/a/b",
            "https://secret:hidden@bad.invalid/user/repo",
            "git@github.com:a/b\nanother",
        ] {
            let error = destination(remote, None).unwrap_err();
            assert!(!format!("{error:#}").contains("hidden"));
        }
        for host in [
            "github.com@evil.invalid",
            "github.com/path",
            "github.com?x",
            "github.com:0",
            "*.com",
        ] {
            assert!(destination("https://github.com/a/b", Some((host, "github"))).is_err());
        }
        Ok(())
    }

    #[test]
    fn two_self_hosted_services_and_stale_approval_no_network() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let fixture = |args: &[&str]| -> Result<()> {
            let out = git(root)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env(
                    "GIT_CONFIG_GLOBAL",
                    if cfg!(windows) { "NUL" } else { "/dev/null" },
                )
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                ])
                .args(args)
                .output()?;
            ensure!(out.status.success(), "Could not create fixture");
            Ok(())
        };
        fixture(&["init", "--template=", "-b", "topic/update", "-q"])?;
        fixture(&["commit", "--allow-empty", "-qm", "fixture"])?;
        let repo = Repo::discover(root)?;
        assert!(preview(&repo, &args("origin repo")).is_err());
        fixture(&[
            "remote",
            "add",
            "gh",
            "ssh://git@enterprise.invalid:2222/acme/widget.git",
        ])?;
        fixture(&[
            "remote",
            "add",
            "gl",
            "https://reader:placeholder@git.invalid:8443/group/child/widget.git?token=private",
        ])?;
        let github = "--host enterprise.invalid github gh";
        let gitlab = "--host git.invalid:8443 gitlab gl";
        let gh = "https://enterprise.invalid/acme/widget";
        let gl = "https://git.invalid:8443/group/child/widget/-";
        let check = |line: &str| preview(&repo, &args(line));
        assert_eq!(
            check(&format!("{github} issue"))?,
            format!("{gh}/issues/new")
        );
        assert_eq!(
            check(&format!("{github} compare topic/update main"))?,
            format!("{gh}/compare/main...topic%2Fupdate")
        );
        assert!(check("gh repo").is_err());
        assert!(check("--host enterprise.invalid gitlab gl repo").is_err());
        assert!(check("--host git.invalid gitlab gl repo").is_err());
        assert_eq!(
            check(&format!("{github} branch"))?,
            format!("{gh}/tree/topic%2Fupdate")
        );
        assert_eq!(
            check(&format!("{gitlab} branch topic/α#x"))?,
            format!("{gl}/tree/topic%2F%CE%B1%23x")
        );
        assert_eq!(
            check(&format!("{github} pr topic/update main"))?,
            format!("{gh}/compare/main...topic%2Fupdate?quick_pull=1")
        );
        assert_eq!(
            check(&format!("{gitlab} mr topic/one&two release/1"))?,
            format!(
                "{gl}/merge_requests/new?merge_request%5Bsource_branch%5D=topic%2Fone%26two&merge_request%5Btarget_branch%5D=release%2F1"
            )
        );
        let head = repo.status()?.oid;
        assert_eq!(
            check(&format!("{gitlab} commit HEAD"))?,
            format!("{gl}/commit/{head}")
        );
        for bad in [
            "branch bad..name",
            "branch /root",
            "commit --help",
            "mr topic",
            "repo extra",
        ] {
            assert!(check(&format!("{github} {bad}")).is_err());
        }
        let request = args(&format!("{github} repo"));
        let approved = preview(&repo, &request)?;
        fixture(&[
            "remote",
            "set-url",
            "gh",
            "git@enterprise.invalid:acme/updated.git",
        ])?;
        assert_eq!(
            preview(&repo, &request)?,
            "https://enterprise.invalid/acme/updated"
        );
        assert!(execute(&repo, &request, &approved).is_err());
        fixture(&[
            "remote",
            "set-url",
            "--add",
            "gh",
            "git@enterprise.invalid:acme/another.git",
        ])?;
        assert!(preview(&repo, &request).is_err());
        Ok(())
    }
}
