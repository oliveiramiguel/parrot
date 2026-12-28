use log::{debug, warn};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use specta::Type;
use std::collections::HashMap;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::Shortcut;
use tauri_plugin_store::StoreExt;

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

// Custom deserializer to handle both old numeric format (1-5) and new string format ("trace", "debug", etc.)
impl<'de> Deserialize<'de> for LogLevel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct LogLevelVisitor;

        impl<'de> Visitor<'de> for LogLevelVisitor {
            type Value = LogLevel;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a string or integer representing log level")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<LogLevel, E> {
                match value.to_lowercase().as_str() {
                    "trace" => Ok(LogLevel::Trace),
                    "debug" => Ok(LogLevel::Debug),
                    "info" => Ok(LogLevel::Info),
                    "warn" => Ok(LogLevel::Warn),
                    "error" => Ok(LogLevel::Error),
                    _ => Err(E::unknown_variant(
                        value,
                        &["trace", "debug", "info", "warn", "error"],
                    )),
                }
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<LogLevel, E> {
                match value {
                    1 => Ok(LogLevel::Trace),
                    2 => Ok(LogLevel::Debug),
                    3 => Ok(LogLevel::Info),
                    4 => Ok(LogLevel::Warn),
                    5 => Ok(LogLevel::Error),
                    _ => Err(E::invalid_value(de::Unexpected::Unsigned(value), &"1-5")),
                }
            }
        }

        deserializer.deserialize_any(LogLevelVisitor)
    }
}

impl From<LogLevel> for tauri_plugin_log::LogLevel {
    fn from(level: LogLevel) -> Self {
        match level {
            LogLevel::Trace => tauri_plugin_log::LogLevel::Trace,
            LogLevel::Debug => tauri_plugin_log::LogLevel::Debug,
            LogLevel::Info => tauri_plugin_log::LogLevel::Info,
            LogLevel::Warn => tauri_plugin_log::LogLevel::Warn,
            LogLevel::Error => tauri_plugin_log::LogLevel::Error,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Type)]
pub struct ShortcutBinding {
    pub id: String,
    pub name: String,
    pub description: String,
    pub default_binding: String,
    pub current_binding: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "lowercase")]
