//! Read-only investigation. Revisions are resolved once, and paths are literal.
mod changes;
mod comparison;
pub use comparison::{Comparison, compare_branches};
mod commit;
mod files;
pub mod graph;
mod pick;
pub use pick::{PickPreview, preview_pick};
mod query;
mod search;

use crate::{git::git, repository::clean};
use anyhow::{Context, Result, bail, ensure};
use command_group::CommandGroup;
pub use commit::{
    CommitFile, CommitView, Publication, browse_commits, commit_files, mark_publication,
    range_files, stash_list, stash_view,
};
pub use query::{Query, parse};
use std::{
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    process::{Output, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub oid: String,
    pub publication: Option<Publication>,
    pub title: String,
    pub detail: String,
    pub graph: String,
    pub node: Option<Box<graph::GraphNode>>,
    pub path: Option<String>,
    pub line: Option<usize>,
    /// Historical blob revision, :disk or :index. Deletions point at the old side.
    pub source: Option<String>,
    pub worktree: Option<PathBuf>,
}

struct Repo<'a> {
    root: &'a Path,
    cancel: &'a AtomicBool,
}

fn label(s: &str) -> String {
    clean(s).replace('\n', "\\n").replace('\t', "\\t")
}

fn short(oid: &str) -> &str {
    oid.get(..10).unwrap_or(oid)
}

fn check_path(path: &str) -> Result<()> {
    ensure!(
        !path.is_empty()
            && path
                .split('/')
                .all(|c| !matches!(c, "" | "." | "..") && !c.eq_ignore_ascii_case(".git"))
            && Path::new(path)
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
        "Нужен путь от корня репозитория без .."
    );
    #[cfg(windows)]
    ensure!(
        !path.contains(['\\', ':']),
        "Используйте / между компонентами пути"
    );
    Ok(())
}

fn read_output(stream: impl Read, max: usize) -> std::io::Result<Vec<u8>> {
    let mut buf = vec![];
    stream.take(max as u64 + 1).read_to_end(&mut buf)?;
    Ok(buf)
}

