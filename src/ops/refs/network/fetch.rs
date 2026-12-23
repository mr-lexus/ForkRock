//! Noninteractive fetches for the terminal. Never log transport diagnostics or URLs.
use super::*;
use command_group::CommandGroup;
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader, Seek},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchSource {
    pub name: String,
    pub fingerprint: String,
    pub display: String,
}

impl FetchSource {
    pub fn read(root: &Path, name: &str) -> Result<Self> {
        let list = urls(root, name, false)?;
        ensure!(list.len() == 1, "Ambiguous fetch destination");
        Ok(Self {
            name: name.into(),
            fingerprint: hash(list[0].as_bytes()),
            display: view(&list[0]),
        })
    }

    /// Return tracking branches that are still cached but no longer advertised.
    pub fn refresh(&self, root: &Path, cancel: &AtomicBool) -> Result<BTreeSet<String>> {
        let root = verified_root(root)?;
        let (_base, _lock) = Journal::lock(&root)?;
        let prefix = format!("refs/remotes/{}/", remote(&self.name)?);
        let mut missing = BTreeSet::new();
        let refs = text(
            &root,
            &["for-each-ref", "--format=%(refname)%00%(symref)", &prefix],
        )?;
        for line in refs.lines() {
            let (full, target) = line.split_once('\0').context("Invalid tracking ref")?;
            if !target.is_empty() {
                ensure!(
                    full == format!("{prefix}HEAD") && target.starts_with(&prefix),
                    "Unexpected symbolic tracking ref. Inspect it before fetching"
                );
                continue;
            }
            missing.insert(full.trim_start_matches("refs/remotes/").to_owned());
        }

        // Pin the reviewed endpoint. A concurrent change to remote.NAME.url
        // must not redirect an approved network request to a different host.
        let addresses = urls(&root, &self.name, false)?;
        ensure!(
            addresses.len() == 1 && hash(addresses[0].as_bytes()) == self.fingerprint,
            "Fetch destination changed. Review access again"
        );
        let url = &addresses[0];
        let (refs, _) = fetch_spec(&root, &self.name, None)?;
        let mut cmd = command(
            &root,
            &[
                "-c",
                "credential.interactive=false",
                "-c",
                "core.askPass=",
                "fetch",
                "--atomic",
                "--no-prune",
                "--no-prune-tags",
                "--no-tags",
                "--no-recurse-submodules",
                "--no-write-fetch-head",
                "--refmap=",
                "--no-auto-maintenance",
                "--porcelain",
                "--verbose",
                "--",
                url,
                &refs,
            ],
        );
        if url.starts_with("ssh://")
            || (!url.contains("://") && url.contains(':') && !Path::new(url).is_absolute())
        {
            ensure!(
                std::env::var_os("GIT_SSH_COMMAND").is_none()
                    && std::env::var_os("GIT_SSH").is_none()
                    && opt(&root, &["config", "--get", "core.sshCommand"])?.is_none(),
                "Custom SSH command. Use manual Fetch"
            );
            cmd.env(
                "GIT_SSH_COMMAND",
                "ssh -o BatchMode=yes -o StrictHostKeyChecking=yes",
            );
        }
        let mut output = tempfile::tempfile()?;
        cmd.env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env_remove("GIT_ASKPASS")
            .env_remove("SSH_ASKPASS")
            .stdin(Stdio::null())
            .stdout(output.try_clone()?)
            .stderr(Stdio::null());
        ensure!(!cancel.load(Ordering::Acquire), "Fetch cancelled");
        let mut child = cmd.group_spawn().context("Cannot start Git Fetch")?;
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            if let Some(status) = child.try_wait()? {
                ensure!(
                    status.success(),
                    "Fetch failed. Check connection or use manual Fetch to sign in"
                );
                break;
            }
            if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
                let _ = child.kill();
                child.wait()?;
                bail!("Fetch cancelled or timed out");
            }
            thread::sleep(Duration::from_millis(40));
        }
        ensure!(
            *self == Self::read(&root, &self.name)?,
            "Fetch destination changed. Review access again"
        );
        // --verbose includes unchanged refs as well as newly fetched tips.
        output.rewind()?;
        for line in BufReader::new(output).lines() {
            if let Some((_, name)) = line?.rsplit_once(' ')
                && let Some(short) = name.strip_prefix("refs/remotes/")
            {
                missing.remove(short);
            }
        }
        Ok(missing)
    }
}
