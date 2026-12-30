//! Public-client Sign in with ChatGPT. Never read credentials belonging to another program.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use reqwest::{Url, blocking::Client};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const ISSUER: &str = "https://auth.openai.com";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const REVOKE: &str = "https://auth.openai.com/api/accounts/oauth/revoke";
const KEYS: &str = "https://auth.openai.com/.well-known/jwks.json";
const RESOURCE: &str = "https://api.openai.com/v1";
const ACCESS: &str = "chatgpt.tokens.use.direct";
const USAGE: &str = "https://chatgpt.com/settings/usage";

#[derive(Serialize, Deserialize, Default)]
struct Registration {
    host: String,
    client: String,
    subject: String,
    session: Option<Session>,
}

#[derive(Serialize, Deserialize)]
struct Session {
    access: String,
    refresh: String,
    expires: u64,
}

#[derive(Deserialize)]
struct Granted {
    access_token: String,
    refresh_token: Option<String>,
    scope: Option<String>,
    expires_in: u64,
    id_token: Option<String>,
}

#[derive(Clone, Deserialize)]
struct Identity {
    sub: String,
    nonce: Option<String>,
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(18))
        .build()?)
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("Недоступен системный генератор случайных чисел"))?;
    Ok(bytes)
}

fn host_id() -> Result<String> {
    let mut bytes = random::<16>()?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let v = format!("{:032x}", u128::from_be_bytes(bytes));
    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &v[..8],
        &v[8..12],
        &v[12..16],
        &v[16..20],
        &v[20..]
    ))
}

fn dir() -> Result<PathBuf> {
    // Deliberately separate from the worktree and configurable review state.
    let path = dirs::data_local_dir()
        .context("Нет локального каталога профиля")?
        .join("forkrock")
        .join("account");
    ensure!(
        path.is_absolute() && !path.is_symlink() && !path.parent().unwrap().is_symlink(),
        "Небезопасный путь аккаунта"
    );
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            path.metadata()?.permissions().mode() & 0o077 == 0,
            "Требуется закрытый каталог для аккаунта"
        );
    }
    Ok(path)
}

fn lock(dir: &Path) -> Result<File> {
    let path = dir.join("session.lock");
    ensure!(!path.is_symlink(), "Небезопасная блокировка аккаунта");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    fs2::FileExt::try_lock_exclusive(&file).context("Сеанс ChatGPT обновляется в другом окне")?;
    Ok(file)
}

impl Registration {
    fn id(&self) -> Result<String> {
        ensure!(
            self.session.is_some() && !self.subject.is_empty() && !self.client.is_empty(),
            "Сначала выполните forkrock ai login chatgpt"
        );
        Ok(
            crate::profile::hash(format!("{}\0{}", self.client, self.subject).as_bytes())[..16]
                .to_owned(),
        )
    }

    fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("chatgpt.json");
        ensure!(!path.is_symlink(), "Небезопасный файл аккаунта");
        match File::open(path) {
            Ok(f) => serde_json::from_reader(f.take(1024 * 1024))
                .map_err(|_| anyhow::anyhow!("Повреждён профиль ChatGPT")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    fn save(&self, dir: &Path) -> Result<()> {
        let mut f = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut f, self)?;
        f.flush()?;
        f.as_file().sync_all()?;
        f.persist(dir.join("chatgpt.json"))?;
        Ok(())
    }

    fn grant(
        &mut self,
        client: &Client,
        params: &[(&str, &str)],
        nonce: Option<&str>,
    ) -> Result<()> {
        let response = client.post(TOKEN).form(params).send()?;
        ensure!(
            response.status().is_success(),
            "ChatGPT отклонил авторизацию. Войдите заново"
        );
        let grant: Granted = serde_json::from_reader(response.take(1024 * 1024))
            .map_err(|_| anyhow::anyhow!("Неполный ответ ChatGPT"))?;
        if nonce.is_some() || grant.scope.is_some() {
            ensure!(
                grant
                    .scope
                    .as_ref()
                    .is_some_and(|s| s.split_ascii_whitespace().any(|v| v == ACCESS)),
                "Нет разрешения ChatGPT plan usage"
            );
        }
        if nonce.is_some() || grant.id_token.is_some() {
            let id_token = grant.id_token.as_deref().context("Отсутствует ID token")?;
            let claims = identity(client, &self.client, id_token)
                .map_err(|_| anyhow::anyhow!("Не подтверждена идентичность ChatGPT"))?;
            ensure!(
                nonce.is_none() || claims.nonce.as_deref() == nonce,
                "Несовпадение nonce"
            );
            ensure!(
                !claims.sub.is_empty() && (self.subject.is_empty() || self.subject == claims.sub),
                "Смена аккаунта во время входа"
            );
            self.subject = claims.sub;
        }
        let refresh = grant
            .refresh_token
            .or_else(|| self.session.as_ref().map(|s| s.refresh.clone()))
            .context("Нет разрешения на обновление сессии")?;
        ensure!(
            !refresh.is_empty() && !grant.access_token.is_empty() && grant.expires_in > 0,
            "Нет доступа к ChatGPT"
        );
        self.session = Some(Session {
            access: grant.access_token,
            refresh,
            expires: now()?
                .checked_add(grant.expires_in)
                .context("Ошибка срока сессии")?,
        });
        Ok(())
    }

    fn login(
        &mut self,
        client: &Client,
        browser: Option<(&crate::repository::Repo, &std::sync::atomic::AtomicBool)>,
    ) -> Result<()> {
        use sha2::{Digest, Sha256};
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let addr = listener.local_addr()?;
        let redirect = format!("http://{addr}/auth/callback");
        let nonce = URL_SAFE_NO_PAD.encode(random::<32>()?);
        let state = URL_SAFE_NO_PAD.encode(random::<32>()?);
        let verifier = URL_SAFE_NO_PAD.encode(random::<32>()?);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = Url::parse("https://auth.openai.com/api/accounts/authorize")?;
        if self.client.is_empty() {
            url.query_pairs_mut()
                .append_pair("client_id", "dynamic_agent_client")
                .append_pair("agent_name_hint", "ForkRock");
        } else {
            url.query_pairs_mut().append_pair("client_id", &self.client);
        }
        url.query_pairs_mut().extend_pairs([
            ("ext_agent_host_id", self.host.as_str()),
            ("response_type", "code"),
            ("redirect_uri", &redirect),
            (
                "scope",
                "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
            ),
            ("resource", RESOURCE),
            ("state", &state),
            ("nonce", &nonce),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ]);
        if let Some((repo, _)) = browser {
            crate::links::open_browser(repo, url.as_str())?;
        } else {
            eprintln!(
                "Continue with ChatGPT · Откройте в браузере на этом компьютере в течение 3 минут\n{url}"
            );
        }
        listener.set_nonblocking(true)?;
        let deadline = Instant::now() + Duration::from_secs(180);
        let (code, issued) = loop {
            if let Some((_, cancel)) = browser {
                ensure!(
                    !cancel.load(std::sync::atomic::Ordering::Acquire),
                    "Вход отменён"
                );
            }
            ensure!(Instant::now() < deadline, "Время входа истекло");
            let mut socket = match listener.accept() {
                Ok((s, _)) => s,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            socket.set_nonblocking(false)?;
            socket.set_read_timeout(Some(Duration::from_secs(3)))?;
            let mut line = String::new();
            BufReader::new((&socket).take(8192)).read_line(&mut line)?;
            let result = callback(&line, &state, &self.client);
            let status = if result.is_ok() {
                "200 OK"
            } else {
                "400 Bad Request"
            };
            write!(
                socket,
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\r\nReturn to ForkRock."
            )?;
            break result?;
        };
        self.client = issued;
        let id = self.client.clone();
        self.grant(
            client,
            &[
                ("grant_type", "authorization_code"),
                ("client_id", &id),
                ("code", &code),
                ("code_verifier", &verifier),
                ("redirect_uri", &redirect),
                ("resource", RESOURCE),
            ],
            Some(&nonce),
        )
    }
}

fn identity(client: &Client, audience: &str, token: &str) -> Result<Identity> {
    let header = decode_header(token)?;
    ensure!(
        header.alg == Algorithm::RS256,
        "Unexpected signing algorithm"
    );
    let response = client.get(KEYS).send()?.error_for_status()?;
    let keys: JwkSet = serde_json::from_reader(response.take(1024 * 1024))?;
    let key = keys
        .find(&header.kid.context("No key ID")?)
        .context("Unknown signing key")?;
    let mut policy = Validation::new(Algorithm::RS256);
    policy.set_issuer(&[ISSUER]);
    policy.set_audience(&[audience]);
    policy.set_required_spec_claims(&["sub", "exp", "iss", "aud"]);
    policy.validate_nbf = true;
    Ok(decode::<Identity>(token, &DecodingKey::from_jwk(key)?, &policy)?.claims)
}

fn callback(request: &str, state: &str, client: &str) -> Result<(String, String)> {
    let mut parts = request.split_ascii_whitespace();
    ensure!(parts.next() == Some("GET"), "Неверный запрос входа");
    let path = parts.next().context("Нет обратного адреса")?;
    ensure!(path.starts_with("/auth/callback?"), "Неверный адрес входа");
    let url = Url::parse(&format!("http://127.0.0.1{path}"))?;
    let mut values = BTreeMap::new();
    for (name, value) in url.query_pairs() {
        ensure!(
            values
                .insert(name.into_owned(), value.into_owned())
                .is_none(),
            "Повтор параметра авторизации"
        );
    }
    ensure!(
        values.get("state").map(String::as_str) == Some(state),
        "Не подтверждено состояние OAuth"
    );
    ensure!(
        !values.contains_key("error"),
        "Пользователь не предоставил доступ ChatGPT"
    );
    let id = values
        .remove("client_id")
        .unwrap_or_else(|| client.to_owned());
    ensure!(
        !id.is_empty() && id != "dynamic_agent_client" && (client.is_empty() || client == id),
        "Неверный клиент OAuth"
    );
    Ok((
        values
            .remove("code")
            .filter(|s| !s.is_empty())
            .context("Нет кода авторизации")?,
        id,
    ))
}

pub fn account(action: &str) -> Result<String> {
    manage(action, None)
}

pub fn login_in_browser(
    repo: &crate::repository::Repo,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String> {
    manage("login", Some((repo, cancel)))
}

fn manage(
    action: &str,
    browser: Option<(&crate::repository::Repo, &std::sync::atomic::AtomicBool)>,
) -> Result<String> {
    let local_only = std::env::var_os("FORKROCK_AI_LOCAL_ONLY").is_some();
    let dir = dir()?;
    let _guard = lock(&dir)?;
    let mut user = Registration::load(&dir)?;
    match action {
        "status" => {
            let state = match user.session {
                Some(s) if s.expires > now()? => "локальная сессия активна",
                Some(_) => "сессия требует обновления",
                None => "вход не выполнен",
            };
            Ok(format!("ChatGPT · {state} · {USAGE}"))
        }
        "login" => {
            use std::io::IsTerminal;
            ensure!(!local_only, "Разрешён только локальный профиль");
            ensure!(
                browser.is_some() || std::io::stderr().is_terminal(),
                "Откройте обычный интерактивный терминал для входа ChatGPT"
            );
            if user.host.is_empty() {
                user.host = host_id()?;
                user.save(&dir)?;
            }
            user.login(&client()?, browser)?;
            user.save(&dir)?;
            Ok(format!(
                "Используется план ChatGPT или доступные кредиты. Управление расходами {USAGE}"
            ))
        }
        "logout" => {
            let Some(session) = user.session.take() else {
                return Ok("Сеанс уже закрыт".into());
            };
            let body = [
                ("token", session.refresh.as_str()),
                ("token_type_hint", "refresh_token"),
                ("client_id", &user.client),
            ];
            let confirmed = !local_only
                && client()
                    .and_then(|http| {
                        Ok(http.post(REVOKE).form(&body).send()?.status().is_success())
                    })
                    .unwrap_or(false);
            user.save(&dir)?;
            if confirmed {
                Ok("Сеанс ChatGPT отозван".into())
            } else {
                bail!(
                    "Локальный сеанс удалён. Отзыв не подтверждён, отключите приложение в настройках ChatGPT"
                )
            }
        }
        _ => bail!("login | status | logout"),
    }
}

pub(super) fn registration_id() -> Result<String> {
    let dir = dir()?;
    let _guard = lock(&dir)?;
    Registration::load(&dir)?.id()
}

pub(super) fn token(expected: &str) -> Result<String> {
    let dir = dir()?;
    let _guard = lock(&dir)?;
    let mut user = Registration::load(&dir)?;
    ensure!(
        user.id()? == expected,
        "Подключение ChatGPT изменилось, подтвердите запрос заново"
    );
    let session = user
        .session
        .as_ref()
        .context("Сначала выполните forkrock ai login chatgpt")?;
    if session.expires <= now()? + 60 {
        let id = user.client.clone();
        let refresh = session.refresh.clone();
        user.grant(
            &client()?,
            &[
                ("grant_type", "refresh_token"),
                ("client_id", &id),
                ("refresh_token", &refresh),
                ("resource", RESOURCE),
            ],
            None,
        )?;
        user.save(&dir)?;
    }
    Ok(user.session.context("Не выполнен вход ChatGPT")?.access)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_registration_state_and_id() {
        let req = "GET /auth/callback?code=example&state=state&client_id=client HTTP/1.1";
        assert!(callback(req, "bad", "").is_err());
        assert!(callback(req, "state", "other").is_err());
        assert_eq!(callback(req, "state", "").unwrap().1, "client");
        assert!(
            callback(
                "GET /auth/callback?code=test&state=state HTTP/1.1",
                "state",
                ""
            )
            .is_err()
        );
    }
    #[test]
    fn tokens_replace_atomically_and_writers_exclude_each_other() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let _guard = lock(dir).unwrap();
        assert!(lock(dir).is_err());
        let mut registration = Registration {
            session: Some(Session {
                access: "synthetic".into(),
                refresh: "rotating".into(),
                expires: 1,
            }),
            ..Default::default()
        };
        registration.save(dir).unwrap();
        assert!(Registration::load(dir).unwrap().session.is_some());
        registration.session = None;
        registration.save(dir).unwrap();
        assert!(Registration::load(dir).unwrap().session.is_none());
    }
}