pub enum OverlayPosition {
    None,
    // Parrot 26.11.1 and earlier could also place the overlay at the top.
    #[serde(alias = "top")]
    Bottom,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelUnloadTimeout {
    #[default]
    Never,
    Immediately,
    // serde's snake_case turns `Min2` into "min2" while specta exports "min_2",
    // so spell the wire names out to keep Rust and the TS bindings in agreement.
    #[serde(rename = "min_2", alias = "min2")]
    Min2,
    #[serde(rename = "min_5", alias = "min5")]
    Min5,
    #[serde(rename = "min_10", alias = "min10")]
    Min10,
    #[serde(rename = "min_15", alias = "min15")]
    Min15,
    #[serde(rename = "hour_1", alias = "hour1")]
    Hour1,
    #[serde(rename = "sec_5", alias = "sec5")]
    Sec5, // Debug mode only
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum HistoryRetentionPeriod {
    Never,
    PreserveLimit,
    // Explicit names: serde writes "days3", which specta would emit as "days_3".
    #[serde(rename = "days3")]
    Days3,
    #[serde(rename = "weeks2")]
    Weeks2,
    #[serde(rename = "months3")]
    Months3,
}

impl ModelUnloadTimeout {
    /// Parse a UI or stored timeout value.
    ///
    /// Accepts both serde snake_case (`min_5`) and the compact UI leftovers
    /// (`min5`) so a settings write round-trips after restart.
    pub fn from_setting_value(value: &str) -> Result<Self, String> {
        serde_json::from_value(serde_json::Value::String(value.to_string()))
            .map_err(|_| format!("Invalid model unload timeout: {value}"))
    }

    pub fn to_minutes(self) -> Option<u64> {
        match self {
            ModelUnloadTimeout::Never => None,
            ModelUnloadTimeout::Immediately => Some(0), // Special case for immediate unloading
            ModelUnloadTimeout::Min2 => Some(2),
            ModelUnloadTimeout::Min5 => Some(5),
            ModelUnloadTimeout::Min10 => Some(10),
            ModelUnloadTimeout::Min15 => Some(15),
            ModelUnloadTimeout::Hour1 => Some(60),
            ModelUnloadTimeout::Sec5 => Some(0), // Special case for debug - handled separately
        }
    }

    pub fn to_seconds(self) -> Option<u64> {
        match self {
            ModelUnloadTimeout::Never => None,
            ModelUnloadTimeout::Immediately => Some(0), // Special case for immediate unloading
            ModelUnloadTimeout::Sec5 => Some(5),
            _ => self.to_minutes().map(|m| m * 60),
        }
    }
}

/* still handy for composing the initial JSON in the store ------------- */
#[derive(Serialize, Deserialize, Debug, Clone, Type)]
pub struct AppSettings {
    pub bindings: HashMap<String, ShortcutBinding>,
    #[serde(default = "default_start_hidden")]
    pub start_hidden: bool,
    #[serde(default = "default_autostart_enabled")]
    pub autostart_enabled: bool,
    #[serde(default = "default_update_checks_enabled")]
    pub update_checks_enabled: bool,
    #[serde(default = "default_model")]
    pub selected_model: String,
    #[serde(default)]
    pub selected_output_device: Option<String>,
    #[serde(default = "default_selected_language")]
    pub selected_language: String,
    #[serde(default)]
    pub selected_kokoro_voice: Option<String>,
    #[serde(default = "default_overlay_position")]
    pub overlay_position: OverlayPosition,
    #[serde(default = "default_log_level")]
    pub log_level: LogLevel,
    #[serde(default)]
    pub model_unload_timeout: ModelUnloadTimeout,
    #[serde(default = "default_history_limit")]
    pub history_limit: usize,
    #[serde(default = "default_history_retention_period")]
    pub history_retention_period: HistoryRetentionPeriod,
    #[serde(default = "default_show_tray_icon")]
    pub show_tray_icon: bool,
    #[serde(default = "default_tts_speed")]
    pub tts_speed: f32,
    /// How far the skip back and skip forward controls move speech.
    #[serde(default = "default_seek_seconds")]
    pub seek_seconds: u32,
}

fn default_model() -> String {
    "".to_string()
}

fn default_start_hidden() -> bool {
    false
}

fn default_autostart_enabled() -> bool {
    false
}

fn default_update_checks_enabled() -> bool {
    true
}

fn default_selected_language() -> String {
    "auto".to_string()
}

fn default_overlay_position() -> OverlayPosition {
    #[cfg(target_os = "linux")]
    return OverlayPosition::None;
    #[cfg(not(target_os = "linux"))]
    return OverlayPosition::Bottom;
}

fn default_log_level() -> LogLevel {
    LogLevel::Debug
}

fn default_history_limit() -> usize {
    3
}

fn default_history_retention_period() -> HistoryRetentionPeriod {
    HistoryRetentionPeriod::PreserveLimit
}

fn default_show_tray_icon() -> bool {
    true
}

fn default_tts_speed() -> f32 {
    1.0
}

/// Fastest speech speed. The time stretcher (wsola) honors up to 4x.
pub const MAX_TTS_SPEED: f32 = 3.0;
pub const MIN_TTS_SPEED: f32 = 0.5;

/// Speeds the speed shortcuts step through: 0.5x to 3x in steps of 0.25.
/// The overlay and Settings offer the same ones (TTS_SPEEDS in ttsSpeed.ts).
pub const SPEED_STEPS: [f32; 11] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 2.75, 3.0];

fn default_seek_seconds() -> u32 {
    5
}

/// Longest skip the seek controls can be set to.
pub const MAX_SEEK_SECONDS: u32 = 60;

pub const SETTINGS_STORE_PATH: &str = "settings_store.json";

/// Shortcut binding IDs. They're keys in the saved settings file, so renaming
/// one would drop the shortcut a user has set.
pub const SPEAK_BINDING: &str = "speak";
pub const PLAY_PAUSE_BINDING: &str = "play_pause";
pub const SEEK_BACK_BINDING: &str = "seek_back";
pub const SEEK_FORWARD_BINDING: &str = "seek_forward";
pub const SPEED_DOWN_BINDING: &str = "speed_down";
pub const SPEED_UP_BINDING: &str = "speed_up";

/// Shortcuts that control the speech playing. Each can be turned off. Except
/// on Linux, they're registered only while speech plays, so they don't take
/// their keys from other apps the rest of the time.
pub const PLAYBACK_BINDINGS: [&str; 5] = [
    PLAY_PAUSE_BINDING,
    SEEK_BACK_BINDING,
    SEEK_FORWARD_BINDING,
    SPEED_DOWN_BINDING,
    SPEED_UP_BINDING,
];

pub fn is_playback_binding(id: &str) -> bool {
    PLAYBACK_BINDINGS.contains(&id)
}

pub fn get_default_settings() -> AppSettings {
    #[cfg(target_os = "windows")]
    let default_shortcut = "ctrl+space";
    #[cfg(target_os = "macos")]
    let default_shortcut = "option+space";
    // Linux defaults use Ctrl+Alt+Shift, which apps rarely use, since
    // shortcuts there take their keys from every app (see PLAYBACK_BINDINGS).
    // Not Super: desktops that open their menu with Super (Cinnamon)
    // take the keyboard while it's held, so Super shortcuts never reach apps.
    // Checked free on Cinnamon, VS Code and Chrome. Not Ctrl+Alt+Shift+R,
    // which Cinnamon uses for screen recording.
    #[cfg(target_os = "linux")]
    let default_shortcut = "ctrl+alt+shift+space";
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let default_shortcut = "alt+space";

    let mut bindings = HashMap::new();
    bindings.insert(
        SPEAK_BINDING.to_string(),
        ShortcutBinding {
            id: SPEAK_BINDING.to_string(),
            name: "Read Aloud Shortcut".to_string(),
            description: "Read the selected text aloud. Press again to stop.".to_string(),
            default_binding: default_shortcut.to_string(),
            current_binding: default_shortcut.to_string(),
        },
    );
    #[cfg(target_os = "macos")]
    let default_play_pause_binding = "option+p";
    #[cfg(target_os = "linux")]
    let default_play_pause_binding = "ctrl+alt+shift+t";
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let default_play_pause_binding = "alt+p";
    // On Linux the playback shortcuts start on; elsewhere they start off.
    let playback_current = |default: &str| {
        if cfg!(target_os = "linux") {
            default.to_string()
        } else {
            "disabled".to_string()
        }
    };

    bindings.insert(
        PLAY_PAUSE_BINDING.to_string(),
        ShortcutBinding {
            id: PLAY_PAUSE_BINDING.to_string(),
            name: "Play/Pause Shortcut".to_string(),
            description: "Pause or resume speech. On Linux, also starts reading the selected text when nothing is playing.".to_string(),
            default_binding: default_play_pause_binding.to_string(),
            current_binding: playback_current(default_play_pause_binding),
        },
    );

    #[cfg(target_os = "macos")]
    let (default_seek_back, default_seek_forward) = ("option+left", "option+right");
    #[cfg(target_os = "linux")]
    let (default_seek_back, default_seek_forward) = ("ctrl+alt+shift+,", "ctrl+alt+shift+.");
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let (default_seek_back, default_seek_forward) = ("alt+left", "alt+right");
    #[cfg(target_os = "macos")]
    let (default_speed_down, default_speed_up) = ("option+-", "option+=");
    #[cfg(target_os = "linux")]
    let (default_speed_down, default_speed_up) = ("ctrl+alt+shift+-", "ctrl+alt+shift+=");
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let (default_speed_down, default_speed_up) = ("alt+-", "alt+=");

    bindings.insert(
        SEEK_BACK_BINDING.to_string(),
        ShortcutBinding {
            id: SEEK_BACK_BINDING.to_string(),
            name: "Skip Back Shortcut".to_string(),
            description: "Go back in the speech playing.".to_string(),
            default_binding: default_seek_back.to_string(),
            current_binding: playback_current(default_seek_back),
        },
    );
    bindings.insert(
        SEEK_FORWARD_BINDING.to_string(),
        ShortcutBinding {
            id: SEEK_FORWARD_BINDING.to_string(),
            name: "Skip Forward Shortcut".to_string(),
            description: "Go forward in the speech playing.".to_string(),
            default_binding: default_seek_forward.to_string(),
            current_binding: playback_current(default_seek_forward),
        },
    );
    bindings.insert(
        SPEED_DOWN_BINDING.to_string(),
        ShortcutBinding {
            id: SPEED_DOWN_BINDING.to_string(),
            name: "Slower Shortcut".to_string(),
            description: "Slow down the speech playing.".to_string(),
            default_binding: default_speed_down.to_string(),
            current_binding: playback_current(default_speed_down),
        },
    );
    bindings.insert(
        SPEED_UP_BINDING.to_string(),
        ShortcutBinding {
            id: SPEED_UP_BINDING.to_string(),
            name: "Faster Shortcut".to_string(),
            description: "Speed up the speech playing.".to_string(),
            default_binding: default_speed_up.to_string(),
            current_binding: playback_current(default_speed_up),
        },
    );

    AppSettings {
        bindings,
        start_hidden: default_start_hidden(),
        autostart_enabled: default_autostart_enabled(),
        update_checks_enabled: default_update_checks_enabled(),
        selected_model: "".to_string(),
        selected_output_device: None,
        selected_language: "auto".to_string(),
        selected_kokoro_voice: None,
        overlay_position: default_overlay_position(),
        log_level: default_log_level(),
        model_unload_timeout: ModelUnloadTimeout::Never,
        history_limit: default_history_limit(),
        history_retention_period: default_history_retention_period(),
        show_tray_icon: default_show_tray_icon(),
        tts_speed: default_tts_speed(),
        seek_seconds: default_seek_seconds(),
    }
}

/// Parses stored settings. If the whole object doesn't parse, keeps every
/// field that does and uses the default for each field that doesn't.
/// Returns the settings and whether any field was reset.
fn parse_settings(stored: &Value) -> (AppSettings, bool) {
    if let Ok(settings) = AppSettings::deserialize(stored) {
        return (settings, false);
    }
    let Some(stored) = stored.as_object() else {
        warn!("Stored settings are not a JSON object, using defaults");
        return (get_default_settings(), true);
    };

    let mut settings = get_default_settings();
    let mut merged = to_object(&settings);
    for (key, value) in stored {
        let value = if key == "bindings" {
            Value::Object(valid_bindings(value))
        } else {
            value.clone()
        };
        let mut candidate = merged.clone();
        candidate.insert(key.clone(), value);
        match AppSettings::deserialize(&Value::Object(candidate.clone())) {
            Ok(parsed) => {
                settings = parsed;
                merged = candidate;
            }
            Err(e) => warn!("Resetting setting `{key}` to its default: {e}"),
        }
    }
    (settings, true)
}

/// Returns the bindings that parse, so one bad entry doesn't reset the rest.
fn valid_bindings(value: &Value) -> Map<String, Value> {
    let Some(bindings) = value.as_object() else {
        return Map::new();
    };
    let mut valid = Map::new();
    for (id, binding) in bindings {
        if ShortcutBinding::deserialize(binding).is_ok() {
            valid.insert(id.clone(), binding.clone());
        } else {
            warn!("Ignoring invalid binding `{id}`");
        }
    }
    valid
}

/// Updates each binding's name, description and default to this version's,
/// so resetting a shortcut uses the current default. Returns whether any
/// changed.
fn refresh_binding_defaults(settings: &mut AppSettings) -> bool {
    let mut changed = false;
    for (id, default) in get_default_settings().bindings {
        if let Some(binding) = settings.bindings.get_mut(&id) {
            if binding.default_binding != default.default_binding
                || binding.name != default.name
                || binding.description != default.description
            {
                binding.default_binding = default.default_binding;
                binding.name = default.name;
                binding.description = default.description;
                changed = true;
            }
        }
    }
    changed
}

/// Adds default bindings that are missing from `settings`. Returns whether
/// any were added.
/// A playback shortcut added this way starts off if its default key is
/// already in use, so it can't take the key of a shortcut the user set.
fn add_missing_bindings(settings: &mut AppSettings) -> bool {
    let mut added = false;
    for (id, mut binding) in get_default_settings().bindings {
        if settings.bindings.contains_key(&id) {
            continue;
        }
        if is_playback_binding(&id) && key_in_use(&settings.bindings, &binding.current_binding) {
            debug!("Adding binding {id} turned off: its default key is in use");
            binding.current_binding = "disabled".to_string();
        } else {
            debug!("Adding missing binding: {id}");
        }
        settings.bindings.insert(id, binding);
        added = true;
    }
    added
}

/// Whether a binding already uses the shortcut `key`.
fn key_in_use(bindings: &HashMap<String, ShortcutBinding>, key: &str) -> bool {
    let Ok(shortcut) = key.parse::<Shortcut>() else {
        return false;
    };
    bindings.values().any(|binding| {
        binding
            .current_binding
            .parse::<Shortcut>()
            .is_ok_and(|other| other == shortcut)
    })
}

/// Merges `settings` into the stored object. Fields and bindings this version
/// doesn't know are kept, so older versions can still read the file. Bindings
/// that don't parse are dropped, because older versions reset all settings
/// when one doesn't.
fn merge_into_stored(stored: Option<Value>, settings: &AppSettings) -> Value {
    let mut merged = match stored {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    let mut bindings = merged
        .remove("bindings")
        .map(|value| valid_bindings(&value))
        .unwrap_or_default();
    let mut fields = to_object(settings);
    if let Some(Value::Object(current)) = fields.remove("bindings") {
        bindings.extend(current);
    }
    fields.insert("bindings".to_string(), Value::Object(bindings));
    merged.extend(fields);
    // Parrot 26.11.1 and earlier reset all settings when this field is missing.
    merged.entry("audio_feedback").or_insert(Value::Bool(false));
    Value::Object(merged)
}

fn to_object(settings: &AppSettings) -> Map<String, Value> {
    match serde_json::to_value(settings).expect("settings serialize to JSON") {
        Value::Object(map) => map,
        _ => unreachable!("AppSettings serializes to a JSON object"),
    }
}

/// Reads stored settings with this version's bindings: the ones an older
/// version didn't have, and current defaults. Returns the settings and
/// whether they differ from what is stored.
fn read_settings(stored: &Value) -> (AppSettings, bool) {
    let (mut settings, repaired) = parse_settings(stored);
    let added = add_missing_bindings(&mut settings);
    let refreshed = refresh_binding_defaults(&mut settings);
    (settings, repaired || added || refreshed)
}

pub fn load_or_create_app_settings(app: &AppHandle) -> AppSettings {
    let store = app
        .store(SETTINGS_STORE_PATH)
        .expect("Failed to initialize store");

    let Some(stored) = store.get("settings") else {
        let defaults = get_default_settings();
        store.set("settings", merge_into_stored(None, &defaults));
        return defaults;
    };

    let (settings, changed) = read_settings(&stored);
    debug!("Found existing settings: {:?}", settings);
    if changed {
        store.set("settings", merge_into_stored(Some(stored), &settings));
    }
    settings
}

pub fn get_settings(app: &AppHandle) -> AppSettings {
    let store = app
        .store(SETTINGS_STORE_PATH)
        .expect("Failed to initialize store");

    match store.get("settings") {
        // The settings page can ask before the shortcuts are initialized,
        // which is when an upgrade's new bindings are saved.
        Some(stored) => read_settings(&stored).0,
        None => get_default_settings(),
    }
}

pub fn write_settings(app: &AppHandle, settings: AppSettings) {
    let store = app
        .store(SETTINGS_STORE_PATH)
        .expect("Failed to initialize store");

    let merged = merge_into_stored(store.get("settings"), &settings);
    store.set("settings", merged);
}

pub fn get_bindings(app: &AppHandle) -> HashMap<String, ShortcutBinding> {
    let settings = get_settings(app);

    settings.bindings
}

/// The speed after `current` in `steps`: the next faster one if `faster`,
/// else the next slower one, staying at the ends.
pub fn step_speed(steps: &[f32], current: f32, faster: bool) -> f32 {
    let found = if faster {
        steps.iter().copied().find(|&s| s > current + 0.01)
    } else {
        steps.iter().rev().copied().find(|&s| s < current - 0.01)
    };
    found.unwrap_or(current)
}

pub fn get_history_limit(app: &AppHandle) -> usize {
    let settings = get_settings(app);
    settings.history_limit
}

pub fn get_history_retention_period(app: &AppHandle) -> HistoryRetentionPeriod {
    let settings = get_settings(app);
    settings.history_retention_period
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_TIMEOUTS: [ModelUnloadTimeout; 8] = [
        ModelUnloadTimeout::Never,
        ModelUnloadTimeout::Immediately,
        ModelUnloadTimeout::Min2,
        ModelUnloadTimeout::Min5,
        ModelUnloadTimeout::Min10,
        ModelUnloadTimeout::Min15,
        ModelUnloadTimeout::Hour1,
        ModelUnloadTimeout::Sec5,
    ];

    #[test]
    fn model_unload_timeout_round_trips_through_json() {
        for timeout in ALL_TIMEOUTS {
            let wire = serde_json::to_value(timeout).unwrap();
            let parsed: ModelUnloadTimeout = serde_json::from_value(wire).unwrap();
            assert_eq!(parsed, timeout);
        }
    }

    #[test]
    fn model_unload_timeout_durations() {
        assert_eq!(ModelUnloadTimeout::Never.to_seconds(), None);
        assert_eq!(ModelUnloadTimeout::Immediately.to_seconds(), Some(0));
        assert_eq!(ModelUnloadTimeout::Sec5.to_seconds(), Some(5));
        assert_eq!(ModelUnloadTimeout::Min2.to_seconds(), Some(120));
        assert_eq!(ModelUnloadTimeout::Min15.to_seconds(), Some(900));
        assert_eq!(ModelUnloadTimeout::Hour1.to_seconds(), Some(3600));
    }

    #[test]
    fn default_settings_round_trip_through_json() {
        let defaults = get_default_settings();
        let json = serde_json::to_value(&defaults).unwrap();
        let parsed: AppSettings = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&parsed).unwrap(), json);
        assert_eq!(parsed.model_unload_timeout, ModelUnloadTimeout::Never);
        assert!(parsed.bindings.contains_key("speak"));
    }

