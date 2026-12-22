//! Parse once. Alternative groups retain independent revision and worktree scopes.
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, NaiveDate};
use regex::{Regex, RegexBuilder};

#[derive(Debug)]
pub struct Query {
    pub(super) clauses: Vec<Vec<Term>>,
    pub(super) oldest: bool,
    pub(super) all: bool,
    pub(super) snapshots: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Term {
    pub field: String,
    pub value: String,
    pub negative: bool,
    regex: Regex,
    pub date: Option<i64>,
}

impl Term {
    pub fn matches(&self, s: &str) -> bool {
        self.regex.is_match(s)
    }

    pub fn count(&self, s: &str) -> usize {
        self.regex.find_iter(s).count()
    }

    pub fn passes(&self, matched: bool) -> bool {
        matched != self.negative
    }

    pub fn local(&self) -> bool {
        matches!(self.field.as_str(), "wt" | "state")
    }

    pub fn file(&self) -> bool {
        matches!(
            self.field.as_str(),
            "path" | "literal" | "status" | "diff" | "added" | "removed" | "count" | "text"
        )
    }

    pub fn patch(&self) -> bool {
        matches!(self.field.as_str(), "diff" | "added" | "removed" | "count")
    }
}

#[derive(Debug)]
enum Expr {
    Term(usize),
    Not(Box<Self>),
    And(Vec<Self>),
    Or(Vec<Self>),
}

// Distribute AND over OR so path and content predicates in the same branch
// refer to the same file. Limit expansion before allocating the product.
impl Expr {
    fn expand(&self, negate: bool) -> Result<Vec<Vec<(usize, bool)>>> {
        match self {
            Self::Term(idx) => Ok(vec![vec![(*idx, negate)]]),
            Self::Not(child) => child.expand(!negate),
            Self::And(children) | Self::Or(children) => {
                let union = matches!(self, Self::Or(_)) ^ negate;
                let mut out: Vec<Vec<(usize, bool)>> = if union { vec![] } else { vec![vec![]] };
                for child in children {
                    let right = child.expand(negate)?;
                    let size = if union {
                        out.len() + right.len()
                    } else {
                        out.len() * right.len()
                    };
                    ensure!(
                        size <= 128,
                        "Слишком много сочетаний условий OR (максимум 128)"
                    );
                    if union {
                        out.extend(right);
                    } else {
                        out = out
                            .iter()
                            .flat_map(|left| {
                                right
                                    .iter()
                                    .map(move |r| left.iter().chain(r).copied().collect())
                            })
                            .collect();
                    }
                }
                Ok(out)
            }
        }
    }
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    terms: Vec<(String, String, bool, usize)>,
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.text[self.pos..]
    }

    fn take(&mut self, token: &str) -> bool {
        if self.rest().starts_with(token) {
            self.pos += token.len();
            true
        } else {
            false
        }
    }

    fn spaces(&mut self) {
        self.pos = self.text.len() - self.rest().trim_start().len();
    }

