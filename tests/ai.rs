//! Synthetic input and loopback HTTP only. Never invoke a provider or its CLI.
use forkrock::ai::{generate, preview, workflow};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::{TempDir, tempdir};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = forkrock::git::git(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", dir.join("no-user-config"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn setup() -> TempDir {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    git(dir, &["init", "-b", "main"]);
    for (name, value) in [
        ("user.email", "user@example.test"),
        ("user.name", "Alex"),
        ("core.autocrlf", "false"),
        ("commit.gpgSign", "false"),
        ("core.hooksPath", ".git/no-hooks"),
    ] {
        git(dir, &["config", name, value]);
    }
    fs::write(dir.join("search.rs"), "return body;\n").unwrap();
    git(dir, &["add", "search.rs"]);
    fs::write(dir.join("search.rs"), "return body;\nsetPanelColor();\n").unwrap();
    temp
}

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().copied().map(String::from).collect()
}

fn local(addr: &str) -> Vec<String> {
    args(&[
        "local",
        "--model",
        "synthetic",
        "--endpoint",
        addr,
        "--ticket",
        "PP-418",
        "--local-only",
    ])
}

#[test]
fn preview_is_staged_only_and_rejects_stale_approval() {
    let t = setup();
    let dir = t.path();
    let args = local("http://127.0.0.1:1/v1");
    let previous = fs::read(dir.join(".git/index")).unwrap();
    let initial = preview(dir, &args).unwrap();
    assert!(initial.contains("return body") && initial.contains("PP-418"));
    assert!(!initial.contains("setPanelColor"));
    assert_eq!(previous, fs::read(dir.join(".git/index")).unwrap());
    assert!(generate(dir, &args, &initial, &AtomicBool::new(true)).is_err());
    fs::write(
        dir.join("COMMIT_WORKFLOW.md"),
        "Only return a concise title",
    )
    .unwrap();
    assert!(workflow(dir).unwrap().contains("concise title"));
    assert!(
        generate(dir, &args, &initial, &AtomicBool::new(false))
            .unwrap_err()
            .to_string()
            .contains("Изменились")
    );
    let changed = preview(dir, &args).unwrap();
    git(dir, &["add", "search.rs"]);
    assert!(generate(dir, &args, &changed, &AtomicBool::new(false)).is_err());
    git(dir, &["commit", "-qm", "init"]);
    assert!(preview(dir, &args).is_err());
    let mut amend = args.clone();
    amend.push("--amend".into());
    let v = preview(dir, &amend).unwrap();
    assert!(v.contains("return body") && v.contains("setPanelColor"));
    let base = git(dir, &["rev-parse", "HEAD^{tree}"]);
    fs::write(dir.join("a"), "next commit").unwrap();
    git(dir, &["add", "a"]);
    let after = git(dir, &["write-tree"]);
    let mut trees = args.clone();
    trees.extend(["--trees".into(), base, after]);
    let v = preview(dir, &trees).unwrap();
    assert!(v.contains("next commit") && !v.contains("setPanelColor"));
}

#[test]
fn sensitive_material_never_reaches_the_request() {
    let t = setup();
    let dir = t.path();
    for (name, value) in [
        (".env", "HIDDEN_VALUE"),
        ("another.txt", "password=RED_CAR"),
        ("other.txt", "Bearer EXAMPLE_ONLY"),
        ("binary", "\0data"),
        ("ignore.txt", "manual omit"),
    ] {
        fs::write(dir.join(name), value).unwrap();
        git(dir, &["add", "-f", name]);
    }
    let mut args = local("http://127.0.0.1:1/v1");
    args.extend(["--exclude".into(), "ignore.txt".into()]);
    let v = preview(dir, &args).unwrap();
    for item in [
        "HIDDEN_VALUE",
        "RED_CAR",
        "EXAMPLE_ONLY",
        "manual omit",
        "setPanelColor",
    ] {
        assert!(!v.contains(item), "{item}");
    }
    assert!(v.contains("omitted"));
    fs::write(
        dir.join("COMMIT_WORKFLOW.md"),
        "-----BEGIN OPENSSH PRIVATE KEY-----",
    )
    .unwrap();
    assert!(preview(dir, &args).is_err());
}

