//! Exact reachability for the two named sides of Compare. Counts are never
//! inferred from loaded pages, patch equivalence or commit author names.
use super::*;

#[derive(Clone, Debug)]
pub struct Comparison {
    pub branch: String,
    pub head: String,
    pub reference: String,
    pub other: String,
    pub left: u64,
    pub right: u64,
    pub bases: Vec<String>,
    pub upstream: Option<String>,
    pub published: Option<u64>,
    pub shallow: bool,
    pub summary: String,
}

impl Comparison {
    pub fn other_name(&self) -> &str {
        self.reference
            .strip_prefix("refs/heads/")
            .or_else(|| self.reference.strip_prefix("refs/remotes/"))
            .unwrap_or(&self.reference)
    }
    pub fn current_name(&self) -> &str {
        self.branch.strip_prefix("refs/heads/").unwrap_or("HEAD")
    }
    pub fn validate(&self, root: &Path, cancel: &AtomicBool) -> Result<()> {
        let r = Repo { root, cancel };
        ensure!(
            r.optional(&["symbolic-ref", "-q", "HEAD"])?
                .unwrap_or_default()
                == self.branch
                && r.resolve("HEAD")? == self.head
                && r.resolve(&self.reference)? == self.other,
            "Branch moved · refresh Compare before continuing"
        );
        Ok(())
    }

    /// The forecast may write temporary Git objects but does not touch the
    /// working tree, index or refs. It runs only on explicit user request.
    pub fn forecast(&self, root: &Path, cancel: &AtomicBool) -> Result<String> {
        self.validate(root, cancel)?;
        ensure!(
            !self.bases.is_empty(),
            "No common base · check shallow history"
        );
        if self.right == 0 {
            return Ok("Already up to date".into());
        }
        let repo = Repo { root, cancel };
        let outcome = repo.run(
            &["merge-tree", "--write-tree", &self.head, &self.other],
            &[],
            &[1],
        )?;
        let text = String::from_utf8_lossy(&outcome.stdout);
        let mut lines = text.lines();
        let tree = lines.next().context("Missing merge tree")?;
        ensure!(
            matches!(tree.len(), 40 | 64) && tree.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid merge result"
        );
        let verdict = if outcome.status.success() {
            if self.left == 0 {
                "Fast-forward available"
            } else {
                "No conflicts predicted"
            }
        } else {
            "Conflicts predicted · resolve after starting the merge"
        };
        let diff = repo.text(&[
            "diff",
            "--no-textconv",
            "--no-ext-diff",
            "--stat",
            &self.head,
            tree,
            "--",
        ])?;
        Ok(format!(
            "{} → {}\n{verdict}\nCommitted changes only · working files excluded\n\n{}\n{}",
            self.other_name(),
            self.current_name(),
            lines.take(100).collect::<Vec<_>>().join("\n"),
            diff
        ))
    }
}

pub fn compare_branches(root: &Path, reference: &str, cancel: &AtomicBool) -> Result<Comparison> {
    ensure!(
        reference.starts_with("refs/heads/") || reference.starts_with("refs/remotes/"),
        "Select a local or remote branch"
    );
    let r = Repo { root, cancel };
    r.bytes(&["check-ref-format", reference])?;
    let branch = r
        .optional(&["symbolic-ref", "-q", "HEAD"])?
        .unwrap_or_default();
    ensure!(branch != reference, "Choose a different branch");
    let head = r
        .resolve("HEAD")
        .context("Create a commit before comparing branches")?;
    let other = r
        .resolve(reference)
        .context("Branch unavailable · choose another base")?;
    let shallow = r.text(&["rev-parse", "--is-shallow-repository"])?.trim() == "true";
    let counts = r.text(&[
        "rev-list",
        "--left-right",
        "--count",
        &format!("{head}...{other}"),
        "--",
    ])?;
    let mut nums = counts.split_whitespace();
    let left = nums
        .next()
        .context("Missing current branch count")?
        .parse::<u64>()?;
    let right = nums
        .next()
        .context("Missing compared branch count")?
        .parse::<u64>()?;
    let bases: Vec<String> = r
        .optional(&["merge-base", "--all", &head, &other])?
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let upstream = if branch.is_empty() {
        None
    } else {
        let lines = r.text(&["for-each-ref", "--format=%(refname)%00%(upstream)", &branch])?;
        lines
            .lines()
            .filter_map(|row| row.split_once('\0'))
            .find(|(name, up)| *name == branch && !up.is_empty())
            .map(|(_, up)| up.to_owned())
    };
    let published = if let Some(up) = &upstream
        && up.starts_with("refs/remotes/")
        && !shallow
        && let Some(server) = r.optional(&[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{up}^{{commit}}"),
        ])? {
        // |(HEAD \ base) ∩ upstream| = left - |HEAD \ (base ∪ upstream)|.
        let missing = r
            .text(&["rev-list", "--count", &head, "--not", &other, &server, "--"])?
            .trim()
            .parse::<u64>()?;
        Some(
            left.checked_sub(missing)
                .context("Inconsistent remote counts")?,
        )
    } else {
        None
    };
    let mut summary = if shallow {
        "Shallow repository · counts cover available history only\n".to_string()
    } else {
        String::new()
    };
    summary.push_str(&match bases.as_slice() {
        [] => "No common ancestor found · direct comparison only\n".into(),
        [base] => format!("Common ancestor  {}\n", short(base)),
        _ => "Multiple merge bases · use direct comparison or merge preview\n".into(),
    });
    let local = branch.strip_prefix("refs/heads/").unwrap_or("HEAD");
    let target = reference
        .strip_prefix("refs/heads/")
        .or_else(|| reference.strip_prefix("refs/remotes/"))
        .unwrap_or(reference);
    if let Some(sent) = published {
        summary.push_str(&format!(
            "Published {sent} of {left}  ·  Not pushed {}  ·  {}\n",
            left - sent,
            upstream
                .as_deref()
                .unwrap_or_default()
                .trim_start_matches("refs/remotes/")
        ));
    } else {
        summary.push_str(if upstream.is_none() {
            "No upstream · publication unknown\n"
        } else {
            "Upstream missing, local or incomplete · publication unknown\n"
        });
    }
    for (name, tip, excluded, count) in
        [(local, &head, &other, left), (target, &other, &head, right)]
    {
        summary.push_str(&format!("\nOnly in {name}  ·  {count}\n"));
        if count == 0 {
            summary.push_str("  No unique commits\n");
            continue;
        }
        let log = r.text(&[
            "log",
            "--no-patch",
            "--topo-order",
            "--max-count=8",
            "--format=  %h  %s  ·  %an",
            tip,
            &format!("^{excluded}"),
            "--",
        ])?;
        summary.push_str(&log);
        if count > 8 {
            summary.push_str(&format!("  … {} more\n", count - 8));
        }
    }
    let comparison = Comparison {
        branch,
        head,
        reference: reference.to_owned(),
        other,
        left,
        right,
        bases,
        upstream,
        published,
        shallow,
        summary,
    };
    comparison.validate(root, cancel)?;
    Ok(comparison)
}
