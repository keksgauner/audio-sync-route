//! The picture inside the app window on Windows, and its own window.
//!
//! Two child windows lie over the web UI: `host`, which gets the mouse, and in
//! it `canvas`, which mpv draws into. The canvas is disabled, so that the
//! mouse passes mpv by and reaches the host.
//!
//! Detached, the host moves into a second window of the app. The page in there
//! (`controls.html`) holds the controls at its lower edge; the host covers it
//! and is cut off above them for as long as they show.

use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use tauri::{Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BLACK_BRUSH, CreateRectRgn, GetStockObject, ScreenToClient, SetWindowRgn,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, GW_CHILD, GetClientRect, GetCursorPos, GetWindow,
    HTCLIENT, HWND_TOP, IDC_ARROW, IsWindowVisible, KillTimer, LoadCursorW, RegisterClassW,
    SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetCursor, SetParent, SetTimer,
    SetWindowPos, ShowWindow, WHEEL_DELTA, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEHWHEEL,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SETCURSOR, WM_SIZE, WM_TIMER, WNDCLASSW, WS_CHILD,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DISABLED, WS_VISIBLE,
};
use windows_sys::w;

use super::Rect;
use crate::log;

/// Height of the controls in `controls.html`, in its pixels.
const BAR: f64 = 84.0;
/// The controls go this long after the mouse last moved.
const HIDE_AFTER: Duration = Duration::from_secs(3);
/// How often it is looked whether they should go, in ms.
const LOOK: u32 = 250;
const TIMER: usize = 1;
/// The name of the picture's own window within the app.
const OWN: &str = "picture";

struct Area {
    host: HWND,
    app: WebviewWindow,
    /// The window for the detached picture, there only while it is detached.
    own: Option<WebviewWindow>,
    /// It is being made.
    opening: bool,
}

thread_local! {
    /// The windows belong to the main thread.
    static AREA: RefCell<Option<Area>> = const { RefCell::new(None) };
    /// When the mouse last moved over the detached picture; `None` while the controls are away.
    static BAR_SINCE: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Where the mouse was. Windows also reports moves when only the windows below it change.
    static MOUSE: Cell<LPARAM> = const { Cell::new(-1) };
}

/// The windows, without holding on to `AREA`: whatever is done with them can
/// come back here through a message.
fn parts() -> Option<(HWND, WebviewWindow, Option<WebviewWindow>)> {
    AREA.with(|area| {
        let area = area.try_borrow().ok()?;
        let area = area.as_ref()?;
        Some((area.host, area.app.clone(), area.own.clone()))
    })
}

fn handle(window: &WebviewWindow) -> Option<HWND> {
    window.hwnd().ok().map(|handle| handle.0)
}

fn client_size(window: HWND) -> (i32, i32) {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `rect` outlives the call; a stale handle only makes it fail.
    unsafe { GetClientRect(window, &mut rect) };
    (rect.right, rect.bottom)
}

/// Creates the hidden windows and gives the one for mpv. Main thread only.
pub fn create(window: &WebviewWindow) -> Option<u64> {
    let parent = handle(window)?;
    // SAFETY: plain window calls on the main thread, with a parent that lives
    // as long as the app and a class whose procedure is a function below.
    let (host, canvas) = unsafe {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(on_message),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: GetStockObject(BLACK_BRUSH),
            lpszMenuName: null(),
            lpszClassName: w!("AudioSyncRoutePicture"),
        };
        if RegisterClassW(&class) == 0 {
            log::warning("picture", "the window class was refused");
            return None;
        }
        let child = |parent: HWND, class, style| {
            CreateWindowExW(
                0,
                class,
                null(),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS | style,
                0,
                0,
                1,
                1,
                parent,
                null_mut(),
                instance,
                null(),
            )
        };
        let host = child(parent, w!("AudioSyncRoutePicture"), 0);
        if host.is_null() {
            log::warning("picture", "there is no window for the picture");
            return None;
        }
        let canvas = child(host, w!("STATIC"), WS_VISIBLE | WS_DISABLED);
        (host, canvas)
    };
    if canvas.is_null() {
        log::warning("picture", "there is no window for mpv");
        return None;
    }
    AREA.with(|area| {
        *area.borrow_mut() = Some(Area {
            host,
            app: window.clone(),
            own: None,
            opening: false,
        });
    });
    // The app ends with its last window, and that must not be the picture's.
    let app = window.app_handle().clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event
            && let Some(own) = app.get_webview_window(OWN)
        {
            let _ = own.destroy();
        }
    });
    Some(canvas as usize as u64)
}