#[test]
fn reject_profile_and_address_confusion() {
    let t = setup();
    for endpoint in [
        "https://example.test",
        "http://127.0.0.1@invalid.test",
        "http://user:pass@127.0.0.1",
        "http://127.0.0.1?key=value",
    ] {
        assert!(preview(t.path(), &local(endpoint)).is_err());
    }
    for profile in [
        "compatible",
        "openai",
        "anthropic",
        "chatgpt",
        "codex",
        "claude",
    ] {
        assert!(
            preview(
                t.path(),
                &args(&[profile, "--model", "synthetic", "--local-only"])
            )
            .is_err()
        );
    }
    for profile in ["openai", "anthropic", "chatgpt"] {
        assert!(
            preview(
                t.path(),
                &args(&[
                    profile,
                    "--model",
                    "synthetic",
                    "--endpoint",
                    "https://invalid.test"
                ])
            )
            .is_err()
        );
    }
}

#[cfg(unix)]
#[test]
fn reject_workflow_symlink() {
    let t = setup();
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::os::unix::fs::symlink(outside.path(), t.path().join("COMMIT_WORKFLOW.md")).unwrap();
    assert!(workflow(t.path()).is_err());
}

fn serve(listener: TcpListener, response: &str, stop: Option<&AtomicBool>) {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut socket = loop {
        if let Ok((sock, _)) = listener.accept() {
            break sock;
        }
        assert!(Instant::now() < deadline, "no request");
        thread::sleep(Duration::from_millis(10));
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut reader = BufReader::new(&socket);
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        headers.push_str(&line.to_lowercase());
    }
    assert!(headers.starts_with("post /v1/chat/completions "));
    assert!(!headers.contains("authorization") && !headers.contains("x-api-key"));
    let len = headers
        .lines()
        .find_map(|s| s.strip_prefix("content-length: "))
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let mut data = vec![0; len];
    reader.read_exact(&mut data).unwrap();
    let obj: serde_json::Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(obj["model"], "synthetic");
    assert!(obj.get("tools").is_none());
    let prompt = obj["messages"][1]["content"].as_str().unwrap();
    assert!(prompt.contains("return body") && !prompt.contains("setPanelColor"));
    if let Some(flag) = stop {
        flag.store(true, Ordering::Release);
        let mut buf = [0];
        let disconnected = socket.read(&mut buf);
        assert!(
            matches!(disconnected, Ok(0))
                || disconnected.is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionReset)
        );
        return;
    }
    socket.write_all(response.as_bytes()).unwrap();
}

fn reply(text: &str) -> String {
    let body = serde_json::json!({"choices":[{"finish_reason":"stop","message":{"content":text}}]})
        .to_string();
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn loopback_only_one_post_cancel_and_never_redirect() {
    let t = setup();
    let dir = t.path();
    let second = TcpListener::bind("127.0.0.1:0").unwrap();
    second.set_nonblocking(true).unwrap();
    let redirect = format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{}/v1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        second.local_addr().unwrap()
    );
    for (response, expected, stop) in [
        (reply("fix: search body"), true, false),
        (reply("NEEDS_CONTEXT"), false, false),
        (reply("\u{1b}[7mtest"), false, false),
        (redirect, false, false),
        (
            "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .into(),
            false,
            false,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 999\r\nConnection: close\r\n\r\npartial".into(),
            false,
            false,
        ),
        (String::new(), false, true),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let args = local(&format!("http://{}/v1", listener.local_addr().unwrap()));
        let flag = AtomicBool::new(false);
        let approved = preview(dir, &args).unwrap();
        thread::scope(|s| {
            s.spawn(|| serve(listener, &response, stop.then_some(&flag)));
            let result = generate(dir, &args, &approved, &flag);
            if expected {
                assert_eq!(result.unwrap(), "fix: search body");
            } else {
                assert!(result.is_err());
            }
        });
    }
    assert!(
        second
            .accept()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
    );
}