impl Repo<'_> {
    fn check(&self) -> Result<()> {
        ensure!(
            !self.cancel.load(Ordering::Relaxed),
            "Отменено. Результаты неполные"
        );
        Ok(())
    }

    fn run(&self, args: &[&str], input: &[u8], allowed: &[i32]) -> Result<Output> {
        self.check()?;
        // Drain both pipes while writing batch input. A synchronous wait_with_output
        // would not let a superseding search cancel a slow history walk.
        const CAP: usize = 192 * 1024 * 1024;
        let mut child = git(self.root)
            .args([
                "--literal-pathspecs",
                "--no-replace-objects",
                "-c",
                "color.ui=false",
                "-c",
                "log.showSignature=false",
                "-c",
                "core.quotePath=false",
                "-c",
                "diff.suppressBlankEmpty=false",
                "-c",
                "diff.mnemonicPrefix=false",
            ])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .group_spawn()
            .context("Не удалось запустить Git")?;
        let mut stdin = child.inner().stdin.take().unwrap();
        let stdout = child.inner().stdout.take().unwrap();
        let stderr = child.inner().stderr.take().unwrap();
        let result = thread::scope(|s| -> Result<Output> {
            let writer = s.spawn(move || stdin.write_all(input));
            let out = s.spawn(move || read_output(stdout, CAP));
            let err = s.spawn(move || read_output(stderr, 1024 * 1024));
            let status = loop {
                if let Some(status) = child.try_wait()? {
                    break status;
                }
                if self.cancel.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    child.wait()?;
                    bail!("Отменено. Результаты неполные");
                }
                thread::sleep(Duration::from_millis(4));
            };
            let stdout = out.join().unwrap()?;
            let stderr = err.join().unwrap()?;
            ensure!(
                stdout.len() <= CAP,
                "Неполная выдача. Данные Git превышают 192 МиБ, сузьте область"
            );
            ensure!(
                status.success() || allowed.contains(&status.code().unwrap_or(-1)),
                "git {}: {}",
                args[0],
                clean(String::from_utf8_lossy(&stderr).trim())
            );
            writer.join().unwrap()?;
            Ok(Output {
                status,
                stdout,
                stderr,
            })
        })?;
        self.check()?;
        Ok(result)
    }

    fn bytes(&self, args: &[&str]) -> Result<Vec<u8>> {
        Ok(self.run(args, &[], &[])?.stdout)
    }

    fn text(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.bytes(args)?).into_owned())
    }

    fn optional(&self, args: &[&str]) -> Result<Option<String>> {
        let out = self.run(args, &[], &[1])?;
        Ok(out
            .status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_owned()))
    }

    fn resolve(&self, rev: &str) -> Result<String> {
        ensure!(
            !rev.is_empty() && !rev.starts_with('-') && !rev.contains([':', '\n', '\r', '\0']),
            "Недопустимая ревизия {}",
            label(rev)
        );
        let out = self.run(
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{rev}^{{commit}}"),
            ],
            &[],
            &[],
        )?;
        ensure!(
            !String::from_utf8_lossy(&out.stderr).contains("ambiguous"),
            "Неоднозначная ревизия. Укажите полный ref или OID"
        );
        Ok(String::from_utf8(out.stdout)?.trim().to_owned())
    }

    fn head(&self) -> Result<Option<String>> {
        self.optional(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
    }

    fn worktrees(&self) -> Result<Vec<(PathBuf, String)>> {
        let bytes = self.bytes(&["worktree", "list", "--porcelain", "-z"])?;
        let mut dir = None;
        let mut trees = vec![];
        for item in bytes.split(|&v| v == 0) {
            if let Some(path) = item.strip_prefix(b"worktree ") {
                dir = Some(PathBuf::from(
                    std::str::from_utf8(path)
                        .context("Неполная выдача. Путь worktree не в UTF-8")?,
                ));
            } else if let Some(id) = item.strip_prefix(b"HEAD ")
                && let Some(path) = dir.take()
            {
                trees.push((path, std::str::from_utf8(id)?.to_string()));
            }
        }
        Ok(trees)
    }

    fn range(&self, arg: &str) -> Result<String> {
        let (a, b) = arg.split_once("..").context("Ожидается A..B")?;
        ensure!(!b.contains("..") && !b.starts_with('.'), "Ожидается A..B");
        Ok(format!("{}..{}", self.resolve(a)?, self.resolve(b)?))
    }

    fn contains(&self, rev: &str) -> Result<String> {
        let id = self.resolve(rev)?;
        let refs = self.text(&[
            "for-each-ref",
            "--sort=version:refname",
            "--format=%(refname)",
            "--contains",
            &id,
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ])?;
        let first = refs
            .lines()
            .find_map(|r| r.strip_prefix("refs/tags/"))
            .unwrap_or("—");
        let mut result = format!(
            "Достижимость {id} · не исключает revert\nПервый тег (version:refname) {first}\n{refs}"
        );
        for (root, head) in self.worktrees()? {
            if !head.bytes().all(|v| v == b'0')
                && self
                    .optional(&["merge-base", "--is-ancestor", &id, &head])?
                    .is_some()
            {
                result.push_str(&format!("worktree {} · {head}\n", root.display()));
            }
        }
        Ok(result)
    }

    fn compare(&self, args: &[String], from_base: bool) -> Result<String> {
        let [a, b, paths @ ..] = args else {
            bail!("compare A B [PATH_A PATH_B]")
        };
        if let [left, right] = paths {
            ensure!(!from_base, "compare-base A B");
            return self.compare_files(a, b, left, right);
        }
        ensure!(paths.is_empty(), "Укажите оба пути для сравнения");
        let a = self.resolve(a)?;
        let b = self.resolve(b)?;
        let bases = self
            .optional(&["merge-base", "--all", &a, &b])?
            .unwrap_or_default();
        let start = if from_base {
            bases.lines().next().context("Нет общей базы")?
        } else {
            &a
        };
        let sides = self.text(&["rev-list", "--left-right", "--count", &format!("{a}...{b}")])?;
        let delta = self.text(&[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--stat",
            "--patch",
            start,
            &b,
            "--",
        ])?;
        Ok(format!(
            "Общие базы\n{bases}\nУникальные коммиты A / B · {sides}Деревья {start} → {b}\n{delta}"
        ))
    }
}

