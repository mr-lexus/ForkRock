//! Review records are local to the profile. Matching never changes a saved anchor.
use super::*;
use forkrock::git::git;
use forkrock::profile::{Review, hash};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;

const NOTES: &str = "Review notes · Markdown";

fn key(repo: &Repo) -> String {
    hash(repo.admin.as_os_str().as_encoded_bytes())
}

fn display_id(id: &str) -> String {
    if id.len() == 16 && id.bytes().all(|c| c.is_ascii_hexdigit()) {
        id.to_owned()
    } else {
        // Older profiles used a key containing the absolute admin path.
        hash(id.as_bytes())[..16].to_owned()
    }
}

fn layer(note: &Review) -> Result<Layer> {
    match note.side.as_str() {
        "Index" => Ok(Layer::Index),
        "Disk" => Ok(Layer::Disk),
        "Total" => Ok(Layer::Total),
        _ => bail!("Unknown review side"),
    }
}

fn current_change<'a>(status: &'a Status, path: &str) -> Option<&'a Change> {
    let path = Path::new(path);
    let mut found = status
        .changes
        .iter()
        .filter(|c| c.path == path || (c.xy.contains('R') && c.old.as_deref() == Some(path)));
    let candidate = found.next()?;
    found.next().is_none().then_some(candidate)
}

fn patch(repo: &Repo, change: &Change, side: Layer) -> Result<Preview> {
    let text = repo.diff(change, side)?;
    let title = format!("{side:?} · {}", change.path.display());
    Ok(Preview::file_change(&title, &text, change))
}

fn complete(lines: &[String]) -> bool {
    !lines.is_empty()
        && !lines[0].starts_with("Binary ·")
        && !lines[0].contains("first MiB only")
        && !lines[0].contains("preview disabled")
        && !lines[0].starts_with("No HEAD yet")
        && !lines
            .iter()
            .any(|l| l.contains('�') || l.starts_with("Binary files "))
}

fn snapshot(lines: &[String], selection: Option<(usize, usize)>, visual: bool) -> Result<Review> {
    ensure!(complete(lines), "Review requires a complete text preview");
    let untracked = lines[0] == "Untracked";
    let (scope, start, end, lower, upper) = match selection {
        None => ("file", 0, lines.len(), 0, lines.len()),
        Some((a, b)) if untracked => {
            ensure!(a > 0 && b < lines.len(), "Select text below the header");
            ("lines", a, b + 1, 1, lines.len())
        }
        Some((a, b)) => {
            let header = lines[..=a]
                .iter()
                .rposition(|l| l.starts_with("@@ "))
                .context("Select a hunk or focus the file list")?;
            let lower = header + 1;
            let upper = lines[lower..]
                .iter()
                .position(|l| l.starts_with("@@ ") || l.starts_with("diff --git "))
                .map_or(lines.len(), |n| lower + n);
            if visual {
                ensure!(a >= lower && b < upper, "Select lines within one hunk");
                ("lines", a, b + 1, lower, upper)
            } else {
                let body = &lines[lower..upper];
                let changed = |l: &String| l.starts_with(['+', '-']);
                let start = body
                    .iter()
                    .position(changed)
                    .context("No text changes in hunk")?;
                let end = body.iter().rposition(changed).unwrap() + 1;
                ("hunk", lower + start, lower + end, lower, upper)
            }
        }
    };
    let excerpt = lines[start..end].join("\n");
    let mut note = Review {
        version: hash(excerpt.as_bytes()),
        excerpt,
        first: start + 1,
        scope: scope.into(),
        before: lines[lower.max(start.saturating_sub(2))..start].to_vec(),
        after: lines[end..upper.min(end + 2)].to_vec(),
        ..Review::default()
    };
    note.ambiguous = !matches!(locate(&note, lines), Match::Same(_));
    Ok(note)
}

#[derive(Debug, PartialEq, Eq)]
enum Match {
    Same(usize),
    Changed(usize, usize),
    Ambiguous,
    Missing,
}

