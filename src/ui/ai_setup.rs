//! Connection settings are application-wide. API secrets never enter command
//! arguments, menu actions, serialized preferences or review text.
use super::*;
use ai::{Connection, KeySource, Profile as Provider};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Model,
    Endpoint,
    Key,
    Program,
    Digest,
}
impl Field {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Model => "Model ID",
            Self::Endpoint => "Server URL · no credentials",
            Self::Key => "API key · hidden",
            Self::Program => "Absolute path to the CLI executable",
            Self::Digest => "SHA-256 of independently verified CLI",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    Menu,
    Profiles,
    Select(Provider),
    Edit(Field),
    Browse,
    Details,
    Remember,
    Source(KeySource),
    Terms,
    Login,
    AccountStatus,
    CheckLogin,
    InspectCli,
    Logout,
    Models,
    LoadModels,
    PickModel(usize),
    Test,
    RunTest,
    Stop,
    Save,
    Generate,
    Forget,
    Remove,
}

enum Check {
    Status(String),
    Models(Vec<String>),
}

#[derive(Default)]
pub(super) struct Setup {
    editing: Option<Connection>,
    keys: BTreeMap<String, String>,
    remember: bool,
    task: Option<Task<Check>>,
    models: Vec<String>,
    status: String,
}

#[cfg(not(test))]
fn vault(id: &str) -> Result<keyring::Entry> {
    ensure!(
        cfg!(any(windows, target_os = "macos", target_os = "linux")),
        "No system store · re-enter key for this session"
    );
    keyring::Entry::new("ForkRock.AI", id)
        .map_err(|_| anyhow::anyhow!("Store unavailable · re-enter key for this session"))
}

// Unit tests must never open the user's credential store.
#[cfg(test)]
fn vault(id: &str) -> Result<std::rc::Rc<keyring::Entry>> {
    thread_local! {
        static ENTRIES: std::cell::RefCell<BTreeMap<String,std::rc::Rc<keyring::Entry>>> = Default::default();
    }
    ENTRIES.with_borrow_mut(|entries| {
        if let Some(entry) = entries.get(id) {
            return Ok(entry.clone());
        }
        let credential =
            keyring::mock::default_credential_builder().build(None, "ForkRock.AI", id)?;
        let entry = std::rc::Rc::new(keyring::Entry::new_with_credential(credential));
        entries.insert(id.into(), entry.clone());
        Ok(entry)
    })
}

impl Drop for Setup {
    fn drop(&mut self) {
        if let Some(job) = self.task.take() {
            job.cancel.store(true, Ordering::Release);
            let _ = job.rx.recv_timeout(Duration::from_secs(2));
        }
    }
}

impl Setup {
    pub(super) fn checking(&self) -> bool {
        self.task.is_some()
    }

    pub(super) fn key(&self, c: &Connection) -> Result<Option<String>> {
        if !c.profile.uses_api() {
            return Ok(None);
        }
        match c.source {
            KeySource::Session => Ok(Some(
                self.keys
                    .get(&c.key_id()?)
                    .context("Session ended · enter your API key again")?
                    .clone(),
            )),
            KeySource::Vault => Ok(Some(vault(&c.key_id()?)?.get_password().map_err(|_| {
                anyhow::anyhow!(
                    "Saved key unavailable · unlock your system store or enter a session key"
                )
            })?)),
            _ => Ok(None),
        }
    }

    fn set_key(&mut self, value: String) -> Result<()> {
        let c = self.editing.as_mut().context("Select a provider first")?;
        let id = c.key_id()?;
        ensure!(
            !value.is_empty() && value.bytes().all(|b| b.is_ascii_graphic()),
            "Enter a key without spaces or line breaks"
        );
        if self.remember {
            vault(&id)?.set_password(&value).map_err(|_| {
                anyhow::anyhow!("Store unavailable · re-enter key for this session")
            })?;
            self.keys.remove(&id);
            c.source = KeySource::Vault;
        } else {
            self.keys.insert(id, value);
            c.source = KeySource::Session;
        }
        Ok(())
    }

    fn validate(&self, c: &Connection, repo: &Repo) -> Result<()> {
        c.validate(&repo.root)?;
        if c.profile.uses_api() {
            c.authorize(self.key(c)?)?;
        }
        Ok(())
    }

