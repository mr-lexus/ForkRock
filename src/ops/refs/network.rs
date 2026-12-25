//! Network commands use a single explicit destination and never include raw
//! transport diagnostics in the UI.
use super::*;
mod fetch;
pub use fetch::FetchSource;

fn remote(name: &str) -> Result<&str> {
    ensure!(
        no_option(name)?
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
            && !name.contains(".."),
        "Unsupported remote name"
    );
    Ok(name)
}
pub(crate) fn validate(url: &str) -> Result<&str> {
    no_option(url)?;
    ensure!(
        !url.contains(['?', '#']) && !url.contains("::"),
        "Use a plain address without tokens or remote helpers"
    );
    if let Some((protocol, rest)) = url.split_once("://") {
        ensure!(
            matches!(protocol, "ssh" | "https" | "http" | "file" | "git"),
            "Unsupported network transport"
        );
        if let Some((user, _)) = rest.split('/').next().unwrap_or_default().rsplit_once('@') {
            ensure!(
                protocol == "ssh" && !user.contains(':'),
                "Use a credential helper, not embedded credentials"
            );
        }
    }
    Ok(url)
}
fn urls(root: &Path, name: &str, push: bool) -> Result<Vec<String>> {
    let mut args = vec!["remote", "get-url", "--all"];
    if push {
        args.push("--push");
    }
    args.push(remote(name)?);
    let list = text(root, &args)?
        .lines()
        .map(|u| validate(u).map(str::to_owned))
        .collect::<Result<Vec<_>>>()?;
    ensure!(!list.is_empty(), "Missing remote address");
    Ok(list)
}

fn view(url: &str) -> String {
    if let Some((_, address)) = url.rsplit_once('@') {
        return format!("…@{address}");
    }
    url.to_string()
}

// A pull must fetch the exact branch: a wildcard fetch without pruning leaves
// a stale tracking ref behind when that branch has disappeared on the server.
fn fetch_spec(root: &Path, name: &str, option: Option<&String>) -> Result<(String, bool)> {
    let dest = format!("refs/remotes/{name}");
    match option.map(String::as_str) {
        None | Some("prune") => Ok((format!("+refs/heads/*:{dest}/*"), option.is_some())),
        Some(reference) => {
            let branch = reference
                .strip_prefix("refs/heads/")
                .context("Expected REMOTE [prune|refs/heads/NAME]")?;
            bytes(root, &["check-ref-format", reference])?;
            Ok((format!("+{reference}:{dest}/{branch}"), false))
        }
    }
}

// A configured upstream can have a different name from the local branch.
// Only allow two full branch refs here; never pass user refspecs through to Git.
fn target<'a>(root: &Path, op: &str, a: &'a [String]) -> Result<(String, &'a str, &'a str)> {
    let name = remote(arg(a, 0)?)?;
    let refspec = arg(a, 1)?;
    let (source, reference) = if let Some((from, to)) = refspec.split_once(':') {
        ensure!(
            op == "push"
                && a.len() == 2
                && from.starts_with("refs/heads/")
                && to.starts_with("refs/heads/"),
            "Use refs/heads/LOCAL:refs/heads/REMOTE without a force lease"
        );
        bytes(root, &["check-ref-format", from])?;
        (from, to)
    } else {
        (refspec, refspec)
    };
    ensure!(
        reference.starts_with("refs/heads/") || reference.starts_with("refs/tags/"),
        "Use refs/heads/NAME or refs/tags/NAME"
    );
    bytes(root, &["check-ref-format", reference])?;
    ensure!(
        opt(
            root,
            &[
                "config",
                "--bool",
                "--get",
                &format!("remote.{name}.mirror")
            ]
        )?
        .as_deref()
            != Some("true"),
        "Refusing a mirror remote"
    );
    let list = urls(root, name, true)?;
    ensure!(
        list.len() == 1,
        "Multiple push URLs. Configure an explicit single destination"
    );
    Ok((list[0].clone(), source, reference))
}