fn locate(note: &Review, lines: &[String]) -> Match {
    if lines.is_empty() || note.scope.is_empty() {
        return Match::Missing;
    }
    if note.scope == "file" {
        return if lines
            .iter()
            .map(String::as_str)
            .eq(note.excerpt.split('\n'))
        {
            Match::Same(0)
        } else {
            Match::Changed(0, lines.len())
        };
    }
    if note.ambiguous {
        return Match::Ambiguous;
    }
    let body: Vec<_> = note.excerpt.split('\n').collect();
    let mut exact = lines.windows(body.len()).enumerate().filter(|(i, part)| {
        *part == body.as_slice()
            && lines[..*i].ends_with(&note.before)
            && lines[*i + body.len()..].starts_with(&note.after)
    });
    if let Some((i, _)) = exact.next() {
        return if exact.next().is_none() {
            Match::Same(i)
        } else {
            Match::Ambiguous
        };
    }
    // A changed span can be shown for comparison only if both boundaries survive.
    if note.before.is_empty() || note.after.is_empty() {
        return Match::Missing;
    }
    let mut starts = lines
        .windows(note.before.len())
        .enumerate()
        .filter(|(_, s)| *s == note.before);
    let Some((i, _)) = starts.next() else {
        return Match::Missing;
    };
    if starts.next().is_some() {
        return Match::Ambiguous;
    }
    let start = i + note.before.len();
    let mut ends = (start..lines.len())
        .take_while(|&j| !lines[j].starts_with("@@ ") && !lines[j].starts_with("diff --git "))
        .filter(|&j| lines[j..].starts_with(&note.after));
    match (ends.next(), ends.next()) {
        (_, Some(_)) => Match::Ambiguous,
        (Some(end), _) if end > start => Match::Changed(start, end),
        _ => Match::Missing,
    }
}

fn entries<'a>(profile: &'a Profile, ids: &[&str]) -> Result<BTreeMap<String, &'a Review>> {
    let wanted: BTreeSet<_> = ids.iter().copied().collect();
    let mut rows = BTreeMap::new();
    for (id, note) in &profile.reviewed {
        let id = display_id(id);
        if wanted.is_empty() || wanted.contains(id.as_str()) {
            ensure!(rows.insert(id, note).is_none(), "Ambiguous note ID");
        }
    }
    ensure!(
        wanted.is_empty() || wanted.len() == rows.len(),
        "Unknown note ID"
    );
    ensure!(!rows.is_empty(), "No review notes yet");
    Ok(rows)
}

fn indented(text: &str) -> String {
    format!("    {}\n\n", clean(text).replace('\n', "\n    "))
}

fn markdown(profile: &Profile, ids: &[&str]) -> Result<String> {
    let mut data = String::new();
    for (id, r) in entries(profile, ids)? {
        let last = r.first.saturating_add(r.excerpt.matches('\n').count());
        data += &format!("## {id}\n\n");
        data += &indented(&format!(
            "Worktree {} ({})\nBase {}\nPath {}\n{} · {} · {} · patch {}–{}\nVersion {}",
            plain_text(&r.checkout),
            short_id(&r.worktree),
            if r.oid.is_empty() { "(unborn)" } else { &r.oid },
            plain_text(&r.path),
            r.side,
            r.decision,
            r.scope,
            r.first,
            last,
            r.version
        ));
        if !r.note.is_empty() {
            data += &indented(&r.note);
        }
        let context = r
            .before
            .iter()
            .chain([&r.excerpt])
            .chain(r.after.iter())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        data += &indented(&context);
    }
    Ok(data)
}

