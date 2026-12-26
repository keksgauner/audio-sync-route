//! Shows the film's picture inside the app window, above the outputs.
//!
//! mpv can draw into a window it is given (`--wid`). On Windows that is a child
//! window of the app window, see `picture_windows.rs`. On Linux it only works
//! with X11 windows, so the app runs on X11 (through XWayland on a Wayland
//! desktop) and keeps a child window of its own for mpv. The web UI reserves
//! the place and reports where it is; the child window is laid exactly over
//! it. Where that is not possible the picture opens in a window of its own.
//!
//! The picture can also be detached, for a projector or a second screen: the
//! child window then moves over into a window of its own. mpv keeps drawing
//! into it, so the film goes on without a break.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;

use crate::player::Player;

/// Whether the picture is drawn into the app window.
static EMBEDDED: AtomicBool = AtomicBool::new(false);
/// Whether the picture is in a window of its own right now.
static DETACHED: AtomicBool = AtomicBool::new(false);
/// Whether its own window is only there to fill the app's screen: leaving full
/// screen then puts the picture back into the app.
static FILLING: AtomicBool = AtomicBool::new(false);

/// A place inside the app window, in the web UI's pixels. An empty one hides
/// the picture.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Rows at the top that are scrolled out of view.
    pub clip_top: i32,
    /// Rows at the bottom that are out of view or under the transport bar.
    pub clip_bottom: i32,
}

impl Rect {
    /// The rows of the picture that can be seen, as (first, count).
    pub(crate) fn visible_rows(self) -> (i32, i32) {
        let first = self.clip_top.clamp(0, self.height.max(0));
        let last = (self.height - self.clip_bottom.max(0)).max(first);
        (first, last - first)
    }

    pub(crate) fn is_empty(self) -> bool {
        self.width <= 0 || self.visible_rows().1 <= 0
    }
}

/// How far one notch of the mouse wheel scrolls the page, in its pixels.
/// About what the web view itself scrolls per notch.
const WHEEL_STEP: f64 = 100.0;

/// Script that scrolls the web UI by a wheel movement over the picture.
/// `None` if there is nothing to scroll.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
pub(crate) fn scroll_script(dx: f64, dy: f64) -> Option<String> {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return None;
    }
    Some(format!(
        "window.scrollBy({}, {})",
        (dx * WHEEL_STEP).round(),
        (dy * WHEEL_STEP).round()
    ))
}

pub fn embedded() -> bool {
    EMBEDDED.load(Ordering::Relaxed)
}

pub fn detached() -> bool {
    DETACHED.load(Ordering::Relaxed)
}

#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
pub(crate) fn filling() -> bool {
    FILLING.load(Ordering::Relaxed)
}

/// Puts the picture back into the app. Main thread only.
#[cfg(target_os = "linux")]
pub(crate) fn back_into_app() {
    linux::set_detached(false);
}

/// Script that tells the web UI whether the picture is in its own window.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
fn detached_script() -> String {
    format!(
        "window.dispatchEvent(new CustomEvent('picture-detached', {{ detail: {} }}))",
        detached()
    )
}

/// The screen to show a detached picture on: one the app is not on, given
/// the number of screens and the app's own.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
pub(crate) fn other_screen(count: i32, own: i32) -> Option<i32> {
    (0..count).find(|index| *index != own)
}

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

#[cfg(windows)]
#[path = "picture_windows.rs"]
mod windows;

#[cfg(target_os = "linux")]
mod linux {
    use std::cell::RefCell;

    use gtk::prelude::*;
    use gtk::{cairo, gdk};

    use std::sync::Arc;

    use super::Rect;
    use crate::log;
    use crate::picture_window::OwnWindow;
    use crate::player::Player;

    pub struct Area {
        /// The child window mpv draws into.
        pub picture: gdk::Window,
        /// The widget holding the web UI; its corner is the UI's origin.
        pub content: gtk::Box,
        pub toplevel: gtk::ApplicationWindow,
        /// Whether it is in sight inside the app right now.
        shown: bool,
        /// The window for the detached picture, made when it is first needed.
        pub own: Option<OwnWindow>,
        app: tauri::WebviewWindow,
        player: Arc<Player>,
    }

    thread_local! {
        /// GTK objects stay on the main thread.
        pub static AREA: RefCell<Option<Area>> = const { RefCell::new(None) };
    }

