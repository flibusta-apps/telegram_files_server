use once_cell::sync::Lazy;
use std::{
    collections::HashSet,
    env::VarError,
    path::{Component, PathBuf},
};

fn optional_env(env: &'static str) -> Result<Option<String>, String> {
    match std::env::var(env) {
        Ok(value) => Ok(Some(value)),
        Err(VarError::NotPresent) => Ok(None),
        Err(VarError::NotUnicode(_)) => Err(format!("{env} env variable is not valid UTF-8")),
    }
}

fn get_env(env: &'static str) -> Result<String, String> {
    std::env::var(env).map_err(|_| format!("Cannot get the {env} env variable"))
}

fn get_non_empty_env(env: &'static str) -> Result<String, String> {
    let value = get_env(env)?;
    if value.trim().is_empty() {
        return Err(format!("{env} env variable must not be empty"));
    }
    Ok(value)
}

fn parse_env<T: std::str::FromStr>(env: &'static str) -> Result<T, String> {
    get_env(env)?
        .trim()
        .parse()
        .map_err(|_| format!("{env} env variable has an invalid value"))
}

/// Optional numeric env variable: default if unset, error if set but invalid or zero.
fn parse_env_or<T>(env: &'static str, default: T) -> Result<T, String>
where
    T: std::str::FromStr + PartialEq + Default,
{
    match std::env::var(env) {
        Err(_) => Ok(default),
        Ok(v) => {
            let parsed: T = v
                .trim()
                .parse()
                .map_err(|_| format!("{env} env variable has an invalid value"))?;
            if parsed == T::default() {
                return Err(format!("{env} env variable must be greater than zero"));
            }
            Ok(parsed)
        }
    }
}

pub struct Config {
    pub api_key: String,
    pub metrics_api_key: Option<String>,

    pub telegram_api_url: String,
    pub bot_api_data_dir: PathBuf,
    pub telegram_chat_id: i64,
    pub telegram_audio_chat_id: i64,
    pub telegram_temp_chat_id: i64,
    telegram_download_chat_ids: HashSet<i64>,
    pub bot_tokens: Vec<String>,

    pub sentry_dsn: String,

    pub upload_timeout_secs: u64,
    pub upload_permit_timeout_secs: u64,
    pub upload_body_idle_timeout_secs: u64,
    pub get_file_timeout_secs: u64,
    pub max_upload_size: usize,
    pub max_concurrent_uploads: usize,
}

impl Config {
    pub fn allows_download_from(&self, chat_id: i64) -> bool {
        self.telegram_download_chat_ids.contains(&chat_id)
    }

    pub fn try_load() -> Result<Config, String> {
        let api_key = get_non_empty_env("API_KEY")?;
        let metrics_api_key = optional_env("METRICS_API_KEY")?;
        if metrics_api_key
            .as_ref()
            .is_some_and(|key| key.trim().is_empty())
        {
            return Err("METRICS_API_KEY env variable must not be empty".into());
        }

        let telegram_api_url = get_non_empty_env("API_URL")?;
        validate_api_url(&telegram_api_url)?;
        let bot_api_data_dir = PathBuf::from(
            optional_env("BOT_API_DATA_DIR")?.unwrap_or_else(|| "/var/lib/telegram-bot-api".into()),
        );
        if !bot_api_data_dir.is_absolute()
            || bot_api_data_dir.parent().is_none()
            || bot_api_data_dir
                .components()
                .any(|part| part == Component::ParentDir)
        {
            return Err(
                "BOT_API_DATA_DIR must be an absolute path other than /, without ..".into(),
            );
        }

        let telegram_chat_id = parse_env("TELEGRAM_CHAT_ID")?;
        let telegram_audio_chat_id = parse_env("TELEGRAM_AUDIO_CHAT_ID")?;
        let extra_chats = optional_env("TELEGRAM_DOWNLOAD_ALLOWED_CHAT_IDS")?;
        let telegram_download_chat_ids = download_chat_ids(
            telegram_chat_id,
            telegram_audio_chat_id,
            extra_chats.as_deref(),
        )?;

        let bot_tokens: Vec<String> = serde_json::from_str(&get_env("BOT_TOKENS")?)
            .map_err(|e| format!("BOT_TOKENS must be a JSON array of strings: {e}"))?;
        if bot_tokens.is_empty() || bot_tokens.iter().any(|t| t.trim().is_empty()) {
            return Err("BOT_TOKENS must contain at least one non-empty token".to_string());
        }

        Ok(Config {
            api_key,
            metrics_api_key,
            telegram_api_url,
            bot_api_data_dir,
            telegram_chat_id,
            telegram_audio_chat_id,
            telegram_temp_chat_id: parse_env("TELEGRAM_TEMP_CHAT_ID")?,
            telegram_download_chat_ids,
            bot_tokens,
            sentry_dsn: get_env("SENTRY_DSN")?,
            upload_timeout_secs: parse_env_or("UPLOAD_TIMEOUT_SECS", 600)?,
            upload_permit_timeout_secs: parse_env_or("UPLOAD_PERMIT_TIMEOUT_SECS", 60)?,
            upload_body_idle_timeout_secs: parse_env_or("UPLOAD_BODY_IDLE_TIMEOUT_SECS", 60)?,
            get_file_timeout_secs: parse_env_or("GET_FILE_TIMEOUT_SECS", 600)?,
            max_upload_size: parse_env_or("MAX_UPLOAD_SIZE", 2usize * 1024 * 1024 * 1024)?,
            max_concurrent_uploads: parse_env_or("MAX_CONCURRENT_UPLOADS", 4)?,
        })
    }
}

fn download_chat_ids(
    storage: i64,
    audio: i64,
    extra: Option<&str>,
) -> Result<HashSet<i64>, String> {
    let mut chats = HashSet::from([storage, audio]);
    if let Some(extra) = extra.filter(|value| !value.trim().is_empty()) {
        for entry in extra.split(',') {
            let id = entry.trim().parse::<i64>().map_err(|_| {
                "TELEGRAM_DOWNLOAD_ALLOWED_CHAT_IDS must be a comma-separated list of chat IDs"
            })?;
            chats.insert(id);
        }
    }
    Ok(chats)
}

fn validate_api_url(value: &str) -> Result<(), String> {
    let url = reqwest::Url::parse(value).map_err(|e| format!("Invalid API_URL: {e}"))?;
    if url.host_str().is_some_and(|host| {
        host.trim_end_matches('.')
            .eq_ignore_ascii_case("api.telegram.org")
    }) {
        return Err("API_URL must point to a local Telegram Bot API server running with --local and a shared volume; api.telegram.org cloud mode is not supported".into());
    }
    Ok(())
}

pub static CONFIG: Lazy<Config> = Lazy::new(|| {
    Config::try_load().unwrap_or_else(|err| {
        eprintln!("Configuration error: {err}");
        std::process::exit(1);
    })
});

#[cfg(test)]
mod tests {
    use super::{download_chat_ids, validate_api_url};

    #[test]
    fn local_api_required() {
        assert!(validate_api_url("https://api.telegram.org").is_err());
        assert!(validate_api_url("https://API.TELEGRAM.ORG./").is_err());
        assert!(validate_api_url("http://telegram-bot-api:8081").is_ok());
    }

    #[test]
    fn download_chat_list_defaults_to_storage_and_audio() {
        for extra in [None, Some(" ")] {
            let chats = download_chat_ids(-1001, -1002, extra).unwrap();
            assert!(chats.contains(&-1001));
            assert!(chats.contains(&-1002));
            assert!(!chats.contains(&-1003));
        }
        let chats = download_chat_ids(-1001, -1002, Some("-1003, -1004")).unwrap();
        assert_eq!(chats.len(), 4);
        assert!(chats.contains(&-1003));
        assert!(chats.contains(&-1004));
        assert!(download_chat_ids(-1001, -1002, Some("-1003,broken")).is_err());
    }
}
