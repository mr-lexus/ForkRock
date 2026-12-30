//! Optional external clients. Require approval of the installation and its
//! enterprise policy independently of the patch approval. No login emulation.
use super::{Profile, Request, check_cancel};
use anyhow::{Context, Result, bail, ensure};
use command_group::CommandGroup;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

fn check_program(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute() && path.is_file() && !path.is_symlink(),
        "Нужен абсолютный путь к проверенной программе. Выберите Browse for executable"
    );
    #[cfg(windows)]
    ensure!(
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")),
        "Choose the native .exe file. Windows command scripts are not supported"
    );
    Ok(())
}

pub(super) fn fingerprint(path: &Path) -> Result<String> {
    check_program(path)?;
    let mut digest = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()))
}

pub(super) fn verified_path(
    profile: Profile,
    connection: Option<&super::Connection>,
) -> Result<PathBuf> {
    let name = match profile {
        Profile::Codex => "CODEX",
        Profile::Claude => "CLAUDE",
        _ => bail!("Ожидается профиль CLI"),
    };
    let selected = connection.and_then(|c| c.installation.as_ref());
    let configured = env::var_os(format!("FORKROCK_{name}_BIN")).map(PathBuf::from);
    let path = match selected {
        Some(install) => {
            ensure!(configured.as_ref().is_none_or(|p| p == &install.path), "Путь не совпадает с заданной установкой CLI");
            install.path.clone()
        }
        None => configured.context("Внешний CLI не подключён. Нужна проверенная установка с изоляцией инструментов, см. docs/user/ai.md")?,
    };
    check_program(&path)?;
    let expected = match env::var(format!("FORKROCK_{name}_VERIFIED_SHA256")) {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => selected
            .map(|i| i.verified_sha256.clone())
            .context("Изоляция CLI не проверена. Запрос не отправлен")?,
        Err(_) => bail!("Проверьте SHA-256 заданной установки CLI"),
    };
    ensure!(
        !expected.is_empty(),
        "Сверьте SHA-256 с проверенной сборкой и введите его в Enter trusted SHA-256"
    );
    ensure!(
        expected.eq_ignore_ascii_case(&fingerprint(&path)?),
        "Версия CLI изменилась. Сначала проверьте изоляцию и полномочия"
    );
    if profile == Profile::Claude {
        ensure!(
            env::var("FORKROCK_CLAUDE_COMMERCIAL_TERMS").map_or_else(
                |e| e == env::VarError::NotPresent && selected.is_some_and(|i| i.terms),
                |s| s == "accepted"
            ),
            "Не подтверждены условия запуска Claude Code в продукте"
        );
    }
    let overrides = if profile == Profile::Codex {
        &[
            "CODEX_API_KEY",
            "OPENAI_API_KEY",
            "CODEX_ACCESS_TOKEN",
            "OPENAI_BASE_URL",
            "CODEX_HOME",
        ][..]
    } else {
        &[
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_BASE_URL",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_USE_VERTEX",
            "CLAUDE_CONFIG_DIR",
        ][..]
    };
    if let Some(name) = overrides.iter().find(|k| env::var_os(k).is_some()) {
        bail!("Конфликт авторизации CLI с {name}. Проверьте выбранный профиль и источник оплаты")
    }
    Ok(path)
}

fn run(
    bin: &Path,
    dir: &Path,
    args: &[&str],
    input: &[u8],
    cancel: &AtomicBool,
) -> Result<(String, String)> {
    check_cancel(cancel)?;
    let mut cmd = Command::new(bin);
    cmd.current_dir(dir).args(args).env_clear();
    for name in [
        "HOME",
        "USERPROFILE",
        "PATH",
        "APPDATA",
        "LOCALAPPDATA",
        "SYSTEMROOT",
        "WINDIR",
        "LANG",
        "XDG_CONFIG_HOME",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
    ] {
        if let Some(value) = env::var_os(name) {
            cmd.env(name, value);
        }
    }
    cmd.env("TMP", dir)
        .env("TEMP", dir)
        .env("TMPDIR", dir)
        .env("NO_COLOR", "1");
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .group_spawn()?;
    let mut stdin = child.inner().stdin.take().unwrap();
    let stdout = child.inner().stdout.take().unwrap();
    let stderr = child.inner().stderr.take().unwrap();
    thread::scope(|s| -> Result<(String, String)> {
        let write = s.spawn(move || stdin.write_all(input));
        let capture = |pipe: &mut dyn Read| -> std::io::Result<String> {
            let mut s = String::new();
            pipe.take(1024 * 1024 + 1).read_to_string(&mut s)?;
            Ok(s)
        };
        let out = s.spawn(move || capture(&mut { stdout }));
        let err = s.spawn(move || capture(&mut { stderr }));
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if start.elapsed() > Duration::from_secs(90) || check_cancel(cancel).is_err() {
                let _ = child.kill();
                child.wait()?;
                bail!("Вызов CLI остановлен. Возможен расход лимита");
            }
            thread::sleep(Duration::from_millis(25));
        };
        ensure!(
            status.success(),
            "CLI не завершил запрос. Проверьте вход, политику организации и лимит"
        );
        write.join().unwrap()?;
        let (out, err) = (out.join().unwrap()?, err.join().unwrap()?);
        ensure!(
            out.len() <= 1024 * 1024 && err.len() <= 1024 * 1024,
            "Слишком большой ответ CLI"
        );
        Ok((out, err))
    })
}

