//! Explicit, data-only credential files. Values never enter project configuration.
use crate::{Error, Result, config, fs::atomic_write};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

pub const VARIABLES: &[&str] = &[
    "OPENROUTER_API_KEY",
    "ELEVENLABS_API_KEY",
    "NIMO_S3_ACCESS_KEY_ID",
    "NIMO_S3_SECRET_ACCESS_KEY",
    "NIMO_S3_SESSION_TOKEN",
];
const MAX_FILE_BYTES: u64 = 64 * 1024;

// Deliberately neither Debug nor Serialize: this type contains secrets.
pub struct CredentialFile {
    pub path: PathBuf,
    pub values: BTreeMap<&'static str, String>,
}

impl CredentialFile {
    pub fn load(path: &Path) -> Result<Self> {
        let unreadable = || {
            Error::new(
                2,
                "CREDENTIAL_FILE_UNREADABLE",
                "Cannot read credential file; select a readable regular file or clear the remembered path",
            )
            .suggest("nimo auth env-file unset")
        };
        let path = path.canonicalize().map_err(|_| unreadable())?;
        if !fs::metadata(&path).map_err(|_| unreadable())?.is_file() {
            return Err(unreadable());
        }
        let file = File::open(&path).map_err(|_| unreadable())?;
        if !file.metadata().map_err(|_| unreadable())?.is_file() {
            return Err(unreadable());
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| unreadable())?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(Error::new(
                2,
                "CREDENTIAL_FILE_TOO_LARGE",
                "Credential files must be at most 64 KiB",
            ));
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| invalid(0, "Expected UTF-8 text"))?;
        Ok(Self {
            path,
            values: parse(text)?,
        })
    }
}

fn invalid(line: usize, reason: &str) -> Error {
    // Never include the offending line, variable name, value, or parser excerpt.
    Error::new(
        2,
        "INVALID_CREDENTIAL_FILE",
        format!("Credential file line {line}: {reason}"),
    )
}

fn parse(text: &str) -> Result<BTreeMap<&'static str, String>> {
    let mut values = BTreeMap::new();
    for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let number = index + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line
            .strip_prefix("export ")
            .or_else(|| line.strip_prefix("export\t"))
            .unwrap_or(line)
            .trim_start();
        let (name, raw) = line
            .split_once('=')
            .ok_or_else(|| invalid(number, "Expected NAME=value"))?;
        let key = VARIABLES
            .iter()
            .copied()
            .find(|key| *key == name.trim())
            .ok_or_else(|| invalid(number, "Only supported credential variables are allowed"))?;
        let value = parse_value(raw.trim(), number)?;
        if values.insert(key, value).is_some() {
            return Err(invalid(number, "Duplicate credential variable"));
        }
    }
    Ok(values)
}

fn parse_value(raw: &str, line: usize) -> Result<String> {
    let mut value = String::new();
    if let Some(quote @ ('\'' | '"')) = raw.chars().next() {
        let mut chars = raw[1..].chars();
        let mut closed = false;
        while let Some(ch) = chars.next() {
            if ch == quote {
                closed = true;
                break;
            }
            if quote == '"' && ch == '\\' {
                value.push(match chars.next() {
                    Some('"') => '"',
                    Some('\\') => '\\',
                    _ => {
                        return Err(invalid(
                            line,
                            "Only escaped quotes and backslashes are supported",
                        ));
                    }
                });
            } else {
                value.push(ch);
            }
        }
        if !closed {
            return Err(invalid(line, "Unclosed quoted value"));
        }
        let trailing = chars.as_str();
        if !trailing.is_empty()
            && !(trailing.starts_with(char::is_whitespace)
                && trailing.trim_start().starts_with('#'))
        {
            return Err(invalid(line, "Unexpected text after quoted value"));
        }
    } else {
        let mut previous_space = true;
        for ch in raw.chars() {
            if ch == '#' && previous_space {
                break;
            }
            value.push(ch);
            previous_space = ch.is_whitespace();
        }
        value.truncate(value.trim_end().len());
        if value.contains(['\'', '"']) {
            return Err(invalid(line, "Quote the entire value"));
        }
    }
    if value.chars().any(char::is_control) {
        return Err(invalid(line, "Control characters are not supported"));
    }
    Ok(value)
}

