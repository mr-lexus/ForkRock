//! Explicit, single-request commit suggestions. Models have no Git write path.
mod account;
mod cli;
mod connection;
mod context;
mod transport;
pub use connection::{Connection, Installation, KeySource};

use crate::{profile::hash, repository::clean};
pub use account::{account, login_in_browser};
use anyhow::{Context, Result, bail, ensure};
pub use context::{EmptyIndex, workflow};
use reqwest::Url;
use serde_json::{Value, json};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub fn help() -> &'static str {
    "PROFILE [--model NAME] [--endpoint URL] [--local-only]\n\
     [--intent TEXT] [--ticket ID] [--workflow ABSOLUTE_PATH] [--exclude PATH]...\n\
     [--amend [--parent N] | --trees BEFORE AFTER]\n\
     local · compatible · openai · anthropic · chatgpt · codex · claude\n\
     No account or model is selected automatically. Review the exact request before sending.\n\
     Only use verified local models. Loopback servers may forward data to cloud providers.\n\
     API profiles use their own key and billing. No automatic fallback. See docs/user/ai.md."
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    Local,
    Compatible,
    OpenAi,
    Anthropic,
    ChatGpt,
    Codex,
    Claude,
}

struct Options {
    profile: Profile,
    connection: Option<Connection>,
    model: String,
    address: String,
    intent: Option<String>,
    ticket: Option<String>,
    file: Option<PathBuf>,
    exclude: Vec<String>,
    amend: bool,
    parent: Option<usize>,
    trees: Option<(String, String)>,
}

fn visible(text: &str) -> bool {
    !text.chars().any(|c| c.is_control()) && clean(text) == text
}

fn valid_model(model: &str) -> bool {
    !model.trim().is_empty()
        && model.len() <= 255
        && !model.starts_with('-')
        && visible(model)
        && !context::sensitive(model)
}

