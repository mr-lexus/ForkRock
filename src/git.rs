//! Git commands are always scoped to one explicit directory.
use std::{path::Path, process::Command};

pub fn git(cwd: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(cwd)
        .args(["--no-pager", "--no-lazy-fetch", "--no-optional-locks"]);
    for key in [
        "OPENAI_API_KEY",
        "ANTHROPIC_API_KEY",
        "FORKROCK_AI_KEY",
        "CODEX_API_KEY",
        "CODEX_ACCESS_TOKEN",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_CEILING_DIRECTORIES",
        "GIT_PREFIX",
        "GIT_NAMESPACE",
        "GIT_CONFIG",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "GIT_GLOB_PATHSPECS",
        "GIT_NOGLOB_PATHSPECS",
        "GIT_LITERAL_PATHSPECS",
        "GIT_ICASE_PATHSPECS",
        "GIT_SHALLOW_FILE",
    ] {
        command.env_remove(key);
    }
    command.env("LC_ALL", "C");
    command
}
