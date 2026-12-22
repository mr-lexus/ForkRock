//! Run exactly the program the user approved. Never construct a shell command.
use super::display;
use anyhow::{Context, Result, ensure};
use command_group::CommandGroup;
use std::{
    env,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub(super) struct Probe {
    pub code: Option<i32>,
    pub reason: String,
    pub output: String,
}

pub(super) struct Test<'a> {
    args: &'a [String],
    executable: PathBuf,
    timeout: Duration,
}

// Do not let a historical checkout supply an executable for a bare program name.
// Relative names are allowed only when the user explicitly names a path.
fn program(arg: &str, cwd: &Path) -> Result<PathBuf> {
    let path = Path::new(arg);
    let explicit = path.is_absolute() || path.components().count() > 1;
    let dirs = if explicit {
        vec![cwd.to_owned()]
    } else {
        env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .filter(|dir| dir.is_absolute() && !dir.starts_with(cwd))
            .collect::<Vec<_>>()
    };
    for dir in dirs {
        let exe = dir.join(path);
        #[cfg(windows)]
        let exe = match exe.extension().and_then(|e| e.to_str()) {
            Some(ext) if ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("com") => exe,
            _ => PathBuf::from(format!("{}.exe", exe.display())),
        };
        if exe.is_file() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if exe.metadata()?.permissions().mode() & 0o111 == 0 {
                    continue;
                }
            }
            if explicit || !exe.canonicalize()?.starts_with(cwd.canonicalize()?) {
                return Ok(exe);
            }
        }
    }
    anyhow::bail!("Cannot find test program in absolute PATH entries or at the specified path")
}

impl<'a> Test<'a> {
    pub fn parse(args: &'a [String], cwd: &Path) -> Result<Self> {
        let (seconds, args) = match args {
            [flag, value, rest @ ..] if flag == "--timeout" => (value.parse()?, rest),
            _ => (300, args),
        };
        ensure!(
            (1..=86400).contains(&seconds),
            "Timeout must be 1..86400 seconds"
        );
        ensure!(
            args.first().is_some_and(|p| !p.is_empty()),
            "Expected PROGRAM [ARGS...]"
        );
        #[cfg(windows)]
        ensure!(
            !matches!(
                args[0].to_ascii_lowercase().rsplit('.').next(),
                Some("bat" | "cmd")
            ),
            "Use an explicit interpreter for batch files"
        );
        Ok(Self {
            executable: program(&args[0], cwd)?,
            args,
            timeout: Duration::from_secs(seconds),
        })
    }

    pub fn run(&self, cwd: &Path, cancel: &AtomicBool) -> Result<Probe> {
        let mut cmd = Command::new(&self.executable);
        cmd.args(&self.args[1..])
            .current_dir(cwd)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for key in [
            "PATH",
            "HOME",
            "USERPROFILE",
            "SystemRoot",
            "TEMP",
            "TMP",
            "TMPDIR",
            "LANG",
            "LC_ALL",
            "PATHEXT",
            "LOCALAPPDATA",
            "APPDATA",
            "CARGO_HOME",
            "RUSTUP_HOME",
        ] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        let start = Instant::now();
        if cancel.load(Ordering::Acquire) {
            return Ok(Probe {
                code: None,
                reason: "Cancelled before test".into(),
                output: String::new(),
            });
        }
        let mut group = cmd.group();
        #[cfg(windows)]
        group.kill_on_drop(true);
        let mut child = match group.spawn() {
            Ok(child) => child,
            Err(e) => {
                return Ok(Probe {
                    code: None,
                    reason: format!("Cannot start test: {e}"),
                    output: String::new(),
                });
            }
        };
        let out = drain(child.inner().stdout.take().context("Missing stdout pipe")?);
        let err = drain(child.inner().stderr.take().context("Missing stderr pipe")?);
        let (code, reason) = loop {
            if let Some(status) = child.try_wait()? {
                break (status.code(), format!("{status}"));
            }
            let stop = cancel.load(Ordering::Acquire);
            if stop || start.elapsed() >= self.timeout {
                child.kill().context("Could not stop test process group")?;
                let deadline = Instant::now() + Duration::from_secs(5);
                while child.try_wait()?.is_none() {
                    ensure!(Instant::now() < deadline, "Could not verify termination");
                    thread::sleep(Duration::from_millis(25));
                }
                break (
                    None,
                    if stop { "Cancelled" } else { "Timed out" }.to_owned(),
                );
            }
            thread::sleep(Duration::from_millis(25));
        };
        // A descendant can outlive its parent and keep the pipes open.
        let deadline = Instant::now() + Duration::from_secs(2);
        while !out.is_finished() || !err.is_finished() {
            if Instant::now() >= deadline {
                child
                    .kill()
                    .context("A test descendant still holds an output pipe")?;
                anyhow::bail!("Output pipe left open. Verify test termination before recovery");
            }
            thread::sleep(Duration::from_millis(10));
        }
        let stdout = out
            .join()
            .map_err(|_| anyhow::anyhow!("stdout reader stopped"))??;
        let stderr = err
            .join()
            .map_err(|_| anyhow::anyhow!("stderr reader stopped"))??;
        Ok(Probe {
            code,
            reason,
            output: format!("{stdout}\n{stderr}"),
        })
    }
}

// Drain both pipes concurrently even after reaching the display limit.
fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<io::Result<String>> {
    thread::spawn(move || {
        const LIMIT: usize = 32 * 1024;
        let mut bytes = Vec::new();
        (&mut pipe).take(LIMIT as u64).read_to_end(&mut bytes)?;
        let mut output = display(&bytes);
        if io::copy(&mut pipe, &mut io::sink())? > 0 {
            output.push_str("\n[output truncated]");
        }
        Ok(output)
    })
}