    fn next(&mut self) -> Option<char> {
        let c = self.rest().chars().next()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn expr(&mut self, depth: usize) -> Result<Expr> {
        ensure!(depth <= 16, "Вложенность скобок превышает 16");
        let mut alternatives = vec![];
        let mut group = vec![];
        loop {
            self.spaces();
            if self.rest().is_empty() || self.rest().starts_with(')') {
                break;
            }
            if self
                .rest()
                .strip_prefix("OR")
                .is_some_and(|s| s.is_empty() || s.starts_with([' ', '\t', '(', ')', '\n']))
            {
                ensure!(!group.is_empty(), "Пропущено условие перед OR");
                alternatives.push(Expr::And(std::mem::take(&mut group)));
                self.pos += 2;
                continue;
            }
            let negate = self.take("-");
            let term = if self.take("(") {
                let expr = self.expr(depth + 1)?;
                ensure!(self.take(")"), "Нет закрывающей скобки");
                expr
            } else {
                self.term()?
            };
            group.push(if negate {
                Expr::Not(Box::new(term))
            } else {
                term
            });
            ensure!(
                self.rest().is_empty()
                    || self.rest().starts_with(')')
                    || self.rest().starts_with(char::is_whitespace),
                "Ожидается пробел"
            );
        }
        ensure!(!group.is_empty(), "Ожидается условие");
        alternatives.push(Expr::And(group));
        Ok(Expr::Or(alternatives))
    }

    fn term(&mut self) -> Result<Expr> {
        let pos = self.pos;
        let n = self
            .rest()
            .bytes()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == b'-')
            .count();
        let mut field = String::new();
        if self.rest()[n..].starts_with(':') {
            field = self.rest()[..n].to_ascii_lowercase();
            self.pos += n + 1;
            ensure!(!field.is_empty(), "Пропущено имя поля");
        }
        let mut value = String::new();
        let regex = self.rest().starts_with('/');
        if regex || self.rest().starts_with('"') {
            let delimiter = self.next().unwrap();
            loop {
                let ch = self.next().context("Нет закрывающей кавычки или /")?;
                if ch == delimiter {
                    break;
                }
                if ch == '\\' {
                    let escaped = self.next().context("Незавершённое экранирование")?;
                    if escaped != delimiter && (regex || escaped != '\\') {
                        value.push(ch);
                    }
                    value.push(escaped);
                } else {
                    value.push(ch);
                }
            }
        } else {
            let end = self
                .rest()
                .find(|c: char| c.is_whitespace() || c == '(' || c == ')')
                .unwrap_or(self.rest().len());
            value.push_str(&self.rest()[..end]);
            self.pos += end;
        }
        ensure!(!value.is_empty(), "Пустое значение поля {field}");
        let idx = self.terms.len();
        ensure!(idx < 128, "Больше 128 условий");
        self.terms.push((field, value, regex, pos));
        Ok(Expr::Term(idx))
    }
}

fn glob(value: &str) -> String {
    let mut pattern = String::from(r"\A");
    let mut tail = value;
    while !tail.is_empty() {
        if let Some(s) = tail.strip_prefix("**/") {
            pattern.push_str("(?:[^/]+/)*");
            tail = s;
        } else if let Some(s) = tail.strip_prefix("**") {
            pattern.push_str("(?s:.*)");
            tail = s;
        } else if let Some(s) = tail.strip_prefix('*') {
            pattern.push_str("[^/]*");
            tail = s;
        } else {
            let end = tail.find('*').unwrap_or(tail.len());
            pattern.push_str(&regex::escape(&tail[..end]));
            tail = &tail[end..];
        }
    }
    if value.ends_with('/') {
        pattern.push_str("(?s:.*)");
    }
    pattern.push_str(r"\z");
    pattern
}

fn date_bound(v: &str) -> Result<i64> {
    if let Ok(date) = NaiveDate::parse_from_str(v, "%Y-%m-%d") {
        Ok(date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp())
    } else {
        let time = DateTime::parse_from_rfc3339(v)
            .context("Ожидается ГГГГ-ММ-ДД (UTC) или RFC3339 со смещением")?;
        Ok(time.timestamp() + i64::from(time.timestamp_subsec_nanos() > 0))
    }
}

