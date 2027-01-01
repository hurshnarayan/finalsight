use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Deserializer, Serialize};

use crate::shots::{validate_capacity, MAX_SHOTS};
use crate::{Error, Result};

pub const MIN_OPACITY: f32 = 0.05;
pub const MAX_OPACITY: f32 = 1.00;
pub const OPACITY_STEP: f32 = 0.05;
pub const GHOST_OPACITY: f32 = 0.10;
pub const GHOST_THRESHOLD: f32 = 0.25;
pub const DEFAULT_OPACITY: f32 = 0.82;
pub const DEFAULT_FONT_SIZE: f32 = 14.0;
pub const PEEK_DURATION_SECS: u32 = 5;

pub fn is_ghost_opacity(opacity: f32) -> bool {
    opacity <= GHOST_THRESHOLD + 0.001
}

/// Step glass opacity in clean 5% increments across `[MIN_OPACITY, MAX_OPACITY]`.
pub fn step_opacity(current: f32, delta_steps: i32) -> f32 {
    let next = current + delta_steps as f32 * OPACITY_STEP;
    ((next / OPACITY_STEP).round() * OPACITY_STEP).clamp(MIN_OPACITY, MAX_OPACITY)
}

/// Toggle between ultra-transparent (`GHOST_OPACITY`) and the previous normal opacity.
pub fn toggle_opacity(current: f32, restore_target: &mut f32) -> f32 {
    if !is_ghost_opacity(current) {
        *restore_target = current.clamp(GHOST_THRESHOLD + OPACITY_STEP, MAX_OPACITY);
        GHOST_OPACITY
    } else if !is_ghost_opacity(*restore_target) {
        restore_target.clamp(MIN_OPACITY, MAX_OPACITY)
    } else {
        DEFAULT_OPACITY
    }
}

/// Settings shared by the frontend and inference worker.
#[derive(Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub api_base_url: String,
    #[serde(deserialize_with = "empty_api_key")]
    api_key: String,
    pub model: String,
    pub capture_window_bounds: bool,
    pub max_shots: u8,
    pub font_size: f32,
    pub opacity: f32,
    pub hotkeys: Hotkeys,
    pub mock: bool,
    pub log_to_disk: bool,
    pub cursor_cue: bool,
    pub auto_hide_on_capture: bool,
    #[serde(skip)]
    manual_api_key: Option<String>,
}

