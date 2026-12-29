//! Prepare credentials without mutating the environment or starting any threads.
use nimo_core::{
    Result,
    credentials::{self, CredentialFile},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub struct Prepared {
    pub exports: BTreeMap<&'static str, String>,
    pub status: Value,
}

pub fn prepare(explicit: Option<&Path>) -> Result<Prepared> {
    let (selected, source) = if let Some(path) = explicit {
        (Some(path.to_path_buf()), "flag")
    } else {
        (credentials::configured_path()?, "user")
    };
    let file = selected.as_deref().map(CredentialFile::load).transpose()?;
    let mut exports = BTreeMap::new();
    let mut status = json!({
        "env_file":file.as_ref().map(|file| &file.path),
        "env_file_source":if file.is_some() { source } else { "unset" },
        "credentials":{},
        "live_provider_verified":false,
    });
    for &key in credentials::VARIABLES {
        let (configured, source) = if let Some(value) = std::env::var_os(key) {
            (!value.is_empty(), "environment")
        } else if let Some(value) = file
            .as_ref()
            .and_then(|f| f.values.get(key))
            .filter(|v| !v.is_empty())
        {
            exports.insert(key, value.clone());
            (true, "env-file")
        } else {
            (false, "unset")
        };
        status["credentials"][key] = json!({"configured":configured,"source":source});
    }
    Ok(Prepared { exports, status })
}