fn compile(field: &str, value: &str, is_regex: bool, sensitive: bool) -> Result<Term> {
    let path = matches!(field, "path" | "literal" | "wt");
    let mut date = None;
    match field {
        "" | "title" | "body" | "description" | "message" | "trailer" | "author" | "committer"
        | "path" | "diff" | "added" | "removed" | "count" | "text" => (),
        _ if is_regex => bail!("Шаблон недоступен для поля {field}"),
        "literal" | "wt" | "rev" | "branch" | "tag" | "range" => (),
        "since" | "until" | "author-since" | "author-until" => date = Some(date_bound(value)?),
        "sha" => ensure!(
            (4..=64).contains(&value.len()) && value.bytes().all(|c| c.is_ascii_hexdigit()),
            "sha требует от 4 до 64 шестнадцатеричных цифр"
        ),
        "scope" => ensure!(
            matches!(
                value,
                "head"
                    | "all"
                    | "refs"
                    | "branches"
                    | "remotes"
                    | "tags"
                    | "worktrees"
                    | "stash"
                    | "reflog"
                    | "everything"
                    | "first-parent"
            ),
            "Неизвестная область {value}"
        ),
        "is" => ensure!(
            matches!(value, "merge" | "root"),
            "Неизвестное свойство {value}"
        ),
        "status" => ensure!(
            matches!(
                value,
                "A" | "C" | "D" | "M" | "R" | "T" | "U" | "X" | "B" | "Mode"
            ),
            "Неизвестный статус {value}"
        ),
        "state" => ensure!(
            matches!(value, "staged" | "unstaged" | "untracked"),
            "Неизвестный слой {value}"
        ),
        "in" => ensure!(
            matches!(value, "all" | "snapshots" | "history"),
            "Неизвестный режим in:{value}"
        ),
        "order" => ensure!(
            matches!(value, "oldest" | "newest"),
            "Неизвестный порядок {value}"
        ),
        "case" => ensure!(
            matches!(value, "sensitive" | "insensitive"),
            "Ожидается case:sensitive или case:insensitive"
        ),
        _ => bail!("Неизвестное поле {field}"),
    }
    let pattern = if is_regex {
        value.to_owned()
    } else if field == "literal" {
        format!(r"\A{}\z", regex::escape(value))
    } else if path {
        glob(value)
    } else {
        regex::escape(value)
    };
    let regex = RegexBuilder::new(&pattern)
        .case_insensitive(!sensitive && !path)
        .size_limit(1024 * 1024)
        .dfa_size_limit(1024 * 1024)
        .build()?;
    Ok(Term {
        field: field.to_string(),
        value: value.to_string(),
        negative: false,
        regex,
        date,
    })
}

pub fn parse(input: &str) -> Result<Query> {
    ensure!(input.len() <= 8192, "Запрос длиннее 8192 байт");
    let mut parser = Parser {
        text: input,
        pos: 0,
        terms: vec![],
    };
    let expr = if input.trim().is_empty() {
        Expr::And(vec![])
    } else {
        parser.expr(0).map_err(|e| {
            anyhow::anyhow!("Позиция {}: {e}", input[..parser.pos].chars().count() + 1)
        })?
    };
    ensure!(
        parser.rest().is_empty(),
        "Лишняя скобка в позиции {}",
        input[..parser.pos].chars().count() + 1
    );
    let sensitive = parser
        .terms
        .iter()
        .any(|(f, v, _, _)| f == "case" && v == "sensitive");
    let terms = parser
        .terms
        .iter()
        .map(|(f, v, r, pos)| {
            compile(f, v, *r, sensitive)
                .map_err(|e| anyhow::anyhow!("Позиция {}: {e}", input[..*pos].chars().count() + 1))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut settings = std::collections::HashMap::new();
    let mut clauses = vec![];
    for group in expr.expand(false)? {
        let mut clause = vec![];
        for (i, negative) in group {
            let t = &terms[i];
            if matches!(t.field.as_str(), "in" | "case" | "order") {
                ensure!(!negative, "Нельзя отрицать настройку {}", t.field);
                ensure!(
                    settings
                        .insert(t.field.as_str(), t.value.as_str())
                        .is_none_or(|v| v == t.value),
                    "Конфликт настроек {}",
                    t.field
                );
            } else {
                ensure!(
                    !(negative && t.field == "scope"),
                    "Для scope задайте положительную область"
                );
                let mut term = t.clone();
                term.negative = negative;
                clause.push(term);
            }
        }
        clauses.push(clause);
    }
    ensure!(
        clauses.len() == 1 || clauses.iter().all(|c| !c.is_empty()),
        "Условие OR не может состоять только из настроек"
    );
    Ok(Query {
        oldest: settings.get("order") == Some(&"oldest"),
        all: settings.get("in") == Some(&"all"),
        snapshots: settings.get("in") == Some(&"snapshots"),
        clauses,
    })
}