impl Config {
    /// Load settings, creating the defaults when the file is absent.
    pub fn load(path: &Path) -> Result<Self> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let defaults = Self::default();
                if defaults.write(path, false)? {
                    return Ok(defaults);
                }
                fs::read(path).map_err(|error| config_io_error(path, "read", error))?
            }
            Err(error) => return Err(config_io_error(path, "read", error)),
        };
        let mut config: Self = serde_json::from_slice(&bytes).map_err(|error| {
            Error::new(format!(
                "Invalid config in {} at line {}, column {}. Check the settings and keep apiKey empty.",
                path.display(),
                error.line(),
                error.column()
            ))
        })?;
        config.validate()?;
        config.reload_manual_api_key(path);
        Ok(config)
    }

    /// Return the sibling `lens.key` file path used for manually saved API keys.
    pub fn api_key_path(config_path: &Path) -> PathBuf {
        config_path.with_file_name("lens.key")
    }

    /// Reload any manually saved API key from `lens.key` beside `config_path`.
    pub fn reload_manual_api_key(&mut self, config_path: &Path) {
        self.manual_api_key = fs::read_to_string(Self::api_key_path(config_path))
            .ok()
            .and_then(|raw| normalize_manual_api_key(&raw).ok());
    }

    /// Use Google's Gemini OpenAI-compatible endpoint and default model.
    pub fn select_provider_gemini(&mut self) {
        self.api_base_url = GEMINI_API_BASE_URL.into();
        self.model = GEMINI_MODEL.into();
    }

    /// Use the default OpenAI endpoint and model.
    pub fn select_provider_openai(&mut self) {
        self.api_base_url = DEFAULT_API_BASE_URL.into();
        self.model = DEFAULT_OPENAI_MODEL.into();
    }

    /// Save a manually entered API key into `0o600` `lens.key` beside `config_path`.
    pub fn save_manual_api_key(&mut self, config_path: &Path, raw: &str) -> Result<()> {
        let key = normalize_manual_api_key(raw)?;
        let path = Self::api_key_path(config_path);
        let mut bytes = key.as_bytes().to_vec();
        bytes.push(b'\n');
        write_private_bytes(&path, &bytes, true)?;
        self.manual_api_key = Some(key);
        Ok(())
    }

    /// Remove any manually saved `lens.key` beside `config_path`.
    pub fn clear_manual_api_key(&mut self, config_path: &Path) -> Result<()> {
        let path = Self::api_key_path(config_path);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(config_io_error(&path, "remove", error)),
        }
        self.manual_api_key = None;
        Ok(())
    }

    /// Effective API key from the environment or the manually saved key.
    pub fn effective_api_key(&self) -> Option<String> {
        env_api_key().or_else(|| self.manual_api_key.clone())
    }

    /// Whether a manual key is stored in `lens.key`.
    pub fn has_manual_api_key(&self) -> bool {
        self.manual_api_key.is_some()
    }

    /// Non-secret status label suitable for the Settings UI.
    pub fn api_key_status(&self) -> &'static str {
        if env_api_key().is_some() {
            "Environment"
        } else if self.manual_api_key.is_some() {
            "Saved (lens.key)"
        } else {
            "Not set"
        }
    }

    /// Hostname for Settings. Omit URL credentials, paths, and other parameters.
    pub fn endpoint_host(&self) -> String {
        reqwest::Url::parse(&self.api_base_url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_else(|| "Unavailable".into())
    }

    /// Atomically replace the config with validated settings.
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        self.write(path, true)?;
        Ok(())
    }

    /// Apply optional Finalsight runtime overrides without touching `config.json`.
    pub fn apply_env(&mut self) -> Result<()> {
        self.apply_env_with(|key| std::env::var(key).ok())
    }

    fn apply_env_with(&mut self, mut get: impl FnMut(&str) -> Option<String>) -> Result<()> {
        let non_empty = |value: Option<String>| value.filter(|v| !v.trim().is_empty());
        let mut pick = |primary, legacy| non_empty(get(primary)).or_else(|| non_empty(get(legacy)));
        if let Some(url) = pick("FINALSIGHT_API_BASE_URL", "LENS_API_BASE_URL") {
            self.api_base_url = url;
        }
        if let Some(model) = pick("FINALSIGHT_MODEL", "LENS_MODEL") {
            self.model = model;
        }
        if let Some(mock) = pick("FINALSIGHT_MOCK", "LENS_MOCK") {
            self.mock = match mock.trim().to_ascii_lowercase().as_str() {
                "true" | "1" => true,
                "false" | "0" => false,
                _ => return Err(Error::new("FINALSIGHT_MOCK must be true or false")),
            };
        }
        self.validate()
    }

    fn validate(&self) -> Result<()> {
        validate_capacity(self.max_shots)?;
        if !self.font_size.is_finite() || self.font_size <= 0.0 {
            return Err(Error::new("fontSize must be finite and positive"));
        }
        if !(0.0..=1.0).contains(&self.opacity) {
            return Err(Error::new("opacity must be between 0 and 1"));
        }
        if self.api_base_url.trim().is_empty() || self.model.trim().is_empty() {
            return Err(Error::new("apiBaseUrl and model must be nonempty"));
        }
        Ok(())
    }

    fn write(&self, path: &Path, replace: bool) -> Result<bool> {
        let mut bytes = serde_json::to_vec_pretty(self)
            .map_err(|error| Error::new(format!("Could not encode config. {error}")))?;
        bytes.push(b'\n');
        write_private_bytes(path, &bytes, replace)
    }
}

