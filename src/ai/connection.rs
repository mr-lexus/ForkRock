//! Explicit TUI profiles. Only non-secret settings may be serialized.
use super::*;
use crate::{projects, repository::Repo};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeySource {
    #[default]
    Environment,
    Session,
    Vault,
    Anonymous,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installation {
    pub path: PathBuf,
    pub verified_sha256: String,
    pub terms: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    pub profile: Profile,
    pub model: String,
    pub endpoint: String,
    pub source: KeySource,
    pub installation: Option<Installation>,
}

impl Profile {
    pub const ALL: [Self; 7] = [
        Self::ChatGpt,
        Self::Codex,
        Self::Claude,
        Self::OpenAi,
        Self::Anthropic,
        Self::Compatible,
        Self::Local,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code CLI",
            Self::Codex => "Codex CLI",
            Self::ChatGpt => "ChatGPT",
            Self::OpenAi => "OpenAI API",
            Self::Anthropic => "Anthropic API",
            Self::Compatible => "Compatible API",
            Self::Local => "Local model",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::ChatGpt => "chatgpt",
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
            Self::Compatible => "compatible",
            Self::Local => "local",
        }
    }

    fn key_var(self) -> Option<&'static str> {
        match self {
            Self::OpenAi => Some("OPENAI_API_KEY"),
            Self::Anthropic => Some("ANTHROPIC_API_KEY"),
            Self::Compatible => Some("FORKROCK_AI_KEY"),
            _ => None,
        }
    }

    pub fn uses_api(self) -> bool {
        self.key_var().is_some()
    }

    pub fn has_environment_key(self) -> bool {
        self.key_var()
            .is_some_and(|var| env::var(var).is_ok_and(|s| !s.trim().is_empty()))
    }

    pub fn allowed(self) -> bool {
        self == Self::Local || env::var_os("FORKROCK_AI_LOCAL_ONLY").is_none()
    }

    pub fn detect(self, repo: &Repo) -> Option<PathBuf> {
        let name = match self {
            Self::Claude => "FORKROCK_CLAUDE_BIN",
            Self::Codex => "FORKROCK_CODEX_BIN",
            _ => return None,
        };
        let bin = env::var(name).unwrap_or_else(|_| self.id().into());
        let path = projects::program(repo, &bin).ok()?;
        if Path::new(&bin).is_absolute() {
            Some(path)
        } else {
            path.canonicalize().ok()
        }
    }
}

impl Connection {
    pub fn new(profile: Profile, repo: &Repo) -> Self {
        let endpoint = match profile {
            Profile::Local => "http://127.0.0.1:11434/v1".to_string(),
            Profile::Compatible => env::var("FORKROCK_AI_ENDPOINT").unwrap_or_default(),
            _ => String::new(),
        };
        let mut c = Self {
            profile,
            model: env::var("FORKROCK_AI_MODEL")
                .ok()
                .filter(|s| valid_model(s))
                .unwrap_or_default(),
            endpoint,
            source: if profile == Profile::Compatible && !profile.has_environment_key() {
                KeySource::Anonymous
            } else {
                KeySource::Environment
            },
            installation: if matches!(profile, Profile::Codex | Profile::Claude) {
                Some(Installation {
                    path: profile.detect(repo).unwrap_or_default(),
                    ..Default::default()
                })
            } else {
                None
            },
        };
        if profile == Profile::Compatible && c.key_id().is_err() {
            c.endpoint.clear();
        }
        c
    }

    pub fn args(&self) -> Vec<String> {
        let mut a = vec![
            self.profile.id().into(),
            "--model".into(),
            self.model.clone(),
        ];
        if matches!(self.profile, Profile::Local | Profile::Compatible) {
            a.extend(["--endpoint".into(), self.endpoint.clone()]);
        }
        a
    }