    // Opening Settings must not touch the credential store or launch any CLI.
    fn next_step(&self, c: &Connection) -> &'static str {
        if let Some(i) = &c.installation {
            if !i.path.is_file() {
                return if cfg!(windows) {
                    "Locate the native .exe outside the project. A .cmd launcher cannot be used."
                } else {
                    "Browse for the installed CLI outside the project."
                };
            }
            let managed = match c.profile {
                Provider::Codex => "FORKROCK_CODEX_VERIFIED_SHA256",
                _ => "FORKROCK_CLAUDE_VERIFIED_SHA256",
            };
            if i.verified_sha256.is_empty() && std::env::var_os(managed).is_none() {
                return "CLI found. Compare its SHA-256 with an independently verified build before entering the trusted value.";
            }
            if c.profile == Provider::Claude
                && !i.terms
                && std::env::var_os("FORKROCK_CLAUDE_COMMERCIAL_TERMS").is_none()
            {
                return "Review the Claude Code terms and confirm only if accepted.";
            }
            return "Check CLI sign-in, then enter the model ID shown by your CLI.";
        }
        if c.profile == Provider::Compatible && c.endpoint.is_empty() {
            return "Enter your HTTPS server URL, then choose a key source if required.";
        }
        if c.profile == Provider::ChatGpt {
            return "Check your ChatGPT session or sign in, then choose a model.";
        }
        if c.profile.uses_api() {
            match c.source {
                KeySource::Environment if !c.profile.has_environment_key() => {
                    return "Enter an API key for this session or choose a saved key.";
                }
                KeySource::Session if !c.key_id().is_ok_and(|id| self.keys.contains_key(&id)) => {
                    return "Session key missing. Enter your API key again or choose a saved key.";
                }
                _ => {}
            }
        }
        if c.model.is_empty() {
            "Choose a model from the server or enter its ID manually."
        } else {
            "Model access not checked. Test the model or save without sending a request."
        }
    }
}

fn item(label: impl Into<String>, action: Command) -> (String, Action) {
    (label.into(), Action::Ai(action))
}

fn program_status(c: &Connection) -> &'static str {
    match c.installation.as_ref() {
        Some(i) if i.path.is_file() => "Found · check setup",
        _ => "Locate CLI",
    }
}

impl App {
    pub(super) fn ai_menu(&mut self) -> Result<()> {
        if self.editor.as_ref().is_some_and(|e| e.mode == Mode::Draft) {
            self.save_editor(false)?;
        }
        if self.setup.task.is_some() {
            self.ai_details();
            return Ok(());
        }
        let mut actions = Vec::new();
        if self.ai_task.is_some() {
            actions.push(("Stop generation".into(), Action::Command("stop-ai".into())));
        } else if self.suggestion.is_some() {
            for (label, cmd) in [
                ("Compare with saved draft", "proposal"),
                ("Edit proposed message", "apply-ai"),
                ("Use title only", "ai-title"),
                ("Use body only", "ai-body"),
                ("Append to draft", "append-ai"),
                ("Dismiss suggestion", "drop-ai"),
            ] {
                actions.push((label.into(), Action::Command(cmd.into())));
            }
        } else if let Some(c) = self
            .preferences
            .global
            .ai
            .as_ref()
            .filter(|c| c.profile.allowed())
        {
            actions.push(item(
                format!(
                    "Generate from Git index · {} / {}",
                    c.profile.name(),
                    plain_text(&c.model)
                ),
                Command::Generate,
            ));
        } else {
            return self.ai_action(Command::Profiles);
        }
        actions.push(item("Connections & models…", Command::Profiles));
        actions.push((
            "Review commit rules".into(),
            Action::Command("workflow".into()),
        ));
        actions.push(("AI guide".into(), Action::Help(help::Topic::Ai)));
        self.menu("AI · commit message", actions);
        Ok(())
    }

    fn ai_profiles(&mut self) {
        let mut items = Vec::new();
        for p in Provider::ALL {
            if !p.allowed() {
                continue;
            }
            let active = self
                .preferences
                .global
                .ai
                .as_ref()
                .is_some_and(|c| c.profile == p);
            let state = if active {
                "Saved profile"
            } else {
                match p {
                    Provider::Claude | Provider::Codex => {
                        program_status(&Connection::new(p, &self.ws.repo))
                    }
                    Provider::ChatGpt => "Browser sign-in",
                    Provider::Local => "On this computer",
                    Provider::Compatible => "HTTPS · optional key",
                    _ if p.has_environment_key() => "Key in environment",
                    _ => "Add your API key",
                }
            };
            items.push(item(
                format!(
                    "{}{} \t{state} ›",
                    if active { "[x] " } else { "" },
                    p.name()
                ),
                Command::Select(p),
            ));
        }
        self.menu(
            if Provider::OpenAi.allowed() {
                "Settings · AI connections"
            } else {
                "AI · local models only"
            },
            items,
        );
    }