pub(super) fn preview(root: &Path, op: &str, a: &[String]) -> Result<String> {
    if matches!(
        op,
        "remote-add" | "remote-url" | "remote-rename" | "remote-remove"
    ) {
        let name = remote(arg(a, 0)?)?;
        let change = match op {
            "remote-url" | "remote-add" => view(validate(arg(a, 1)?)?),
            "remote-rename" => remote(arg(a, 1)?)?.to_owned(),
            _ => "remove remote and tracking refs".into(),
        };
        return Ok(format!(
            "{name} → {change}\n{}",
            preview(root, "remote-list", &[])?
        ));
    }
    if op == "remote-list" {
        let mut lines = Vec::new();
        for r in text(root, &["remote"])?.lines() {
            for push in [false, true] {
                let direction = if push { "push" } else { "fetch" };
                match urls(root, r, push) {
                    Ok(list) => {
                        for u in list {
                            lines.push(format!("{r} {direction} {}", view(&u)));
                        }
                    }
                    Err(_) => {
                        lines.push(format!("{r} {direction} [unsupported or private address]"))
                    }
                }
            }
        }
        return Ok(lines.join("\n"));
    }
    if op == "fetch" {
        let name = arg(a, 0)?;
        let list = urls(root, name, false)?;
        ensure!(list.len() == 1, "Ambiguous fetch destination");
        let (refs, prune) = fetch_spec(root, name, a.get(1))?;
        return Ok(format!(
            "{} → {refs}\nprune={prune}\nTarget fingerprint {}",
            view(&list[0]),
            hash(list[0].as_bytes())
        ));
    }
    let (to, local, reference) = target(root, op, a)?;
    let source = if op == "push-delete" {
        "DELETE".into()
    } else {
        text(root, &["rev-parse", "--verify", "--end-of-options", local])?
    };
    let mut info = format!(
        "{} → {} {reference}\nTarget fingerprint {}",
        source,
        view(&to),
        hash(to.as_bytes())
    );
    let name = &a[0];
    for key in ["url", "pushurl"] {
        if let Some(entry) = opt(
            root,
            &[
                "config",
                "--show-origin",
                "--get",
                &format!("remote.{name}.{key}"),
            ],
        )? && let Some((origin, _)) = entry.split_once('\t')
        {
            info.push_str(&format!("\nremote.{name}.{key} from {origin}"));
        }
    }
    if let Some(lease) = a.get(2) {
        info.push_str(&format!("\nExpected server OID: {lease}"));
    }
    if op == "push" && reference.starts_with("refs/heads/") {
        let upstream = text(root, &["for-each-ref", "--format=%(upstream)", local])?;
        if local != reference {
            info.push_str(&format!("\nSource branch: {local}"));
        }
        info.push_str(&format!("\nUpstream: {upstream:?}"));
        let list = text(
            root,
            &[
                "log",
                "--no-color",
                "--format=%h %an %s",
                "-n",
                "20",
                &source,
                "--not",
                &format!("--remotes={}", a[0]),
            ],
        )?;
        info.push_str(&format!("\nNot in local tracking refs (up to 20):\n{list}"));
    }
    Ok(info)
}

pub(super) fn execute(root: &Path, op: &str, a: &[String], j: &mut Journal) -> Result<String> {
    let name = remote(arg(a, 0)?)?;
    let second = || arg(a, 1);
    match op {
        "remote-add" | "remote-url" => {
            let u = validate(second()?)?;
            let action = if op == "remote-add" { "add" } else { "set-url" };
            bytes(root, &["remote", action, name, u])?;
        }
        "remote-rename" => {
            bytes(root, &["remote", "rename", name, remote(second()?)?])?;
        }
        "remote-remove" => {
            bytes(root, &["remote", "remove", name])?;
        }
        "fetch" => {
            let urls = urls(root, name, false)?;
            ensure!(urls.len() == 1, "Ambiguous fetch address");
            let (refs, prune) = fetch_spec(root, name, a.get(1))?;
            let pruning = if prune { "--prune" } else { "--no-prune" };
            let before = bytes(
                root,
                &[
                    "for-each-ref",
                    "--format=%(refname) %(objectname)",
                    &format!("refs/remotes/{name}/"),
                ],
            )?;
            j.save("tracking-refs", &before)?;
            bytes(
                root,
                &[
                    "fetch",
                    "--atomic",
                    pruning,
                    "--no-tags",
                    "--no-prune-tags",
                    "--refmap=",
                    "--no-recurse-submodules",
                    "--",
                    name,
                    &refs,
                ],
            )?;
            return text(
                root,
                &[
                    "for-each-ref",
                    "--format=%(refname) %(objectname)",
                    &format!("refs/remotes/{name}/"),
                ],
            );
        }
        "push" | "push-delete" => {
            ensure!(
                a.len() == 3 || (a.len() == 2 && op == "push"),
                "Use REMOTE REF [EXPECTED_OID], required for deletion"
            );
            let (to, local, reference) = target(root, op, a)?;
            let source = if op == "push-delete" {
                String::new()
            } else {
                text(root, &["rev-parse", "--verify", "--end-of-options", local])?
            };
            let mut args = vec![
                "push",
                "--porcelain",
                "--no-follow-tags",
                "--recurse-submodules=no",
            ];
            let lease;
            if let Some(oid) = a.get(2) {
                let size = if text(root, &["rev-parse", "--show-object-format"])? == "sha256" {
                    64
                } else {
                    40
                };
                ensure!(
                    oid.len() == size
                        && oid.bytes().all(|b| b.is_ascii_hexdigit())
                        && oid.bytes().any(|b| b != b'0'),
                    "Expected the exact full server OID"
                );
                lease = format!("--force-with-lease={reference}:{oid}");
                args.push(&lease);
            }
            let spec = format!("{source}:{reference}");
            args.extend(["--", name, &spec]);
            j.log(&format!("push {spec} destination={}", hash(to.as_bytes())))?;
            let out = run(command(root, &args), None)?;
            let observed = text(root, &["ls-remote", "--refs", "--", &to, reference]).context(
                "Push attempted. Cannot verify server state. Inspect target before retrying",
            )?;
            let actual = observed.split_whitespace().next().unwrap_or("");
            ensure!(
                actual.is_empty() || actual.bytes().all(|b| b.is_ascii_hexdigit()),
                "Unexpected reply"
            );
            j.log(&format!("server {reference} {actual}"))?;
            check(out, "push").with_context(|| {
                format!("Current remote value: {actual:?}. Do not retry blindly")
            })?;
            ensure!(
                actual == source,
                "Server ref differs after push. Inspect before retrying"
            );
            return Ok(format!("{reference} confirmed: {actual}"));
        }
        _ => bail!("Unknown remote operation"),
    }
    preview(root, "remote-list", &[])
}