    #[test]
    fn every_model_unload_timeout_survives_settings_round_trip() {
        for timeout in ALL_TIMEOUTS {
            let mut settings = get_default_settings();
            settings.model_unload_timeout = timeout;
            let json = serde_json::to_value(&settings).unwrap();
            let parsed: AppSettings = serde_json::from_value(json).unwrap();
            assert_eq!(parsed.model_unload_timeout, timeout);
        }
    }

    #[test]
    fn settings_missing_newer_fields_fall_back_to_defaults() {
        let defaults = get_default_settings();
        let minimal = serde_json::json!({
            "bindings": serde_json::to_value(&defaults.bindings).unwrap(),
        });
        let parsed: AppSettings = serde_json::from_value(minimal).unwrap();
        assert_eq!(parsed.model_unload_timeout, ModelUnloadTimeout::Never);
        assert_eq!(parsed.selected_model, defaults.selected_model);
        assert_eq!(parsed.tts_speed, defaults.tts_speed);
        assert_eq!(parsed.history_limit, defaults.history_limit);
    }

    #[test]
    fn settings_with_removed_fields_still_load() {
        let mut stored = serde_json::to_value(get_default_settings()).unwrap();
        stored["tts_shorten_first_chunk"] = serde_json::json!(false);
        let (_, repaired) = parse_settings(&stored);
        assert!(!repaired);
    }

