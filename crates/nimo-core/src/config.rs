use crate::{
    Error, Project, Result,
    fs::{atomic_write, safe_join},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

pub fn user_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("NIMO_CONFIG_HOME") {
        return Ok(PathBuf::from(path).join("config.toml"));
    }
    directories::ProjectDirs::from("com", "NimoStudios", "nimo")
        .map(|p| p.config_dir().join("config.toml"))
        .ok_or_else(|| {
            Error::new(
                2,
                "CONFIG_PATH_UNAVAILABLE",
                "Cannot locate user configuration directory",
            )
        })
}
const KEYS: &[&str] = &[
    "defaults.width",
    "defaults.height",
    "defaults.framerate",
    "defaults.aspect_ratio",
    "defaults.language",
    "production.max_parallel_jobs",
    "production.max_attempts_per_shot",
    "providers.default",
    "providers.ignore",
    "models.text",
    "models.video",
    "models.image",
    "models.speech",
    "models.qc",
    "privacy.zdr",
    "privacy.data_collection",
    "staging.endpoint",
    "staging.bucket",
    "staging.region",
    "delivery.mode",
    "storage.media_backend",
    "storage.media_root",
];
pub fn effective(project: Option<&Project>) -> Result<Value> {
    let mut result = json!({});
    let builtins = json!({"defaults":{"width":1920,"height":1080,"framerate":24,"aspect_ratio":"16:9","language":"en-US"},"production":{"max_parallel_jobs":2,"max_attempts_per_shot":2},"providers":{"default":"openrouter"}});
    let project_value = if let Some(project) = project {
        let value: toml::Value =
            toml::from_str(&fs::read_to_string(safe_join(&project.root, "nimo.toml")?)?)
                .map_err(|e| Error::new(2, "INVALID_CONFIG", e.to_string()))?;
        serde_json::to_value(value)?
    } else {
        json!({})
    };
    let path = user_path()?;
    let user: toml::Value = if path.exists() {
        toml::from_str(&fs::read_to_string(path)?)
            .map_err(|e| Error::new(2, "INVALID_USER_CONFIG", e.to_string()))?
    } else {
        toml::Value::Table(Default::default())
    };
    let user = serde_json::to_value(user)?;
    for key in KEYS {
        let pointer = format!("/{}", key.replace('.', "/"));
        let mut value = builtins.pointer(&pointer).cloned();
        let mut source = "builtin";
        for (name, layer) in [("project", &project_value), ("user", &user)] {
            if let Some(found) = layer.pointer(&pointer) {
                value = Some(found.clone());
                source = name;
            }
        }
        let env = format!("NIMO_{}", key.replace('.', "_").to_uppercase());
        if let Ok(found) = std::env::var(&env) {
            value = Some(serde_json::from_str(&found).unwrap_or(Value::String(found)));
            source = "environment";
        }
        if let Some(value) = value {
            result[*key] = json!({"value":value,"source":source});
        }
    }
    Ok(result)
}
pub fn set(project: Option<&Project>, scope: &str, key: &str, value: &str) -> Result<Value> {
    if !KEYS.contains(&key) {
        return Err(Error::new(
            2,
            "UNSAFE_CONFIG_KEY",
            "Unknown key or secret; use the environment or nimo auth env-file for credentials",
        ));
    }
    let path = match scope {
        "user" => user_path()?,
        "project" => safe_join(
            &project
                .ok_or_else(|| {
                    Error::new(3, "PROJECT_NOT_FOUND", "Project scope requires a project")
                })?
                .root,
            "nimo.toml",
        )?,
        _ => {
            return Err(Error::new(
                2,
                "INVALID_SCOPE",
                "Scope must be user or project",
            ));
        }
    };
    let text = if path.exists() {
        fs::read_to_string(&path)?
    } else {
        String::new()
    };
    let mut doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| Error::new(2, "INVALID_CONFIG", e.to_string()))?;
    let (table, field) = key
        .split_once('.')
        .ok_or_else(|| Error::new(2, "INVALID_CONFIG_KEY", "Expected table.field"))?;
    if key == "privacy.data_collection" && !["allow", "deny"].contains(&value) {
        return Err(Error::new(
            2,
            "INVALID_CONFIG_VALUE",
            "data_collection must be allow or deny",
        ));
    }
    if (key == "delivery.mode" && !["local", "s3", "none"].contains(&value))
        || (key == "storage.media_backend" && value != "local")
    {
        return Err(Error::new(
            2,
            "INVALID_CONFIG_VALUE",
            "Choose delivery.mode local|s3|none; retained media currently uses the local backend",
        ));
    }
    let item = if field == "ignore" {
        let providers = serde_json::from_str::<Vec<String>>(value).map_err(|_| {
            Error::new(
                2,
                "INVALID_CONFIG_VALUE",
                "providers.ignore expects a JSON array of provider slugs",
            )
        })?;
        let mut array = toml_edit::Array::new();
        for provider in providers {
            if !crate::project::valid_slug(&provider) {
                return Err(Error::new(
                    2,
                    "INVALID_CONFIG_VALUE",
                    "Expected provider slugs",
                ));
            }
            array.push(provider);
        }
        toml_edit::value(array)
    } else if [
        "width",
        "height",
        "framerate",
        "max_parallel_jobs",
        "max_attempts_per_shot",
    ]
    .contains(&field)
    {
        let n = value
            .parse::<i64>()
            .map_err(|_| Error::new(2, "INVALID_CONFIG_VALUE", "Expected positive integer"))?;
        if n <= 0
            || n > 8192
            || (field == "framerate" && n > 240)
            || (field == "max_parallel_jobs" && n > 32)
            || (field == "max_attempts_per_shot" && n > 10)
            || (["width", "height"].contains(&field) && n % 2 != 0)
        {
            return Err(Error::new(
                2,
                "INVALID_CONFIG_VALUE",
                "Value is outside supported limits",
            ));
        }
        toml_edit::value(n)
    } else if field == "zdr" {
        toml_edit::value(
            value
                .parse::<bool>()
                .map_err(|_| Error::new(2, "INVALID_CONFIG_VALUE", "Expected true or false"))?,
        )
    } else {
        if value.is_empty() || value.contains('?') || value.contains('@') {
            return Err(Error::new(
                2,
                "INVALID_CONFIG_VALUE",
                "Empty values and credential-bearing URLs are not allowed",
            ));
        }
        toml_edit::value(value)
    };
    if !doc.contains_key(table) {
        doc[table] = toml_edit::Item::Table(toml_edit::Table::new());
    }
    doc[table][field] = item;
    atomic_write(&path, doc.to_string().as_bytes(), true)?;
    Ok(json!({"key":key,"scope":scope,"updated":true}))
}

/// Resolve runtime defaults without changing the film's configuration bytes.
pub fn apply_effective(project: &mut Project) -> Result<()> {
    let resolved = effective(Some(project))?;
    let mut config = serde_json::to_value(&project.config)?;
    for key in KEYS {
        if (key.starts_with("defaults.") || key.starts_with("production."))
            && let Some(value) = resolved[*key].get("value")
            && let Some((table, field)) = key.split_once('.')
        {
            config[table][field] = value.clone();
        }
    }
    let config: crate::ProjectConfig = serde_json::from_value(config)
        .map_err(|e| Error::new(2, "INVALID_EFFECTIVE_CONFIG", e.to_string()))?;
    crate::project::validate_config(&config)?;
    project.config = config;
    Ok(())
}