    // Selecting a file never approves or runs it. Changing it clears the trusted digest.
    pub(super) fn choose_cli_path(&mut self, path: std::path::PathBuf) -> Result<()> {
        if path.is_file() {
            return self.ai_input(
                Field::Program,
                Some(path.to_str().context("Use a UTF-8 path")?.to_owned()),
            );
        }
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&path)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            let file = entry.path();
            let name = plain_text(&entry.file_name().to_string_lossy());
            if ty.is_dir() {
                files.push((format!("{name}/"), Action::AiPath(file)));
            } else if ty.is_file()
                && (!cfg!(windows)
                    || file
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")))
            {
                files.push((name, Action::AiPath(file)));
            }
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let mut items = Vec::new();
        if let Some(parent) = path.parent() {
            items.push(("../".into(), Action::AiPath(parent.to_owned())));
        }
        items.extend(files);
        self.ai_details();
        let parent = self.menu.take();
        self.menu(plain_text(&path.to_string_lossy()), items);
        self.menu.as_mut().unwrap().parent = parent.map(Box::new);
        Ok(())
    }

    fn ai_details(&mut self) {
        let Some(c) = &self.setup.editing else {
            return self.ai_profiles();
        };
        let mut items = Vec::new();
        let field = |name: &str, value: &str, field| {
            item(
                format!(
                    "{name} · {} ›",
                    if value.is_empty() {
                        "Set up".into()
                    } else {
                        plain_text(value)
                    }
                ),
                Command::Edit(field),
            )
        };
        if self.setup.task.is_some() {
            items.push(item("Cancel check", Command::Stop));
        } else {
            if let Some(i) = &c.installation {
                items.push(field("Program", &i.path.to_string_lossy(), Field::Program));
                items.push(item("Browse for executable…", Command::Browse));
                items.push(item("Show SHA-256 · read file only", Command::InspectCli));
                items.push(item(
                    if i.verified_sha256.is_empty() {
                        "Enter trusted SHA-256…"
                    } else {
                        "Trusted SHA-256 entered · change…"
                    },
                    Command::Edit(Field::Digest),
                ));
                if c.profile == Provider::Claude {
                    items.push(item(
                        format!(
                            "[{}] Claude Code usage terms accepted",
                            if i.terms { "x" } else { " " }
                        ),
                        Command::Terms,
                    ));
                }
                items.push((
                    "How to verify the CLI and sign in".into(),
                    Action::Help(help::Topic::Ai),
                ));
                items.push(item(
                    "Check CLI sign-in · account only",
                    Command::CheckLogin,
                ));
            }
            if c.profile == Provider::ChatGpt {
                items.push(item("Check ChatGPT session", Command::AccountStatus));
                items.push(item("Sign in with ChatGPT in your browser", Command::Login));
                items.push(item("Sign out of ChatGPT", Command::Logout));
            }
            if matches!(c.profile, Provider::Compatible | Provider::Local) {
                items.push(field("Server", &c.endpoint, Field::Endpoint));
            }
            if c.profile.uses_api() {
                let key = match c.source {
                    KeySource::Vault => "System store",
                    KeySource::Session
                        if c.key_id().is_ok_and(|id| self.setup.keys.contains_key(&id)) =>
                    {
                        "This session"
                    }
                    KeySource::Environment if c.profile.has_environment_key() => "Environment",
                    KeySource::Anonymous => "No key",
                    _ => "Add key",
                };
                items.push(item(
                    format!("API key (BYOK) · {key} ›"),
                    Command::Edit(Field::Key),
                ));
                items.push(item(
                    format!(
                        "[{}] Save next key in system store",
                        if self.setup.remember { "x" } else { " " }
                    ),
                    Command::Remember,
                ));
                if c.profile.has_environment_key() {
                    items.push(item(
                        "Use key from environment",
                        Command::Source(KeySource::Environment),
                    ));
                }
                if c.profile == Provider::Compatible {
                    items.push(item(
                        "Use without a key",
                        Command::Source(KeySource::Anonymous),
                    ));
                }
                if c.source != KeySource::Vault {
                    items.push(item("Use saved key", Command::Source(KeySource::Vault)));
                } else {
                    items.push(item("Forget saved key…", Command::Forget));
                }
            }
            items.push(field("Model", &c.model, Field::Model));
            if c.installation.is_none() {
                items.push(item("Choose a model from server…", Command::Models));
            }
            items.push(item("Test model · no project data…", Command::Test));
            items.push(item(
                "Save & use this connection · all projects",
                Command::Save,
            ));
            if c.installation.is_none() {
                items.push(("AI guide".into(), Action::Help(help::Topic::Ai)));
            }
            items.push(item("Back to providers", Command::Profiles));
        }
        let status = if self.setup.status.is_empty() {
            self.setup.next_step(c)
        } else {
            &self.setup.status
        };
        if !status.is_empty() {
            let width = usize::from(self.areas.tabs.width).clamp(25, 90) - 12;
            for (_, range) in draw::wrap_rows(status, width).into_iter().rev() {
                items.insert(
                    1,
                    (
                        plain_text(&status[range]),
                        Action::Unavailable("Review connection settings"),
                    ),
                );
            }
        }
        self.menu(c.billing(), items);
    }