    #[test]
    fn model_unload_timeout_wire_names_match_typescript_bindings() {
        let cases = [
            (ModelUnloadTimeout::Never, "never"),
            (ModelUnloadTimeout::Immediately, "immediately"),
            (ModelUnloadTimeout::Min2, "min_2"),
            (ModelUnloadTimeout::Min5, "min_5"),
            (ModelUnloadTimeout::Min10, "min_10"),
            (ModelUnloadTimeout::Min15, "min_15"),
            (ModelUnloadTimeout::Hour1, "hour_1"),
            (ModelUnloadTimeout::Sec5, "sec_5"),
        ];
        let bindings = include_str!("../../src/bindings.ts");
        for (timeout, wire) in cases {
            assert_eq!(serde_json::to_value(timeout).unwrap(), wire);
            let parsed: ModelUnloadTimeout =
                serde_json::from_value(serde_json::json!(wire)).unwrap();
            assert_eq!(parsed, timeout);
            assert!(
                bindings.contains(&format!("\"{wire}\"")),
                "{wire} missing from bindings.ts"
            );
        }
    }

    #[test]
    fn model_unload_timeout_accepts_legacy_names() {
        for (legacy, expected) in [
            ("min2", ModelUnloadTimeout::Min2),
            ("min5", ModelUnloadTimeout::Min5),
            ("min10", ModelUnloadTimeout::Min10),
            ("min15", ModelUnloadTimeout::Min15),
            ("hour1", ModelUnloadTimeout::Hour1),
            ("sec5", ModelUnloadTimeout::Sec5),
        ] {
            let parsed: ModelUnloadTimeout =
                serde_json::from_value(serde_json::json!(legacy)).unwrap();
            assert_eq!(parsed, expected);
        }
    }

