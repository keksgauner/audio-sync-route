//! The window of its own for the detached picture (Linux): the picture fills
//! it, and controls lie over its lower edge while the mouse is in use.
//!
//! Keys: space plays and pauses, left and right jump, up and down change the
//! volume, M mutes, N goes to the next title, F or F11 or a double-click switch
//! full screen, Esc leaves it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use gtk::gdk;
use gtk::glib::{self, Propagation};
use gtk::prelude::*;

use crate::error::Result;
use crate::player::{Player, PlayerState};

/// The buttons and arrow keys jump this far, in seconds.
const SKIP: f64 = 10.0;
/// One press of an arrow key changes the volume by this many percent.
const VOLUME_STEP: f64 = 5.0;
/// The controls go this long after the mouse last moved.
const HIDE_AFTER: Duration = Duration::from_secs(3);
/// How often the controls follow the player.
const REFRESH: Duration = Duration::from_millis(200);
/// A slider that rests this long is where the user wants it.
const SETTLED: Duration = Duration::from_millis(150);
/// After sending a value the slider waits this long for the player to report it.
const HOLD: Duration = Duration::from_millis(600);

const STYLE: &[u8] = b"
.picture-controls { background: #1e222a; color: #e8eaee; padding: 8px 12px; }
.picture-controls button { background: #2b303a; color: #e8eaee; border: 1px solid #343a46; border-radius: 7px; box-shadow: none; text-shadow: none; padding: 5px 10px; }
.picture-controls button:hover { border-color: #5b8cff; }
.picture-controls label { color: #e8eaee; }
";

/// The speeds to choose from; the app's own window offers the same.
const SPEEDS: [f64; 9] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

type Job = Box<dyn FnOnce(&Player) -> Result<PlayerState> + Send>;

/// `m:ss`, from an hour on `h:mm:ss`.
fn clock_text(seconds: f64) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 {
        seconds as u64
    } else {
        0
    };
    let (hours, minutes, seconds) = (total / 3600, total % 3600 / 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// A slider the user can move while the player moves it as well.
struct Slider {
    scale: gtk::Scale,
    /// Where the user put it, not sent yet.
    wanted: Cell<Option<(f64, Instant)>>,
    sent: Cell<Option<Instant>>,
}

impl Slider {
    fn new(max: f64) -> Rc<Self> {
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, max, 1.0);
        scale.set_draw_value(false);
        // The arrow keys belong to the window.
        scale.set_can_focus(false);
        let slider = Rc::new(Self {
            scale,
            wanted: Cell::new(None),
            sent: Cell::new(None),
        });
        let weak = Rc::downgrade(&slider);
        slider.scale.connect_change_value(move |_, _, value| {
            if let Some(slider) = weak.upgrade() {
                slider.wanted.set(Some((value, Instant::now())));
            }
            Propagation::Proceed
        });
        slider
    }

    /// The value to send now, once the user has let it rest.
    fn settled(&self) -> Option<f64> {
        let (value, at) = self.wanted.get()?;
        if at.elapsed() < SETTLED {
            return None;
        }
        self.wanted.set(None);
        self.sent.set(Some(Instant::now()));
        Some(value.clamp(0.0, self.scale.adjustment().upper()))
    }

    /// Follows the player, unless the user has just moved it.
    fn follow(&self, value: f64) {
        let held = self.sent.get().is_some_and(|at| at.elapsed() < HOLD);
        if self.wanted.get().is_none() && !held {
            self.scale.set_value(value);
        }
    }
}

struct Controls {
    window: gtk::Window,
    bar: gtk::EventBox,
    play: gtk::Button,
    back: gtk::Button,
    ahead: gtk::Button,
    /// To the next title of the queue; there only while something is queued.
    next: gtk::Button,
    /// Silent, or back to the volume before.
    mute: gtk::Button,
    loud: Cell<f64>,
    full: gtk::Button,
    speed: gtk::ComboBoxText,
    position: Rc<Slider>,
    time: gtk::Label,
    volume: Rc<Slider>,
    volume_text: gtk::Label,
    player: Arc<Player>,
    jobs: Sender<Job>,
    picture: gdk::Window,
    /// When the mouse last moved over the window.
    moved: Cell<Instant>,
    pointer: Cell<(f64, f64)>,
    /// The pointer is on the controls; they stay then.
    over_bar: Cell<bool>,
}

fn icon_button(icon: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(Some(icon), gtk::IconSize::Button);
    button.set_can_focus(false);
    button
}

fn set_icon(button: &gtk::Button, icon: &str) {
    if let Some(image) = button.image().and_then(|i| i.downcast::<gtk::Image>().ok())
        && image.icon_name().as_deref() != Some(icon)
    {
        image.set_from_icon_name(Some(icon), gtk::IconSize::Button);
    }
}

impl Controls {
    /// Title and tooltips in the app's language, which may have changed
    /// since the window was last shown.
    fn apply_language(&self) {
        let language = self.player.language();
        self.window.set_title(language.pick(
            "Video Audio Sync Route – Bild",
            "Video Audio Sync Route – Picture",
        ));
        let tips: [(&gtk::Widget, &str, &str); 8] = [
            (
                self.next.upcast_ref(),
                "Nächstes aus der Warteschlange (N)",
                "Next in the queue (N)",
            ),
            (self.mute.upcast_ref(), "Stumm (M)", "Mute (M)"),
            (self.speed.upcast_ref(), "Geschwindigkeit", "Speed"),
            (
                self.play.upcast_ref(),
                "Wiedergabe / Pause (Leertaste)",
                "Play / pause (space)",
            ),
            (
                self.back.upcast_ref(),
                "10 Sekunden zurück (Pfeil links)",
                "Back 10 seconds (left)",
            ),
            (
                self.ahead.upcast_ref(),
                "10 Sekunden vor (Pfeil rechts)",
                "Ahead 10 seconds (right)",
            ),
            (
                self.volume.scale.upcast_ref(),
                "Lautstärke aller Ausgaben (Pfeil hoch/runter)",
                "Volume of all outputs (up/down)",
            ),
            (
                self.full.upcast_ref(),
                "Vollbild (F, Doppelklick)",
                "Full screen (F, double-click)",
            ),
        ];
        for (widget, german, english) in tips {
            widget.set_tooltip_text(Some(language.pick(german, english)));
        }
    }

    /// The player may be busy loading; the window must not wait for it.
    fn send(&self, job: impl FnOnce(&Player) -> Result<PlayerState> + Send + 'static) {
        let _ = self.jobs.send(Box::new(job));
    }

    fn toggle_play(&self) {
        if self.player.state().playing {
            self.send(Player::pause);
        } else {
            self.send(Player::play);
        }
    }

    fn change_volume(&self, by: f64) {
        self.send(move |player| player.set_general_volume(player.state().volume + by));
        self.show_bar();
    }

    fn next(&self) {
        self.send(Player::next);
        self.show_bar();
    }

    fn toggle_mute(&self) {
        let volume = self.player.state().volume;
        let wanted = if volume > 0.0 {
            self.loud.set(volume);
            0.0
        } else {
            self.loud.get()
        };
        self.send(move |player| player.set_general_volume(wanted));
        self.show_bar();
    }

    fn skip(&self, seconds: f64) {
        self.send(move |player| player.skip(seconds));
        self.show_bar();
    }

    fn is_full(&self) -> bool {
        self.window
            .window()
            .is_some_and(|window| window.state().contains(gdk::WindowState::FULLSCREEN))
    }

    fn toggle_full(&self) {
        if self.is_full() {
            self.leave_full();
        } else {
            self.window.fullscreen();
        }
    }

    fn leave_full(&self) {
        if crate::picture::filling() {
            // Once this event is through: the window goes with it.
            glib::idle_add_local_once(crate::picture::back_into_app);
        } else {
            self.window.unfullscreen();
        }
    }

    fn show_bar(&self) {
        self.moved.set(Instant::now());
        if !self.bar.is_visible() {
            self.bar.show();
            self.picture.set_cursor(None);
        }
        // The picture is a window as well and would lie on top.
        if let Some(window) = self.bar.window() {
            window.raise();
        }
    }

    fn mouse_moved(&self, root: (f64, f64)) {
        // Showing and hiding the bar sends movements without any.
        if self.pointer.replace(root) != root {
            self.show_bar();
        }
    }

    fn key(&self, key: gdk::keys::Key) -> Propagation {
        use gdk::keys::constants as keys;
        match key {
            keys::Escape => self.leave_full(),
            keys::F11 | keys::f | keys::F => self.toggle_full(),
            keys::space => self.toggle_play(),
            keys::n | keys::N => self.next(),
            keys::m | keys::M => self.toggle_mute(),
            keys::Left => self.skip(-SKIP),
            keys::Right => self.skip(SKIP),
            keys::Up => self.change_volume(VOLUME_STEP),
            keys::Down => self.change_volume(-VOLUME_STEP),
            _ => return Propagation::Proceed,
        }
        Propagation::Stop
    }

    /// Brings the controls in line with the player and sends what the user moved.
    fn refresh(&self) {
        if let Some(seconds) = self.position.settled() {
            self.send(move |player| player.seek(seconds));
        }
        if let Some(volume) = self.volume.settled() {
            self.send(move |player| player.set_general_volume(volume));
        }
        if self.over_bar.get()
            || self.position.wanted.get().is_some()
            || self.speed.is_popup_shown()
        {
            self.moved.set(Instant::now());
        }
        if self.bar.is_visible() && self.moved.get().elapsed() > HIDE_AFTER {
            self.bar.hide();
            // No pointer in the middle of the film.
            let blank =
                gdk::Cursor::for_display(&self.window.display(), gdk::CursorType::BlankCursor);
            self.picture.set_cursor(blank.as_ref());
        }
        if !self.bar.is_visible() {
            return;
        }
        let state = self.player.state();
        let loaded = state.duration > 0.0;
        self.position.scale.set_sensitive(loaded);
        self.play.set_sensitive(loaded);
        self.position
            .scale
            .set_range(0.0, if loaded { state.duration } else { 1.0 });
        self.position.follow(state.position);
        self.volume.follow(state.volume);
        self.speed.set_sensitive(loaded && !state.live);
        if !self.speed.is_popup_shown() {
            // None is shown for one that only a script can set.
            self.speed.set_active_id(Some(&state.speed.to_string()));
        }
        let shown = self.position.scale.value();
        self.time.set_text(&if state.live {
            clock_text(shown)
        } else {
            format!("{} / {}", clock_text(shown), clock_text(state.duration))
        });
        self.volume_text
            .set_text(&format!("{:.0} %", self.volume.scale.value()));
        self.next.set_visible(!state.queue.is_empty());
        set_icon(
            &self.mute,
            if state.volume > 0.0 {
                "audio-volume-high-symbolic"
            } else {
                "audio-volume-muted-symbolic"
            },
        );
        set_icon(
            &self.play,
            if state.playing {
                "media-playback-pause-symbolic"
            } else {
                "media-playback-start-symbolic"
            },
        );
        set_icon(
            &self.full,
            if self.is_full() {
                "view-restore-symbolic"
            } else {
                "view-fullscreen-symbolic"
            },
        );
    }
}

pub struct OwnWindow {
    pub window: gtk::Window,
    controls: Rc<Controls>,
    timer: Rc<RefCell<Option<glib::SourceId>>>,
}

impl OwnWindow {
    /// Makes the window, still hidden. `close` is called when the user closes
    /// it. `None` if no thread for the commands can be started.
    pub fn new(
        picture: &gdk::Window,
        player: &Arc<Player>,
        close: impl Fn() + 'static,
    ) -> Option<Self> {
        let (jobs, waiting) = channel::<Job>();
        let worker = Arc::clone(player);
        thread::Builder::new()
            .name("picture-window".to_string())
            .spawn(move || {
                for job in waiting {
                    // What went wrong shows in the app; here the controls just stay.
                    let _ = job(&worker);
                }
            })
            .ok()?;

        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_default_size(960, 540);
        window.set_app_paintable(true);
        window.connect_draw(|_, context| {
            context.set_source_rgb(0.0, 0.0, 0.0);
            let _ = context.paint();
            Propagation::Proceed
        });
        // A copy of its own: the app's window keeps its look.
        let style = gtk::CssProvider::new();
        let _ = style.load_from_data(STYLE);
        if let Some(screen) = gdk::Screen::default() {
            gtk::StyleContext::add_provider_for_screen(
                &screen,
                &style,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let play = icon_button("media-playback-start-symbolic");
        let jump = |label: &str| {
            let button = gtk::Button::with_label(label);
            button.set_can_focus(false);
            button
        };
        let back = jump("−10 s");
        let ahead = jump("+10 s");
        let position = Slider::new(1.0);
        position.scale.set_hexpand(true);
        let time = gtk::Label::new(None);
        let next = icon_button("media-skip-forward-symbolic");
        let mute = icon_button("audio-volume-high-symbolic");
        let volume = Slider::new(100.0);
        volume.scale.set_size_request(110, -1);
        let volume_text = gtk::Label::new(None);
        volume_text.set_width_chars(5);
        let speed = gtk::ComboBoxText::new();
        for value in SPEEDS {
            speed.append(Some(&value.to_string()), &format!("{value}×"));
        }
        speed.set_focus_on_click(false);
        let full = icon_button("view-fullscreen-symbolic");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        for widget in [
            back.upcast_ref::<gtk::Widget>(),
            play.upcast_ref(),
            ahead.upcast_ref(),
            next.upcast_ref(),
            position.scale.upcast_ref(),
            time.upcast_ref(),
            mute.upcast_ref(),
            volume.scale.upcast_ref(),
            volume_text.upcast_ref(),
            speed.upcast_ref(),
            full.upcast_ref(),
        ] {
            row.add(widget);
        }
        // A window of its own, or it could not lie over the picture.
        let bar = gtk::EventBox::new();
        bar.set_visible_window(true);
        bar.style_context().add_class("picture-controls");
        bar.set_valign(gtk::Align::End);
        bar.set_halign(gtk::Align::Fill);
        bar.add_events(
            gdk::EventMask::ENTER_NOTIFY_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK
                | gdk::EventMask::POINTER_MOTION_MASK,
        );
        bar.add(&row);
        let overlay = gtk::Overlay::new();
        overlay.add_overlay(&bar);
        window.add(&overlay);
        overlay.show_all();
        window.realize();

        let controls = Rc::new(Controls {
            window: window.clone(),
            bar,
            play,
            back: back.clone(),
            ahead: ahead.clone(),
            next: next.clone(),
            mute: mute.clone(),
            loud: Cell::new(100.0),
            full,
            speed,
            position,
            time,
            volume,
            volume_text,
            player: Arc::clone(player),
            jobs,
            picture: picture.clone(),
            moved: Cell::new(Instant::now()),
            pointer: Cell::new((0.0, 0.0)),
            over_bar: Cell::new(false),
        });
        // Above a native window only another native one stays visible.
        controls.bar.connect_realize(|bar| {
            if let Some(window) = bar.window() {
                window.ensure_native();
            }
        });
        if let Some(window) = controls.bar.window() {
            window.ensure_native();
        }

        // The widgets outlive every call, and the window is never destroyed,
        // so the handlers may keep the controls alive.
        let on = |action: fn(&Controls)| {
            let controls = Rc::clone(&controls);
            move |_: &gtk::Button| action(&controls)
        };
        controls.play.connect_clicked(on(Controls::toggle_play));
        controls.full.connect_clicked(on(Controls::toggle_full));
        next.connect_clicked(on(Controls::next));
        mute.connect_clicked(on(Controls::toggle_mute));
        back.connect_clicked(on(|controls| controls.skip(-SKIP)));
        ahead.connect_clicked(on(|controls| controls.skip(SKIP)));
        let own = Rc::clone(&controls);
        controls.speed.connect_changed(move |speed| {
            let chosen = speed.active_id().and_then(|id| id.parse::<f64>().ok());
            // Following the player changes it as well.
            if let Some(chosen) = chosen
                && chosen != own.player.state().speed
            {
                own.send(move |player| player.set_speed(chosen));
            }
        });
        let own = Rc::clone(&controls);
        controls.bar.connect_enter_notify_event(move |_, _| {
            own.over_bar.set(true);
            Propagation::Proceed
        });
        let own = Rc::clone(&controls);
        controls.bar.connect_leave_notify_event(move |_, event| {
            // Onto a button inside is still on the controls.
            if event.detail() != gdk::NotifyType::Inferior {
                own.over_bar.set(false);
            }
            Propagation::Proceed
        });
        let own = Rc::clone(&controls);
        window.connect_motion_notify_event(move |_, event| {
            own.mouse_moved(event.root());
            Propagation::Proceed
        });
        let own = Rc::clone(&controls);
        window.connect_button_press_event(move |_, event| {
            if event.event_type() == gdk::EventType::DoubleButtonPress && !own.over_bar.get() {
                own.toggle_full();
            }
            Propagation::Proceed
        });
        let own = Rc::clone(&controls);
        window.connect_key_press_event(move |_, event| own.key(event.keyval()));
        let resized = picture.clone();
        let own = Rc::clone(&controls);
        window.connect_size_allocate(move |_, size| {
            if crate::picture::detached() {
                resized.move_resize(0, 0, size.width().max(1), size.height().max(1));
                if let Some(bar) = own.bar.window() {
                    bar.raise();
                }
            }
        });
        window.connect_delete_event(move |_, _| {
            close();
            Propagation::Stop
        });
        Some(Self {
            window,
            controls,
            timer: Rc::default(),
        })
    }

    /// Takes the events of the picture, which now lies in this window.
    pub fn take(&self, picture: &gdk::Window) {
        self.window.register_window(picture);
        picture.set_events(
            picture.events()
                | gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::POINTER_MOTION_MASK,
        );
    }

    /// Gives the picture back and stops following the player.
    pub fn release(&self, picture: &gdk::Window) {
        self.window.unregister_window(picture);
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
    }

    pub fn show(&self) {
        self.controls.apply_language();
        self.window.show();
        let controls = Rc::clone(&self.controls);
        let timer = glib::timeout_add_local(REFRESH, move || {
            controls.refresh();
            glib::ControlFlow::Continue
        });
        if let Some(old) = self.timer.borrow_mut().replace(timer) {
            old.remove();
        }
    }

    pub fn show_controls(&self) {
        self.controls.show_bar();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_like_in_the_app() {
        assert_eq!(clock_text(0.0), "0:00");
        assert_eq!(clock_text(754.9), "12:34");
        assert_eq!(clock_text(6843.0), "1:54:03");
        assert_eq!(clock_text(f64::NAN), "0:00");
        assert_eq!(clock_text(-3.0), "0:00");
    }
}