    /// Creates the hidden child window and gives its X11 id, if there is one.
    pub fn create(window: &tauri::WebviewWindow, player: &Arc<Player>) -> Option<u64> {
        let content = window.default_vbox().ok()?;
        let toplevel = window.gtk_window().ok()?;
        let parent = toplevel.window()?;
        let attributes = gdk::WindowAttr {
            window_type: gdk::WindowType::Child,
            wclass: gdk::WindowWindowClass::InputOutput,
            x: Some(0),
            y: Some(0),
            width: 1,
            height: 1,
            ..gdk::WindowAttr::default()
        };
        let picture = gdk::Window::new(Some(&parent), &attributes);
        if !picture.ensure_native() {
            return None;
        }
        // On Wayland there is no window id mpv could use.
        let id = picture.clone().downcast::<gdkx11::X11Window>().ok()?.xid();
        paint_black(&picture);
        forward_wheel(window, &content, &picture);
        // From now on it stays mapped, see `conceal`.
        conceal(&picture);
        picture.show();
        AREA.with(|area| {
            *area.borrow_mut() = Some(Area {
                picture,
                content,
                toplevel,
                shown: false,
                own: None,
                app: window.clone(),
                player: Arc::clone(player),
            });
        });
        // The id is 32 bits wide on 32-bit systems, hence the conversion.
        #[allow(clippy::useless_conversion)]
        Some(u64::from(id))
    }

    /// Takes the picture out of sight by cutting all of it off. The window is
    /// not hidden: mpv's own window inside it stays invisible for good if mpv
    /// opens it just as the one around it comes back.
    fn conceal(picture: &gdk::Window) {
        picture.shape_combine_region(Some(&cairo::Region::create()), 0, 0);
    }

    /// Without a background of its own the window would show what was on the
    /// screen before for as long as mpv does not draw into it.
    fn paint_black(picture: &gdk::Window) {
        // SAFETY: both pointers are valid during the call, which copies the
        // colour. The bindings leave this function out.
        unsafe {
            gdk::ffi::gdk_window_set_background_rgba(
                picture.as_ptr(),
                gdk::RGBA::BLACK.as_ptr().cast_const(),
            );
        }
    }

    /// The picture lies over the web UI and would swallow the mouse wheel.
    /// Its wheel events go to the app instead, which scrolls the page by them.
    fn forward_wheel(window: &tauri::WebviewWindow, content: &gtk::Box, picture: &gdk::Window) {
        picture.set_events(gdk::EventMask::SCROLL_MASK | gdk::EventMask::SMOOTH_SCROLL_MASK);
        // Events of a window reach the widget it is registered with.
        content.register_window(picture);
        let window = window.clone();
        let picture = picture.clone();
        content.connect_scroll_event(move |_, event| {
            if event.window().as_ref() != Some(&picture) {
                return gtk::glib::Propagation::Proceed;
            }
            let (dx, dy) = match event.direction() {
                gdk::ScrollDirection::Up => (0.0, -1.0),
                gdk::ScrollDirection::Down => (0.0, 1.0),
                gdk::ScrollDirection::Left => (-1.0, 0.0),
                gdk::ScrollDirection::Right => (1.0, 0.0),
                _ => event.delta(),
            };
            if let Some(script) = super::scroll_script(dx, dy) {
                let _ = window.eval(&script);
            }
            gtk::glib::Propagation::Stop
        });
    }

    /// Fills the screen the app is on with the picture. Main thread only.
    pub fn fill_screen() {
        if !super::detached() {
            super::FILLING.store(true, super::Ordering::Relaxed);
            set_detached(true);
            // Without a window there is nothing to leave.
            if !super::detached() {
                super::FILLING.store(false, super::Ordering::Relaxed);
            }
        }
    }

    /// Moves the picture into a window of its own or back into the app. With
    /// a second screen it goes there, filling it. Main thread only.
    pub fn set_detached(detached: bool) {
        AREA.with(|area| {
            let mut area = area.borrow_mut();
            let Some(area) = area.as_mut() else {
                return;
            };
            if detached == super::detached() {
                if let (true, Some(own)) = (detached, &area.own) {
                    own.window.present();
                }
                return;
            }
            log::info(
                "picture",
                if detached {
                    "detached"
                } else {
                    "back in the app"
                },
            );
            if detached {
                attach_to_own(area);
            } else {
                attach_to_app(area);
            }
            let _ = area.app.eval(super::detached_script());
        });
    }