    #[test]
    fn model_unload_timeout_survives_settings_round_trip() {
        let mut settings = get_default_settings();
        settings.model_unload_timeout = ModelUnloadTimeout::Min5;
        let json = serde_json::to_value(&settings).unwrap();
        assert_eq!(json["model_unload_timeout"], "min_5");
        let parsed: AppSettings = serde_json::from_value(json).unwrap();
        assert_eq!(parsed.model_unload_timeout, ModelUnloadTimeout::Min5);
    }

    #[test]
    fn parses_unload_timeout_setting_from_either_form() {
        assert_eq!(
            ModelUnloadTimeout::from_setting_value("min_5").unwrap(),
            ModelUnloadTimeout::Min5
        );
        assert_eq!(
            ModelUnloadTimeout::from_setting_value("min5").unwrap(),
            ModelUnloadTimeout::Min5
        );
        assert!(ModelUnloadTimeout::from_setting_value("min3").is_err());
    }

    #[test]
    fn history_retention_wire_names_match_typescript_bindings() {
        let bindings = include_str!("../../src/bindings.ts");
        assert!(bindings.contains(
            r#"export type HistoryRetentionPeriod = "never" | "preserve_limit" | "days3" | "weeks2" | "months3""#
        ));
        for (period, wire) in [
            (HistoryRetentionPeriod::Never, "never"),
            (HistoryRetentionPeriod::PreserveLimit, "preserve_limit"),
            (HistoryRetentionPeriod::Days3, "days3"),
            (HistoryRetentionPeriod::Weeks2, "weeks2"),
            (HistoryRetentionPeriod::Months3, "months3"),
        ] {
            assert_eq!(serde_json::to_value(period).unwrap(), wire);
        }
    }