fn user_document() -> Result<toml_edit::DocumentMut> {
    let text = match fs::read_to_string(config::user_path()?) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => {
            return Err(Error::new(
                2,
                "INVALID_USER_CONFIG",
                "Cannot read user settings",
            ));
        }
    };
    text.parse()
        .map_err(|_| Error::new(2, "INVALID_USER_CONFIG", "Cannot parse user settings"))
}

pub fn configured_path() -> Result<Option<PathBuf>> {
    let doc = user_document()?;
    let Some(credentials) = doc.get("credentials") else {
        return Ok(None);
    };
    let table = credentials
        .as_table_like()
        .ok_or_else(|| Error::new(2, "INVALID_USER_CONFIG", "credentials must be a table"))?;
    let Some(item) = table.get("env_file") else {
        return Ok(None);
    };
    let path = item
        .as_str()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| {
            Error::new(
                2,
                "INVALID_USER_CONFIG",
                "credentials.env_file must be an absolute path; use nimo auth env-file set PATH",
            )
        })?;
    Ok(Some(path))
}

pub fn remember(path: &Path) -> Result<Value> {
    let file = CredentialFile::load(path)?;
    let path = file.path.to_str().ok_or_else(|| {
        Error::new(
            2,
            "INVALID_CREDENTIAL_PATH",
            "Credential file paths must be UTF-8",
        )
    })?;
    let mut doc = user_document()?;
    if doc
        .get("credentials")
        .is_some_and(|c| c.as_table_like().is_none())
    {
        return Err(Error::new(
            2,
            "INVALID_USER_CONFIG",
            "credentials must be a table",
        ));
    }
    if !doc.contains_key("credentials") {
        doc["credentials"] = toml_edit::Item::Table(toml_edit::Table::new());
    }
    doc["credentials"]["env_file"] = toml_edit::value(path);
    atomic_write(&config::user_path()?, doc.to_string().as_bytes(), true)?;
    Ok(json!({"env_file":file.path,"scope":"user"}))
}

pub fn forget() -> Result<Value> {
    let mut doc = user_document()?;
    let removed = doc
        .get_mut("credentials")
        .and_then(|c| c.as_table_like_mut())
        .and_then(|c| c.remove("env_file"))
        .is_some();
    if removed {
        atomic_write(&config::user_path()?, doc.to_string().as_bytes(), true)?;
    }
    Ok(json!({"env_file":null,"scope":"user","removed":removed}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotenv_subset_keeps_secret_text_literal() {
        let values = parse(
            "\u{feff}# TEST FIXTURE, dummy credentials only\r\nexport OPENROUTER_API_KEY = 'dummy#literal${HOME}' # comment\r\nELEVENLABS_API_KEY=\"dummy\\\"quote\\\\slash\"\nNIMO_S3_ACCESS_KEY_ID=fixture#id\nNIMO_S3_SECRET_ACCESS_KEY=fixture-secret # comment\nNIMO_S3_SESSION_TOKEN=\n",
        ).unwrap();
        assert_eq!(values["OPENROUTER_API_KEY"], "dummy#literal${HOME}");
        assert_eq!(values["ELEVENLABS_API_KEY"], "dummy\"quote\\slash");
        assert_eq!(values["NIMO_S3_ACCESS_KEY_ID"], "fixture#id");
        assert_eq!(values["NIMO_S3_SECRET_ACCESS_KEY"], "fixture-secret");
        assert!(values["NIMO_S3_SESSION_TOKEN"].is_empty());
    }

    #[test]
    fn invalid_files_never_quote_contents_and_cannot_set_policy() {
        for text in [
            "OPENROUTER_API_KEY='dummy-unclosed",
            "OPENROUTER_API_KEY=\"dummy\" trailing",
            "OPENROUTER_API_KEY=dummy\nOPENROUTER_API_KEY=other",
            "NIMO_TRUSTED_OPENROUTER_ORIGINS=dummy",
            "NIMO_ALLOW_MOCK_PROVIDER=dummy",
            "OPENROUTER_BASE_URL=dummy",
            "NIMO_PRIVACY_ZDR=dummy",
            "NIMO_ELEVENLABS_PRICING=dummy",
            "dummy-invalid-line",
            "OPENROUTER_API_KEY=\"dummy\\n\"",
            "OPENROUTER_API_KEY=dummy\0",
        ] {
            let error = match parse(text) {
                Ok(_) => panic!("Accepted invalid fixture"),
                Err(error) => error,
            };
            assert_eq!(error.code, "INVALID_CREDENTIAL_FILE");
            assert!(!serde_json::to_string(&error).unwrap().contains("dummy"));
        }
    }
}
