use super::changes::{Edge, hunk};
use super::search::records;
use super::{Repo, check_path, label, short};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use tempfile::tempdir;

pub(super) fn metadata(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"version https://git-lfs.github.com/spec/v1") {
        Some("Git LFS pointer")
    } else if data.iter().take(8192).any(|&v| v == 0) {
        Some("Бинарный файл")
    } else {
        None
    }
}

fn span(start: usize, end: usize, patch: &str) -> Result<(usize, usize)> {
    let mut shift = 0isize;
    for ((a, m), (b, n)) in patch.lines().filter_map(hunk) {
        if n > 0 && start < b + n && end >= b {
            if m == 0 && start >= b && end < b + n {
                bail!("Новый текст. Предшественника нет (вставка после строки {a})");
            }
            bail!("Неоднозначное соответствие. Сравните блок -{a},{m} +{b},{n}");
        }
        if b + n <= start && (n > 0 || b < start) {
            shift += m as isize - n as isize;
        }
        if n == 0 && b >= start && b < end {
            bail!("Выделение пересекает удаление. Сравните блок -{a},{m} +{b},{n}");
        }
    }
    Ok((
        start
            .checked_add_signed(shift)
            .context("Неверное смещение")?,
        end.checked_add_signed(shift).context("Неверное смещение")?,
    ))
}

#[derive(Clone, Debug)]
struct Credit {
    oid: String,
    author: String,
    date: String,
    source: String,
    number: usize,
    uncertain: bool,
}

// Blame emits complete ranges in discovery order, not file order.
fn credits(raw: &str, n: usize) -> Result<Vec<Credit>> {
    let mut out = vec![None; n];
    let mut fields = raw.lines();
    let mut meta = HashMap::<&str, (&str, String)>::new();
    while let Some(header) = fields.next() {
        let header = header.split_ascii_whitespace().collect::<Vec<_>>();
        let [oid, src, dst, count] = header.as_slice() else {
            bail!("Неизвестный формат диапазона blame")
        };
        let src = src.parse::<usize>()?;
        let dst = dst
            .parse::<usize>()?
            .checked_sub(1)
            .context("Нулевая строка blame")?;
        let count = count.parse::<usize>()?;
        let mut uncertain = false;
        let info = meta.entry(oid).or_default();
        let source = loop {
            let item = fields.next().context("Оборванный диапазон blame")?;
            if let Some(name) = item.strip_prefix("filename ") {
                break name;
            }
            if let Some(name) = item.strip_prefix("author ") {
                info.0 = name;
            }
            if let Some(time) = item.strip_prefix("author-time ") {
                info.1 = chrono::DateTime::from_timestamp(time.parse()?, 0)
                    .map(|d| d.date_naive().to_string())
                    .unwrap_or_default();
            }
            if item == "ignored" || item == "unblamable" {
                uncertain = true;
            }
        };
        ensure!(
            count > 0 && dst < n && count <= n - dst,
            "Диапазон blame не относится к открытому снимку"
        );
        for (i, s) in out[dst..dst + count].iter_mut().enumerate() {
            ensure!(s.is_none(), "Перекрывающиеся диапазоны blame");
            *s = Some(Credit {
                oid: oid.to_string(),
                author: info.0.to_owned(),
                date: info.1.clone(),
                source: source.into(),
                number: src + i,
                uncertain,
            });
        }
    }
    out.into_iter()
        .map(|x| x.context("Остались строки без аннотаций"))
        .collect()
}

fn is_local(rev: &str) -> bool {
    matches!(rev, ":index" | ":disk")
}