    fn stored_defaults() -> Value {
        serde_json::to_value(get_default_settings()).unwrap()
    }

    #[test]
    fn one_invalid_field_keeps_the_others() {
        let mut stored = stored_defaults();
        stored["tts_speed"] = serde_json::json!(1.5);
        stored["overlay_position"] = serde_json::json!("sideways");
        let (settings, repaired) = parse_settings(&stored);
        assert!(repaired);
        assert_eq!(settings.tts_speed, 1.5);
        assert_eq!(settings.overlay_position, default_overlay_position());
    }

    #[test]
    fn missing_bindings_keeps_the_others() {
        let mut stored = stored_defaults();
        stored.as_object_mut().unwrap().remove("bindings");
        stored["tts_speed"] = serde_json::json!(1.5);
        let (settings, repaired) = parse_settings(&stored);
        assert!(repaired);
        assert_eq!(settings.tts_speed, 1.5);
        assert!(settings.bindings.contains_key("speak"));
    }

    #[test]
    fn unknown_field_and_binding_survive_load_and_save() {
        let mut stored = stored_defaults();
        stored["removed_setting"] = serde_json::json!(42);
        stored["bindings"]["removed_action"] = serde_json::json!({
            "id": "removed_action",
            "name": "Removed",
            "description": "",
            "default_binding": "alt+r",
            "current_binding": "alt+r"
        });
        let (mut settings, _) = parse_settings(&stored);
        settings.tts_speed = 1.5;
        let saved = merge_into_stored(Some(stored), &settings);
        assert_eq!(saved["removed_setting"], 42);
        assert_eq!(saved["bindings"]["removed_action"]["id"], "removed_action");
        assert_eq!(saved["tts_speed"], 1.5);
        assert!(saved["bindings"].get("speak").is_some());
    }

