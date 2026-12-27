//! Use Git's sequencer in the destination checkout, never switch the source.
use super::*;
use crate::{history::PickPreview, repository::Repo};

pub fn apply_pick(plan: &PickPreview) -> Result<String> {
    plan.origin.verify()?;
    let source = &plan.origin.root;
    let mut journal = Journal::begin(source, "cherry-pick")?;
    let result = apply(plan, &mut journal);
    journal.finish(source, result)
}

fn apply(plan: &PickPreview, journal: &mut Journal) -> Result<String> {
    plan.recheck()?;
    let source = &plan.origin.root;
    let branch = refs::branch(source, &plan.branch)?;
    journal.log(&format!(
        "target {branch} {} commits {:?}",
        plan.tip, plan.commits
    ))?;
    let mut args = Vec::new();
    if let Some(parent) = plan.mainline {
        args.extend(["-m".to_owned(), parent.to_string()]);
    }
    args.extend(plan.commits.iter().cloned());

    let checkout = if let Some(repo) = &plan.checkout {
        repo.verify()?;
        repo.clone()
    } else {
        // Never auto-delete this directory on failure. An interrupted sequence
        // belongs to the user and must remain accessible from Worktrees.
        let dir = tempfile::Builder::new()
            .prefix("pick-")
            .tempdir_in(crate::state_dir()?)?;
        let path = dir.path().join("tree");
        let dest = absolute(&path)?.to_owned();
        ensure!(
            !dir.path()
                .canonicalize()?
                .starts_with(source.canonicalize()?),
            "Worktree storage inside the current checkout"
        );
        let parent = dir.keep();
        refs::execute(source, "wt-add", &[dest, plan.branch.clone()], journal)
            .with_context(|| format!("Check Worktrees · {}", path.display()))?;
        let repo = Repo::discover(&path)?;
        ensure!(
            repo.root.canonicalize()? == parent.canonicalize()?.join("tree"),
            "Unexpected worktree location"
        );
        repo
    };
    let path = &checkout.root;
    ensure!(
        checkout.common == plan.origin.common && checkout.unchanged(),
        "Target worktree changed"
    );
    refs::integrate::execute(path, "cherry-pick", &args, journal, Some((&branch, &plan.tip)))
        .with_context(|| format!("Cherry-pick stopped on {} · {}\nOpen the target in Worktrees to resolve, continue or abort.", plan.branch, path.display()))?;
    let tip = rev(path, "HEAD")?;
    let mut report = format!(
        "Cherry-picked {} → {} · {}",
        plan.commits.len(),
        plan.branch,
        &tip[..8]
    );
    journal.log(&report)?;
    if plan.checkout.is_none() {
        let mut remove = || -> Result<()> {
            checkout.verify()?;
            ensure!(
                text(path, &["symbolic-ref", "HEAD"])? == branch && rev(path, "HEAD")? == tip,
                "Target changed after cherry-pick"
            );
            refs::execute(source, "wt-remove", &[absolute(path)?.to_owned()], journal)?;
            Ok(())
        };
        match remove() {
            Ok(()) => {
                if let Some(parent) = path.parent() {
                    let _ = fs::remove_dir(parent);
                }
            }
            Err(e) => report.push_str(&format!(" · worktree kept at {} ({e})", path.display())),
        }
    }
    Ok(report)
}
