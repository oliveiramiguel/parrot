//! Registers shortcuts with Tauri's global-shortcut plugin.

use log::{error, warn};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::settings::{self, get_settings, ShortcutBinding};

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
/// only while speech plays. Upstream never registered play/pause on Linux,
/// citing instability with registering shortcuts dynamically (a note from
/// Handy). On Linux they're registered once at startup, like the speak
/// shortcut, and again only when the user changes one in settings, as speak
/// always is; they do nothing while no speech plays.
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

// The playback shortcut sync below runs only off Linux, but compiles
// everywhere so the Linux build checks it too.

/// Whether the playback shortcuts should be registered: true while speech plays.
#[cfg_attr(target_os = "linux", allow(dead_code))]
static PLAYBACK_WANTED: AtomicBool = AtomicBool::new(false);
/// The playback shortcuts the sync registered, so it releases exactly those,
/// even after their bindings change or are turned off.
#[cfg_attr(target_os = "linux", allow(dead_code))]
static PLAYBACK_REGISTERED: Mutex<Vec<Shortcut>> = Mutex::new(Vec::new());

/// Registers the playback shortcuts (`settings::PLAYBACK_BINDINGS`) while
/// `PLAYBACK_WANTED` is set and releases them otherwise. `wanted` updates it
/// first. Runs on a background task, because callers include the main
/// thread, which the plugin needs; the lock makes the latest state win even
/// when tasks run out of order.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn sync_playback_shortcuts(app: &AppHandle, wanted: Option<bool>) {
    if let Some(wanted) = wanted {
        PLAYBACK_WANTED.store(wanted, Ordering::SeqCst);
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut registered = PLAYBACK_REGISTERED
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let desired: Vec<(ShortcutBinding, Shortcut)> = if PLAYBACK_WANTED.load(Ordering::SeqCst) {
            let bindings = get_settings(&app).bindings;
            settings::PLAYBACK_BINDINGS
                .iter()
                .filter_map(|id| bindings.get(*id).cloned())
                // "disabled" doesn't parse, so turned-off shortcuts are skipped.
                .filter_map(|b| {
                    let shortcut = b.current_binding.parse::<Shortcut>().ok()?;
                    Some((b, shortcut))
                })
                .collect()
        } else {
            Vec::new()
        };
        // Release what is no longer wanted, including keys a binding had
        // before it changed.
        registered.retain(|shortcut| {
            let keep = desired.iter().any(|(_, wanted)| wanted == shortcut);
            if !keep {
                let _ = app.global_shortcut().unregister(*shortcut);
            }
            keep
        });
        for (binding, shortcut) in desired {
            if !registered.contains(&shortcut) && register_shortcut(&app, binding).is_ok() {
                registered.push(shortcut);
            }
        }
    });
}

/// Register the playback shortcuts (called when speaking starts). On Linux
/// they're registered at startup instead.
pub fn register_playback_shortcuts(app: &AppHandle) {
    if !PLAYBACK_ALWAYS_REGISTERED {
        sync_playback_shortcuts(app, Some(true));
    }
}

/// Unregister the playback shortcuts (called when speaking stops). On Linux
/// they stay registered.
pub fn unregister_playback_shortcuts(app: &AppHandle) {
    if !PLAYBACK_ALWAYS_REGISTERED {
        sync_playback_shortcuts(app, Some(false));
    }
}

/// Applies a change to a playback binding: while speech plays, releases the
/// old key and registers the new one. On Linux, change_binding re-registers
/// the binding itself.
pub fn resync_playback_shortcuts(app: &AppHandle) {
    if !PLAYBACK_ALWAYS_REGISTERED {
        sync_playback_shortcuts(app, None);
    }
}