    pub fn billing(&self) -> &'static str {
        match self.profile {
            Profile::Local => "Local server · verify that the model runs locally",
            Profile::Compatible => "Compatible API · operator billing",
            Profile::OpenAi => "OpenAI API · separate API billing",
            Profile::Anthropic => "Anthropic API · Claude Console billing",
            Profile::ChatGpt => "ChatGPT · plan or credits",
            Profile::Codex => "Codex CLI · ChatGPT plan or credits",
            Profile::Claude => "Claude Code CLI · Claude.ai plan",
        }
    }

    /// Display the local file digest for comparison only. This does not grant trust.
    pub fn cli_fingerprint(&self, root: &Path) -> Result<String> {
        let path = &self.installation.as_ref().context("Select a CLI")?.path;
        ensure!(
            path.is_file()
                && path.is_absolute()
                && !path.canonicalize()?.starts_with(root.canonicalize()?),
            "Choose a CLI executable outside the project"
        );
        cli::fingerprint(path)
    }

    pub fn check_cli_login(&self, root: &Path, cancel: &AtomicBool) -> Result<()> {
        ensure!(
            matches!(self.profile, Profile::Codex | Profile::Claude),
            "Select a CLI"
        );
        let mut probe = self.clone();
        probe.model = "check".into();
        let options = validated_options(root, &probe.args(), Some(&probe))?;
        let dir = tempfile::tempdir()?;
        cli::check_login(
            self.profile,
            Path::new(&options.address),
            dir.path(),
            cancel,
        )
    }

    pub fn validate(&self, root: &Path) -> Result<()> {
        ensure!(
            valid_model(&self.model),
            "Choose a model or enter a valid model ID"
        );
        validated_options(root, &self.args(), Some(self))?;
        if self.profile == Profile::ChatGpt {
            account::registration_id().context("Sign in with ChatGPT first")?;
        }
        Ok(())
    }

    /// Fetch only when the user asks for the provider's catalog. The connection
    /// must pass the same endpoint, key and local-only checks as generation.
    pub fn list_models(&self, key: Option<String>, cancel: &AtomicBool) -> Result<Vec<String>> {
        check_cancel(cancel)?;
        ensure!(
            !matches!(self.profile, Profile::Codex | Profile::Claude),
            "Enter a model ID from your CLI"
        );
        let mut probe = self.clone();
        probe.model = "check".into();
        let options = Options::parse(&probe.args(), Some(&probe))?;
        let auth = match self.profile {
            Profile::ChatGpt => Some(account::token(
                &account::registration_id().context("Sign in with ChatGPT first")?,
            )?),
            Profile::Local => None,
            _ => self.authorize(key)?,
        };
        transport::list_models(&options, auth, cancel)
    }

    // A compatible server never inherits a key from a different destination.
    pub fn key_id(&self) -> Result<String> {
        ensure!(
            self.profile.uses_api() && self.profile.allowed(),
            "API keys disabled for this profile"
        );
        if self.profile == Profile::Compatible {
            let mut probe = self.clone();
            probe.source = KeySource::Session;
            probe.model = "check".into();
            Options::parse(&probe.args(), Some(&probe))?;
        }
        Ok(format!(
            "{}-{}",
            self.profile.id(),
            hash(self.endpoint.as_bytes())
        ))
    }

    pub fn authorize(&self, supplied: Option<String>) -> Result<Option<String>> {
        ensure!(self.profile.allowed(), "Only local models are allowed");
        let key = match self.source {
            KeySource::Anonymous if self.profile == Profile::Compatible => return Ok(None),
            KeySource::Anonymous => bail!("This provider requires an API key"),
            KeySource::Environment => {
                let name = self
                    .profile
                    .key_var()
                    .context("This profile does not use keys")?;
                env::var(name).context("Add an API key in Settings → AI")?
            }
            KeySource::Session | KeySource::Vault => {
                supplied.context("Enter the API key in Settings → AI")?
            }
        };
        ensure!(
            !key.is_empty() && key.bytes().all(|b| b.is_ascii_graphic()),
            "Invalid API key"
        );
        Ok(Some(key))
    }

    /// The caller must explicitly approve this separate, potentially billed test.
    /// No workflow, index, file name or repository context is read into the request.
    pub fn test_model(&self, root: &Path, key: Option<String>, cancel: &AtomicBool) -> Result<()> {
        let options = validated_options(root, &self.args(), Some(self))?;
        let body = options.request("Reply only with OK.", &json!({"test":"OK"}));
        let account = if self.profile == Profile::ChatGpt {
            Some(account::registration_id()?)
        } else {
            None
        };
        let req = Request {
            options,
            body,
            account,
            preview: String::new(),
        };
        let result = match self.profile {
            Profile::Claude | Profile::Codex => cli::generate(&req, cancel)?,
            _ => transport::generate(&req, cancel, key)?,
        };
        ensure!(
            !result.trim().is_empty(),
            "Model returned an empty response"
        );
        Ok(())
    }
}