/// A bounded walk of a branch tip or an exact two-dot range, without query parsing of ref names.
pub fn tip_log(
    root: &Path,
    tip: &str,
    exclude: Option<&str>,
    limit: usize,
    graph: bool,
    cancel: &AtomicBool,
) -> Result<Vec<Entry>> {
    Repo { root, cancel }.search_scoped("", graph, limit, Some((tip, exclude)))
}

pub fn log(
    root: &Path,
    query: &str,
    graph: bool,
    limit: usize,
    cancel: &AtomicBool,
) -> Result<Vec<Entry>> {
    Repo { root, cancel }.search(query, graph, limit)
}

pub fn execute(root: &Path, args: &[String], cancel: &AtomicBool) -> Result<String> {
    let repo = Repo { root, cancel };
    repo.check()?;
    let (cmd, tail) = args.split_first().context("Укажите команду истории")?;
    let arg = |i: usize| {
        tail.get(i)
            .map(String::as_str)
            .with_context(|| format!("{}: пропущен аргумент {}", cmd, i + 1))
    };
    let out = match cmd.as_str() {
        "show" => {
            let id = repo.resolve(arg(0)?)?;
            repo.text(&[
                "show",
                "--format=%H%n%P%n%an <%ae> %aI%n%cn <%ce> %cI%n%D%n%n%B",
                "--diff-merges=separate",
                "--no-ext-diff",
                "--no-textconv",
                "--stat",
                "--patch",
                &id,
                "--",
            ])?
        }
        "search" | "log" | "graph" => {
            let entries = log(root, &tail.join(" "), cmd == "graph", usize::MAX, cancel)?;
            if entries.is_empty() {
                return Ok("Совпадений нет".to_string());
            }
            entries
                .iter()
                .map(|e| format!("{}{} {} · {}", e.graph, e.oid, e.title, e.detail))
                .collect::<Vec<_>>()
                .join("\n")
        }
        "file" | "blame" | "lines" | "versions" => repo.file_command(cmd, tail)?,
        "compare" | "compare-base" => repo.compare(tail, cmd == "compare-base")?,
        "contains" => repo.contains(arg(0)?)?,
        "equivalent" => {
            let id = repo.resolve(arg(0)?)?;
            let target = repo.resolve(arg(1)?)?;
            if repo
                .optional(&["merge-base", "--is-ancestor", &id, &target])?
                .is_some()
            {
                format!("Точный OID {id} достижим из {target}")
            } else {
                let listing = repo.text(&["cherry", &target, &id])?;
                match listing
                    .lines()
                    .find(|line| line.ends_with(&id))
                    .and_then(|line| line.chars().next())
                {
                    Some('-') => format!(
                        "Эквивалентный патч для {id} в {target} по git cherry. Эффект требует проверки"
                    ),
                    Some('+') => {
                        format!("Эквивалентный патч для {id} не найден. Squash может изменить патч")
                    }
                    _ => "Git не сопоставил патч, например для merge".to_owned(),
                }
            }
        }
        "series" => format!(
            "Сопоставление серий эвристическое\n{}",
            repo.text(&[
                "range-diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                &repo.range(arg(0)?)?,
                &repo.range(arg(1)?)?,
                "--"
            ])?
        ),
        "origin" => {
            let branch = arg(0)?;
            let base = arg(1)?;
            let id = repo.resolve(branch)?;
            repo.resolve(base)?;
            let reflog = repo.text(&[
                "reflog",
                "show",
                "--format=%gD %gs",
                &format!("--max-count={}", 200),
                branch,
                "--",
            ])?;
            let guessed = repo
                .optional(&["merge-base", "--fork-point", base, &id])?
                .unwrap_or_else(|| "неизвестно".to_owned());
            format!(
                "Локальный reflog (до 200 событий)\n{reflog}Гипотеза --fork-point · {guessed}\nИсходное имя ветки может быть неизвестно."
            )
        }
        _ => bail!("Неизвестная команда истории"),
    };
    Ok(clean(&out))
}
