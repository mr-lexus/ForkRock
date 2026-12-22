use super::{Repo, query::Term, search::Commit};
use anyhow::{Context, Result, bail, ensure};
use std::collections::HashMap;

#[derive(Debug, Default)]
pub(super) struct Change {
    pub old_path: String,
    pub path: String,
    pub before: String,
    pub after: String,
    pub old_mode: String,
    pub mode: String,
    pub status: String,
    pub patch: String,
}

#[derive(Debug)]
pub(super) struct Edge {
    pub parent: Option<String>,
    pub changes: Vec<Change>,
}

#[derive(Default)]
pub(super) struct Matches {
    pub reasons: Vec<String>,
    pub path: Option<String>,
    pub line: Option<usize>,
    pub source: Option<String>,
}

impl Matches {
    pub fn hit(&mut self, field: &str, text: &str, source: &str, path: &str, line: Option<usize>) {
        if self.line.is_none() {
            self.path = Some(path.to_owned());
            self.line = line;
            self.source = Some(source.to_owned());
        }
        let number = line.map_or(String::new(), |n| format!(":{n}"));
        let snippet = text.chars().take(100).collect::<String>();
        self.reasons.push(format!(
            "{field} {path}{number} ({}) {snippet}",
            super::short(source)
        ));
    }
}

fn raw_change<'a>(header: &str, fields: &mut impl Iterator<Item = &'a str>) -> Result<Change> {
    let parts = header
        .trim_start_matches(':')
        .split_ascii_whitespace()
        .collect::<Vec<_>>();
    let [old_mode, mode, before, after, status] = parts.as_slice() else {
        bail!("Повреждён заголовок Git diff")
    };
    let old = fields.next().context("Нет пути Git diff")?;
    let new = if status.starts_with(['R', 'C']) {
        fields.next().context("Нет нового пути")?
    } else {
        old
    };
    Ok(Change {
        old_path: old.into(),
        path: new.into(),
        before: (*before).into(),
        after: (*after).into(),
        old_mode: (*old_mode).into(),
        mode: (*mode).into(),
        status: (*status).into(),
        ..Default::default()
    })
}

fn raw_list(raw: &str) -> Result<Vec<Change>> {
    let mut fields = raw.split_terminator('\0');
    let mut list = vec![];
    while let Some(header) = fields.next() {
        list.push(raw_change(header, &mut fields)?);
    }
    Ok(list)
}

fn set_patches(changes: &mut [Change], patches: &str) -> Result<()> {
    let mut current = 0;
    for line in patches.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            current += 1;
        }
        if current == 0 {
            continue;
        }
        changes
            .get_mut(current - 1)
            .context("Состав diff изменился, обновите данные")?
            .patch
            .push_str(line);
    }
    ensure!(
        current == changes.len(),
        "Неполная выдача. Состав diff изменился или Git пропустил файлы"
    );
    Ok(())
}

pub(super) fn hunk(header: &str) -> Option<((usize, usize), (usize, usize))> {
    fn span(s: &str) -> Option<(usize, usize)> {
        let (start, n) = s[1..].split_once(',').unwrap_or((&s[1..], "1"));
        Some((start.parse().ok()?, n.parse().ok()?))
    }
    let mut parts = header.strip_prefix("@@ -")?.split_whitespace();
    let from = format!("-{}", parts.next()?);
    let to = parts.next()?;
    Some((span(&from)?, span(to)?))
}

impl Change {
    pub fn path_matches(&self, t: &Term) -> bool {
        match t.field.as_str() {
            "status" => {
                self.status.starts_with(&t.value)
                    || (t.value == "Mode"
                        && self.mode != self.old_mode
                        && self.before == self.after)
            }
            _ => t.matches(&self.old_path) || t.matches(&self.path),
        }
    }

    pub fn stats(&self) -> String {
        if self.patch.contains("\nBinary files ") {
            return "binary".to_owned();
        }
        let mut add = 0;
        let mut del = 0;
        for ((_, old), (_, new)) in self.patch.lines().filter_map(hunk) {
            add += new;
            del += old;
        }
        format!("+{add} -{del}")
    }

    // Only changed lines in hunk bodies are eligible. For count the unchanged
    // lines on both sides cancel, including repeated occurrences on one line.
    pub fn patch_match(
        &self,
        t: &Term,
        before: &str,
        after: &str,
        out: &mut Matches,
    ) -> Option<bool> {
        if self.patch.contains("\nBinary files ")
            || self
                .patch
                .contains("version https://git-lfs.github.com/spec/v1")
            || self.old_mode == "160000"
            || self.mode == "160000"
        {
            return None;
        }
        let mut cursor = None;
        let mut count = 0isize;
        let mut found = false;
        for line in self.patch.lines() {
            if let Some(((a, _), (b, _))) = hunk(line) {
                cursor = Some((a, b));
                continue;
            }
            let Some((old, new)) = cursor.as_mut() else {
                continue;
            };
            let (field, source, path, n) = match line.as_bytes().first() {
                Some(b'+') => {
                    *new += 1;
                    ("added", after, &self.path, *new - 1)
                }
                Some(b'-') => {
                    *old += 1;
                    ("removed", before, &self.old_path, *old - 1)
                }
                Some(b' ') => {
                    *new += 1;
                    *old += 1;
                    continue;
                }
                _ => continue,
            };
            let text = &line[1..];
            if t.field == "count" {
                count += t.count(text) as isize * if field == "added" { 1 } else { -1 };
            } else if (t.field == field || t.field == "diff" || t.field.is_empty())
                && t.matches(text)
            {
                if !t.negative {
                    out.hit(field, text, source, path, Some(n));
                }
                found = true;
            }
        }
        if count != 0 && !t.negative {
            let (source, path) = if count < 0 {
                (before, &self.old_path)
            } else {
                (after, &self.path)
            };
            out.hit("count", &format!("{count:+}"), source, path, None);
        }
        Some(found || count != 0)
    }
}

