//! Model each cherry-pick as a three-way merge with the selected parent as base.
//! Only Git objects are written during preview. No refs, worktrees or indexes move.
use super::{commit::check_oid, *};
use crate::repository::Repo as Checkout;

#[derive(Debug, PartialEq, Eq)]
pub struct PickPreview {
    pub(crate) origin: Checkout,
    pub(crate) checkout: Option<Checkout>,
    pub(crate) branch: String,
    pub(crate) tip: String,
    pub(crate) commits: Vec<String>,
    pub(crate) mainline: Option<usize>,
    tree: String,
    pub conflict: bool,
    pub summary: String,
    pub patch: String,
}

impl PickPreview {
    pub fn branch(&self) -> &str {
        &self.branch
    }

    pub(crate) fn recheck(&self) -> Result<()> {
        let current = preview_pick(
            &self.origin,
            &self.branch,
            &self.tip,
            &self.commits,
            self.mainline.unwrap_or(1),
            &AtomicBool::new(false),
        )?;
        ensure!(
            *self == current,
            "Cherry-pick preview changed · review again"
        );
        Ok(())
    }
}

fn destination(origin: &Checkout, branch: &str, tip: &str) -> Result<Option<Checkout>> {
    let mut found = None;
    for tree in origin
        .worktrees()?
        .into_iter()
        .filter(|t| t.branch == branch)
    {
        ensure!(
            !tree.stale && tree.lock.is_none(),
            "Target worktree is locked or unavailable"
        );
        let repo = Checkout::discover(&tree.path)?;
        ensure!(
            repo.common == origin.common && !repo.bare,
            "Target worktree changed"
        );
        let status = repo.status()?;
        ensure!(
            status.branch == branch && status.oid == tip && found.is_none(),
            "Target worktree changed or ambiguous"
        );
        ensure!(
            repo.operation().is_none(),
            "Finish the operation in {} first",
            repo.root.display()
        );
        ensure!(
            status.changes.iter().all(|c| c.xy == "??"),
            "Target has local changes · {}",
            repo.root.display()
        );
        found = Some(repo);
    }
    Ok(found)
}

/// Commits are already in replay order. A merge within a range uses parent one.
pub fn preview_pick(
    origin: &Checkout,
    branch: &str,
    tip: &str,
    commits: &[String],
    parent: usize,
    cancel: &AtomicBool,
) -> Result<PickPreview> {
    ensure!(
        !commits.is_empty() && parent > 0,
        "Select a commit and parent"
    );
    check_oid(tip)?;
    let r = Repo {
        root: &origin.root,
        cancel,
    };
    let reference = format!("refs/heads/{branch}");
    ensure!(
        branch != "HEAD" && !branch.starts_with(['-', '@']),
        "Invalid local branch"
    );
    r.bytes(&["check-ref-format", &reference])?;
    ensure!(
        r.resolve(&reference)? == tip,
        "Target moved · reopen Cherry-pick"
    );
    ensure!(
        commits.last().is_none_or(|oid| oid != tip),
        "Target already points at {} · choose another branch",
        short(tip)
    );
    let checkout = destination(origin, branch, tip)?;
    let r = Repo {
        root: checkout.as_ref().map_or(&origin.root, |c| &c.root),
        cancel,
    };
    let boundaries = r.boundaries()?;
    let mut tree = r
        .text(&["rev-parse", &format!("{tip}^{{tree}}")])?
        .trim()
        .to_owned();
    let mut mainline = None;
    let mut conflict = false;
    let mut summary = format!("Cherry-pick → {branch} · {}\n", short(tip));
    match &checkout {
        None => summary.push_str("Separate worktree · current checkout stays in place\n"),
        Some(c) => summary.push_str(&format!("Worktree · {}\n", c.root.display())),
    }
    for (i, oid) in commits.iter().enumerate() {
        check_oid(oid)?;
        ensure!(
            !boundaries.contains(oid),
            "Shallow boundary · missing parent of {}",
            short(oid)
        );
        let info = r.text(&["show", "-s", "--format=%P%x00%s", oid])?;
        let (parents, subject) = info.split_once('\0').context("Missing commit data")?;
        let parents = parents.split_whitespace().collect::<Vec<_>>();
        let side = if commits.len() == 1 { parent } else { 1 };
        let merge = if parents.len() > 1 {
            mainline = Some(side);
            format!(" · P{side}")
        } else {
            String::new()
        };
        summary.push_str(&format!(
            "{}  {}{merge}  {}\n",
            i + 1,
            short(oid),
            label(subject.trim_end())
        ));
        // Git stops at the first conflict. Later commits depend on its resolution.
        if conflict {
            continue;
        }
        let base = if parents.is_empty() {
            r.text(&["mktree"])?.trim().to_owned()
        } else {
            parents
                .get(side - 1)
                .context("Invalid merge parent")?
                .to_string()
        };
        let out = r.run(
            &[
                "merge-tree",
                "--write-tree",
                "--name-only",
                "--no-messages",
                &format!("--merge-base={base}"),
                &tree,
                oid,
            ],
            &[],
            &[1],
        )?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut lines = text.lines();
        let result = lines.next().context("Missing merge tree")?;
        check_oid(result)?;
        conflict = !out.status.success();
        if conflict {
            summary.push_str(&format!("Conflict at {}\n", short(oid)));
            if i + 1 < commits.len() {
                summary.push_str("Later commits depend on resolution and are not previewed.\n");
            }
            for path in lines.take(100) {
                summary.push_str(&format!("  ! {path}\n"));
            }
        } else {
            ensure!(
                tree != result,
                "{} is empty or already applied · select only new changes",
                short(oid)
            );
        }
        tree = result.to_owned();
    }
    if conflict {
        summary.push_str(
            "Git will stop for resolution. Open the target in Worktrees to continue or abort.",
        );
    } else {
        summary.push_str("No conflicts predicted");
    }
    let mut patch = r.text(&[
        "diff",
        "--no-textconv",
        "--no-ext-diff",
        "--no-relative",
        "--stat",
        "--patch",
        tip,
        &tree,
        "--",
    ])?;
    if patch.len() > 256 * 1024 {
        let end = patch.as_bytes()[..256 * 1024]
            .iter()
            .rposition(|b| *b == b'\n')
            .unwrap_or(0);
        patch.truncate(end);
        patch.push_str("\n… preview truncated");
    }
    Ok(PickPreview {
        origin: origin.clone(),
        checkout,
        branch: branch.to_owned(),
        tip: tip.to_owned(),
        commits: commits.to_vec(),
        mainline,
        tree,
        conflict,
        summary: clean(&summary),
        patch: clean(&patch),
    })
}