    fn attach_to_own(area: &mut Area) {
        if area.own.is_none() {
            // Closing it puts the picture back. It is not destroyed: the
            // picture would go down with it.
            let close = || set_detached(false);
            area.own = OwnWindow::new(&area.picture, &area.player, close);
        }
        let Some(own) = &area.own else {
            return;
        };
        let Some(parent) = own.window.window() else {
            return;
        };
        super::DETACHED.store(true, super::Ordering::Relaxed);
        area.picture.hide();
        area.content.unregister_window(&area.picture);
        area.picture.reparent(&parent, 0, 0);
        own.take(&area.picture);
        // Whole again, whatever was cut off in the app.
        area.picture.shape_combine_region(None, 0, 0);

        let window = &own.window;
        let display = window.display();
        let screens = display.n_monitors();
        let app_screen = area
            .toplevel
            .window()
            .and_then(|window| display.monitor_at_window(&window))
            .and_then(|monitor| {
                (0..screens).find(|index| display.monitor(*index).as_ref() == Some(&monitor))
            });
        let target = if super::filling() {
            app_screen
        } else {
            app_screen.and_then(|app| super::other_screen(screens, app))
        };
        if let Some(place) = target.and_then(|index| display.monitor(index)) {
            let place = place.geometry();
            window.move_(place.x(), place.y());
        }
        own.show();
        if let (Some(index), Some(screen)) = (target, gdk::Screen::default()) {
            window.fullscreen_on_monitor(&screen, index);
        } else if super::filling() {
            window.fullscreen();
        }
        let (width, height) = window.size();
        area.picture.move_resize(0, 0, width.max(1), height.max(1));
        area.picture.show();
        own.show_controls();
        window.present();
    }

    fn attach_to_app(area: &mut Area) {
        let Some(parent) = area.toplevel.window() else {
            return;
        };
        area.picture.hide();
        if let Some(own) = &area.own {
            own.release(&area.picture);
        }
        // Out of sight until the web UI says where it belongs.
        area.picture.reparent(&parent, 0, 0);
        conceal(&area.picture);
        area.shown = false;
        area.picture.show();
        area.picture.set_cursor(None);
        area.content.register_window(&area.picture);
        super::DETACHED.store(false, super::Ordering::Relaxed);
        super::FILLING.store(false, super::Ordering::Relaxed);
        if let Some(own) = &area.own {
            own.window.unfullscreen();
            own.window.hide();
        }
    }

    /// Moves the picture over `rect`, or hides it. Main thread only.
    pub fn place(rect: Rect) {
        AREA.with(|area| {
            let mut area = area.borrow_mut();
            // In its own window the picture has nothing to do with the web UI.
            let Some(area) = area.as_mut().filter(|_| !super::detached()) else {
                return;
            };
            if rect.is_empty() {
                if area.shown {
                    log::info("picture", "hidden");
                }
                area.shown = false;
                conceal(&area.picture);
                return;
            }
            let (left, top) = area
                .content
                .translate_coordinates(&area.toplevel, 0, 0)
                .unwrap_or((0, 0));
            area.picture
                .move_resize(left + rect.x, top + rect.y, rect.width, rect.height);
            // What is out of view is cut off; the picture keeps its size.
            let (first, rows) = rect.visible_rows();
            let visible = cairo::Region::create_rectangle(&cairo::RectangleInt::new(
                0, first, rect.width, rows,
            ));
            area.picture.shape_combine_region(Some(&visible), 0, 0);
            if !area.shown {
                log::info(
                    "picture",
                    format!("shown, {} x {}", rect.width, rect.height),
                );
                area.shown = true;
                // Above the web UI.
                area.picture.raise();
            }
        });
    }
}

/// Prepares the window mpv draws into and tells the player about it. Does
/// nothing if the window system cannot embed; the player then keeps opening
/// its own window.
#[cfg(target_os = "linux")]
pub fn embed(window: &tauri::WebviewWindow, player: &Arc<Player>) {
    if let Some(id) = linux::create(window, player) {
        player.set_video_window(Some(id));
        EMBEDDED.store(true, Ordering::Relaxed);
    }
}

