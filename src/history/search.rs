use super::changes::{Change, Edge, Matches};
use super::query::Term;
use super::{Entry, Query, Repo, label, parse, short};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeSet, HashMap, HashSet};

pub(super) struct Commit<'a> {
    pub id: &'a str,
    pub parents: Vec<&'a str>,
    pub boundary: bool,
    pub author: &'a str,
    committer: &'a str,
    authored: i64,
    time: i64,
    pub date: &'a str,
    pub title: &'a str,
    body: &'a str,
    message: &'a str,
    trailers: &'a str,
    refs: &'a str,
}

const FORMAT: &str = "--format=%H%x00%P%x00%an <%ae>%x00%cn <%ce>%x00%at%x00%ct%x00%cI%x00%s%x00%b%x00%B%x00%(trailers:only)%x00%D";

pub(super) fn records<'a>(data: &'a str, boundaries: &HashSet<String>) -> Result<Vec<Commit<'a>>> {
    let mut fields = data.split_terminator('\0');
    let mut list = vec![];
    while let Some(id) = fields.next() {
        let mut next = || fields.next().context("Неполная запись git log");
        ensure!(
            matches!(id.len(), 40 | 64) && id.bytes().all(|v| v.is_ascii_hexdigit()),
            "Некорректная запись git log"
        );
        list.push(Commit {
            id,
            parents: next()?.split_ascii_whitespace().collect(),
            boundary: boundaries.contains(id),
            author: next()?,
            committer: next()?,
            authored: next()?.parse()?,
            time: next()?.parse()?,
            date: next()?,
            title: next()?,
            body: next()?,
            message: next()?,
            trailers: next()?,
            refs: next()?,
        });
    }
    Ok(list)
}

#[derive(Default)]
struct Lanes<'a>(Vec<&'a str>);

impl<'a> Lanes<'a> {
    fn next(&mut self, c: &Commit<'a>) -> String {
        let idx = self.0.iter().position(|v| *v == c.id).unwrap_or_else(|| {
            self.0.push(c.id);
            self.0.len() - 1
        });
        let mut cells = String::new();
        for i in 0..self.0.len() {
            if i != idx {
                cells.push_str("│ ");
            } else if c.boundary {
                cells.push_str("◇ ");
            } else if c.parents.len() > 1 {
                cells.push_str("●╲");
            } else if c.parents.is_empty() {
                cells.push_str("◆ ");
            } else {
                cells.push_str("● ");
            }
        }
        self.0.remove(idx);
        for &p in c.parents.iter().rev() {
            if !self.0.contains(&p) {
                self.0.insert(idx, p);
            }
        }
        cells
    }
}

#[derive(Default)]
struct Scope {
    roots: BTreeSet<String>,
    exclude: BTreeSet<String>,
    exact: Option<String>,
    reject: HashSet<String>,
    first_parent: bool,
    local: bool,
    history: bool,
    labels: HashMap<String, Vec<String>>,
}

impl Scope {
    fn mark(&mut self, id: &str, name: &str) {
        self.roots.insert(id.to_string());
        self.labels
            .entry(id.to_string())
            .or_default()
            .push(name.to_owned());
    }
}

#[derive(Default)]
struct Summary {
    skipped: usize,
    truncated: bool,
    shallow: bool,
}

fn meta<'a>(
    c: &'a Commit,
    t: &Term,
    me: Option<&str>,
    refs: &str,
) -> Option<(&'static str, &'a str)> {
    let name = t.field.as_str();
    let value = match name {
        "title" => ("title", c.title),
        "description" | "body" => ("body", c.body),
        "message" => ("message", c.message),
        "trailer" => ("trailer", c.trailers),
        "author" if t.value == "me" => {
            return me
                .filter(|email| c.author.ends_with(&format!("<{email}>")))
                .map(|_| ("author", c.author));
        }
        "author" => ("author", c.author),
        "committer" => ("committer", c.committer),
        "is" => {
            return ((t.value == "merge" && c.parents.len() > 1)
                || (t.value == "root" && c.parents.is_empty() && !c.boundary))
                .then_some(("is", c.title));
        }
        "since" | "until" | "author-since" | "author-until" => {
            let time = if name.starts_with("author-") {
                c.authored
            } else {
                c.time
            };
            return ((time >= t.date.unwrap()) == name.ends_with("since"))
                .then_some(("date", c.date));
        }
        "" => {
            if t.matches(refs) {
                return Some(("ref", c.refs));
            }
            return [
                ("title", c.title),
                ("body", c.body),
                ("author", c.author),
                ("committer", c.committer),
                ("oid", c.id),
            ]
            .into_iter()
            .find(|(_, s)| t.matches(s));
        }
        _ => return None,
    };
    t.matches(value.1).then_some(value)
}

