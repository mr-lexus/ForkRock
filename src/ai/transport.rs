use super::{Options, Profile, Request, account, check_cancel, valid_model};
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, RequestBuilder, StatusCode, header::HeaderValue, redirect::Policy};
use serde_json::Value;
use std::{env, sync::atomic::AtomicBool, time::Duration};

fn key(name: &str) -> Result<String> {
    env::var(name)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("Требуется {name}. Автоматическая смена оплаты отключена"))
}

fn parse_response(profile: Profile, data: &Value) -> Result<String> {
    ensure!(
        data.get("error").is_none_or(Value::is_null),
        "Поставщик вернул ошибку"
    );
    match profile {
        Profile::OpenAi | Profile::ChatGpt => {
            ensure!(data["status"] == "completed", "Генерация не завершена");
            let mut answer = String::new();
            for entry in data["output"]
                .as_array()
                .context("Нет результата Responses")?
            {
                if entry["type"] == "reasoning" {
                    continue;
                }
                ensure!(
                    entry["type"] == "message"
                        && entry.get("status").is_none_or(|v| v == "completed"),
                    "Неподдерживаемое действие или неполный ответ"
                );
                for part in entry["content"]
                    .as_array()
                    .context("Нет содержимого Responses")?
                {
                    ensure!(
                        part["type"] == "output_text",
                        "Модель отказалась или вернула неподдерживаемые данные"
                    );
                    answer.push_str(part["text"].as_str().context("Нет текста")?);
                }
            }
            Ok(answer)
        }
        Profile::Anthropic => {
            ensure!(
                data["stop_reason"] == "end_turn",
                "Незавершённое сообщение Anthropic или превышение лимита"
            );
            let mut answer = String::new();
            for part in data["content"]
                .as_array()
                .context("Нет содержимого Messages")?
            {
                ensure!(part["type"] == "text", "Ожидался только текст");
                answer.push_str(part["text"].as_str().context("Нет текста")?);
            }
            Ok(answer)
        }
        Profile::Local | Profile::Compatible => {
            let first = &data["choices"][0];
            ensure!(
                first["finish_reason"] == "stop"
                    && first["message"]["tool_calls"].is_null()
                    && first["message"]["function_call"].is_null(),
                "Неожиданный вызов инструмента, лимит или прерванный ответ"
            );
            Ok(first["message"]["content"]
                .as_str()
                .context("Ожидался текст Chat Completions")?
                .to_owned())
        }
        _ => bail!("Для CLI нужен отдельный способ подключения"),
    }
}

fn sse(data: &[u8]) -> Result<String> {
    let source = std::str::from_utf8(data)
        .context("Повреждён поток ChatGPT")?
        .replace("\r\n", "\n");
    let mut result = None;
    for block in source.split("\n\n") {
        let payload = block
            .lines()
            .filter_map(|s| s.strip_prefix("data:"))
            .map(str::trim_start)
            .collect::<Vec<_>>()
            .join("\n");
        if payload.is_empty() || payload == "[DONE]" {
            continue;
        }
        let event: Value = serde_json::from_str(&payload)
            .map_err(|_| anyhow::anyhow!("Повреждён поток ChatGPT"))?;
        match event["type"].as_str() {
            Some("response.completed") => {
                result = Some(parse_response(Profile::ChatGpt, &event["response"])?)
            }
            Some("error" | "response.failed" | "response.incomplete") => {
                bail!("ChatGPT не завершил запрос. Проверьте доступ и лимит в настройках ChatGPT")
            }
            _ => (),
        }
    }
    result.context("Обрыв потока до response.completed")
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(90))
        .no_proxy()
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .build()?)
}

fn authorized(
    request: RequestBuilder,
    profile: Profile,
    auth: Option<&str>,
) -> Result<RequestBuilder> {
    let Some(key) = auth else { return Ok(request) };
    let mut secret = if profile == Profile::Anthropic {
        HeaderValue::from_str(key)
    } else {
        HeaderValue::from_str(&format!("Bearer {key}"))
    }
    .context("Некорректный ключ")?;
    secret.set_sensitive(true);
    Ok(if profile == Profile::Anthropic {
        request
            .header("x-api-key", secret)
            .header("anthropic-version", "2023-06-01")
    } else {
        request.header("authorization", secret)
    })
}