const PATCH: &[&str] = &[
    "--patch",
    "--unified=0",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--no-relative",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];
const RAW: &[&str] = &[
    "--raw",
    "--no-abbrev",
    "-z",
    "--no-ext-diff",
    "--no-textconv",
    "--no-relative",
];

impl Repo<'_> {
    pub fn local_changes(&self, layer: &str, patches: bool) -> Result<Vec<Change>> {
        let mut args = vec!["diff", "-M"];
        if layer == "staged" {
            args.push("--cached");
        }
        let mut raw_args = args.clone();
        raw_args.extend(RAW);
        raw_args.push("--");
        let raw = self.bytes(&raw_args)?;
        let mut changes =
            raw_list(std::str::from_utf8(&raw).context("Путь Git не в UTF-8. Неполная выдача")?)?;
        ensure!(
            !changes.iter().any(|c| c.status == "U"),
            "Неполная выдача. Сначала разрешите конфликты индекса"
        );
        if patches && !changes.is_empty() {
            args.extend(PATCH);
            args.push("--");
            set_patches(&mut changes, &self.text(&args)?)?;
            ensure!(
                self.bytes(&raw_args)? == raw,
                "Состав изменений устарел. Повторите поиск"
            );
        }
        Ok(changes)
    }

    pub fn edges(
        &self,
        commits: &[Commit],
        patches: bool,
        copies: bool,
    ) -> Result<HashMap<String, Vec<Edge>>> {
        let mut result = HashMap::new();
        // One batch for ordinary commits. Ask for explicit parent pairs for merges:
        // git log -m can omit a parent whose tree did not change.
        for batch in commits.chunks(512) {
            let mut input = String::new();
            for c in batch {
                self.check()?;
                if c.boundary {
                    continue;
                }
                if c.parents.len() < 2 {
                    input.push_str(c.id);
                    input.push('\n');
                } else {
                    let mut edges = vec![];
                    for p in &c.parents {
                        let mut raw = vec![
                            "diff-tree",
                            "-r",
                            "--no-commit-id",
                            if copies { "-C" } else { "-M" },
                        ];
                        let mut patch = raw.clone();
                        raw.extend(RAW);
                        raw.extend([*p, c.id, "--"]);
                        let mut changes = raw_list(
                            &String::from_utf8(self.bytes(&raw)?)
                                .context("Путь Git не в UTF-8. Неполная выдача")?,
                        )?;
                        if patches && !changes.is_empty() {
                            patch.extend(PATCH);
                            patch.extend([*p, c.id, "--"]);
                            set_patches(&mut changes, &self.text(&patch)?)?;
                        }
                        edges.push(Edge {
                            parent: Some(p.to_string()),
                            changes,
                        });
                    }
                    result.insert(c.id.to_owned(), edges);
                }
            }
            if input.is_empty() {
                continue;
            }
            let mut args = vec![
                "diff-tree",
                "-r",
                "--root",
                "--stdin",
                if copies { "-C" } else { "-M" },
            ];
            let mut patch = args.clone();
            args.extend(RAW);
            let bytes = self.run(&args, input.as_bytes(), &[])?.stdout;
            let raw =
                std::str::from_utf8(&bytes).context("Путь Git не в UTF-8. Неполная выдача")?;
            let mut rows = raw.split_terminator('\0');
            let mut files = HashMap::<&str, Vec<Change>>::new();
            let mut active = "";
            while let Some(item) = rows.next() {
                if item.starts_with(':') {
                    ensure!(!active.is_empty(), "Отсутствует OID пары diff-tree");
                    files
                        .entry(active)
                        .or_default()
                        .push(raw_change(item, &mut rows)?);
                } else {
                    active = item.trim();
                    ensure!(
                        active.len() >= 40 && active.bytes().all(|v| v.is_ascii_hexdigit()),
                        "Неверный OID diff-tree"
                    );
                }
            }
            if patches && !files.is_empty() {
                patch.extend(PATCH);
                patch.push("--format=%x00%H%x00");
                let bytes = self.run(&patch, input.as_bytes(), &[])?.stdout;
                let data = String::from_utf8_lossy(&bytes);
                let mut blocks = data.split('\0').skip(1);
                while let Some(id) = blocks.next() {
                    let body = blocks.next().context("Неполный блок diff-tree")?;
                    if let Some(changes) = files.get_mut(id) {
                        set_patches(changes, body)?;
                    }
                }
            }
            for c in batch {
                if let Some(changes) = files.remove(c.id) {
                    ensure!(
                        !patches || changes.iter().all(|f| !f.patch.is_empty()),
                        "Неполная выдача патчей Git"
                    );
                    result.insert(
                        c.id.to_owned(),
                        vec![Edge {
                            parent: c.parents.first().map(|s| s.to_string()),
                            changes,
                        }],
                    );
                }
            }
        }
        Ok(result)
    }
}