    #[test]
    fn repair_keeps_valid_values_and_drops_invalid_ones() {
        let mut stored = stored_defaults();
        stored["overlay_position"] = serde_json::json!("sideways");
        stored["bindings"]["speak"]["current_binding"] = serde_json::json!("ctrl+shift+s");
        stored["bindings"]["broken"] = serde_json::json!({ "id": "broken" });
        let (settings, repaired) = parse_settings(&stored);
        assert!(repaired);
        assert_eq!(settings.bindings["speak"].current_binding, "ctrl+shift+s");
        let saved = merge_into_stored(Some(stored), &settings);
        assert!(saved["bindings"].get("broken").is_none());
        assert!(!parse_settings(&saved).1);
    }

    #[test]
    fn saved_file_has_fields_older_versions_require() {
        let saved = merge_into_stored(None, &get_default_settings());
        assert!(saved.get("bindings").is_some());
        assert!(saved.get("audio_feedback").is_some());
    }

    #[test]
    fn valid_file_is_not_rewritten() {
        let (mut settings, repaired) = parse_settings(&stored_defaults());
        assert!(!repaired);
        assert!(!add_missing_bindings(&mut settings));
    }

    #[test]
    fn settings_from_an_older_version_are_read_with_every_binding() {
        let mut stored = serde_json::to_value(get_default_settings()).unwrap();
        let bindings = stored["bindings"].as_object_mut().unwrap();
        bindings.retain(|id, _| id == SPEAK_BINDING || id == PLAY_PAUSE_BINDING);

        let (settings, changed) = read_settings(&stored);

        assert!(changed);
        for id in PLAYBACK_BINDINGS {
            assert!(settings.bindings.contains_key(id), "{id}");
        }
        let saved = serde_json::to_value(&settings).unwrap();
        assert!(!read_settings(&saved).1, "nothing left to add");
    }