async fn send(request: RequestBuilder, cancel: &AtomicBool) -> Result<Vec<u8>> {
    check_cancel(cancel)?;
    let mut response = request.send().await.map_err(|_| {
        anyhow::anyhow!("Нет соединения, ошибка TLS или тайм-аут. Повторный запрос не отправлен")
    })?;
    match response.status() {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            bail!("Нет доступа. Проверьте авторизацию выбранного профиля")
        }
        StatusCode::TOO_MANY_REQUESTS => {
            let after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            bail!(
                "Лимит профиля исчерпан. Проверьте расходы. {}",
                after
                    .map(|s| format!("Повтор через {s} с"))
                    .unwrap_or_default()
            );
        }
        status if status.is_redirection() => bail!("Перенаправление заблокировано"),
        status if !status.is_success() => {
            bail!("Ошибка HTTP {status}. Проверьте профиль, модель и размер контекста")
        }
        _ => (),
    }
    let mut bytes = vec![];
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow::anyhow!("Оборван ответ модели"))?
    {
        check_cancel(cancel)?;
        ensure!(
            bytes.len() + chunk.len() <= 1024 * 1024,
            "Ответ модели превышает 1 МиБ"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

// Derive the catalog from the validated generation URL. Never follow URLs
// returned by a provider or forward credentials to a second destination.
fn catalog_request(
    client: &Client,
    options: &Options,
    auth: Option<&str>,
) -> Result<RequestBuilder> {
    let suffix = match options.profile {
        Profile::OpenAi | Profile::ChatGpt => "/responses",
        Profile::Anthropic => "/messages",
        Profile::Local | Profile::Compatible => "/chat/completions",
        _ => bail!("Enter the model ID shown by your CLI"),
    };
    let base = options
        .address
        .trim_end_matches('/')
        .strip_suffix(suffix)
        .context("Check the server URL")?;
    let request = client
        .get(format!("{base}/models"))
        .timeout(Duration::from_secs(15));
    authorized(request, options.profile, auth)
}

async fn catalog(
    client: &Client,
    options: &Options,
    auth: Option<&str>,
    cancel: &AtomicBool,
) -> Result<Vec<String>> {
    let bytes = send(catalog_request(client, options, auth)?, cancel).await?;
    let catalog: Value =
        serde_json::from_slice(&bytes).map_err(|_| anyhow::anyhow!("Invalid model catalog"))?;
    let mut ids = catalog["data"]
        .as_array()
        .context("Unsupported model catalog")?
        .iter()
        .filter_map(|m| m["id"].as_str())
        .filter(|id| {
            valid_model(id)
                && id.trim() == *id
                && !auth.is_some_and(|key| !key.is_empty() && id.contains(key))
        })
        .map(String::from)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    ensure!(!ids.is_empty(), "No usable models returned");
    Ok(ids)
}

pub(super) fn list_models(
    options: &Options,
    auth: Option<String>,
    cancel: &AtomicBool,
) -> Result<Vec<String>> {
    run(cancel, async {
        catalog(&client()?, options, auth.as_deref(), cancel)
            .await
            .context("Cannot load models. Check access or enter a model ID manually")
    })
}

async fn generate_text(req: &Request, auth: Option<String>, cancel: &AtomicBool) -> Result<String> {
    let client = client()?;
    let profile = req.options.profile;
    if profile == Profile::ChatGpt {
        // A previous listing is never approval for a later request.
        let models = catalog(&client, &req.options, auth.as_deref(), cancel).await?;
        ensure!(
            models.contains(&req.options.model),
            "Выбранная модель недоступна с этим подключением ChatGPT"
        );
    }
    let request = client.post(&req.options.address).json(&req.body);
    let bytes = send(authorized(request, profile, auth.as_deref())?, cancel).await?;
    if profile == Profile::ChatGpt {
        sse(&bytes)
    } else {
        parse_response(
            profile,
            &serde_json::from_slice(&bytes)
                .map_err(|_| anyhow::anyhow!("Повреждён ответ модели"))?,
        )
    }
}

pub(super) fn generate(
    req: &Request,
    cancel: &AtomicBool,
    supplied: Option<String>,
) -> Result<String> {
    let auth = if let Some(c) = &req.options.connection
        && c.profile.uses_api()
    {
        c.authorize(supplied)?
    } else {
        match req.options.profile {
            Profile::OpenAi => Some(key("OPENAI_API_KEY")?),
            Profile::Anthropic => Some(key("ANTHROPIC_API_KEY")?),
            Profile::ChatGpt => Some(account::token(
                req.account
                    .as_deref()
                    .context("Нет подтверждённого подключения ChatGPT")?,
            )?),
            Profile::Local => None,
            Profile::Compatible => env::var("FORKROCK_AI_KEY").ok(),
            _ => bail!("Профиль не поддерживает HTTP"),
        }
    };
    run(cancel, generate_text(req, auth, cancel))
}

fn run<T>(cancel: &AtomicBool, request: impl Future<Output = Result<T>>) -> Result<T> {
    check_cancel(cancel)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut request = std::pin::pin!(request);
        loop {
            check_cancel(cancel)?;
            if let Ok(result) =
                tokio::time::timeout(Duration::from_millis(40), request.as_mut()).await
            {
                return result;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn catalog_requests_keep_profile_hosts_and_auth_without_sending() -> Result<()> {
        let client = client()?;
        for (profile, expected) in [
            (Profile::OpenAi, "https://api.openai.com/v1/models"),
            (Profile::ChatGpt, "https://api.openai.com/v1/models"),
            (Profile::Anthropic, "https://api.anthropic.com/v1/models"),
            (
                Profile::Compatible,
                "https://example.invalid/team/v1/models",
            ),
        ] {
            let connection = crate::ai::Connection {
                profile,
                model: "synthetic".into(),
                endpoint: if profile == Profile::Compatible {
                    "https://example.invalid/team/v1".into()
                } else {
                    String::new()
                },
                source: crate::ai::KeySource::Session,
                installation: None,
            };
            if !profile.allowed() {
                assert!(Options::parse(&connection.args(), Some(&connection)).is_err());
                continue;
            }
            let options = Options::parse(&connection.args(), Some(&connection))?;
            let request = catalog_request(&client, &options, Some("synthetic"))?.build()?;
            assert_eq!(request.url().as_str(), expected);
            assert_eq!(request.method(), reqwest::Method::GET);
            assert!(request.body().is_none());
            let headers = request.headers();
            if profile == Profile::Anthropic {
                assert!(headers["x-api-key"].is_sensitive());
                assert!(
                    headers.contains_key("anthropic-version")
                        && !headers.contains_key("authorization")
                );
            } else {
                assert!(headers["authorization"].is_sensitive());
                assert!(!headers.contains_key("x-api-key"));
            }
        }
        Ok(())
    }

    #[test]
    fn only_a_completed_message_can_reach_the_editor() {
        let text = json!({"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"summary"}]}]});
        assert_eq!(parse_response(Profile::OpenAi, &text).unwrap(), "summary");
        let delta = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\n";
        let event = json!({"type":"response.completed","response":text});
        assert!(sse(delta.as_bytes()).is_err());
        assert!(
            sse(format!("{delta}data: {{\"type\":\"response.failed\"}}\n\n").as_bytes()).is_err()
        );
        assert_eq!(
            sse(format!("{delta}data: {event}\r\n\r\n").as_bytes()).unwrap(),
            "summary"
        );
        let mut msg = json!({"stop_reason":"end_turn","content":[{"type":"text","text":"draft"}]});
        assert_eq!(parse_response(Profile::Anthropic, &msg).unwrap(), "draft");
        msg["stop_reason"] = json!("max_tokens");
        assert!(parse_response(Profile::Anthropic, &msg).is_err());
        assert!(parse_response(Profile::Compatible,&json!({"choices":[{"finish_reason":"stop","message":{"content":"draft","tool_calls":[{}]}}]})).is_err());
    }
}