const DEFAULT_API_BASE_URL: &str = "https://api.openai.com";
const DEFAULT_OPENAI_MODEL: &str = "gpt-4o-mini";
const GEMINI_API_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta/openai/";
const GEMINI_MODEL: &str = "gemini-2.5-flash";

const DOTENV_KEYS: [&str; 8] = [
    "FINALSIGHT_API_BASE_URL",
    "FINALSIGHT_MODEL",
    "FINALSIGHT_MOCK",
    "FINALSIGHT_API_KEY",
    "LENS_API_BASE_URL",
    "LENS_MODEL",
    "LENS_MOCK",
    "LENS_API_KEY",
];

/// Load supported keys from `.env` files into the process environment.
/// Earlier files and existing environment variables take priority.
pub fn apply_dotenv_files(paths: &[PathBuf]) {
    for path in paths {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        for (key, value) in parse_dotenv(&text) {
            if std::env::var_os(&key).is_none() {
                std::env::set_var(key, value);
            }
        }
    }
}

fn parse_dotenv(text: &str) -> Vec<(String, String)> {
    let mut values = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if !DOTENV_KEYS.contains(&key) {
            continue;
        }
        let mut value = value.trim();
        let bytes = value.as_bytes();
        if value.len() >= 2 {
            let first = bytes[0];
            if (first == b'"' || first == b'\'') && bytes[value.len() - 1] == first {
                value = &value[1..value.len() - 1];
            }
        }
        if !value.is_empty() {
            values.push((key.to_owned(), value.to_owned()));
        }
    }
    values
}

pub(crate) fn env_api_key() -> Option<String> {
    ["FINALSIGHT_API_KEY", "LENS_API_KEY"]
        .into_iter()
        .find_map(|name| {
            std::env::var(name)
                .ok()
                .map(|key| key.trim().to_owned())
                .filter(|key| !key.is_empty())
        })
}

fn normalize_manual_api_key(raw: &str) -> Result<String> {
    let key = raw.trim();
    if key.is_empty() || key.chars().any(|ch| ch.is_control()) {
        return Err(Error::new("API key must be a single non-empty line"));
    }
    Ok(key.to_owned())
}

fn write_private_bytes(path: &Path, bytes: &[u8], replace: bool) -> Result<bool> {
    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let temp = path.with_file_name(format!(".lens-config-{}-{id}.tmp", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temp)
        .map_err(|error| config_io_error(path, "write", error))?;

    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if replace {
            fs::rename(&temp, path)?;
        } else if let Err(error) = fs::hard_link(&temp, path) {
            if error.kind() == io::ErrorKind::AlreadyExists {
                return Ok(false);
            }
            return Err(error);
        }
        Ok(true)
    })();
    if !replace || result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map_err(|error| config_io_error(path, "write", error))
}

fn config_io_error(path: &Path, operation: &str, error: io::Error) -> Error {
    Error::new(format!("Could not {operation} {}. {error}", path.display()))
}