    #[test]
    fn speed_steps_up_and_down() {
        assert_eq!(step_speed(&SPEED_STEPS, 1.0, true), 1.25);
        assert_eq!(step_speed(&SPEED_STEPS, 1.0, false), 0.75);
        assert_eq!(step_speed(&SPEED_STEPS, 3.0, true), 3.0);
        assert_eq!(step_speed(&SPEED_STEPS, 0.5, false), 0.5);
        assert_eq!(step_speed(&SPEED_STEPS, 1.5, true), 1.75);
        assert_eq!(step_speed(&SPEED_STEPS, 2.5, false), 2.25);
    }

    #[test]
    fn playback_bindings_parse_or_are_disabled() {
        let bindings = get_default_settings().bindings;
        for id in PLAYBACK_BINDINGS {
            let binding = &bindings[id];
            let expected = if cfg!(target_os = "linux") {
                binding.default_binding.as_str()
            } else {
                "disabled"
            };
            assert_eq!(binding.current_binding, expected);
            assert!(
                binding.default_binding.parse::<Shortcut>().is_ok(),
                "{}",
                binding.default_binding
            );
        }
    }

    #[test]
    fn stale_binding_defaults_are_refreshed() {
        let mut settings = get_default_settings();
        assert!(!refresh_binding_defaults(&mut settings));
        let speak = settings.bindings.get_mut(SPEAK_BINDING).unwrap();
        speak.default_binding = "ctrl+alt+x".to_string();
        speak.current_binding = "ctrl+k".to_string();
        assert!(refresh_binding_defaults(&mut settings));
        let speak = &settings.bindings[SPEAK_BINDING];
        assert_eq!(
            speak.default_binding,
            get_default_settings().bindings[SPEAK_BINDING].default_binding
        );
        // The shortcut the user set is kept.
        assert_eq!(speak.current_binding, "ctrl+k");
    }

    #[test]
    fn added_binding_starts_off_when_its_key_is_taken() {
        let mut settings = get_default_settings();
        let speed_up = settings.bindings.remove(SPEED_UP_BINDING).unwrap();
        settings
            .bindings
            .get_mut(SPEAK_BINDING)
            .unwrap()
            .current_binding = speed_up.default_binding.clone();
        assert!(add_missing_bindings(&mut settings));
        assert_eq!(
            settings.bindings[SPEED_UP_BINDING].current_binding,
            "disabled"
        );
        assert_eq!(
            settings.bindings[SPEAK_BINDING].current_binding,
            speed_up.default_binding
        );
    }

    #[test]
    fn missing_default_binding_is_added() {
        let mut settings = get_default_settings();
        settings.bindings.remove("play_pause");
        assert!(add_missing_bindings(&mut settings));
        assert!(settings.bindings.contains_key("play_pause"));
    }

    #[test]
    fn stored_top_overlay_position_moves_to_bottom() {
        let mut stored = stored_defaults();
        stored["overlay_position"] = serde_json::json!("top");
        let (settings, repaired) = parse_settings(&stored);
        assert!(!repaired);
        assert_eq!(settings.overlay_position, OverlayPosition::Bottom);
    }
}
