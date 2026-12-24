//! Shows the film's picture inside the app window, above the web UI.
//!
//! mpv can draw into a window it is given (`--wid`). On Linux that only works
//! with X11 windows, so the app runs on X11 (through XWayland on a Wayland
//! desktop) and reserves a native area at the top of its window for mpv.
//! Where that is not possible the picture opens in a window of its own.

use std::sync::Arc;

use crate::player::Player;

/// Share of the window height the picture may take at most, in percent.
#[cfg(target_os = "linux")]
const MAX_HEIGHT_PERCENT: i32 = 35;

/// Must run before anything else starts: makes GTK use X11 when there is an
/// X server, because the picture cannot be embedded on plain Wayland.
pub fn prepare() {
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some() && std::env::var_os("GDK_BACKEND").is_none() {
        // SAFETY: called first thing in `run`, before any other thread exists
        // that could read or write the environment at the same time.
        unsafe { std::env::set_var("GDK_BACKEND", "x11") };
    }
}

/// Height of the picture area for a window of the given size: 16:9 across the
/// full width, but never more than `MAX_HEIGHT_PERCENT` of the window.
#[cfg(target_os = "linux")]
fn area_height(window_width: i32, window_height: i32) -> i32 {
    (window_width * 9 / 16)
        .min(window_height * MAX_HEIGHT_PERCENT / 100)
        .max(0)
}

/// Adds the picture area to the window and tells the player to draw into it.
/// Does nothing if the window system cannot embed; the player then keeps
/// opening its own window.
#[cfg(target_os = "linux")]
pub fn embed(window: &tauri::WebviewWindow, player: Arc<Player>) {
    use std::time::Duration;

    use gtk::glib;
    use gtk::prelude::*;

    let (Ok(vbox), Ok(gtk_window)) = (window.default_vbox(), window.gtk_window()) else {
        return;
    };
    let area = gtk::DrawingArea::new();
    // mpv needs a window of its own to draw into, not a share of the main one.
    area.set_has_window(true);
    area.set_size_request(-1, 0);
    area.connect_draw(|_, context| {
        context.set_source_rgb(0.0, 0.0, 0.0);
        let _ = context.paint();
        glib::Propagation::Proceed
    });
    vbox.pack_start(&area, false, true, 0);
    vbox.reorder_child(&area, 0);
    area.show();
    area.realize();

    let Some(gdk_window) = area.window() else {
        return;
    };
    if !gdk_window.ensure_native() {
        return;
    }
    let Ok(x11_window) = gdk_window.downcast::<gdkx11::X11Window>() else {
        // GTK runs on Wayland; there is no window id mpv could use.
        return;
    };
    // The id is 32 bits wide on 32-bit systems, hence the conversion.
    #[allow(clippy::useless_conversion)]
    let id = u64::from(x11_window.xid());
    player.set_video_window(Some(id));

    // The area is only as tall as needed: nothing without a picture.
    glib::timeout_add_local(Duration::from_millis(200), move || {
        let (width, height) = gtk_window.size();
        let wanted = if player.shows_picture() {
            area_height(width, height)
        } else {
            0
        };
        if area.height_request() != wanted {
            area.set_size_request(-1, wanted);
        }
        glib::ControlFlow::Continue
    });
}

#[cfg(not(target_os = "linux"))]
pub fn embed(_window: &tauri::WebviewWindow, _player: Arc<Player>) {}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn picture_is_wide_screen_but_leaves_room_for_the_controls() {
        // Narrow window: the full 16:9 height fits.
        assert_eq!(area_height(480, 900), 270);
        // A wide window: capped at 35 % of the height.
        assert_eq!(area_height(960, 980), 343);
        assert_eq!(area_height(0, 0), 0);
    }
}
