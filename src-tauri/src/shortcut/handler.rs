//! Routes shortcut presses from either shortcut backend to their actions.

use log::warn;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

use super::tauri_impl::PLAYBACK_ALWAYS_REGISTERED;
use crate::actions::{seek, step_speed, toggle_pause};
use crate::managers::tts::TTSManager;
use crate::settings::{
    PLAY_PAUSE_BINDING, SEEK_BACK_BINDING, SEEK_FORWARD_BINDING, SPEAK_BINDING, SPEED_DOWN_BINDING,
    SPEED_UP_BINDING,
};
use crate::ActionCoordinator;

/// Whether a shortcut's key is held down.
static SHORTCUT_HELD: AtomicBool = AtomicBool::new(false);

/// Waits until the shortcut's key is released, or `timeout` passes. On X11
/// the app that registered a shortcut receives every key event while its key
/// is held, so a copy keystroke sent before then reaches Parrot instead of
/// the app with the selection.
#[cfg(target_os = "linux")]
pub fn wait_for_shortcut_release(timeout: std::time::Duration) {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + timeout;
    while SHORTCUT_HELD.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn handle_shortcut_event(app: &AppHandle, binding_id: &str, is_pressed: bool) {
    SHORTCUT_HELD.store(is_pressed, Ordering::SeqCst);
    match binding_id {
        SPEAK_BINDING => match app.try_state::<ActionCoordinator>() {
            Some(coordinator) => coordinator.send(is_pressed),
            None => warn!("ActionCoordinator is not initialized"),
        },
        // Pauses or resumes speech; with nothing to read yet, starts reading
        // the selection, as the speak shortcut does. Off Linux it's only
        // registered while speech plays, so there it only pauses and resumes.
        PLAY_PAUSE_BINDING => {
            if !is_pressed {
                return;
            }
            if speech_has_request(app) {
                toggle_pause(app);
            } else if !PLAYBACK_ALWAYS_REGISTERED {
                // Off Linux a press can still arrive just after speech ends,
                // before the shortcut is released; it mustn't start reading.
            } else if let Some(coordinator) = app.try_state::<ActionCoordinator>() {
                coordinator.send(true);
                coordinator.send(false);
            }
        }
        SEEK_BACK_BINDING => {
            if is_pressed {
                seek(app, false);
            }
        }
        SEEK_FORWARD_BINDING => {
            if is_pressed {
                seek(app, true);
            }
        }
        // Speed shortcuts only work while speech plays, like the others.
        SPEED_DOWN_BINDING | SPEED_UP_BINDING => {
            if is_pressed && speech_is_playing(app) {
                step_speed(app, binding_id == SPEED_UP_BINDING);
            }
        }
        _ => warn!("No action for shortcut '{binding_id}'"),
    }
}

/// Runs a shortcut's action once, as pressing and releasing its keys does.
pub fn run_action(app: &AppHandle, binding_id: &str) {
    handle_shortcut_event(app, binding_id, true);
    handle_shortcut_event(app, binding_id, false);
}

/// Whether speech is being prepared, playing or paused.
fn speech_has_request(app: &AppHandle) -> bool {
    app.try_state::<Arc<TTSManager>>()
        .is_some_and(|speech| speech.has_active_request())
}

fn speech_is_playing(app: &AppHandle) -> bool {
    app.try_state::<Arc<TTSManager>>()
        .is_some_and(|speech| speech.is_playing())
}
