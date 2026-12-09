use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("HOME not set: {0}")]
    HomeNotSet(#[from] env::VarError),
}

pub fn xdg_config_home() -> Option<OsString> {
    env::var_os("XDG_CONFIG_HOME")
}

pub fn home() -> Result<String, Error> {
    let val = env::var("HOME")?;
    Ok(val)
}

pub fn home_path() -> Result<PathBuf, Error> {
    let val = home()?;
    let path = PathBuf::from(val);
    Ok(path)
}