fn parse_codex(output: &str) -> Result<String> {
    let mut text = None;
    let mut done = false;
    for line in output.lines() {
        let event: Value =
            serde_json::from_str(line).map_err(|_| anyhow::anyhow!("Неизвестный ответ Codex"))?;
        match event["type"].as_str() {
            Some("turn.completed") => done = true,
            Some("thread.started" | "turn.started") => (),
            Some("item.completed" | "item.started" | "item.updated") => {
                match event["item"]["type"].as_str() {
                    Some("agent_message") if event["type"] == "item.completed" => {
                        text = event["item"]["text"].as_str().map(String::from)
                    }
                    Some("agent_message" | "reasoning") => (),
                    _ => bail!("Codex сообщил о стороннем действии. Проверьте изоляцию CLI"),
                }
            }
            _ => bail!("Ошибка или неизвестное событие Codex"),
        }
    }
    ensure!(done, "Незавершённый ход Codex");
    text.context("Нет сообщения Codex")
}

fn parse_claude(output: &str) -> Result<String> {
    let event: Value = serde_json::from_str(output)
        .map_err(|_| anyhow::anyhow!("Неизвестный ответ Claude Code"))?;
    ensure!(
        event["type"] == "result"
            && event["subtype"] == "success"
            && event["is_error"] == false
            && event["num_turns"] == 1,
        "Незавершённый или неоднозначный ответ Claude Code"
    );
    Ok(event["result"]
        .as_str()
        .context("Нет сообщения Claude Code")?
        .to_owned())
}

pub(super) fn check_login(
    profile: Profile,
    path: &Path,
    dir: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let call = |args: &[&str], input: &[u8]| run(path, dir, args, input, cancel);
    match profile {
        Profile::Codex => {
            let (out, err) = call(&["login", "status"], &[])?;
            ensure!(
                [out.trim(), err.trim()].contains(&"Logged in using ChatGPT"),
                "CLI не подтвердил подписку ChatGPT. Войдите через codex login и повторите проверку"
            );
        }
        Profile::Claude => {
            let (out, _) = call(&["auth", "status"], &[])?;
            let auth: Value = serde_json::from_str(&out)
                .map_err(|_| anyhow::anyhow!("Не подтверждён источник оплаты Claude Code"))?;
            ensure!(
                auth["authMethod"] == "claude.ai" && auth["loggedIn"] == true,
                "CLI не подтвердил подписку Claude. Войдите в Claude Code и повторите проверку"
            );
        }
        _ => bail!("Неверный профиль CLI"),
    }
    Ok(())
}

pub(super) fn generate(request: &Request, cancel: &AtomicBool) -> Result<String> {
    let profile = request.options.profile;
    let verified = || verified_path(profile, request.options.connection.as_ref());
    let path = verified()?;
    let dir = tempfile::tempdir()?;
    check_login(profile, &path, dir.path(), cancel)?;
    let model = &request.options.model;
    let input = request.body["stdin"].as_str().context("Нет запроса")?;
    let call = |args: &[&str], input: &[u8]| run(&path, dir.path(), args, input, cancel);
    match profile {
        Profile::Codex => {
            let args = [
                "exec",
                "--ephemeral",
                "--ignore-user-config",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
                "--json",
                "--disable",
                "shell_tool",
                "--disable",
                "hooks",
                "--disable",
                "apps",
                "--disable",
                "multi_agent",
                "-c",
                "web_search=\"disabled\"",
                "-c",
                "project_doc_max_bytes=0",
                "--model",
                model,
                "-",
            ];
            let (help, _) = call(&["exec", "--help"], &[])?;
            ensure!(
                args.iter()
                    .filter(|s| s.starts_with("--"))
                    .all(|flag| help.contains(flag)),
                "Параметры изоляции Codex недоступны"
            );
            ensure!(
                verified()? == path,
                "Программа CLI изменилась во время проверки"
            );
            let (out, _) = call(&args, input.as_bytes())?;
            parse_codex(&out)
        }
        Profile::Claude => {
            let args = [
                "-p",
                "--safe-mode",
                "--tools",
                "",
                "--strict-mcp-config",
                "--disallowedTools",
                "mcp__*",
                "--no-session-persistence",
                "--output-format",
                "json",
                "--max-turns",
                "1",
                "--model",
                model,
            ];
            let (help, _) = call(&["--help"], &[])?;
            ensure!(
                args.iter()
                    .filter(|s| s.starts_with("--"))
                    .all(|flag| help.contains(flag)),
                "Параметры изоляции Claude Code недоступны"
            );
            ensure!(
                verified()? == path,
                "Программа CLI изменилась во время проверки"
            );
            let (out, _) = call(&args, input.as_bytes())?;
            parse_claude(&out)
        }
        _ => bail!("Неверный профиль CLI"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_success_requires_complete_text_only() {
        let message =
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"summary"}}"#;
        assert!(parse_codex(message).is_err());
        assert_eq!(
            parse_codex(&format!("{message}\n{{\"type\":\"turn.completed\"}}")).unwrap(),
            "summary"
        );
        assert!(
            parse_codex(r#"{"type":"item.started","item":{"type":"command_execution"}}"#).is_err()
        );
        assert_eq!(parse_claude(r#"{"type":"result","subtype":"success","num_turns":1,"is_error":false,"result":"summary"}"#).unwrap(),"summary");
        assert!(parse_claude(r#"{"type":"result","subtype":"success","num_turns":2,"is_error":false,"result":"summary"}"#).is_err());
    }
}