/// Messages of the host.
unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_SIZE => {
            let (width, height) = client_size(window);
            // SAFETY: the canvas is the host's only child and goes with it.
            unsafe {
                let canvas = GetWindow(window, GW_CHILD);
                if !canvas.is_null() {
                    let keep = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER;
                    SetWindowPos(canvas, null_mut(), 0, 0, width, height, keep);
                }
            }
            return 0;
        }
        // The picture would swallow the wheel; the page below is scrolled by it.
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL if !super::detached() => {
            let notches = f64::from((wparam >> 16) as u16 as i16) / f64::from(WHEEL_DELTA);
            let (dx, dy) = if message == WM_MOUSEWHEEL {
                (0.0, -notches)
            } else {
                (notches, 0.0)
            };
            if let (Some((_, app, _)), Some(script)) = (parts(), super::scroll_script(dx, dy)) {
                let _ = app.eval(script);
            }
            return 0;
        }
        WM_MOUSEMOVE if super::detached() => {
            if MOUSE.replace(lparam) != lparam {
                show_bar();
            }
            return 0;
        }
        // The keys are the page's.
        WM_LBUTTONDOWN if super::detached() => {
            if let Some((_, _, Some(own))) = parts() {
                let _ = own.set_focus();
            }
            return 0;
        }
        WM_LBUTTONDBLCLK if super::detached() => {
            toggle_fullscreen(false);
            return 0;
        }
        WM_SETCURSOR
            if super::detached()
                && BAR_SINCE.get().is_none()
                && lparam as u32 & 0xffff == HTCLIENT =>
        {
            // SAFETY: no cursor is a valid cursor.
            unsafe { SetCursor(null_mut()) };
            return 1;
        }
        WM_TIMER if wparam == TIMER => {
            look_after_bar();
            return 0;
        }
        _ => {}
    }
    // SAFETY: the arguments are the ones Windows gave.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Fills the own window with the picture, down to the controls if they show.
fn lay_out() {
    let Some((host, _, Some(own))) = parts() else {
        return;
    };
    let Some(parent) = handle(&own).filter(|_| super::detached()) else {
        return;
    };
    let (width, height) = client_size(parent);
    // Minimised.
    if width <= 0 || height <= 0 {
        return;
    }
    let bar = if BAR_SINCE.get().is_some() {
        bar_height(&own)
    } else {
        0
    };
    // SAFETY: both windows are alive on this thread; Windows takes over the region.
    unsafe {
        SetWindowPos(host, HWND_TOP, 0, 0, width, height, SWP_NOACTIVATE);
        SetWindowRgn(host, CreateRectRgn(0, 0, width, (height - bar).max(0)), 1);
    }
}

fn bar_height(own: &WebviewWindow) -> i32 {
    (BAR * own.scale_factor().unwrap_or(1.0)).round() as i32
}

fn show_bar() {
    let Some((host, _, _)) = parts() else {
        return;
    };
    if BAR_SINCE.replace(Some(Instant::now())).is_none() {
        lay_out();
        // SAFETY: the host is alive; the timer is ended in `hide_bar`.
        unsafe { SetTimer(host, TIMER, LOOK, None) };
    }
}

fn hide_bar() {
    BAR_SINCE.set(None);
    if let Some((host, _, _)) = parts() {
        // SAFETY: the host is alive; a timer that is not there is no harm.
        unsafe { KillTimer(host, TIMER) };
    }
    lay_out();
}

/// Lets the controls go once the mouse has rested, unless it is on them.
fn look_after_bar() {
    let Some((_, _, Some(own))) = parts() else {
        hide_bar();
        return;
    };
    if let Some(parent) = handle(&own) {
        let mut mouse = POINT { x: 0, y: 0 };
        // SAFETY: `mouse` outlives the calls.
        let known =
            unsafe { GetCursorPos(&mut mouse) != 0 && ScreenToClient(parent, &mut mouse) != 0 };
        let (width, height) = client_size(parent);
        let on_bar =
            (0..width).contains(&mouse.x) && (height - bar_height(&own)..height).contains(&mouse.y);
        if known && on_bar {
            BAR_SINCE.set(Some(Instant::now()));
        }
    }
    if BAR_SINCE
        .get()
        .is_none_or(|since| since.elapsed() > HIDE_AFTER)
    {
        hide_bar();
    }
}

pub fn toggle_fullscreen(only_leave: bool) {
    if let Some((_, _, Some(own))) = parts() {
        let full = own.is_fullscreen().unwrap_or(false);
        if full && super::filling() {
            // Not from in here: the window may still be busy with the message.
            let app = own.app_handle().clone();
            std::thread::spawn(move || super::set_detached(&app, false));
            return;
        }
        if full || !only_leave {
            let _ = own.set_fullscreen(!full);
        }
    }
}

/// Fills the screen the app is on with the picture. Main thread only.
pub fn fill_screen() {
    let opening = AREA.with(|area| area.borrow().as_ref().is_none_or(|area| area.opening));
    if !super::detached() && !opening {
        super::FILLING.store(true, super::Ordering::Relaxed);
        set_detached(true);
    }
}