fn match_change(
    change: &Change,
    terms: &[&Term],
    before: &str,
    after: &str,
    all: bool,
    summary: &mut Summary,
) -> Option<Matches> {
    let mut hit = Matches::default();
    for &t in terms {
        let matched = if t.patch() || (t.field.is_empty() && all && !change.path_matches(t)) {
            change.patch_match(t, before, after, &mut hit)
        } else {
            Some(change.path_matches(t))
        };
        match matched {
            None => {
                summary.skipped += 1;
                return None;
            }
            Some(val) if !t.passes(val) => return None,
            _ => (),
        }
    }
    if hit.path.is_none() {
        let (source, path) = if change.status == "D" {
            (before, &change.old_path)
        } else {
            (after, &change.path)
        };
        hit.hit(&change.status, "", source, path, None);
    }
    Some(hit)
}

fn merge_matches(out: &mut Matches, hit: Matches) {
    if out.path.is_none() || out.line.is_none() && hit.line.is_some() {
        out.path = hit.path;
        out.line = hit.line;
        out.source = hit.source;
    }
    out.reasons.extend(hit.reasons);
}

fn text_match(
    data: &[u8],
    path: &str,
    source: &str,
    terms: &[&Term],
    summary: &mut Summary,
) -> Option<Matches> {
    if super::files::metadata(data).is_some() || data.len() > 8 * 1024 * 1024 {
        summary.skipped += 1;
        return None;
    }
    let Ok(s) = std::str::from_utf8(data) else {
        summary.skipped += 1;
        return None;
    };
    let mut hit = Matches::default();
    for t in terms {
        let mut found = false;
        for (i, line) in s.lines().enumerate() {
            if t.matches(line) {
                if !t.negative {
                    hit.hit("text", line, source, path, Some(i + 1));
                }
                found = true;
            }
        }
        if !t.passes(found) {
            return None;
        }
    }
    if hit.path.is_none() {
        hit.hit("text", "", source, path, None);
    }
    Some(hit)
}

