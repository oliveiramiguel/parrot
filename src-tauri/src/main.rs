// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(target_os = "linux")]
    {
        // DMABUF renderer causes crashes on various GPU/display server configurations
        // See: https://github.com/tauri-apps/tauri/issues/9394
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");

        let var = |name: &str| std::env::var(name).ok();
        if needs_xwayland(
            var("XDG_CURRENT_DESKTOP").as_deref(),
            var("WAYLAND_DISPLAY").as_deref(),
            var("DISPLAY").as_deref(),
            var("GDK_BACKEND").as_deref(),
        ) {
            std::env::set_var("GDK_BACKEND", "x11");
        }
    }

    parrot_app_lib::run()
}

/// Whether to run through XWayland. On Cinnamon's Wayland session the overlay
/// never appears as a layer-shell window, but it does as an X11 window. A
/// GDK_BACKEND that the user set wins.
#[cfg(target_os = "linux")]
fn needs_xwayland(
    desktop: Option<&str>,
    wayland_display: Option<&str>,
    x11_display: Option<&str>,
    gdk_backend: Option<&str>,
) -> bool {
    let is_set = |value: Option<&str>| value.is_some_and(|value| !value.is_empty());
    let is_cinnamon = desktop.is_some_and(|desktop| {
        desktop
            .split(':')
            .any(|name| name.eq_ignore_ascii_case("X-Cinnamon") || name == "Cinnamon")
    });
    is_cinnamon && is_set(wayland_display) && is_set(x11_display) && !is_set(gdk_backend)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::needs_xwayland;

    const WAYLAND: Option<&str> = Some("wayland-0");
    const X11: Option<&str> = Some(":0");

    #[test]
    fn cinnamon_on_wayland_runs_through_xwayland() {
        assert!(needs_xwayland(Some("X-Cinnamon"), WAYLAND, X11, None));
    }

    #[test]
    fn other_sessions_and_an_explicit_backend_are_left_alone() {
        assert!(!needs_xwayland(Some("X-Cinnamon"), None, X11, None));
        assert!(!needs_xwayland(Some("X-Cinnamon"), WAYLAND, None, None));
        assert!(!needs_xwayland(Some("GNOME"), WAYLAND, X11, None));
        assert!(!needs_xwayland(None, WAYLAND, X11, None));
        let explicit = Some("wayland");
        assert!(!needs_xwayland(Some("X-Cinnamon"), WAYLAND, X11, explicit));
    }
}
