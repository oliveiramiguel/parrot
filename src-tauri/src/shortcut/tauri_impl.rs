//! Registers shortcuts with Tauri's global-shortcut plugin.

use log::{error, warn};
#[cfg(not(target_os = "linux"))]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

#[cfg(not(target_os = "linux"))]
use crate::settings::get_settings;
use crate::settings::{self, ShortcutBinding};

use super::handler::handle_shortcut_event;

/// Initialize shortcuts using Tauri's global-shortcut plugin
pub fn init_shortcuts(app: &AppHandle) {
    let default_bindings = settings::get_default_settings().bindings;
    let user_settings = settings::load_or_create_app_settings(app);

    // Register all default shortcuts, applying user customizations
    for (id, default_binding) in default_bindings {
        if settings::is_playback_binding(&id) && !PLAYBACK_ALWAYS_REGISTERED {
            continue; // Skip dynamically-managed shortcuts
        }
        let binding = user_settings
            .bindings
            .get(&id)
            .cloned()
            .unwrap_or(default_binding);
        if is_disabled(&binding.current_binding) {
            continue;
        }

        if let Err(e) = register_shortcut(app, binding) {
            error!("Failed to register shortcut {} during init: {}", id, e);
        }
    }
}

/// Whether the playback shortcuts stay registered all the time instead of
/// only while speech plays. On Linux, registering and unregistering global
/// shortcuts while the app runs is unreliable (the X11 backend can hang or
/// crash), so they're registered once, like the speak shortcut, and do
/// nothing while no speech plays.
pub const PLAYBACK_ALWAYS_REGISTERED: bool = cfg!(target_os = "linux");

/// Whether a binding is turned off.
pub fn is_disabled(binding: &str) -> bool {
    binding.eq_ignore_ascii_case("disabled")
}

/// Checks that Tauri's global-shortcut plugin can register `raw`: modifiers
/// plus exactly one main key, which rules out modifier-only and fn shortcuts.
pub fn validate_shortcut(raw: &str) -> Result<(), String> {
    if raw.trim().is_empty() {
        return Err("Shortcut cannot be empty".into());
    }
    raw.parse::<Shortcut>()
        .map(|_| ())
        .map_err(|e| format!("Couldn't read shortcut '{raw}': {e}"))
}

/// Register a shortcut using Tauri's global-shortcut plugin
pub fn register_shortcut(app: &AppHandle, binding: ShortcutBinding) -> Result<(), String> {
    let shortcut = match binding.current_binding.parse::<Shortcut>() {
        Ok(s) => s,
        Err(e) => {
            let error_msg = format!(
                "Failed to parse shortcut '{}': {}",
                binding.current_binding, e
            );
            error!("register_tauri_shortcut parse error: {}", error_msg);
            return Err(error_msg);
        }
    };

    // Prevent duplicate registrations that would silently shadow one another
    if app.global_shortcut().is_registered(shortcut) {
        let error_msg = format!("Shortcut '{}' is already in use", binding.current_binding);
        warn!("register_tauri_shortcut duplicate error: {}", error_msg);
        return Err(error_msg);
    }

    // Clone binding.id for use in the closure
    let binding_id_for_closure = binding.id.clone();

    app.global_shortcut()
        .on_shortcut(shortcut, move |app_handle, scut, event| {
            if scut == &shortcut {
                let is_pressed = event.state == ShortcutState::Pressed;
                handle_shortcut_event(app_handle, &binding_id_for_closure, is_pressed);
            }
        })
        .map_err(|e| {
            let error_msg = format!(
                "Couldn't register shortcut '{}': {}",
                binding.current_binding, e
            );
            error!("register_tauri_shortcut registration error: {}", error_msg);
            error_msg
        })?;

    Ok(())
}

/// Unregister a shortcut from Tauri's global-shortcut plugin
pub fn unregister_shortcut(app: &AppHandle, binding: ShortcutBinding) -> Result<(), String> {
    let shortcut = match binding.current_binding.parse::<Shortcut>() {
        Ok(s) => s,
        Err(e) => {
            let error_msg = format!(
                "Failed to parse shortcut '{}' for unregistration: {}",
                binding.current_binding, e
            );
            error!("unregister_tauri_shortcut parse error: {}", error_msg);
            return Err(error_msg);
        }
    };

    app.global_shortcut().unregister(shortcut).map_err(|e| {
        let error_msg = format!(
            "Failed to unregister shortcut '{}': {}",
            binding.current_binding, e
        );
        error!("unregister_tauri_shortcut error: {}", error_msg);
        error_msg
    })?;

    Ok(())
}

/// Whether the playback shortcuts should be registered: true while speech plays.
#[cfg(not(target_os = "linux"))]
static PLAYBACK_WANTED: AtomicBool = AtomicBool::new(false);
/// Serializes applying `PLAYBACK_WANTED`, so the latest request wins even
/// when the background tasks run out of order.
#[cfg(not(target_os = "linux"))]
static PLAYBACK_LOCK: Mutex<()> = Mutex::new(());

/// Registers or unregisters the playback shortcuts (play/pause, skip back,
/// skip forward) to match `wanted`. Runs on a background task, because
/// callers include the main thread, which the plugin needs.
#[cfg(not(target_os = "linux"))]
fn sync_playback_shortcuts(app: &AppHandle, wanted: bool) {
    PLAYBACK_WANTED.store(wanted, Ordering::SeqCst);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _guard = PLAYBACK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let wanted = PLAYBACK_WANTED.load(Ordering::SeqCst);
        let bindings = get_settings(&app).bindings;
        for id in settings::PLAYBACK_BINDINGS {
            let Some(binding) = bindings.get(id).cloned() else {
                continue;
            };
            // "disabled" doesn't parse, so turned-off shortcuts are skipped.
            let Ok(shortcut) = binding.current_binding.parse::<Shortcut>() else {
                continue;
            };
            let registered = app.global_shortcut().is_registered(shortcut);
            if wanted && !registered {
                let _ = register_shortcut(&app, binding);
            } else if !wanted && registered {
                let _ = unregister_shortcut(&app, binding);
            }
        }
    });
}

/// Register the playback shortcuts (called when speaking starts). On Linux
/// they're registered at startup instead.
pub fn register_playback_shortcuts(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    let _ = app;
    #[cfg(not(target_os = "linux"))]
    sync_playback_shortcuts(app, true);
}

/// Unregister the playback shortcuts (called when speaking stops). On Linux
/// they stay registered.
pub fn unregister_playback_shortcuts(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    let _ = app;
    #[cfg(not(target_os = "linux"))]
    sync_playback_shortcuts(app, false);
}