impl Options {
    fn parse(args: &[String], connection: Option<&Connection>) -> Result<Self> {
        if let Some(c) = connection {
            ensure!(args == c.args(), "Connection changed. Review AI settings");
        }
        let (name, args) = args
            .split_first()
            .context("Выберите AI-профиль. Ручной ввод доступен без подключения")?;
        let profile = match name.as_str() {
            "local" => Profile::Local,
            "compatible" => Profile::Compatible,
            "openai" => Profile::OpenAi,
            "anthropic" => Profile::Anthropic,
            "chatgpt" => Profile::ChatGpt,
            "codex" => Profile::Codex,
            "claude" => Profile::Claude,
            _ => bail!("Неизвестный AI-профиль\n{}", help()),
        };
        let mut args = args.iter();
        let mut local_only = env::var_os("FORKROCK_AI_LOCAL_ONLY").is_some();
        let mut endpoint = None;
        let mut options = Self {
            profile,
            connection: connection.cloned(),
            model: env::var("FORKROCK_AI_MODEL").unwrap_or_default(),
            address: String::new(),
            intent: None,
            ticket: None,
            file: None,
            exclude: vec![],
            amend: false,
            parent: None,
            trees: None,
        };
        while let Some(flag) = args.next() {
            let mut value = || {
                args.next()
                    .cloned()
                    .with_context(|| format!("Укажите значение {flag}"))
            };
            match flag.as_str() {
                "--model" => options.model = value()?,
                "--endpoint" => endpoint = Some(value()?),
                "--intent" => options.intent = Some(value()?),
                "--ticket" => options.ticket = Some(value()?),
                "--workflow" => options.file = Some(value()?.into()),
                "--exclude" => options.exclude.push(value()?),
                "--amend" => options.amend = true,
                "--parent" => options.parent = Some(value()?.parse()?),
                "--trees" => options.trees = Some((value()?, value()?)),
                "--local-only" => local_only = true,
                _ => bail!("Неизвестный аргумент AI\n{}", help()),
            }
        }
        ensure!(
            !local_only || profile == Profile::Local,
            "Разрешён только локальный профиль"
        );
        ensure!(
            options.parent.is_none() || options.amend,
            "--parent требует --amend"
        );
        ensure!(
            !options.amend || options.trees.is_none(),
            "Выберите --amend или --trees"
        );
        ensure!(
            matches!(profile, Profile::Local | Profile::Compatible) || endpoint.is_none(),
            "Адрес встроенного поставщика нельзя менять"
        );
        ensure!(
            valid_model(&options.model),
            "Укажите модель через --model или FORKROCK_AI_MODEL"
        );
        for text in [options.ticket.as_ref(), options.intent.as_ref()]
            .into_iter()
            .flatten()
        {
            ensure!(
                visible(text) && text.len() <= 4096 && !context::sensitive(text),
                "Проверьте цель или номер задачи. Возможны личные данные, секрет или недопустимые символы"
            );
        }
        options.address = match profile {
            Profile::OpenAi | Profile::ChatGpt => "https://api.openai.com/v1/responses".into(),
            Profile::Anthropic => "https://api.anthropic.com/v1/messages".into(),
            Profile::Claude | Profile::Codex => cli::verified_path(profile, connection)?
                .display()
                .to_string(),
            Profile::Local | Profile::Compatible => {
                if profile == Profile::Compatible
                    && connection.is_none_or(|c| c.source == KeySource::Environment)
                    && env::var_os("FORKROCK_AI_KEY").is_some()
                {
                    let trusted = env::var("FORKROCK_AI_ENDPOINT")
                        .context("Для FORKROCK_AI_KEY задайте доверенный FORKROCK_AI_ENDPOINT")?;
                    ensure!(
                        endpoint.as_ref().is_none_or(|value| value == &trusted),
                        "Нельзя передать FORKROCK_AI_KEY другому получателю"
                    );
                }
                let endpoint = endpoint
                    .or_else(|| env::var("FORKROCK_AI_ENDPOINT").ok())
                    .or_else(|| {
                        (profile == Profile::Local).then(|| "http://127.0.0.1:11434/v1".to_string())
                    })
                    .context("Укажите --endpoint https://HOST/v1")?;
                let mut url =
                    Url::parse(&endpoint).map_err(|_| anyhow::anyhow!("Проверьте адрес модели"))?;
                ensure!(
                    url.username().is_empty()
                        && url.password().is_none()
                        && url.query().is_none()
                        && url.fragment().is_none()
                        && !context::sensitive(url.path()),
                    "Адрес не должен содержать секреты или параметры"
                );
                if profile == Profile::Local {
                    ensure!(
                        matches!(url.scheme(), "http" | "https")
                            && matches!(url.host_str(), Some("127.0.0.1" | "[::1]")),
                        "Для local укажите 127.0.0.1 или [::1]. Прокси и перенаправления выключены"
                    );
                } else {
                    ensure!(
                        url.scheme() == "https" && url.host().is_some(),
                        "Для compatible нужен HTTPS"
                    );
                }
                let base = url.path().trim_end_matches('/');
                if !base.ends_with("/chat/completions") {
                    url.set_path(&format!("{base}/chat/completions"));
                }
                url.to_string()
            }
        };
        Ok(options)
    }

    fn billing(&self) -> &'static str {
        if let Some(c) = &self.connection {
            return c.billing();
        }
        match self.profile {
            Profile::Local => {
                "local · подтвердите локальную модель и отсутствие пересылки сервером"
            }
            Profile::Compatible => "compatible · условия оператора, FORKROCK_AI_KEY при наличии",
            Profile::Anthropic => "Anthropic API · ANTHROPIC_API_KEY · счёт Claude Console",
            Profile::OpenAi => "OpenAI API · OPENAI_API_KEY · отдельная оплата API",
            Profile::ChatGpt => {
                "ChatGPT · план или кредиты · управление расходами https://chatgpt.com/settings/usage"
            }
            Profile::Codex => {
                "Codex CLI · ChatGPT · лимит плана или кредиты · только проверенное окружение"
            }
            Profile::Claude => {
                "Claude Code CLI · Claude.ai · лимит плана · только проверенное окружение"
            }
        }
    }

    fn request(&self, rules: &str, data: &Value) -> Value {
        let prompt = data.to_string();
        match self.profile {
            Profile::Anthropic => {
                json!({"model":self.model,"system":rules,"max_tokens":1024,"messages":[{"role":"user","content":prompt}]})
            }
            Profile::OpenAi | Profile::ChatGpt => {
                json!({"model":self.model,"instructions":rules,"store":false,"stream":self.profile==Profile::ChatGpt,"input":[{"role":"user","content":prompt}]})
            }
            Profile::Local | Profile::Compatible => {
                json!({"model":self.model,"stream":false,"messages":[{"role":"system","content":rules},{"role":"user","content":prompt}]})
            }
            Profile::Codex | Profile::Claude => json!({"stdin":format!("{rules}\n{prompt}")}),
        }
    }
}

