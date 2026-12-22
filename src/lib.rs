pub mod ai;
pub mod bisect;
pub mod git;
pub mod history;
pub mod links;
pub mod media;
pub mod ops;
pub mod profile;
pub mod projects;
pub mod repository;
pub mod terminal;
pub mod workspace;

use anyhow::{Context, Result, ensure};
use std::{env, fs, path::PathBuf};

/// User-owned state is never loaded from repository settings.
pub fn state_dir() -> Result<PathBuf> {
    let path = env::var_os("FORKROCK_STATE_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            dirs::state_dir()
                .or_else(dirs::data_local_dir)
                .map(|p| p.join("forkrock"))
        })
        .context("Cannot locate user profile")?;
    ensure!(path.is_absolute(), "FORKROCK_STATE_DIR must be absolute");
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&path)?;
    ensure!(!path.is_symlink() && path.is_dir(), "Unsafe profile path");
    Ok(path)
}