impl Repo<'_> {
    fn source(&self, rev: &str) -> Result<String> {
        if is_local(rev) {
            Ok(rev.into())
        } else {
            self.resolve(rev)
        }
    }

    pub fn content(&self, path: &str, rev: &str) -> Result<Vec<u8>> {
        check_path(path)?;
        if rev == ":disk" {
            let mut item = self.root.to_path_buf();
            for component in path.split('/') {
                item.push(component);
                ensure!(
                    !item.is_symlink(),
                    "Ссылка на диске. Откройте индекс или объект Git, переход по ссылке отключён"
                );
            }
            ensure!(
                item.is_file() && item.canonicalize()?.starts_with(self.root.canonicalize()?),
                "Обычный файл не найден внутри worktree"
            );
            let mut buf = vec![];
            fs::File::open(item)?
                .take(192 * 1024 * 1024 + 1)
                .read_to_end(&mut buf)?;
            ensure!(
                buf.len() <= 192 * 1024 * 1024,
                "Файл больше 192 МиБ, откройте его во внешнем просмотрщике"
            );
            Ok(buf)
        } else {
            let spec = if rev == ":index" {
                format!(":{path}")
            } else {
                format!("{rev}:{path}")
            };
            self.bytes(&["cat-file", "blob", &spec]).with_context(|| {
                format!(
                    "Файл {} не найден в {rev}. Проверьте путь у родителя и доступность объекта",
                    label(path)
                )
            })
        }
    }

    fn local_patch(&self, left: &[u8], right: &[u8]) -> Result<String> {
        let temp = tempdir()?;
        let a = temp.path().join("A");
        let b = temp.path().join("B");
        fs::write(&a, left)?;
        fs::write(&b, right)?;
        let repo = Repo {
            root: temp.path(),
            cancel: self.cancel,
        };
        let out = repo.run(
            &[
                "diff",
                "--no-index",
                "--no-ext-diff",
                "--no-textconv",
                "-U0",
                "--",
                "A",
                "B",
            ],
            &[],
            &[1],
        )?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    pub fn compare_files(&self, a: &str, b: &str, left: &str, right: &str) -> Result<String> {
        let a = self.source(a)?;
        let b = self.source(b)?;
        let delta = if is_local(&a) || is_local(&b) {
            self.local_patch(&self.content(left, &a)?, &self.content(right, &b)?)?
        } else {
            check_path(left)?;
            check_path(right)?;
            self.text(&[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                &format!("{a}:{left}"),
                &format!("{b}:{right}"),
                "--",
            ])?
        };
        Ok(format!("{a}:{left} → {b}:{right}\n{delta}"))
    }

    pub fn file_command(&self, cmd: &str, args: &[String]) -> Result<String> {
        let (path, args) = args.split_first().context("Укажите файл")?;
        check_path(path)?;
        let default = if cmd == "versions" { "HEAD" } else { ":disk" };
        let (range, args) = if cmd == "lines" {
            let [a, b, rest @ ..] = args else {
                bail!("lines PATH START END [REV]")
            };
            (Some((a.parse::<usize>()?, b.parse::<usize>()?)), rest)
        } else {
            (None, args)
        };
        let (rev, flags) = match args.split_first() {
            Some((v, rest)) if !v.starts_with('-') => (v.as_str(), rest),
            _ => (default, args),
        };
        let rev = self.source(rev)?;
        if cmd == "versions" {
            ensure!(!is_local(&rev), "Для ленты версий выберите коммит");
            return self.versions(path, &rev, flags);
        }
        let base = if is_local(&rev) {
            self.head()?
        } else {
            Some(rev.clone())
        };
        let bytes = self.content(path, &rev)?;
        if let Some(kind) = metadata(&bytes) {
            return Ok(format!(
                "{kind} · {path} · {rev} · {} байт. История доступна через versions.",
                bytes.len()
            ));
        }
        let data = String::from_utf8(bytes)
            .context("Текст не в UTF-8. История доступна через versions")?;
        let full = flags.iter().any(|v| v == "--full");
        if data.len() > 8 * 1024 * 1024 && !full {
            let preview = data.chars().take(65536).collect::<String>();
            return Ok(format!(
                "{preview}\n… файл {} байт. Для полного просмотра укажите --full",
                data.len()
            ));
        }
        if cmd == "file" {
            return Ok(data);
        }
        let Some(base) = base else {
            return Ok(format!("Первый коммит ещё не создан\n{data}"));
        };
        if is_local(&rev) && self.text(&["ls-tree", "-z", &base, "--", path])?.is_empty() {
            return Ok(format!("Локальный файл без истории по этому пути\n{data}"));
        }
        let result = if let Some((mut start, mut end)) = range {
            ensure!(
                start > 0 && start <= end && end <= data.lines().count(),
                "Строки должны быть в пределах файла"
            );
            if is_local(&rev) {
                let prior = self.content(path, &base)?;
                let patch = self.local_patch(&prior, data.as_bytes())?;
                (start, end) = span(start, end, &patch)?;
            }
            self.text(&[
                "log",
                "--no-ext-diff",
                "--no-textconv",
                "--format=%H %s",
                &format!("-L{start},{end}:{path}"),
                &base,
                "--",
            ])?
        } else {
            let mut blame = vec!["blame", "--incremental", "--no-textconv"];
            let mut highlight = None;
            for flag in flags {
                match flag.as_str() {
                    "--first-parent" | "-w" | "-M" | "-C" => blame.push(flag),
                    "--full" => (),
                    _ if flag.starts_with("--highlight=") => {
                        highlight = flag.strip_prefix("--highlight=")
                    }
                    _ if flag.starts_with("--ignore-revs-file=") => {
                        let filename = flag.trim_start_matches("--ignore-revs-file=");
                        check_path(filename)?;
                        let p = self.root.join(filename);
                        ensure!(
                            p.is_file() && p.canonicalize()?.starts_with(self.root.canonicalize()?),
                            "Нужен файл игнорируемых ревизий в репозитории"
                        );
                        blame.push(flag);
                    }
                    _ => bail!("Неизвестный параметр blame {}", label(flag)),
                }
            }
            let input = if is_local(&rev) {
                blame.extend(["--contents", "-"]);
                data.as_bytes()
            } else {
                blame.push(&base);
                &[][..]
            };
            blame.extend(["--", path]);
            let raw = self.run(&blame, input, &[])?.stdout;
            let info = credits(&String::from_utf8_lossy(&raw), data.lines().count())?;
            let active = flags
                .iter()
                .filter(|s| s.as_str() != "--full")
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            let mut printed = String::new();
            for (i, (line, item)) in data.lines().zip(info).enumerate() {
                self.check()?;
                let local = item.oid.bytes().all(|v| v == b'0');
                let marker = if highlight.is_some_and(|s| {
                    item.oid.starts_with(s)
                        || item.author.to_lowercase().contains(&s.to_lowercase())
                }) {
                    "★"
                } else if item.uncertain {
                    "?"
                } else {
                    ""
                };
                let id = if local {
                    if rev == ":index" {
                        "Индекс"
                    } else {
                        "Диск"
                    }
                } else {
                    short(&item.oid)
                };
                let name = if local {
                    String::new()
                } else {
                    format!("{} {}", item.author, item.date)
                };
                write!(
                    printed,
                    "{id} {marker}{name} {}:{} │ {line}",
                    item.source, item.number
                )?;
                if i == 0 && !active.is_empty() {
                    write!(printed, "    [{active}]")?;
                }
                printed.push('\n');
            }
            printed
        };
        if is_local(&rev) {
            ensure!(
                self.head()?.as_deref() == Some(&base)
                    && self.content(path, &rev)? == data.as_bytes(),
                "Снимок устарел. Откройте файл заново"
            );
        }
        Ok(result)
    }

    fn versions(&self, path: &str, rev: &str, flags: &[String]) -> Result<String> {
        let flag = |name: &str| flags.iter().any(|f| f == name);
        for f in flags {
            ensure!(
                matches!(
                    f.as_str(),
                    "--exact"
                        | "--copies"
                        | "--oldest"
                        | "--patch"
                        | "--all"
                        | "--reflog"
                        | "--first-parent"
                ),
                "Неизвестный параметр versions {}",
                label(f)
            );
        }
        let mut roots = BTreeSet::from([rev.to_owned()]);
        if flag("--all") {
            roots.extend(
                self.text(&["rev-list", "--no-walk", "--branches", "--tags", "--remotes"])?
                    .lines()
                    .map(String::from),
            );
            roots.extend(
                self.worktrees()?
                    .into_iter()
                    .map(|(_, id)| id)
                    .filter(|id| !id.bytes().all(|b| b == b'0')),
            );
        }
        if flag("--reflog") {
            roots.extend(
                self.text(&["reflog", "show", "--all", "--format=%H"])?
                    .lines()
                    .map(String::from),
            );
        }
        let history = self.history_data(&roots, &BTreeSet::new(), flag("--first-parent"), None)?;
        let commits = records(&history, &self.boundaries()?)?;
        let mut paths: HashMap<String, BTreeSet<String>> = roots
            .into_iter()
            .map(|root| (root, BTreeSet::from([path.to_string()])))
            .collect();
        let mut rows = vec![];
        let is_dir = self
            .text(&["ls-tree", "-z", rev, "--", path])?
            .starts_with("040000 ");
        let subtree = format!("{path}/");
        for batch in commits.chunks(256) {
            let edges = self.edges(batch, true, flag("--copies"))?;
            for c in batch {
                self.check()?;
                let Some(names) = paths.remove(c.id) else {
                    continue;
                };
                if c.boundary {
                    rows.push(format!("{} Самая ранняя доступная версия · shallow", c.id));
                    continue;
                }
                let fallback = [Edge {
                    parent: c.parents.first().map(|p| p.to_string()),
                    changes: vec![],
                }];
                for edge in edges.get(c.id).map(Vec::as_slice).unwrap_or(&fallback) {
                    let mut block = String::new();
                    for name in &names {
                        let mut prior = name;
                        for f in &edge.changes {
                            if f.path != *name
                                && f.old_path != *name
                                && !(is_dir
                                    && (f.path.starts_with(&subtree)
                                        || f.old_path.starts_with(&subtree)))
                            {
                                continue;
                            }
                            if !flag("--exact")
                                && !is_dir
                                && f.path == *name
                                && f.status.starts_with(['R', 'C'])
                            {
                                prior = &f.old_path;
                            }
                            let change = if f.old_path == f.path {
                                label(&f.path)
                            } else {
                                format!("{} → {} (эвристика)", label(&f.old_path), label(&f.path))
                            };
                            let note = match f.status.as_str() {
                                "A" => " · начало эпизода",
                                "D" => " · конец эпизода",
                                _ => "",
                            };
                            write!(
                                block,
                                "\n  {} {} {} · {} {} → {} {}{note}",
                                f.status,
                                change,
                                f.stats(),
                                f.old_mode,
                                f.before,
                                f.mode,
                                f.after
                            )?;
                            if flag("--patch") {
                                write!(block, "\n{}", f.patch)?;
                            }
                        }
                        if let Some(p) = &edge.parent {
                            paths
                                .entry(p.clone())
                                .or_default()
                                .insert(prior.to_string());
                        }
                    }
                    if !block.is_empty() {
                        rows.push(format!(
                            "{} {} {} · {} · ← {}{}",
                            c.id,
                            c.date,
                            c.author,
                            c.title,
                            edge.parent.as_deref().unwrap_or("∅"),
                            block
                        ));
                    }
                }
            }
        }
        if flag("--oldest") {
            rows.reverse();
        }
        let mut local = String::new();
        if self.head()?.as_deref() == Some(rev)
            && self.text(&["rev-parse", "--is-bare-repository"])?.trim() == "false"
        {
            for layer in ["unstaged", "staged"] {
                for f in self.local_changes(layer, false)? {
                    if f.path == path || f.old_path == path {
                        writeln!(local, "{layer} {} {}", f.status, label(&f.path))?;
                    }
                }
            }
        }
        if rows.is_empty() {
            rows.push("В доступной истории изменений пути нет".into());
        }
        Ok(local + &rows.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reorders_ranges_and_rejects_mixed_blame() {
        let input =
            "aaa 2 3 1\nauthor Sam\nfilename old.txt\nbbb 1 1 2\nauthor Joe\nfilename new.txt\n";
        let result = credits(input, 3).unwrap();
        assert_eq!(result[0].author, "Joe");
        assert_eq!(result[1].number, 2);
        assert_eq!(result[2].source, "old.txt");
        assert!(credits(input, 2).is_err());
    }

    #[test]
    fn insertion_and_replacement_are_not_exact_matches() {
        assert_eq!(span(4, 4, "@@ -1,0 +2,2 @@").unwrap(), (2, 2));
        assert!(span(2, 2, "@@ -1,0 +2,2 @@").is_err());
        assert!(span(2, 2, "@@ -2 +2 @@").is_err());
    }
}