struct Request {
    options: Options,
    body: Value,
    preview: String,
    account: Option<String>,
}

fn validated_options(
    root: &Path,
    args: &[String],
    connection: Option<&Connection>,
) -> Result<Options> {
    let options = Options::parse(args, connection)?;
    if matches!(options.profile, Profile::Codex | Profile::Claude) {
        let project = root.canonicalize()?;
        ensure!(
            !Path::new(&options.address)
                .canonicalize()?
                .starts_with(&project)
                && !env::temp_dir().canonicalize()?.starts_with(&project),
            "CLI и временный каталог должны находиться вне репозитория"
        );
    }
    Ok(options)
}

fn prepare(root: &Path, args: &[String], connection: Option<&Connection>) -> Result<Request> {
    let options = validated_options(root, args, connection)?;
    let (source, rules) = context::rules(root, options.file.as_deref())?;
    let (version, data, exclusions) = context::selection(root, &options)?;
    let body = options.request(&rules, &data);
    ensure!(
        body.to_string().len() <= 256 * 1024,
        "Запрос превышает 256 КиБ. Уточните группу или исключите файлы"
    );
    let account = if options.profile == Profile::ChatGpt {
        Some(account::registration_id()?)
    } else {
        None
    };
    let account_label = account
        .as_ref()
        .map(|id| format!("Подключение ChatGPT · {id}\n"))
        .unwrap_or_default();
    let display = account_label
        + &clean(&format!(
            "{}\n{} · {}\nСнимок {version}\nПравила {source} · {}\n{rules}\nИсключено только из AI\n{exclusions}\nДанные запроса\n{}\nПодтверждение разрешает одну отправку этого текста и этих правил. Проверьте секреты вручную.",
            options.billing(),
            options.address,
            options.model,
            hash(rules.as_bytes()),
            serde_json::to_string_pretty(&data)?
        ));
    Ok(Request {
        options,
        body,
        preview: display,
        account,
    })
}

pub fn preview(root: &Path, args: &[String]) -> Result<String> {
    preview_with(root, args, None)
}

pub fn preview_with(
    root: &Path,
    args: &[String],
    connection: Option<&Connection>,
) -> Result<String> {
    Ok(prepare(root, args, connection)?.preview)
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    ensure!(
        !cancel.load(Ordering::Acquire),
        "Генерация остановлена. Если запрос уже отправлен, расход возможен"
    );
    Ok(())
}

pub fn generate(
    root: &Path,
    args: &[String],
    approved_preview: &str,
    cancel: &AtomicBool,
) -> Result<String> {
    generate_with(root, args, approved_preview, cancel, None, None)
}

pub fn generate_with(
    root: &Path,
    args: &[String],
    approved_preview: &str,
    cancel: &AtomicBool,
    connection: Option<&Connection>,
    key: Option<String>,
) -> Result<String> {
    check_cancel(cancel)?;
    let req = prepare(root, args, connection)?;
    ensure!(
        req.preview == approved_preview,
        "Изменились состав, профиль или правила. Проверьте новый запрос"
    );
    check_cancel(cancel)?;
    let text = match req.options.profile {
        Profile::Codex | Profile::Claude => cli::generate(&req, cancel)?,
        _ => transport::generate(&req, cancel, key)?,
    };
    check_cancel(cancel)?;
    ensure!(
        preview_with(root, args, connection)? == approved_preview,
        "Предложение устарело. Снимок, профиль или правила изменились во время генерации"
    );
    let message = text.trim();
    ensure!(
        !message.is_empty() && message != "NEEDS_CONTEXT" && message.len() <= 16384,
        "Модель не предложила сообщение. Проверьте исключения и цель изменения"
    );
    ensure!(
        text == clean(&text)
            && !message.starts_with("\u{60}\u{60}\u{60}")
            && !context::sensitive(message),
        "Ответ содержит секрет, служебные символы или недопустимую разметку"
    );
    Ok(message.to_string())
}