fn export(repo: &Repo, preview: &Preview, profile: &Profile, args: &[String]) -> Result<()> {
    ensure!(args.len() >= 2, "Use :export-notes DEST ID [ID …]");
    let ids = args[1..].iter().map(String::as_str).collect::<Vec<_>>();
    let data = markdown(profile, &ids)?;
    ensure!(
        preview.title == NOTES && preview.lines == Preview::from("", &data).lines,
        "Preview this exact selection with :notes ID [ID …] first"
    );
    let target = repo.root.join(&args[0]);
    let dir = target
        .parent()
        .context("Expected export path")?
        .canonicalize()?;
    ensure!(
        !dir.starts_with(repo.common.canonicalize()?)
            && !dir.starts_with(repo.admin.canonicalize()?)
            && !dir
                .components()
                .any(|p| p.as_os_str().eq_ignore_ascii_case(".git")),
        "Choose a destination outside Git metadata"
    );
    let name = target.file_name().context("Expected a file name")?;
    let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
    temp.write_all(data.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(dir.join(name))?;
    Ok(())
}

fn relation(repo: &Repo, old: &str, new: &str) -> Result<Option<bool>> {
    if old == new {
        return Ok(Some(true));
    }
    if ![old, new]
        .iter()
        .all(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Ok(None);
    }
    let out = git(&repo.root)
        .args(["merge-base", "--is-ancestor", old, new])
        .output()?;
    Ok(match out.status.code() {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    })
}

fn commits(repo: &Repo, old: Option<&String>, new: &str) -> Result<String> {
    let Some(old) = old else {
        return Ok("No reviewed tip yet. Mark a change with r.\n".into());
    };
    if old == new {
        return Ok("No new commits.\n".into());
    }
    let mut text = format!("Base {old} → {new}\n");
    match relation(repo, old, new)? {
        Some(true) => {
            let range = format!("{old}..{new}");
            let output = forkrock::repository::output(
                &repo.root,
                &[
                    "log",
                    "--no-color",
                    "--no-show-signature",
                    "--format=%h %s",
                    "-n",
                    "50",
                    &range,
                    "--",
                ],
            )?;
            text += "New commits (up to 50)\n";
            text += &clean(&String::from_utf8_lossy(&output));
        }
        Some(false) => {
            text += "Diverged or rewritten history. Compare the old and new series with git range-diff before reviewing again.\n"
        }
        None => text += "Base unavailable or unborn. Review current changes again.\n",
    }
    Ok(text)
}

fn comparison(note: &Review, lines: &[String], state: Match, verified: bool) -> String {
    let old = || indented(&note.excerpt);
    match state {
        Match::Same(i) if verified => format!("same text · patch line {}\n", i + 1),
        Match::Same(i) => format!("base changed · review again at line {}\n{}", i + 1, old()),
        Match::Changed(i, j) => format!(
            "review again · patch line {}\nOld\n{}Current candidate\n{}",
            i + 1,
            old(),
            indented(&lines[i..j].join("\n"))
        ),
        Match::Ambiguous => format!("ambiguous · original kept separately\n{}", old()),
        Match::Missing => format!("stale · no reliable match\n{}", old()),
    }
}

fn since(repo: &Repo, profile: &Profile, cancel: &AtomicBool) -> Result<String> {
    let worktree = key(repo);
    let status = repo.status()?;
    let mut text = commits(repo, profile.review_tip.get(&worktree), &status.oid)?;
    text += "\nCurrent local changes (index / disk)\n";
    for change in &status.changes {
        text += &format!(
            "{} {}\n",
            change.xy,
            plain_text(&change.path.to_string_lossy())
        );
    }
    text += "\nSaved versions in this worktree · :jump-note ID\n";
    let mut bases = BTreeMap::new();
    let mut groups = BTreeMap::new();
    for (id, note) in &profile.reviewed {
        if note.worktree == worktree {
            groups
                .entry((&note.path, &note.side))
                .or_insert_with(Vec::new)
                .push((display_id(id), note));
        }
    }
    // Read each side of a file once. Drop its patch before loading the next one.
    for ((path, side), notes) in groups {
        ensure!(!cancel.load(Ordering::Acquire), "Review cancelled");
        let change = current_change(&status, path);
        let mut current = Preview::default();
        text += &format!("\n{side} · {}", plain_text(path));
        if let Some(change) = change {
            if change.path != Path::new(path) {
                text += &format!(" → {}", plain_text(&change.path.to_string_lossy()));
            }
            match patch(repo, change, layer(notes[0].1)?) {
                Ok(p) if complete(&p.lines) => current = p,
                Ok(_) => text += " · no complete text patch",
                Err(_) => text += " · unable to load patch",
            }
        }
        text += "\n";
        for (id, note) in notes {
            ensure!(!cancel.load(Ordering::Acquire), "Review cancelled");
            if !bases.contains_key(&note.oid) {
                bases.insert(
                    &note.oid,
                    relation(repo, &note.oid, &status.oid)? == Some(true),
                );
            }
            let state = locate(note, &current.lines);
            text += &format!(
                "{id} · {} · {}",
                note.decision,
                comparison(note, &current.lines, state, bases[&note.oid])
            );
        }
    }
    Ok(text)
}

impl App {
    pub(super) fn review(&mut self, note: String, decision: &str) -> Result<()> {
        let Some(Target::File(change)) = self.target() else {
            bail!("Select a file first");
        };
        let path = change
            .path
            .to_str()
            .context("Path is not UTF-8")?
            .to_owned();
        let repo = &self.ws.repo;
        let status = repo.status()?;
        ensure!(
            status.oid == self.ws.status.oid
                && status.changes.contains(&change)
                && patch(repo, &change, self.place.layer)?.lines == self.preview.lines,
            "Stale diff. Refresh first."
        );
        if self.place.focus {
            self.preview.view.require_source(&self.place)?;
        }
        let selection = self.place.focus.then(|| self.selection());
        let entry = Review {
            path,
            side: format!("{:?}", self.place.layer),
            oid: status.oid,
            worktree: key(repo),
            checkout: repo
                .root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            decision: decision.into(),
            note,
            ..snapshot(&self.preview.lines, selection, self.place.anchor.is_some())?
        };
        let id = hash(&serde_json::to_vec(&entry)?)[..16].to_owned();
        self.save(|p| {
            if decision == "reviewed" {
                p.review_tip
                    .insert(entry.worktree.clone(), entry.oid.clone());
            }
            p.reviewed.insert(id.clone(), entry);
        })?;
        self.notice = format!("Saved {id} · :notes to view · index unchanged");
        self.review_cursor = Some(id);
        Ok(())
    }

    pub(super) fn notes(&mut self, tail: &str) -> Result<()> {
        let ids = tail.split_whitespace().collect::<Vec<_>>();
        let data = markdown(&self.profile, &ids)?;
        self.page(NOTES, &data);
        Ok(())
    }

    pub(super) fn export_notes(&mut self, tail: &str) -> Result<()> {
        let args = shell_words::split(tail)?;
        export(&self.ws.repo, &self.preview, &self.profile, &args)?;
        self.notice = "Selected notes exported".into();
        Ok(())
    }

    pub(super) fn since_review(&mut self) -> Result<()> {
        ensure!(!self.ws.repo.bare, "Open a worktree first");
        let repo = self.ws.repo.clone();
        let profile = self.profile.clone();
        self.job(false, move |cancel| {
            Ok(Response::Report(since(&repo, &profile, cancel)?))
        });
        Ok(())
    }

    pub(super) fn jump_note(&mut self, tail: &str) -> Result<()> {
        let id = tail.trim();
        let note = entries(&self.profile, &[id])?[id];
        let repo = &self.ws.repo;
        if note.worktree != key(repo) {
            let data = markdown(&self.profile, &[id])?;
            self.page("Other or unknown worktree · saved version", &data);
        } else {
            let status = repo.status()?;
            let change = current_change(&status, &note.path);
            let side = layer(note)?;
            let current = change
                .map(|c| patch(repo, c, side))
                .transpose()?
                .unwrap_or_default();
            let state = if complete(&current.lines) {
                locate(note, &current.lines)
            } else {
                Match::Missing
            };
            let verified = relation(repo, &note.oid, &status.oid)? == Some(true);
            if let (Some(change), Match::Same(cursor), true) = (change, &state, verified) {
                let item = status
                    .changes
                    .iter()
                    .position(|c| c == change)
                    .context("Change unavailable")?;
                let stamp = file_stamp(repo, change);
                let notice = format!("{id} · {} · {}", note.decision, plain_text(&note.note));
                self.record();
                self.busy = None;
                self.deferred = None;
                self.ws.status = status;
                self.draft_key = draft_key(&self.ws);
                self.refresh_selection();
                self.place = Place {
                    item,
                    cursor: *cursor,
                    layer: side,
                    focus: true,
                    split: self.place.split,
                    wrap: self.place.wrap,
                    ..Place::default()
                };
                self.rows();
                self.stamp = Some(stamp);
                self.preview = current.with_context(&self.ws.repo.root, &AtomicBool::new(false));
                self.notice = notice;
            } else {
                let details = comparison(note, &current.lines, state, verified);
                let data = markdown(&self.profile, &[id])?;
                self.page("Review · saved version", &format!("{details}\n{data}"));
            }
        }
        self.review_cursor = Some(id.to_owned());
        Ok(())
    }

    pub(super) fn next_review(&mut self, prev: bool) -> Result<()> {
        let worktree = key(&self.ws.repo);
        let mut ids = entries(&self.profile, &[])?
            .into_iter()
            .filter_map(|(id, r)| (r.worktree == worktree).then_some(id))
            .collect::<Vec<_>>();
        ensure!(!ids.is_empty(), "No review notes in this worktree");
        if prev {
            ids.reverse();
        }
        let i = ids
            .iter()
            .position(|id| Some(id) == self.review_cursor.as_ref())
            .map_or(0, |i| (i + 1) % ids.len());
        self.jump_note(&ids[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn run(root: &Path, args: &[&str]) -> Result<()> {
        let out = git(root)
            .args(["-c", "core.autocrlf=false"])
            .args(args)
            .output()?;
        ensure!(
            out.status.success(),
            "Fixture failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(())
    }

    fn document(phase: usize) -> String {
        let mut lines = String::new();
        if phase == 2 {
            lines += "inserted above every block\n";
        }
        for i in 0..12 {
            for j in 0..13 {
                let value = match (phase, i, j) {
                    (0, _, _) | (2, 11, 6) => "old",
                    (2, 9 | 10, 6) => "changed",
                    (_, _, 6) => "new",
                    _ => "old",
                };
                lines += &format!("{i}/{j} {value}\n");
            }
        }
        lines
    }

    #[test]
    fn jump_after_rename_and_distinguish_rewritten_history() -> Result<()> {
        // Isolate both Git and the real App profile without process-wide environment changes.
        if std::env::var_os("FORKROCK_REVIEW_FIXTURE").is_none() {
            let dir = tempfile::tempdir()?;
            let result = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "ui::review::tests::jump_after_rename_and_distinguish_rewritten_history",
                    "--nocapture",
                ])
                .env("FORKROCK_REVIEW_FIXTURE", "1")
                .env("FORKROCK_STATE_DIR", dir.path())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env(
                    "GIT_CONFIG_GLOBAL",
                    if cfg!(windows) { "NUL" } else { "/dev/null" },
                )
                .output()?;
            ensure!(
                result.status.success()
                    && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
                "Review fixture failed: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            return Ok(());
        }
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        run(root, &["init", "--template=", "-q"])?;
        run(root, &["config", "user.name", "Test"])?;
        run(root, &["config", "user.email", "test@example.invalid"])?;
        fs::write(root.join("before.txt"), document(0))?;
        run(root, &["add", "before.txt"])?;
        run(root, &["commit", "-qm", "initial"])?;
        fs::write(root.join("before.txt"), document(1))?;
        let repo = Repo::discover(root)?;
        let mut app = App::open(Workspace::open(repo.clone())?)?;
        app.busy = None;
        app.preview = patch(&repo, &app.ws.status.changes[0], Layer::Disk)?;
        app.place.focus = true;
        app.place.cursor = app
            .preview
            .lines
            .iter()
            .position(|l| l == "+2/6 new")
            .unwrap();
        let base = app.ws.status.oid.clone();
        let initial_index = fs::read(repo.admin.join("index"))?;
        app.review("check me".into(), "note")?;
        let id = app.review_cursor.clone().unwrap();
        app.review("needs tests".into(), "rejected")?;
        assert!(app.profile.review_tip.is_empty());
        app.review(String::new(), "reviewed")?;
        assert_eq!(app.profile.review_tip[&key(&repo)], base);
        assert_eq!(app.profile.reviewed.len(), 3);
        assert_eq!(initial_index, fs::read(repo.admin.join("index"))?);
        run(root, &["mv", "before.txt", "after.txt"])?;
        app.notes(&id)?;
        app.jump_note(&id)?;
        assert_eq!(app.place.tab, Tab::Changes);
        assert_eq!(app.preview.lines[app.place.cursor], "-2/6 old");
        assert!(app.preview.title.contains("after.txt"));
        run(root, &["commit", "-qm", "rename"])?;
        let first = repo.status()?.oid;
        assert!(commits(&repo, Some(&base), &first)?.contains("rename"));
        run(root, &["commit", "--amend", "-qm", "replacement"])?;
        let replacement = repo.status()?.oid;
        assert!(commits(&repo, Some(&first), &replacement)?.contains("range-diff"));
        Ok(())
    }

    #[test]
    fn shifted_hunks_and_selected_export_preserve_index() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        run(root, &["init", "-q"])?;
        let file = root.join("blocks.txt");
        fs::write(&file, document(0))?;
        run(root, &["add", "blocks.txt"])?;
        fs::write(&file, document(1))?;
        let repo = Repo::discover(root)?;
        let index = repo.admin.join("index");
        let index_before = fs::read(&index)?;
        let status = repo.status()?;
        let view = patch(&repo, &status.changes[0], Layer::Disk)?;
        let mut profile = Profile::default();
        for (i, (line, _)) in view
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.starts_with("@@ "))
            .enumerate()
        {
            let note = Review {
                worktree: key(&repo),
                path: "blocks.txt".into(),
                side: "Disk".into(),
                decision: "reviewed".into(),
                note: format!("private-{i}-comment"),
                ..snapshot(&view.lines, Some((line, line)), false)?
            };
            profile.reviewed.insert(format!("{i:016x}"), note);
        }
        assert_eq!(profile.reviewed.len(), 12);
        profile.review_tip.insert(key(&repo), String::new());
        fs::write(&file, document(2))?;
        let report = since(&repo, &profile, &AtomicBool::new(false))?;
        assert_eq!(report.matches("same text").count(), 9, "{report}");
        assert_eq!(report.matches("review again").count(), 2, "{report}");
        assert_eq!(report.matches("stale").count(), 1, "{report}");
        assert!(report.contains("+9/6 new") && report.contains("+9/6 changed"));
        let id = "0000000000000002";
        let data = markdown(&profile, &[id])?;
        assert!(data.contains("private-2-comment") && data.contains("2/6 new"));
        assert!(!data.contains("private-3-comment") && !data.contains("3/6 new"));
        let args = ["review.md".to_string(), id.into()];
        let full = Preview::from(NOTES, &markdown(&profile, &[])?);
        assert!(export(&repo, &full, &profile, &args).is_err());
        assert!(!root.join("review.md").exists());
        let shown = Preview::from(NOTES, &data);
        assert!(
            export(
                &repo,
                &shown,
                &profile,
                &[".git/review.md".into(), id.into()]
            )
            .is_err()
        );
        export(&repo, &shown, &profile, &args)?;
        assert_eq!(fs::read_to_string(root.join("review.md"))?, data);
        assert!(export(&repo, &shown, &profile, &args).is_err());
        assert_eq!(fs::read(index)?, index_before);
        assert_eq!(fs::read_to_string(file)?, document(2));
        Ok(())
    }

    #[test]
    fn save_ambiguous_or_deleted_anchors_separately() -> Result<()> {
        let original = Preview::from("", "@@ -5,3 +5,3 @@\n before\n-old\n+new\n after");
        let note = snapshot(&original.lines, Some((2, 3)), true)?;
        assert_eq!(note.excerpt, "-old\n+new");
        let repeated = [original.lines.clone(), original.lines.clone()].concat();
        assert_eq!(locate(&note, &repeated), Match::Ambiguous);
        let ambiguous = snapshot(&repeated, Some((2, 3)), true)?;
        assert_eq!(locate(&ambiguous, &original.lines), Match::Ambiguous);
        assert_eq!(locate(&note, &[]), Match::Missing);
        let shifted = Preview::from(
            "",
            "header\n@@ -120,3 +120,3 @@\n before\n-old\n+new\n after",
        );
        assert_eq!(locate(&note, &shifted.lines), Match::Same(3));
        assert!(comparison(&note, &shifted.lines, Match::Same(3), false).contains("review again"));
        assert!(snapshot(&repeated, Some((2, 7)), true).is_err());
        Ok(())
    }

    #[test]
    fn rename_requires_unique_status_and_review_keeps_old_profile_data() -> Result<()> {
        let change = Change {
            old: Some("before.txt".into()),
            path: "after.txt".into(),
            xy: "RM".into(),
            submodule: String::new(),
        };
        let mut status = Status {
            changes: vec![change.clone()],
            ..Status::default()
        };
        assert_eq!(current_change(&status, "before.txt"), Some(&change));
        status.changes.push(Change {
            path: "before.txt".into(),
            xy: "??".into(),
            old: None,
            submodule: String::new(),
        });
        assert!(current_change(&status, "before.txt").is_none());
        let mut profile: Profile = serde_json::from_str(
            r#"{"schema":1,"reviewed":{"admin/private/repo":{"note":"legacy text","excerpt":"original"}}}"#,
        )?;
        let old = markdown(&profile, &[])?;
        assert!(old.contains("legacy text") && !old.contains("admin/private/repo"));
        for i in 0..1000 {
            profile.reviewed.insert(
                format!("{i:016x}"),
                Review {
                    note: format!("comment-{i}"),
                    ..Review::default()
                },
            );
        }
        let one = markdown(&profile, &["00000000000003e7"])?;
        assert!(
            one.contains("comment-999")
                && !one.contains("comment-998")
                && !one.contains("legacy text")
        );
        assert!(markdown(&profile, &["no-such-id"]).is_err());
        Ok(())
    }
}