    pub(super) fn ai_input(&mut self, field: Field, value: Option<String>) -> Result<()> {
        if let Some(text) = value {
            let value = text.trim();
            let c = self.setup.editing.as_mut().context("Reopen AI settings")?;
            self.setup.status.clear();
            match field {
                Field::Model => c.model = value.to_owned(),
                Field::Endpoint => {
                    if value != c.endpoint {
                        let mut probe = c.clone();
                        probe.model = "check".into();
                        probe.endpoint = value.to_owned();
                        probe.source = KeySource::Session;
                        if let Err(e) = probe.validate(&self.ws.repo.root) {
                            self.setup.status = format!("{e:#}");
                            self.ai_details();
                            return Ok(());
                        }
                        c.endpoint = value.to_owned();
                        if c.profile == Provider::Compatible {
                            c.source = KeySource::Anonymous;
                        }
                    }
                }
                Field::Program => {
                    let i = c.installation.as_mut().context("Select a CLI")?;
                    if i.path != std::path::Path::new(value) {
                        i.path = value.into();
                        i.verified_sha256.clear();
                    }
                }
                Field::Digest => {
                    let install = c.installation.as_mut().context("Select a CLI")?;
                    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                        install.verified_sha256.clear();
                        self.setup.status = "Use the 64 hex digits of the verified version".into();
                    } else {
                        install.verified_sha256 = value.into();
                    }
                }
                Field::Key => {
                    if let Err(e) = self.setup.set_key(value.into()) {
                        self.setup.status = format!("{e:#}");
                        self.setup.remember = false;
                    }
                }
            }
        }
        self.ai_details();
        Ok(())
    }

    pub(super) fn ai_action(&mut self, cmd: Command) -> Result<()> {
        use self::Command::*;
        let result = self.apply_ai_action(cmd);
        if let Err(e) = result {
            if matches!(
                cmd,
                Generate
                    | Save
                    | RunTest
                    | Remove
                    | Test
                    | Browse
                    | AccountStatus
                    | Models
                    | LoadModels
                    | InspectCli
            ) && self.setup.editing.is_some()
            {
                self.setup.status = format!("{e:#}");
                self.ai_details();
                return Ok(());
            }
            return Err(e);
        }
        Ok(())
    }

    fn apply_ai_action(&mut self, cmd: Command) -> Result<()> {
        use self::Command::*;
        match cmd {
            Menu => return self.ai_menu(),
            Profiles => {
                if self.setup.task.is_some() {
                    self.ai_details()
                } else {
                    self.ai_profiles()
                }
                return Ok(());
            }
            Select(p) => {
                ensure!(p.allowed(), "Local models only");
                let c = self
                    .preferences
                    .global
                    .ai
                    .as_ref()
                    .filter(|c| c.profile == p)
                    .cloned()
                    .unwrap_or_else(|| Connection::new(p, &self.ws.repo));
                self.setup.status.clear();
                self.setup.models.clear();
                self.setup.remember = false;
                self.setup.editing = Some(c);
                self.ai_details();
                return Ok(());
            }
            Stop => {
                if let Some(job) = &self.setup.task {
                    job.cancel.store(true, Ordering::Release);
                }
                self.setup.status = "Stopping…".into();
                self.ai_details();
                return Ok(());
            }
            Generate => {
                self.setup.editing = self.preferences.global.ai.clone();
            }
            _ => {}
        }
        let c = self.setup.editing.as_mut().context("Select a provider")?;
        ensure!(c.profile.allowed(), "Local models only");
        self.setup.status.clear();
        match cmd {
            Edit(f) => {
                let text = match f {
                    Field::Model => c.model.clone(),
                    Field::Endpoint => c.endpoint.clone(),
                    Field::Key | Field::Digest => String::new(),
                    Field::Program => c
                        .installation
                        .as_ref()
                        .context("Select a CLI")?
                        .path
                        .to_string_lossy()
                        .into_owned(),
                };
                self.open_editor(Mode::Ai(f), text);
                return Ok(());
            }
            Details => {}
            Browse => {
                let path = c
                    .installation
                    .as_ref()
                    .context("Select a CLI")?
                    .path
                    .clone();
                let directory = if path.is_dir() {
                    path
                } else {
                    path.parent()
                        .filter(|dir| dir.is_dir())
                        .map(ToOwned::to_owned)
                        .or_else(dirs::home_dir)
                        .context("Enter the full path to the executable")?
                };
                return self.choose_cli_path(directory);
            }
            Remember => self.setup.remember = !self.setup.remember,
            Source(source) => {
                c.source = source;
                self.setup.remember = false;
            }
            Terms => {
                let install = c.installation.as_mut().context("Select Claude Code")?;
                install.terms = !install.terms;
            }
            AccountStatus => self.setup.status = ai::account("status")?,
            InspectCli => {
                let root = self.ws.repo.root.clone();
                let c = c.clone();
                self.setup.status = "Reading CLI file…".into();
                self.setup.task = Some(Task::start(false, move |_| {
                    let digest = c.cli_fingerprint(&root)?;
                    Ok(Check::Status(format!(
                        "SHA-256 · {digest}\nCompare with an independently verified build. No trust granted."
                    )))
                }));
            }
            CheckLogin => {
                let root = self.ws.repo.root.clone();
                let c = c.clone();
                self.setup.status = "Checking CLI sign-in…".into();
                self.setup.task = Some(Task::start(false, move |cancel| {
                    c.check_cli_login(&root, cancel)?;
                    Ok(Check::Status("Signed in · model access not checked. Enter the model ID shown by your CLI, then test it.".into()))
                }));
            }
            Login | Logout => {
                let repo = self.ws.repo.clone();
                self.setup.status = if matches!(cmd, Login) {
                    "Complete sign-in in your browser"
                } else {
                    "Signing out…"
                }
                .into();
                self.setup.task = Some(Task::start(false, move |cancel| {
                    let result = if matches!(cmd, Login) {
                        ai::login_in_browser(&repo, cancel)
                    } else {
                        ai::account("logout")
                    }?;
                    Ok(Check::Status(result))
                }));
            }
            Forget => {
                self.menu(
                    "Remove key from system store?",
                    vec![
                        item("Keep key", Source(KeySource::Vault)),
                        item("Remove key", Remove),
                    ],
                );
                return Ok(());
            }
            Remove => {
                vault(&c.key_id()?)?
                    .delete_credential()
                    .map_err(|_| anyhow::anyhow!("Could not remove saved key"))?;
                c.source = KeySource::Session;
            }
            Models | Test => {
                let c = c.clone();
                let listing = matches!(cmd, Models);
                if listing {
                    ensure!(c.installation.is_none(), "Enter the model ID from your CLI");
                    if c.profile == Provider::Compatible {
                        c.key_id().context("Enter an HTTPS server URL first")?;
                    }
                } else {
                    self.setup.validate(&c, &self.ws.repo)?;
                }
                let target = if c.endpoint.is_empty() {
                    c.profile.name()
                } else {
                    &c.endpoint
                };
                self.menu(
                    if listing {
                        "Request model list · no project data"
                    } else {
                        "Test model · may use credits"
                    },
                    vec![
                        item("Cancel", Details),
                        if listing {
                            item(
                                format!("Load models from {}", plain_text(target)),
                                LoadModels,
                            )
                        } else {
                            item(
                                format!(
                                    "Send test only · {} / {}",
                                    plain_text(target),
                                    plain_text(&c.model)
                                ),
                                RunTest,
                            )
                        },
                        (
                            c.billing().into(),
                            Action::Unavailable("Review connection and billing"),
                        ),
                    ],
                );
                return Ok(());
            }
            LoadModels => {
                ensure!(
                    self.ai_task.is_none(),
                    "Stop generation before listing models"
                );
                let c = c.clone();
                let key = self.setup.key(&c)?;
                self.setup.status = "Requesting model list…".into();
                self.setup.task = Some(Task::start(false, move |cancel| {
                    c.list_models(key, cancel).map(Check::Models)
                }));
            }
            PickModel(index) => {
                c.model = self
                    .setup
                    .models
                    .get(index)
                    .context("Reload the model list")?
                    .clone();
                self.setup.models.clear();
                self.setup.status = "Model selected. Test access or save without testing.".into();
            }
            RunTest => {
                ensure!(self.ai_task.is_none(), "Stop generation before testing");
                let c = c.clone();
                let key = self.setup.key(&c)?;
                let root = self.ws.repo.root.clone();
                self.setup.status = "Checking model access…".into();
                self.setup.task = Some(Task::start(false, move |cancel| {
                    c.test_model(&root, key, cancel)?;
                    Ok(Check::Status(
                        "Model answered · Save & use this connection to continue.".into(),
                    ))
                }));
            }
            Save | Generate => {
                let c = c.clone();
                self.setup.validate(&c, &self.ws.repo)?;
                if matches!(cmd, Save) {
                    self.preferences
                        .update(Scope::Application, |o| o.ai = Some(c))?;
                    self.notice = "AI connection saved · F8 for actions".into();
                    return self.ai_menu();
                }
                let mut args = vec!["ai".into()];
                args.extend(c.args());
                if let Err(e) = self.request_with(args, Some(c)) {
                    if !e.is::<ai::EmptyIndex>() {
                        return Err(e);
                    }
                    self.menu(
                        "Git index is empty · nothing sent",
                        vec![
                            ("Open Changes".into(), Action::Tab(Tab::Changes)),
                            (
                                "For commit checkboxes are separate.".into(),
                                Action::Unavailable("Nothing has been staged"),
                            ),
                            (
                                "Switch to Git index (m), stage changes (s), then press F8.".into(),
                                Action::Unavailable("Stage the changes you want to send"),
                            ),
                            item("Back to AI", Menu),
                        ],
                    );
                    return Ok(());
                }
                if let Some(prompt) = &mut self.confirm {
                    prompt.message = format!(
                        "AI · Git index only · For commit checkboxes are separate\n\n{}",
                        prompt.message
                    );
                }
                return Ok(());
            }
            Menu | Profiles | Select(_) | Stop => unreachable!(),
        }
        self.ai_details();
        Ok(())
    }

    pub(super) fn poll_setup(&mut self) {
        let Some(job) = &self.setup.task else { return };
        let result = match job.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            other => other.context("Connection check stopped").and_then(|r| r),
        };
        let mut show_models = false;
        self.setup.status = match result {
            _ if job.cancel.load(Ordering::Acquire) => "Check stopped".into(),
            Ok(Check::Status(text)) => text,
            Ok(Check::Models(models)) => {
                show_models = true;
                self.setup.models = models;
                "Catalog loaded. Model access not checked.".into()
            }
            Err(e) => format!("{e:#}"),
        };
        self.setup.task = None;
        if self
            .menu
            .as_ref()
            .is_some_and(|m| matches!(m.items.first(), Some((_, Action::Ai(Command::Stop)))))
        {
            self.ai_details();
            if show_models {
                let parent = self.menu.take();
                let items = self
                    .setup
                    .models
                    .iter()
                    .enumerate()
                    .map(|(index, id)| item(id.clone(), Command::PickModel(index)))
                    .collect();
                self.menu("Choose model · Esc to enter ID manually", items);
                self.menu.as_mut().unwrap().parent = parent.map(Box::new);
            }
        } else {
            self.notice = plain_text(&self.setup.status);
        }
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::Command::*;
    use super::*;
    use crate::ui::tests::{isolated_ui_test, ready, screen};

    fn fixture() -> Result<(tempfile::TempDir, App)> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        forkrock::repository::output(root, &["init", "--template=", "-b", "main"])?;
        std::fs::write(root.join("code.rs"), "let staged = 1;\n")?;
        forkrock::repository::output(root, &["add", "code.rs"])?;
        std::fs::write(root.join("code.rs"), "let unstaged = 2;\n")?;
        let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
        ready(&mut app)?;
        Ok((temp, app))
    }

    fn choose(app: &mut App, label: &str) -> Result<()> {
        let m = app.menu.as_ref().context("missing menu")?;
        let index = m
            .items
            .iter()
            .position(|(s, _)| s.starts_with(label))
            .with_context(|| format!("Missing {label}"))?;
        app.choose_menu(index)
    }

    #[test]
    fn model_list_has_only_models_and_selecting_one_never_sends_or_saves() -> Result<()> {
        if !isolated_ui_test(
            "ui::ai_setup::tests::model_list_has_only_models_and_selecting_one_never_sends_or_saves",
        )? {
            return Ok(());
        }
        let (_tmp, mut app) = fixture()?;
        app.ai_action(Select(Provider::Local))?;
        choose(&mut app, "Choose a model")?;
        assert!(matches!(
            app.menu.as_ref().unwrap().current(),
            Some(Action::Ai(Details))
        ));
        choose(&mut app, "Cancel")?;
        assert!(app.setup.task.is_none());
        app.setup.task = Some(Task::start(false, |_| {
            Ok(Check::Models(vec!["alpha".into(), "beta".into()]))
        }));
        app.ai_details();
        let deadline = Instant::now() + Duration::from_secs(3);
        while app.setup.task.is_some() {
            ensure!(Instant::now() < deadline, "No model list");
            thread::sleep(Duration::from_millis(10));
            app.poll_setup();
        }
        let menu = app.menu.as_ref().unwrap();
        assert!(
            menu.items
                .iter()
                .all(|(_, action)| matches!(action, Action::Ai(PickModel(_))))
        );
        assert!(menu.parent.is_some());
        screen(&mut app, 90, 22)?;
        app.menu_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE))?;
        app.menu_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))?;
        assert_eq!(app.setup.editing.as_ref().unwrap().model, "beta");
        assert!(
            app.preferences.global.ai.is_none() && app.ai_task.is_none() && app.confirm.is_none()
        );
        Ok(())
    }

    #[test]
    fn empty_index_offers_changes_without_sending_or_staging() -> Result<()> {
        if !isolated_ui_test(
            "ui::ai_setup::tests::empty_index_offers_changes_without_sending_or_staging",
        )? {
            return Ok(());
        }
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        forkrock::repository::output(root, &["init", "--template=", "-b", "main"])?;
        std::fs::write(root.join("unstaged.rs"), "let new = 1;\n")?;
        let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
        ready(&mut app)?;
        app.ai_action(Select(Provider::Local))?;
        app.ai_input(Field::Model, Some("synthetic".into()))?;
        app.ai_action(Save)?;
        choose(&mut app, "Generate from Git")?;
        let frame = screen(&mut app, 100, 25)?;
        assert!(frame.contains("Git index is empty") && frame.contains("For commit"));
        choose(&mut app, "Open Changes")?;
        assert!(app.place.tab == Tab::Changes && app.ai_task.is_none() && app.confirm.is_none());
        assert!(forkrock::repository::output(root, &["ls-files", "--cached"])?.is_empty());
        Ok(())
    }

    #[test]
    fn choosing_executable_clears_previous_approval_without_running_it() -> Result<()> {
        if !isolated_ui_test(
            "ui::ai_setup::tests::choosing_executable_clears_previous_approval_without_running_it",
        )? {
            return Ok(());
        }
        let (_tmp, mut app) = fixture()?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("codex.exe");
        std::fs::write(&path, "mock")?;
        app.ai_action(Select(Provider::Codex))?;
        app.ai_input(Field::Digest, Some("a".repeat(64)))?;
        app.choose_cli_path(dir.path().to_owned())?;
        choose(&mut app, "codex.exe")?;
        let install = app
            .setup
            .editing
            .as_ref()
            .unwrap()
            .installation
            .as_ref()
            .unwrap();
        assert_eq!(install.path, path);
        assert!(install.verified_sha256.is_empty() && app.setup.task.is_none());
        Ok(())
    }

    #[test]
    fn cancelling_model_check_does_not_save_or_send_a_draft() -> Result<()> {
        if !isolated_ui_test(
            "ui::ai_setup::tests::cancelling_model_check_does_not_save_or_send_a_draft",
        )? {
            return Ok(());
        }
        let (_tmp, mut app) = fixture()?;
        app.ai_action(Select(Provider::Local))?;
        app.ai_input(Field::Model, Some("demo".into()))?;
        app.ai_action(Test)?;
        assert!(app.setup.task.is_none());
        choose(&mut app, "Cancel")?;
        assert!(app.setup.task.is_none());
        app.setup.task = Some(Task::start(false, |cancel| {
            while !cancel.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(5));
            }
            Ok(Check::Status("late response".into()))
        }));
        app.ai_details();
        choose(&mut app, "Cancel check")?;
        let deadline = Instant::now() + Duration::from_secs(3);
        while app.setup.task.is_some() {
            ensure!(Instant::now() < deadline, "Cancel timed out");
            thread::sleep(Duration::from_millis(10));
            app.poll_setup();
        }
        assert_eq!(app.setup.status, "Check stopped");
        assert!(app.preferences.global.ai.is_none() && app.ai_task.is_none());
        Ok(())
    }

    #[test]
    fn seven_profiles_by_mouse_and_keyboard_without_sending() -> Result<()> {
        if !isolated_ui_test(
            "ui::ai_setup::tests::seven_profiles_by_mouse_and_keyboard_without_sending",
        )? {
            return Ok(());
        }
        let (_tmp, mut app) = fixture()?;
        app.ai_profiles();
        for ch in "browser".chars() {
            app.menu_key(KeyCode::Char(ch).into())?;
        }
        assert!(app.menu.as_ref().unwrap().visible.is_empty());
        app.close_menu();
        for mouse in [false, true] {
            for (n, p) in Provider::ALL.iter().enumerate() {
                app.command("settings")?;
                choose(&mut app, "AI ·")?;
                let frame = screen(&mut app, 110, 28)?;
                assert!(frame.contains(p.name()));
                if mouse {
                    app.mouse(event::MouseEvent {
                        kind: MouseEventKind::Down(MouseButton::Left),
                        column: app.areas.menu.x + 1,
                        row: app.areas.menu.y + n as u16,
                        modifiers: KeyModifiers::NONE,
                    })?;
                } else {
                    for _ in 0..n {
                        app.menu_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))?;
                    }
                    app.menu_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))?;
                }
                assert_eq!(app.setup.editing.as_ref().unwrap().profile, *p);
                assert!(app.setup.task.is_none() && app.ai_task.is_none() && app.confirm.is_none());
                assert!(app.preferences.global.ai.is_none());
                assert!(screen(&mut app, 110, 28)?.contains("Test model"));
                for ch in "model".chars() {
                    app.menu_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))?;
                }
                assert!(matches!(
                    app.menu.as_ref().unwrap().current(),
                    Some(Action::Ai(Edit(Field::Model)))
                ));
                screen(&mut app, 40, 10)?;
                app.close_menu();
            }
        }
        Ok(())
    }

    #[test]
    fn hidden_session_key_and_git_index_preview_preserve_draft() -> Result<()> {
        if !isolated_ui_test(
            "ui::ai_setup::tests::hidden_session_key_and_git_index_preview_preserve_draft",
        )? {
            return Ok(());
        }
        let (_tmp, mut app) = fixture()?;
        app.open_editor(Mode::Draft, "manual subject".into());
        screen(&mut app, 120, 28)?;
        let button = app
            .areas
            .buttons
            .iter()
            .find(|(_, a)| matches!(a, Action::Ai(Command::Menu)))
            .context("AI button")?
            .0;
        app.mouse(event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: button.x,
            row: button.y,
            modifiers: KeyModifiers::NONE,
        })?;
        choose(&mut app, "OpenAI API")?;
        choose(&mut app, "API key")?;
        let secret = "synthetic-key-for-session";
        app.editor.as_mut().unwrap().insert(secret);
        let frame = screen(&mut app, 120, 28)?;
        assert!(frame.contains("••••") && !frame.contains(secret));
        assert!(app.main_action(menubar::Main::Copy).is_err());
        app.save_editor(true)?;
        choose(&mut app, "Model ·")?;
        app.editor.as_mut().unwrap().insert("synthetic");
        app.save_editor(true)?;
        choose(&mut app, "Save & use")?;
        let prefs = Preferences::load(&app.ws.repo)?;
        let saved = prefs.global.ai.as_ref().context("not saved")?;
        assert_eq!(saved.model, "synthetic");
        assert_eq!(saved.source, KeySource::Session);
        assert!(Setup::default().key(saved).is_err());
        assert!(!serde_json::to_string(&prefs.global)?.contains(secret));
        choose(&mut app, "Generate from Git")?;
        let prompt = app
            .confirm
            .as_ref()
            .with_context(|| app.setup.status.clone())?;
        assert!(
            prompt.message.contains("Git index") && prompt.message.contains("separate API billing")
        );
        assert!(prompt.preview.contains("let staged") && !prompt.preview.contains("let unstaged"));
        assert!(!prompt.message.contains(secret) && !prompt.args.join(" ").contains(secret));
        app.action(Action::Cancel)?;
        assert!(app.confirm.is_none() && app.ai_task.is_none());
        assert_eq!(app.profile.draft[&app.draft_key], "manual subject");
        Ok(())
    }

    #[test]
    fn saved_key_is_bound_to_recipient_and_store_failure_is_explicit() -> Result<()> {
        if !isolated_ui_test(
            "ui::ai_setup::tests::saved_key_is_bound_to_recipient_and_store_failure_is_explicit",
        )? {
            return Ok(());
        }
        let (_tmp, mut app) = fixture()?;
        app.ai_action(Select(Provider::Compatible))?;
        app.ai_input(
            Field::Endpoint,
            Some("https://first.example.invalid/v1".into()),
        )?;
        app.ai_input(Field::Model, Some("example".into()))?;
        app.ai_action(Remember)?;
        app.ai_input(Field::Key, Some("synthetic-key".into()))?;
        app.ai_action(Save)?;
        let c = Preferences::load(&app.ws.repo)?
            .global
            .ai
            .context("not saved")?;
        assert_eq!(c.source, KeySource::Vault);
        assert_eq!(Setup::default().key(&c)?.as_deref(), Some("synthetic-key"));
        let mut other = c.clone();
        other.endpoint = "https://other.example.invalid/v1".into();
        assert!(app.setup.key(&other).is_err());
        app.ai_action(Select(Provider::Compatible))?;
        app.ai_action(Remember)?;
        let entry = vault(&c.key_id()?)?;
        let mock = entry
            .get_credential()
            .downcast_ref::<keyring::mock::MockCredential>()
            .unwrap();
        mock.set_error(keyring::Error::NoEntry);
        app.ai_input(Field::Key, Some("rejected".into()))?;
        assert!(app.setup.status.contains("session") && !app.setup.remember);
        assert_eq!(app.setup.key(&c)?.as_deref(), Some("synthetic-key"));
        app.ai_input(Field::Key, Some("session-only".into()))?;
        assert_eq!(
            app.setup
                .key(app.setup.editing.as_ref().unwrap())?
                .as_deref(),
            Some("session-only")
        );
        app.ai_action(Source(KeySource::Vault))?;
        app.ai_action(Forget)?;
        choose(&mut app, "Remove key")?;
        assert!(app.setup.key(&c).is_err());
        Ok(())
    }
}