/// Moves the picture into a window of its own or back into the app. With a
/// second screen it goes there, filling it. Main thread only.
pub fn set_detached(detached: bool) {
    let Some((_, app, own)) = parts() else {
        return;
    };
    if !detached {
        if let Some(own) = own {
            attach_to_app(&app, &own);
        }
        return;
    }
    if let Some(own) = own {
        let _ = own.set_focus();
        return;
    }
    let opening = AREA.with(|area| {
        area.borrow_mut()
            .as_mut()
            .is_none_or(|area| std::mem::replace(&mut area.opening, true))
    });
    if opening {
        return;
    }
    // On Windows a web view must not be made on the main thread while that
    // handles a command: it would wait for itself.
    std::thread::spawn(move || {
        let title = app.title().unwrap_or_default();
        let made = WebviewWindowBuilder::new(&app, OWN, WebviewUrl::App("controls.html".into()))
            .title(title)
            .inner_size(960.0, 540.0)
            .min_inner_size(480.0, 270.0)
            .visible(false)
            .build();
        let _ = app.clone().run_on_main_thread(move || {
            AREA.with(|area| {
                if let Some(area) = area.borrow_mut().as_mut() {
                    area.opening = false;
                }
            });
            match made {
                Ok(own) => attach_to_own(&app, own),
                Err(error) => {
                    super::FILLING.store(false, super::Ordering::Relaxed);
                    log::error("picture", format!("no window of its own: {error}"));
                }
            }
        });
    });
}

fn attach_to_own(app: &WebviewWindow, own: WebviewWindow) {
    let (Some((host, _, _)), Some(parent)) = (parts(), handle(&own)) else {
        super::FILLING.store(false, super::Ordering::Relaxed);
        let _ = own.destroy();
        return;
    };
    AREA.with(|area| {
        if let Some(area) = area.borrow_mut().as_mut() {
            area.own = Some(own.clone());
        }
    });
    let handler = app.app_handle().clone();
    own.on_window_event(move |event| match event {
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => lay_out(),
        WindowEvent::CloseRequested { api, .. } => {
            // Closing it puts the picture back, and first of all takes the
            // picture out: it would go down with the window. Not from in
            // here, where the window is still busy with the event.
            api.prevent_close();
            let app = handler.clone();
            std::thread::spawn(move || super::set_detached(&app, false));
        }
        _ => {}
    });
    super::DETACHED.store(true, super::Ordering::Relaxed);
    // SAFETY: both windows are alive and belong to this thread.
    unsafe {
        ShowWindow(host, SW_HIDE);
        SetParent(host, parent);
    }
    let screens = app.available_monitors().unwrap_or_default();
    let app_screen = app.current_monitor().ok().flatten().and_then(|monitor| {
        screens
            .iter()
            .position(|screen| screen.position() == monitor.position())
    });
    let target = app_screen
        .and_then(|own| {
            if super::filling() {
                return Some(own);
            }
            let other = super::other_screen(screens.len() as i32, own as i32)?;
            usize::try_from(other).ok()
        })
        .and_then(|index| screens.get(index));
    if let Some(screen) = target {
        let _ = own.set_position(*screen.position());
    }
    let _ = own.show();
    if target.is_some() || super::filling() {
        let _ = own.set_fullscreen(true);
    }
    show_bar();
    lay_out();
    // SAFETY: as above.
    unsafe { ShowWindow(host, SW_SHOWNA) };
    let _ = own.set_focus();
    log::info("picture", "detached");
    let _ = app.eval(super::detached_script());
}

fn attach_to_app(app: &WebviewWindow, own: &WebviewWindow) {
    let (Some((host, _, _)), Some(parent)) = (parts(), handle(app)) else {
        return;
    };
    super::DETACHED.store(false, super::Ordering::Relaxed);
    super::FILLING.store(false, super::Ordering::Relaxed);
    hide_bar();
    // SAFETY: both windows are alive and belong to this thread. Hidden until
    // the web UI says where the picture belongs.
    unsafe {
        ShowWindow(host, SW_HIDE);
        SetParent(host, parent);
    }
    AREA.with(|area| {
        if let Some(area) = area.borrow_mut().as_mut() {
            area.own = None;
        }
    });
    let _ = own.destroy();
    log::info("picture", "back in the app");
    let _ = app.eval(super::detached_script());
}

/// Moves the picture over `rect`, or hides it. Main thread only.
pub fn place(rect: Rect) {
    // In its own window the picture has nothing to do with the web UI.
    let Some((host, app, _)) = parts().filter(|_| !super::detached()) else {
        return;
    };
    // SAFETY: the host is alive on this thread; Windows takes over the region.
    unsafe {
        let visible = IsWindowVisible(host) != 0;
        if rect.is_empty() {
            if visible {
                log::info("picture", "hidden");
            }
            ShowWindow(host, SW_HIDE);
            return;
        }
        let scale = app.scale_factor().unwrap_or(1.0);
        let pixels = |length: i32| (f64::from(length) * scale).round() as i32;
        let (first, rows) = rect.visible_rows();
        // What is out of view is cut off; the picture keeps its size.
        let region = CreateRectRgn(0, pixels(first), pixels(rect.width), pixels(first + rows));
        SetWindowRgn(host, region, 1);
        // On top, that is above the web UI.
        SetWindowPos(
            host,
            HWND_TOP,
            pixels(rect.x),
            pixels(rect.y),
            pixels(rect.width),
            pixels(rect.height),
            SWP_NOACTIVATE,
        );
        if !visible {
            log::info(
                "picture",
                format!("shown, {} x {}", rect.width, rect.height),
            );
            ShowWindow(host, SW_SHOWNA);
        }
    }
}