impl Repo<'_> {
    pub fn boundaries(&self) -> Result<HashSet<String>> {
        let path = self.text(&[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "shallow",
        ])?;
        match std::fs::read_to_string(path.trim_end_matches('\n')) {
            Ok(data) => Ok(data.lines().map(String::from).collect()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HashSet::new()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn history_data(
        &self,
        roots: &BTreeSet<String>,
        exclude: &BTreeSet<String>,
        first_parent: bool,
        limit: Option<usize>,
    ) -> Result<String> {
        if roots.is_empty() {
            return Ok(String::new());
        }
        let mut input = String::new();
        for id in roots {
            input.push_str(id);
            input.push('\n');
        }
        for id in exclude {
            input.push('^');
            input.push_str(id);
            input.push('\n');
        }
        let mut args = vec![
            "log",
            "--stdin",
            "--topo-order",
            "--no-patch",
            "--decorate=short",
            "--decorate-refs=refs/heads",
            "--decorate-refs=refs/tags",
            "--decorate-refs=refs/remotes",
            "--decorate-refs=HEAD",
            "-z",
            FORMAT,
        ];
        if first_parent {
            args.push("--first-parent");
        }
        let count = format!("--max-count={}", limit.unwrap_or(0));
        if limit.is_some() {
            args.push(&count);
        }
        let data = self.run(&args, input.as_bytes(), &[])?.stdout;
        Ok(String::from_utf8_lossy(&data).into_owned())
    }

    fn named_rev(&self, t: &Term) -> Result<String> {
        match t.field.as_str() {
            "branch" if !t.value.starts_with("refs/") => {
                let name = format!("refs/heads/{}^{{commit}}", t.value);
                if let Some(id) = self.optional(&[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    "--end-of-options",
                    &name,
                ])? {
                    Ok(id)
                } else {
                    self.resolve(&format!("refs/remotes/{}", t.value))
                }
            }
            "tag" => self.resolve(&format!(
                "refs/tags/{}",
                t.value.strip_prefix("refs/tags/").unwrap_or(&t.value)
            )),
            "sha" => {
                let candidates =
                    self.text(&["rev-parse", &format!("--disambiguate={}", t.value)])?;
                ensure!(
                    candidates.lines().count() <= 1,
                    "Неоднозначный префикс. Уточните OID\n{candidates}"
                );
                self.resolve(candidates.lines().next().context("Такого OID нет")?)
            }
            _ => self.resolve(&t.value),
        }
    }

    fn scope(
        &self,
        terms: &[Term],
        all: bool,
        trees: &[(std::path::PathBuf, String)],
    ) -> Result<Scope> {
        let local = terms.iter().any(Term::local);
        let mut s = Scope {
            history: !local,
            local: local || (all && terms.iter().all(|t| t.field.is_empty() || t.file())),
            ..Default::default()
        };
        if !s.history {
            return Ok(s);
        }
        let mut specified = false;
        let mut required_tips = vec![];
        for t in terms {
            match t.field.as_str() {
                "scope" => {
                    specified = true;
                    let what = t.value.as_str();
                    if matches!(what, "head" | "first-parent" | "all" | "everything")
                        && let Some(id) = self.head()?
                    {
                        s.roots.insert(id);
                    }
                    s.first_parent |= what == "first-parent";
                    if matches!(
                        what,
                        "all" | "everything" | "branches" | "tags" | "refs" | "remotes"
                    ) {
                        let kinds = match what {
                            "branches" => vec!["refs/heads"],
                            "remotes" => vec!["refs/remotes"],
                            "tags" => vec!["refs/tags"],
                            _ => vec!["refs/heads", "refs/tags", "refs/remotes"],
                        };
                        let mut args = vec![
                            "for-each-ref",
                            "--format=%(objectname) %(objecttype) %(*objectname) %(*objecttype)",
                        ];
                        args.extend(kinds);
                        for row in self.text(&args)?.lines() {
                            let parts = row.split_ascii_whitespace().collect::<Vec<_>>();
                            match parts.as_slice() {
                                [id, "commit"] | [_, "tag", id, "commit"] => {
                                    s.roots.insert(id.to_string());
                                }
                                _ => (),
                            }
                        }
                    }
                    if matches!(what, "worktrees" | "all" | "everything") {
                        for (_, id) in trees {
                            if !id.bytes().all(|b| b == b'0') {
                                s.roots.insert(id.clone());
                            }
                        }
                    }
                    if matches!(what, "stash" | "everything") {
                        for (idx, id) in self
                            .text(&["stash", "list", "--format=%H"])?
                            .lines()
                            .enumerate()
                        {
                            s.mark(id, &format!("stash@{{{idx}}}"));
                        }
                    }
                    if matches!(what, "reflog" | "everything") {
                        for row in self
                            .text(&["reflog", "show", "--all", "--format=%H %gD"])?
                            .lines()
                        {
                            if let Some((id, name)) = row.split_once(' ') {
                                s.mark(id, name);
                            }
                        }
                    }
                }
                "tag" | "rev" | "sha" | "branch" => {
                    let id = self.named_rev(t)?;
                    if t.negative {
                        if t.field == "branch" {
                            s.exclude.insert(id);
                        } else {
                            s.reject.insert(id);
                        }
                    } else {
                        if t.field == "branch" {
                            required_tips.push(id.clone());
                        } else {
                            ensure!(
                                s.exact.as_ref().is_none_or(|v| v == &id),
                                "Две разные точные ревизии в одном условии AND"
                            );
                            s.exact = Some(id.clone());
                        }
                        s.labels.entry(id).or_default().push(t.value.clone());
                    }
                }
                "range" => {
                    ensure!(
                        !t.negative,
                        "Для исключения используйте -branch или range:A..B"
                    );
                    let range = self.range(&t.value)?;
                    let (a, b) = range.split_once("..").unwrap();
                    required_tips.push(b.to_string());
                    s.exclude.insert(a.to_string());
                }
                _ => (),
            }
        }
        // AND across two branch constraints means the intersection of their
        // histories: the union of ancestors of all best common ancestors.
        for tip in required_tips {
            if !specified {
                s.roots.insert(tip);
                specified = true;
            } else {
                for id in std::mem::take(&mut s.roots) {
                    if let Some(bases) = self.optional(&["merge-base", "--all", &id, &tip])? {
                        s.roots.extend(bases.lines().map(String::from));
                    }
                }
            }
        }
        if let Some(id) = &s.exact {
            let mut allowed = !specified;
            for root in &s.roots {
                if self
                    .optional(&["merge-base", "--is-ancestor", id, root])?
                    .is_some()
                {
                    allowed = true;
                    break;
                }
            }
            s.roots.clear();
            if allowed {
                s.roots.insert(id.clone());
            }
        } else if !specified && let Some(head) = self.head()? {
            s.roots.insert(head);
        }
        for (path, id) in trees {
            s.labels
                .entry(id.clone())
                .or_default()
                .push(format!("wt {}", path.display()));
        }
        Ok(s)
    }

    fn tree_text(&self, id: &str, terms: &[&Term], summary: &mut Summary) -> Result<Matches> {
        let mut out = Matches::default();
        let data = self.bytes(&["ls-tree", "-rlz", id, "--"])?;
        let mut list = vec![];
        for item in data.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            self.check()?;
            let Ok(s) = std::str::from_utf8(item) else {
                summary.skipped += 1;
                continue;
            };
            let (meta, path) = s.split_once('\t').context("Неполный ls-tree")?;
            if !terms
                .iter()
                .filter(|t| matches!(t.field.as_str(), "path" | "literal"))
                .all(|t| t.passes(t.matches(path)))
            {
                continue;
            }
            let parts = meta.split_whitespace().collect::<Vec<_>>();
            let [_, "blob", blob, size] = parts.as_slice() else {
                continue;
            };
            let len = size.parse::<usize>()?;
            if len > 8 * 1024 * 1024 {
                summary.skipped += 1;
                continue;
            }
            list.push((path, *blob, len));
        }
        let text = terms
            .iter()
            .copied()
            .filter(|t| t.field == "text" || t.field.is_empty())
            .collect::<Vec<_>>();
        let mut start = 0;
        while start < list.len() {
            let mut nbytes = 0;
            let mut input = String::new();
            let mut end = start;
            while end < list.len() && end - start < 512 && nbytes < 8 * 1024 * 1024 {
                input.push_str(list[end].1);
                input.push('\n');
                nbytes += list[end].2;
                end += 1;
            }
            let bytes = self
                .run(&["cat-file", "--batch"], input.as_bytes(), &[])?
                .stdout;
            let mut rest = bytes.as_slice();
            for &(path, _, len) in &list[start..end] {
                self.check()?;
                let header = rest
                    .iter()
                    .position(|b| *b == b'\n')
                    .context("Пропущен объект снимка")?;
                let missing = rest[..header].ends_with(b" missing");
                rest = &rest[header + 1..];
                if missing {
                    summary.skipped += 1;
                    continue;
                }
                ensure!(
                    rest.len() > len && rest[len] == b'\n',
                    "Неполное содержимое объекта"
                );
                if let Some(hit) = text_match(&rest[..len], path, id, &text, summary) {
                    merge_matches(&mut out, hit);
                }
                rest = &rest[len + 1..];
            }
            start = end;
        }
        Ok(out)
    }

    fn local_search(&self, terms: &[Term], all: bool, summary: &mut Summary) -> Result<Vec<Entry>> {
        ensure!(
            terms
                .iter()
                .all(|t| t.field.is_empty() || t.file() || t.local()),
            "Слой worktree нельзя совмещать с полями коммита в одной группе AND"
        );
        let mut entries = vec![];
        let file_terms = terms
            .iter()
            .filter(|t| !t.local() && t.field != "text")
            .collect::<Vec<_>>();
        let text = terms
            .iter()
            .filter(|t| t.field == "text")
            .collect::<Vec<_>>();
        for layer in ["staged", "unstaged", "untracked"] {
            if !terms
                .iter()
                .filter(|t| t.field == "state")
                .all(|t| t.passes(t.value == layer))
            {
                continue;
            }
            self.check()?;
            let (before, after) = if layer == "staged" {
                ("HEAD", ":index")
            } else {
                (":index", ":disk")
            };
            let patches = all || terms.iter().any(Term::patch);
            let changes = if layer == "untracked" {
                let paths = self.bytes(&["ls-files", "--others", "--exclude-standard", "-z"])?;
                let mut changes = vec![];
                for path in paths.split(|b| *b == 0).filter(|v| !v.is_empty()) {
                    let Ok(path) = std::str::from_utf8(path) else {
                        summary.skipped += 1;
                        continue;
                    };
                    if path.ends_with('/') {
                        continue;
                    }
                    changes.push(Change {
                        old_path: path.to_owned(),
                        path: path.to_owned(),
                        status: "A".to_string(),
                        ..Default::default()
                    });
                }
                changes
            } else {
                self.local_changes(layer, patches)?
            };
            for mut f in changes {
                self.check()?;
                if !file_terms
                    .iter()
                    .filter(|t| matches!(t.field.as_str(), "path" | "literal" | "status"))
                    .all(|t| t.passes(f.path_matches(t)))
                {
                    continue;
                }
                if layer == "untracked" && patches {
                    let Ok(data) = self.content(&f.path, after) else {
                        summary.skipped += 1;
                        continue;
                    };
                    if super::files::metadata(&data).is_some() || data.len() > 8 * 1024 * 1024 {
                        summary.skipped += 1;
                        continue;
                    }
                    f.patch.push_str("@@ -0,0 +1 @@\n");
                    for line in String::from_utf8_lossy(&data).lines() {
                        f.patch.push('+');
                        f.patch.push_str(line);
                        f.patch.push('\n');
                    }
                }
                let Some(mut hit) = match_change(&f, &file_terms, before, after, all, summary)
                else {
                    continue;
                };
                if !text.is_empty() {
                    if f.status == "D" {
                        continue;
                    }
                    let data = self.content(&f.path, after)?;
                    let Some(extra) = text_match(&data, &f.path, after, &text, summary) else {
                        continue;
                    };
                    merge_matches(&mut hit, extra);
                }
                entries.push(Entry {
                    title: label(&format!("{layer} {} · {}", self.root.display(), f.path)),
                    detail: label(&hit.reasons.join(" · ")),
                    path: hit.path,
                    line: hit.line,
                    source: hit.source,
                    worktree: Some(self.root.to_path_buf()),
                    ..Default::default()
                });
            }
        }
        Ok(entries)
    }

    fn file_matches(
        &self,
        c: &Commit,
        scope: &Scope,
        query: &Query,
        terms: &[&Term],
        edges: Option<&Vec<Edge>>,
        summary: &mut Summary,
    ) -> Result<Option<Matches>> {
        let mut hits = Matches::default();
        let text = terms.iter().any(|t| t.field == "text");
        let snapshot = query.snapshots || scope.roots.contains(c.id);
        let patch = terms.iter().any(|t| t.patch() || t.field == "status");
        if text && !snapshot {
            return Ok(None);
        }
        // A purely negative file clause excludes the commit if any file
        // contains the forbidden term. Unavailable data cannot prove absence.
        let negative_only = terms.iter().all(|t| t.negative);
        let mut matched = negative_only && !text;
        if !text || patch {
            if c.boundary {
                summary.shallow = true;
                return Ok(None);
            }
            let tests = terms
                .iter()
                .copied()
                .filter(|t| t.field != "text")
                .collect::<Vec<_>>();
            for edge in edges.into_iter().flatten() {
                let parent = edge.parent.as_deref().unwrap_or("");
                for f in &edge.changes {
                    let Some(mut hit) = match_change(f, &tests, parent, c.id, query.all, summary)
                    else {
                        if negative_only {
                            return Ok(None);
                        }
                        continue;
                    };
                    if negative_only && !text {
                        continue;
                    }
                    if text {
                        if f.status == "D" {
                            continue;
                        }
                        let data = self.content(&f.path, c.id)?;
                        let text_terms = terms
                            .iter()
                            .copied()
                            .filter(|t| t.field == "text")
                            .collect::<Vec<_>>();
                        let Some(extra) = text_match(&data, &f.path, c.id, &text_terms, summary)
                        else {
                            continue;
                        };
                        merge_matches(&mut hit, extra);
                    }
                    matched = true;
                    merge_matches(&mut hits, hit);
                }
            }
        }
        if snapshot
            && !patch
            && (text || (query.all || query.snapshots) && terms.iter().any(|t| t.field.is_empty()))
        {
            let extra = self.tree_text(c.id, terms, summary)?;
            if extra.path.is_some() {
                matched = true;
                merge_matches(&mut hits, extra);
            }
        }
        Ok(matched.then_some(hits))
    }

    pub fn search(&self, input: &str, graph: bool, limit: usize) -> Result<Vec<Entry>> {
        self.search_scoped(input, graph, limit, None)
    }

    pub(super) fn search_scoped(
        &self,
        input: &str,
        graph: bool,
        limit: usize,
        range: Option<(&str, Option<&str>)>,
    ) -> Result<Vec<Entry>> {
        let query = parse(input)?;
        self.check()?;
        if limit == 0 {
            return Ok(vec![]);
        }
        let mut summary = Summary::default();
        let mut entries = Vec::<(i64, Entry)>::new();
        let mut known = HashMap::<String, usize>::new();
        let mut local_known = HashSet::new();
        let trees = self.worktrees()?;
        let boundaries = self.boundaries()?;
        let me = if query
            .clauses
            .iter()
            .flatten()
            .any(|t| t.field == "author" && t.value == "me")
        {
            Some(
                self.optional(&["config", "--get", "user.email"])?
                    .context("Для author:me задайте user.email")?,
            )
        } else {
            None
        };
        for terms in &query.clauses {
            let scope = if let Some((tip, exclude)) = range {
                Scope {
                    roots: BTreeSet::from([self.resolve(tip)?]),
                    exclude: exclude
                        .map(|oid| self.resolve(oid))
                        .transpose()?
                        .into_iter()
                        .collect(),
                    history: true,
                    ..Default::default()
                }
            } else {
                self.scope(terms, query.all, &trees)?
            };
            if scope.local {
                let all_trees = terms.iter().any(|t| t.field == "wt");
                let dirs = if all_trees {
                    trees
                        .iter()
                        .map(|(dir, _)| dir.as_path())
                        .collect::<Vec<_>>()
                } else {
                    vec![self.root]
                };
                let expected =
                    self.text(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
                for dir in dirs {
                    self.check()?;
                    if !terms.iter().filter(|t| t.field == "wt").all(|t| {
                        t.passes(
                            t.value == "*"
                                || t.matches(&dir.to_string_lossy())
                                || dir
                                    .file_name()
                                    .is_some_and(|s| t.matches(&s.to_string_lossy())),
                        )
                    }) {
                        continue;
                    }
                    let repo = Repo {
                        root: dir,
                        cancel: self.cancel,
                    };
                    if !dir.is_dir()
                        || repo
                            .text(&["rev-parse", "--path-format=absolute", "--git-common-dir"])
                            .ok()
                            .as_ref()
                            != Some(&expected)
                    {
                        summary.skipped += 1;
                        continue;
                    }
                    for entry in repo.local_search(terms, query.all, &mut summary)? {
                        if local_known.insert((
                            entry.title.clone(),
                            entry.path.clone(),
                            entry.worktree.clone(),
                        )) {
                            entries.push((i64::MAX, entry));
                        }
                    }
                }
            }
            if !scope.history {
                continue;
            }
            let plain = terms.iter().all(|t| t.field == "scope") && !query.oldest;
            let cap = if plain && limit != usize::MAX {
                Some(limit + 1)
            } else if scope.exact.is_some() && scope.roots.len() == 1 {
                Some(1)
            } else {
                None
            };
            let data = self.history_data(&scope.roots, &scope.exclude, scope.first_parent, cap)?;
            let commits = records(&data, &boundaries)?;
            let had_text = terms.iter().any(|t| t.field == "text");
            let need_patch = terms
                .iter()
                .any(|t| t.patch() || (t.field.is_empty() && query.all));
            let need_files = need_patch
                || terms.iter().any(|t| {
                    t.field == "status" || (!had_text && (t.file() || t.field.is_empty()))
                });
            let mut lanes = Lanes::default();
            let mut hidden = 0;
            for batch in commits.chunks(2048) {
                let edges = if need_files {
                    self.edges(batch, need_patch, false)?
                } else {
                    HashMap::new()
                };
                'commit: for c in batch {
                    self.check()?;
                    let mut prefix = if graph { lanes.next(c) } else { String::new() };
                    hidden += 1;
                    if c.boundary {
                        summary.shallow = true;
                    }
                    if scope.reject.contains(c.id)
                        || scope.exact.as_deref().is_some_and(|id| id != c.id)
                    {
                        continue;
                    }
                    let mut refs = c.refs.to_owned();
                    if let Some(labels) = scope.labels.get(c.id) {
                        for l in labels {
                            refs.push(' ');
                            refs.push_str(l);
                        }
                    }
                    let mut reasons = vec![];
                    let mut files = vec![];
                    for t in terms {
                        if t.file() {
                            files.push(t);
                            continue;
                        }
                        if matches!(
                            t.field.as_str(),
                            "scope" | "rev" | "sha" | "range" | "branch" | "tag"
                        ) {
                            continue;
                        }
                        let result = meta(c, t, me.as_deref(), &refs);
                        if t.field.is_empty() && result.is_none() {
                            files.push(t);
                            continue;
                        }
                        if !t.passes(result.is_some()) {
                            continue 'commit;
                        }
                        if let Some((field, text)) = result {
                            let line = text.lines().find(|line| t.matches(line)).unwrap_or(text);
                            reasons.push(format!(
                                "{field} {}",
                                line.chars().take(120).collect::<String>()
                            ));
                        }
                    }
                    let hit = if files.is_empty() {
                        Matches::default()
                    } else {
                        let Some(hit) = self.file_matches(
                            c,
                            &scope,
                            &query,
                            &files,
                            edges.get(c.id),
                            &mut summary,
                        )?
                        else {
                            continue;
                        };
                        hit
                    };
                    reasons.extend(hit.reasons);
                    if graph {
                        if hidden > 1 {
                            prefix = format!("⋮{} {prefix}", hidden - 1);
                        }
                        let parents = c
                            .parents
                            .iter()
                            .map(|id| short(id))
                            .collect::<Vec<_>>()
                            .join(", ");
                        if !parents.is_empty() {
                            reasons.push(format!("← {parents}"));
                        }
                    }
                    hidden = 0;
                    let detail = label(&format!(
                        "{} · {} {} {}",
                        c.author,
                        c.date,
                        refs,
                        reasons.join(" · ")
                    ));
                    if let Some(&idx) = known.get(c.id) {
                        let prev = &mut entries[idx].1;
                        if prev.detail != detail {
                            prev.detail.push_str(" · ");
                            prev.detail.push_str(&detail);
                        }
                    } else {
                        known.insert(c.id.to_owned(), entries.len());
                        entries.push((
                            c.time,
                            Entry {
                                oid: c.id.into(),
                                publication: None,
                                title: label(c.title),
                                detail,
                                graph: prefix,
                                path: hit.path,
                                line: hit.line,
                                source: hit.source,
                                worktree: None,
                            },
                        ));
                    }
                }
            }
        }
        self.check()?;
        if query.oldest || query.clauses.len() > 1 {
            entries.sort_by(|(a, x), (b, y)| {
                let order = if query.oldest { a.cmp(b) } else { b.cmp(a) };
                order.then_with(|| x.oid.cmp(&y.oid))
            });
            if graph {
                for (_, item) in &mut entries {
                    if !item.oid.is_empty() {
                        item.graph = "● ".to_string();
                    }
                }
            }
        }
        summary.truncated = entries.len() > limit;
        entries.truncate(limit);
        if summary.shallow || summary.skipped > 0 {
            let note = format!(
                "Неполная выдача · {}пропущено {} (бинарные, LFS, крупные или недоступные файлы и копии)",
                if summary.shallow { "shallow · " } else { "" },
                summary.skipped
            );
            if let Some((_, entry)) = entries.first_mut() {
                entry.detail = format!("{note} · {}", entry.detail);
            } else {
                bail!("{note}");
            }
        }
        if summary.truncated
            && let Some((_, entry)) = entries.last_mut()
        {
            entry.detail.push_str(" · ↓ следующая страница");
        }
        Ok(entries.into_iter().map(|(_, e)| e).collect())
    }
}