fn empty_api_key<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<String, D::Error> {
    let key = String::deserialize(deserializer)?;
    if !key.is_empty() {
        return Err(serde::de::Error::custom("apiKey must be empty"));
    }
    Ok(key)
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_base_url: "https://api.openai.com".into(),
            api_key: String::new(),
            model: "gpt-4o-mini".into(),
            capture_window_bounds: true,
            max_shots: MAX_SHOTS,
            font_size: DEFAULT_FONT_SIZE,
            opacity: DEFAULT_OPACITY,
            hotkeys: Hotkeys::default(),
            mock: false,
            log_to_disk: false,
            cursor_cue: true,
            auto_hide_on_capture: true,
            manual_api_key: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Hotkeys {
    pub capture: String,
    pub send: String,
    pub drop_last: String,
    pub preview: String,
    pub new_session: String,
    pub hide: String,
    pub toggle_click_through: String,
    pub toggle_opacity: String,
    pub opacity_dec: String,
    pub opacity_inc: String,
    pub peek: String,
    pub copy: String,
    pub quit: String,
    pub vim_left: String,
    pub vim_down: String,
    pub vim_up: String,
    pub vim_right: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            capture: "Ctrl+Shift+Space".into(),
            send: "Ctrl+Shift+Enter".into(),
            drop_last: "Ctrl+Shift+Backspace".into(),
            preview: "Ctrl+Shift+P".into(),
            new_session: "Ctrl+Shift+N".into(),
            hide: "Shift+Option+X".into(),
            toggle_click_through: "Ctrl+Shift+C".into(),
            toggle_opacity: "Ctrl+Shift+O".into(),
            opacity_dec: "Ctrl+Shift+Minus".into(),
            opacity_inc: "Ctrl+Shift+Equal".into(),
            peek: "Ctrl+Shift+V".into(),
            copy: "Ctrl+Shift+A".into(),
            quit: "Ctrl+Shift+Q".into(),
            vim_left: "Ctrl+Alt+H".into(),
            vim_down: "Ctrl+Alt+J".into(),
            vim_up: "Ctrl+Alt+K".into(),
            vim_right: "Ctrl+Alt+L".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::Barrier;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            static NEXT_DIR: AtomicU64 = AtomicU64::new(0);
            let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("finalsight-test-{}-{id}", std::process::id()));
            fs::create_dir(&path).expect("create test directory");
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn concurrent_first_run_reads_complete_defaults() {
        let directory = TestDirectory::new();
        let path = directory.0.join("config.json");
        let start = Barrier::new(8);

        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    start.wait();
                    let config = Config::load(&path).expect("load config");
                    assert_eq!(config.max_shots, 10);
                    assert_eq!(config.hotkeys.capture, "Ctrl+Shift+Space");
                });
            }
        });
        assert_eq!(fs::read_dir(&directory.0).expect("list files").count(), 1);
    }

    #[test]
    fn partial_settings_round_trip_and_invalid_save_preserves_file() {
        let directory = TestDirectory::new();
        let path = directory.0.join("config.json");
        fs::write(&path, r#"{"hotkeys":{"hide":"Ctrl+H"},"mock":true}"#).expect("write settings");

        let mut config = Config::load(&path).expect("load config");
        assert_eq!(config.hotkeys.hide, "Ctrl+H");
        assert_eq!(config.hotkeys.capture, "Ctrl+Shift+Space");
        config.max_shots = 5;
        config.save(&path).expect("save config");
        let saved = fs::read(&path).expect("read saved config");
        let reloaded = Config::load(&path).expect("reload config");
        assert!(reloaded.mock);
        assert_eq!(reloaded.max_shots, 5);
        assert_eq!(reloaded.hotkeys.hide, "Ctrl+H");

        config.max_shots = 11;
        assert!(config.save(&path).is_err());
        assert_eq!(fs::read(&path).expect("read config"), saved);
    }

    #[test]
    fn load_preserves_invalid_config_without_echoing_credentials() {
        let directory = TestDirectory::new();
        let path = directory.0.join("config.json");
        for original in [
            r#"{"apiKey":"synthetic-test-value"}"#,
            r#"{"maxShots":0}"#,
            "{",
        ] {
            fs::write(&path, original).expect("write invalid settings");

            let Err(error) = Config::load(&path) else {
                panic!("invalid settings were accepted");
            };
            assert!(!error.to_string().contains("synthetic-test-value"));
            assert_eq!(fs::read_to_string(&path).expect("read config"), original);
        }
    }

    #[test]
    fn env_overrides_ignore_empty_values_and_validate_mock_flag() {
        let mut config = Config::default();
        config
            .apply_env_with(|key| match key {
                "FINALSIGHT_API_BASE_URL" => Some("http://127.0.0.1:11434".into()),
                "FINALSIGHT_MODEL" => Some("   ".into()),
                "LENS_MOCK" => Some("false".into()),
                "FINALSIGHT_MOCK" => Some("true".into()),
                _ => None,
            })
            .expect("apply env");
        assert_eq!(config.api_base_url, "http://127.0.0.1:11434");
        assert_eq!(config.model, "gpt-4o-mini");
        assert!(config.mock);

        let err = config
            .apply_env_with(|key| (key == "LENS_MOCK").then(|| "maybe".into()))
            .expect_err("reject invalid LENS_MOCK");
        assert_eq!(err.to_string(), "FINALSIGHT_MOCK must be true or false");
    }

    #[test]
    fn dotenv_reads_only_supported_keys_and_strips_quotes() {
        let values = parse_dotenv(
            "# comment\nFINALSIGHT_API_BASE_URL=https://generativelanguage.googleapis.com/v1beta/openai/\nPATH=/bad\nexport FINALSIGHT_MODEL=\"gemini-2.5-flash\"\nLENS_MOCK=\nLENS_API_KEY='key'\n",
        );
        assert_eq!(
            values,
            [
                (
                    "FINALSIGHT_API_BASE_URL".to_owned(),
                    "https://generativelanguage.googleapis.com/v1beta/openai/".to_owned()
                ),
                ("FINALSIGHT_MODEL".to_owned(), "gemini-2.5-flash".to_owned()),
                ("LENS_API_KEY".to_owned(), "key".to_owned()),
            ]
        );
    }

    #[test]
    fn provider_selection_sets_endpoint_and_model() {
        let mut config = Config::default();
        config.select_provider_gemini();
        assert_eq!(config.api_base_url, GEMINI_API_BASE_URL);
        assert_eq!(config.model, GEMINI_MODEL);
        config.select_provider_openai();
        assert_eq!(config.api_base_url, DEFAULT_API_BASE_URL);
        assert_eq!(config.model, DEFAULT_OPENAI_MODEL);
    }

    #[test]
    fn manual_api_key_persists_outside_config_json_and_reloads() {
        let directory = TestDirectory::new();
        let path = directory.0.join("config.json");
        let mut config = Config::load(&path).expect("load config");
        assert!(!config.has_manual_api_key());
        assert!(config.save_manual_api_key(&path, "  \n").is_err());

        config
            .save_manual_api_key(&path, "  sk-manual-test-key  ")
            .expect("save manual key");
        assert!(config.has_manual_api_key());
        assert_eq!(
            fs::read_to_string(Config::api_key_path(&path)).expect("read key file"),
            "sk-manual-test-key\n"
        );
        // config.json keeps apiKey empty when saving settings.
        config.save(&path).expect("save config");
        let json = fs::read_to_string(&path).expect("read config json");
        assert!(!json.contains("sk-manual-test-key"));

        let mut reloaded = Config::load(&path).expect("reload config");
        assert!(reloaded.has_manual_api_key());
        assert_eq!(
            reloaded.effective_api_key().as_deref(),
            Some("sk-manual-test-key")
        );
        reloaded
            .clear_manual_api_key(&path)
            .expect("clear manual key");
        assert!(!reloaded.has_manual_api_key());
        assert!(!Config::api_key_path(&path).exists());
    }

    #[test]
    fn opacity_step_and_toggle_reach_transparent_range_and_restore() {
        let mut restore = DEFAULT_OPACITY;
        assert!((step_opacity(0.10, -2) - MIN_OPACITY).abs() < 1e-6);
        assert!((step_opacity(0.95, 3) - MAX_OPACITY).abs() < 1e-6);
        assert!((step_opacity(0.82, -1) - 0.75).abs() < 1e-6);

        let ghost = toggle_opacity(0.65, &mut restore);
        assert!((ghost - GHOST_OPACITY).abs() < 1e-6);
        assert!((restore - 0.65).abs() < 1e-6);
        assert!((toggle_opacity(ghost, &mut restore) - 0.65).abs() < 1e-6);
    }
}