#[cfg(windows)]
pub fn embed(window: &tauri::WebviewWindow, player: &Arc<Player>) {
    if let Some(id) = windows::create(window) {
        player.set_video_window(Some(id));
        EMBEDDED.store(true, Ordering::Relaxed);
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn embed(_window: &tauri::WebviewWindow, _player: &Arc<Player>) {}

/// Lays the picture over `rect` of the web UI. Safe to call from any thread.
pub fn place(app: &tauri::AppHandle, rect: Rect) {
    #[cfg(target_os = "linux")]
    {
        let _ = app.run_on_main_thread(move || linux::place(rect));
    }
    #[cfg(windows)]
    {
        let _ = app.run_on_main_thread(move || windows::place(rect));
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (app, rect);
    }
}

/// Moves the picture into a window of its own, or back. Safe to call from any thread.
pub fn set_detached(app: &tauri::AppHandle, detached: bool) {
    #[cfg(target_os = "linux")]
    {
        let _ = app.run_on_main_thread(move || linux::set_detached(detached));
    }
    #[cfg(windows)]
    {
        let _ = app.run_on_main_thread(move || windows::set_detached(detached));
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (app, detached);
    }
}

/// Fills the screen the app is on with the picture. Leaving that puts it back
/// into the app. Safe to call from any thread.
pub fn fill_screen(app: &tauri::AppHandle) {
    #[cfg(target_os = "linux")]
    {
        let _ = app.run_on_main_thread(linux::fill_screen);
    }
    #[cfg(windows)]
    {
        let _ = app.run_on_main_thread(windows::fill_screen);
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = app;
    }
}

/// Switches full screen of the picture's own window on Windows, where its
/// controls are a page: on or off, or off only. The window on Linux does this itself.
pub fn toggle_fullscreen(app: &tauri::AppHandle, only_leave: bool) {
    #[cfg(windows)]
    {
        let _ = app.run_on_main_thread(move || windows::toggle_fullscreen(only_leave));
    }
    #[cfg(not(windows))]
    {
        let _ = (app, only_leave);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(width: i32, height: i32, clip_top: i32, clip_bottom: i32) -> Rect {
        Rect {
            x: 20,
            y: 140,
            width,
            height,
            clip_top,
            clip_bottom,
        }
    }

    #[test]
    fn a_detached_picture_goes_to_a_screen_the_app_is_not_on() {
        assert_eq!(other_screen(1, 0), None);
        assert_eq!(other_screen(2, 0), Some(1));
        assert_eq!(other_screen(3, 1), Some(0));
    }

    #[test]
    fn a_place_without_size_hides_the_picture() {
        assert!(rect(0, 0, 0, 0).is_empty());
        assert!(rect(640, 0, 0, 0).is_empty());
        assert!(rect(-5, 360, 0, 0).is_empty());
        assert!(!rect(640, 360, 0, 0).is_empty());
    }

    #[test]
    fn the_wheel_over_the_picture_scrolls_the_page() {
        assert_eq!(
            scroll_script(0.0, 1.0).as_deref(),
            Some("window.scrollBy(0, 100)")
        );
        assert_eq!(
            scroll_script(0.0, -1.0).as_deref(),
            Some("window.scrollBy(0, -100)")
        );
        // A touchpad sends fractions of a notch.
        assert_eq!(
            scroll_script(0.25, 0.4).as_deref(),
            Some("window.scrollBy(25, 40)")
        );
        assert_eq!(scroll_script(0.0, 0.0), None);
        assert_eq!(scroll_script(f64::NAN, 1.0), None);
        assert_eq!(scroll_script(0.0, f64::INFINITY), None);
    }

    #[test]
    fn scrolled_out_rows_are_cut_off() {
        assert_eq!(rect(640, 360, 0, 0).visible_rows(), (0, 360));
        assert_eq!(rect(640, 360, 100, 0).visible_rows(), (100, 260));
        assert_eq!(rect(640, 360, 0, 60).visible_rows(), (0, 300));
        assert_eq!(rect(640, 360, 100, 60).visible_rows(), (100, 200));
        // Entirely out of view, or nonsense from the page.
        assert!(rect(640, 360, 360, 0).is_empty());
        assert!(rect(640, 360, 300, 200).is_empty());
        assert_eq!(rect(640, 360, -10, -10).visible_rows(), (0, 360));
    }
}
