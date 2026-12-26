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

/// As the controls in the app's window look, see `.picture-controls` there.
const STYLE: &[u8] = b"
.picture-controls { background: #14171d; color: #e8eaee; }
.picture-controls button { background: none; color: #e8eaee; border: none; border-radius: 7px; box-shadow: none; text-shadow: none; min-width: 40px; min-height: 40px; padding: 0; }
.picture-controls button:hover { background: rgba(255, 255, 255, 0.14); }
.picture-controls button:disabled { opacity: 0.45; }
.picture-controls label { color: #e8eaee; }
.picture-controls scale { padding: 7px 0; min-height: 4px; }
.picture-controls scale trough { background: rgba(255, 255, 255, 0.28); border: none; border-radius: 2px; min-height: 4px; }
.picture-controls scale highlight { background: #5b8cff; border: none; border-radius: 2px; min-height: 4px; }
.picture-controls scale slider { background: #ffffff; border: none; border-radius: 7px; box-shadow: none; min-width: 14px; min-height: 14px; margin: -5px 0; }
.picture-controls scale:disabled slider { opacity: 0; }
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
    /// The button to the next title is there only while something is queued.
    parts: Bar,
    /// The volume to go back to when the sound is switched on again.
    loud: Cell<f64>,
    player: Arc<Player>,
    jobs: Sender<Job>,
    picture: gdk::Window,
    /// When the mouse last moved over the window.
    moved: Cell<Instant>,
    pointer: Cell<(f64, f64)>,
    /// The pointer is on the controls; they stay then.
    over_bar: Cell<bool>,
    /// The list of speeds, once it was opened.
    choosing: RefCell<Option<gtk::Menu>>,
}

/// The pictures on the buttons, drawn as in the app's window. A theme's own
/// would look different on every desktop.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Icon {
    Play,
    Pause,
    Back,
    Ahead,
    Next,
    Loud,
    Silent,
    Full,
    Leave,
}

/// Draws `icon` in a square of 24 units.
fn draw_icon(
    context: &gtk::cairo::Context,
    icon: Icon,
) -> std::result::Result<(), gtk::cairo::Error> {
    use gtk::cairo::{FontSlant, FontWeight, LineCap, LineJoin};
    let lines = |points: &[(f64, f64)]| {
        for (index, (x, y)) in points.iter().enumerate() {
            if index == 0 {
                context.move_to(*x, *y);
            } else {
                context.line_to(*x, *y);
            }
        }
    };
    context.set_line_width(2.0);
    context.set_line_cap(LineCap::Round);
    context.set_line_join(LineJoin::Round);
    match icon {
        Icon::Play => {
            lines(&[(8.5, 5.0), (19.5, 12.0), (8.5, 19.0)]);
            context.close_path();
            context.fill()?;
        }
        Icon::Pause => {
            context.rectangle(6.0, 5.0, 4.2, 14.0);
            context.rectangle(13.8, 5.0, 4.2, 14.0);
            context.fill()?;
        }
        Icon::Back | Icon::Ahead => {
            context.save()?;
            if icon == Icon::Ahead {
                context.translate(24.0, 0.0);
                context.scale(-1.0, 1.0);
            }
            context.arc_negative(12.0, 12.5, 8.0, 180f64.to_radians(), -132.5f64.to_radians());
            context.stroke()?;
            lines(&[(6.8, 2.8), (6.8, 6.8), (10.8, 6.8)]);
            context.stroke()?;
            context.restore()?;
            context.select_font_face("sans-serif", FontSlant::Normal, FontWeight::Bold);
            context.set_font_size(8.0);
            let size = context.text_extents("10")?;
            context.move_to(12.0 - size.width() / 2.0 - size.x_bearing(), 15.6);
            context.show_text("10")?;
        }
        Icon::Next => {
            lines(&[(5.0, 5.0), (16.0, 12.0), (5.0, 19.0)]);
            context.close_path();
            context.rectangle(16.0, 5.0, 3.0, 14.0);
            context.fill()?;
        }
        Icon::Loud | Icon::Silent => {
            lines(&[
                (4.0, 9.5),
                (4.0, 14.5),
                (7.5, 14.5),
                (12.0, 19.0),
                (12.0, 5.0),
                (7.5, 9.5),
            ]);
            context.close_path();
            context.fill()?;
            if icon == Icon::Loud {
                for (x, radius) in [(12.34, 4.5), (12.39, 8.0)] {
                    context.new_sub_path();
                    context.arc(x, 12.0, radius, -45.3f64.to_radians(), 45.3f64.to_radians());
                }
            } else {
                lines(&[(15.5, 9.5), (20.5, 14.5)]);
                lines(&[(20.5, 9.5), (15.5, 14.5)]);
            }
            context.stroke()?;
        }
        Icon::Full => {
            lines(&[(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)]);
            lines(&[(15.0, 4.0), (20.0, 4.0), (20.0, 9.0)]);
            lines(&[(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)]);
            lines(&[(9.0, 20.0), (4.0, 20.0), (4.0, 15.0)]);
            context.stroke()?;
        }
        Icon::Leave => {
            lines(&[(9.0, 4.0), (9.0, 9.0), (4.0, 9.0)]);
            lines(&[(20.0, 9.0), (15.0, 9.0), (15.0, 4.0)]);
            lines(&[(15.0, 20.0), (15.0, 15.0), (20.0, 15.0)]);
            lines(&[(4.0, 15.0), (9.0, 15.0), (9.0, 20.0)]);
            context.stroke()?;
        }
    }
    Ok(())
}

/// A button with one of the pictures above.
struct IconButton {
    button: gtk::Button,
    area: gtk::DrawingArea,
    icon: Rc<Cell<Icon>>,
}

impl IconButton {
    fn new(icon: Icon) -> Self {
        let button = gtk::Button::new();
        button.set_can_focus(false);
        let area = gtk::DrawingArea::new();
        area.set_size_request(24, 24);
        area.set_halign(gtk::Align::Center);
        area.set_valign(gtk::Align::Center);
        let icon = Rc::new(Cell::new(icon));
        let shown = Rc::clone(&icon);
        area.connect_draw(move |area, context| {
            let color = area.style_context().color(area.state_flags());
            context.set_source_rgba(color.red(), color.green(), color.blue(), color.alpha());
            // A button without its picture still works.
            let _ = draw_icon(context, shown.get());
            Propagation::Proceed
        });
        button.add(&area);
        Self { button, area, icon }
    }

    fn set(&self, icon: Icon) {
        if self.icon.replace(icon) != icon {
            self.area.queue_draw();
        }
    }
}

/// The controls as they stand in the bar: the place in the film in a line of
/// its own, the buttons below. The same order as in the app's window.
struct Bar {
    bar: gtk::EventBox,
    play: IconButton,
    back: IconButton,
    ahead: IconButton,
    next: IconButton,
    mute: IconButton,
    full: IconButton,
    speed: gtk::Button,
    position: Rc<Slider>,
    time: gtk::Label,
    volume: Rc<Slider>,
}

impl Bar {
    fn new() -> Self {
        let play = IconButton::new(Icon::Play);
        let back = IconButton::new(Icon::Back);
        let ahead = IconButton::new(Icon::Ahead);
        let next = IconButton::new(Icon::Next);
        let mute = IconButton::new(Icon::Loud);
        let full = IconButton::new(Icon::Full);
        let position = Slider::new(1.0);
        let volume = Slider::new(100.0);
        volume.scale.set_size_request(90, -1);
        volume.scale.set_valign(gtk::Align::Center);
        let time = gtk::Label::new(None);
        time.set_margin_start(8);
        let speed = gtk::Button::with_label("1×");
        speed.set_can_focus(false);

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        for widget in [
            play.button.upcast_ref::<gtk::Widget>(),
            back.button.upcast_ref(),
            ahead.button.upcast_ref(),
            next.button.upcast_ref(),
            mute.button.upcast_ref(),
            volume.scale.upcast_ref(),
            time.upcast_ref(),
        ] {
            row.pack_start(widget, false, false, 0);
        }
        row.pack_end(&full.button, false, false, 0);
        row.pack_end(&speed, false, false, 0);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 2);
        // The bar itself knows no padding.
        column.set_margin_start(14);
        column.set_margin_end(14);
        column.set_margin_top(6);
        column.set_margin_bottom(8);
        column.add(&position.scale);
        column.add(&row);

        // A window of its own, or it could not lie over the picture.
        let bar = gtk::EventBox::new();
        bar.set_visible_window(true);
        bar.style_context().add_class("picture-controls");
        bar.add(&column);
        Self {
            bar,
            play,
            back,
            ahead,
            next,
            mute,
            full,
            speed,
            position,
            time,
            volume,
        }
    }
}

/// Has the controls look as `STYLE` says, and nothing else of the app.
fn load_style() {
    let style = gtk::CssProvider::new();
    let _ = style.load_from_data(STYLE);
    if let Some(screen) = gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(
            &screen,
            &style,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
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
                self.parts.next.button.upcast_ref(),
                "Nächstes aus der Warteschlange (N)",
                "Next in the queue (N)",
            ),
            (self.parts.mute.button.upcast_ref(), "Stumm (M)", "Mute (M)"),
            (self.parts.speed.upcast_ref(), "Geschwindigkeit", "Speed"),
            (
                self.parts.play.button.upcast_ref(),
                "Wiedergabe / Pause (Leertaste)",
                "Play / pause (space)",
            ),
            (
                self.parts.back.button.upcast_ref(),
                "10 Sekunden zurück (Pfeil links)",
                "Back 10 seconds (left)",
            ),
            (
                self.parts.ahead.button.upcast_ref(),
                "10 Sekunden vor (Pfeil rechts)",
                "Ahead 10 seconds (right)",
            ),
            (
                self.parts.volume.scale.upcast_ref(),
                "Lautstärke aller Ausgaben (Pfeil hoch/runter)",
                "Volume of all outputs (up/down)",
            ),
            (
                self.parts.full.button.upcast_ref(),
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

    /// Opens the list of speeds above the button.
    fn choose_speed(&self) {
        let now = self.player.state().speed;
        let menu = gtk::Menu::new();
        // Belongs to this window, so that it opens above it and on its screen.
        menu.set_attach_widget(Some(&self.parts.speed));
        for speed in SPEEDS {
            let item = gtk::CheckMenuItem::with_label(&self.speed_text(speed));
            item.set_draw_as_radio(true);
            item.set_active(speed == now);
            let jobs = self.jobs.clone();
            item.connect_activate(move |_| {
                let _ = jobs.send(Box::new(move |player| player.set_speed(speed)));
            });
            menu.append(&item);
        }
        menu.show_all();
        menu.popup_at_widget(
            &self.parts.speed,
            gdk::Gravity::NorthEast,
            gdk::Gravity::SouthEast,
            None,
        );
        self.choosing.replace(Some(menu));
        self.show_bar();
    }

    fn speed_text(&self, speed: f64) -> String {
        let comma = self.player.language().pick(",", ".");
        format!("{}×", speed.to_string().replace('.', comma))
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
        if !self.parts.bar.is_visible() {
            self.parts.bar.show();
            self.picture.set_cursor(None);
        }
        // The picture is a window as well and would lie on top.
        if let Some(window) = self.parts.bar.window() {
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
        if let Some(seconds) = self.parts.position.settled() {
            self.send(move |player| player.seek(seconds));
        }
        if let Some(volume) = self.parts.volume.settled() {
            self.send(move |player| player.set_general_volume(volume));
        }
        if self
            .choosing
            .borrow()
            .as_ref()
            .is_some_and(WidgetExt::is_visible)
            || self.over_bar.get()
            || self.parts.position.wanted.get().is_some()
        {
            self.moved.set(Instant::now());
        }
        if self.parts.bar.is_visible() && self.moved.get().elapsed() > HIDE_AFTER {
            self.parts.bar.hide();
            // No pointer in the middle of the film.
            let blank =
                gdk::Cursor::for_display(&self.window.display(), gdk::CursorType::BlankCursor);
            self.picture.set_cursor(blank.as_ref());
        }
        if !self.parts.bar.is_visible() {
            return;
        }
        let state = self.player.state();
        let loaded = state.duration > 0.0;
        self.parts.position.scale.set_sensitive(loaded);
        self.parts.play.button.set_sensitive(loaded);
        self.parts
            .position
            .scale
            .set_range(0.0, if loaded { state.duration } else { 1.0 });
        self.parts.position.follow(state.position);
        self.parts.volume.follow(state.volume);
        self.parts.speed.set_sensitive(!state.live);
        self.parts.speed.set_label(&self.speed_text(state.speed));
        let shown = self.parts.position.scale.value();
        self.parts.time.set_text(&if state.live {
            clock_text(shown)
        } else {
            format!("{} / {}", clock_text(shown), clock_text(state.duration))
        });
        self.parts.next.button.set_visible(!state.queue.is_empty());
        self.parts.mute.set(if state.volume > 0.0 {
            Icon::Loud
        } else {
            Icon::Silent
        });
        self.parts.play.set(if state.playing {
            Icon::Pause
        } else {
            Icon::Play
        });
        self.parts.full.set(if self.is_full() {
            Icon::Leave
        } else {
            Icon::Full
        });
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
        load_style();
        let parts = Bar::new();
        let bar = &parts.bar;
        bar.set_valign(gtk::Align::End);
        bar.set_halign(gtk::Align::Fill);
        bar.add_events(
            gdk::EventMask::ENTER_NOTIFY_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK
                | gdk::EventMask::POINTER_MOTION_MASK,
        );
        let overlay = gtk::Overlay::new();
        overlay.add_overlay(bar);
        window.add(&overlay);
        overlay.show_all();
        window.realize();

        let controls = Rc::new(Controls {
            window: window.clone(),
            parts,
            loud: Cell::new(100.0),
            player: Arc::clone(player),
            jobs,
            picture: picture.clone(),
            moved: Cell::new(Instant::now()),
            pointer: Cell::new((0.0, 0.0)),
            over_bar: Cell::new(false),
            choosing: RefCell::default(),
        });
        // Above a native window only another native one stays visible.
        controls.parts.bar.connect_realize(|bar| {
            if let Some(window) = bar.window() {
                window.ensure_native();
            }
        });
        if let Some(window) = controls.parts.bar.window() {
            window.ensure_native();
        }

        // The widgets outlive every call, and the window is never destroyed,
        // so the handlers may keep the controls alive.
        let on = |action: fn(&Controls)| {
            let controls = Rc::clone(&controls);
            move |_: &gtk::Button| action(&controls)
        };
        let parts = &controls.parts;
        parts.play.button.connect_clicked(on(Controls::toggle_play));
        parts.full.button.connect_clicked(on(Controls::toggle_full));
        parts.next.button.connect_clicked(on(Controls::next));
        parts.mute.button.connect_clicked(on(Controls::toggle_mute));
        parts.speed.connect_clicked(on(Controls::choose_speed));
        parts
            .back
            .button
            .connect_clicked(on(|controls| controls.skip(-SKIP)));
        parts
            .ahead
            .button
            .connect_clicked(on(|controls| controls.skip(SKIP)));
        let own = Rc::clone(&controls);
        controls.parts.bar.connect_enter_notify_event(move |_, _| {
            own.over_bar.set(true);
            Propagation::Proceed
        });
        let own = Rc::clone(&controls);
        controls
            .parts
            .bar
            .connect_leave_notify_event(move |_, event| {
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
                if let Some(bar) = own.parts.bar.window() {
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

    /// Draws the bar off the screen into the file `CONTROLS_PNG`, to look at.
    #[test]
    #[ignore = "needs a display"]
    fn the_bar_can_be_drawn() {
        gtk::init().unwrap();
        load_style();
        let parts = Bar::new();
        parts.position.scale.set_range(0.0, 240.0);
        parts.position.scale.set_value(40.0);
        parts.volume.scale.set_value(80.0);
        parts.time.set_text("0:40 / 4:00");
        parts.play.set(Icon::Pause);
        let window = gtk::OffscreenWindow::new();
        window.set_default_size(960, 90);
        window.add(&parts.bar);
        window.show_all();
        while gtk::events_pending() {
            gtk::main_iteration();
        }
        let drawn = window.pixbuf().unwrap();
        assert_eq!(drawn.width(), 960);
        if let Some(file) = std::env::var_os("CONTROLS_PNG") {
            drawn.savev(file, "png", &[]).unwrap();
        }
    }
}
