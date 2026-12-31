//! The window. How it looks is in the folder ui; this part decides what it says and does what is clicked.

use crate::{apps::{App, search}, files, keys::{self, Item, Keys, Kind, PAD}, swipe::Swipe, system, update::{self, Version}};
use slint::{
    CloseRequestResponse, ComponentHandle, Image, LogicalPosition, Model, ModelNotify, ModelRc, ModelTracker, PhysicalSize, Timer, TimerMode, VecModel, platform::{WindowEvent as SlintEvent, WindowEventDispatchResult},
    winit_030::{EventResult, WinitWindowAccessor, winit::{self, event::{ElementState, MouseScrollDelta, TouchPhase, WindowEvent}, keyboard::{KeyCode, PhysicalKey}}},
};
use std::{cell::{Cell, RefCell}, collections::HashMap, process::{Command, Stdio}, rc::Rc, time::{Duration, Instant}};

slint::include_modules!();

/// What just happened, shown for some seconds instead of the usual line at the top.
struct Notice { text: String, bad: bool, before: Option<Keys> } // the keys as they were, for Undo

#[derive(Default)]
struct State {
    keys: Keys,
    current: Option<usize>,
    notice: Option<Notice>,
    apps: Option<Rc<Vec<App>>>, // once they were looked up
    picked: String,             // the file that was last chosen
    numlock: Option<bool>,
    on: bool,
    problem: String,                     // why the shortcuts do not work, if they do not
    line: Option<(&'static str, String)>, // for the config of a desktop that starts nothing by itself
    waits: u32,                          // how long the background program is not there, in seconds
    colours: Option<String>,
    newer: Option<Version>, // that can be downloaded
    getting: bool,          // it is being downloaded
    failed: bool,           // that did not work, so it has to be done by hand
    updated: bool,          // another version is installed since this window was opened
}

struct Page {
    ui: MainWindow,
    state: RefCell<State>,
    pad: Rc<VecModel<PadKey>>,
    rows: Rc<Rows>,
    icons: RefCell<HashMap<String, Image>>,
    hush: Timer,
    pointer: Cell<Option<LogicalPosition>>, // nothing while it is not in the window
    swipe: Cell<Swipe>,
    scrolled: Cell<f32>, // how far the list was in the last picture
    size: Cell<(PhysicalSize, f32)>, // the window's in the last picture, and its scale
    id: String,
}

/// The apps in the list. Their pictures are only looked for when they come into sight.
struct Rows { page: RefCell<std::rc::Weak<Page>>, shown: RefCell<Vec<usize>>, notify: ModelNotify }
impl Model for Rows {
    type Data = AppRow;
    fn row_count(&self) -> usize { self.shown.borrow().len() }
    fn row_data(&self, row: usize) -> Option<AppRow> {
        let page = self.page.borrow().upgrade()?;
        let place = *self.shown.borrow().get(row)?;
        let (apps, chosen) = { let state = page.state.borrow(); (state.apps.clone()?, state.app().map(|i| i.value.clone())) };
        let app = apps.get(place)?;
        Some(AppRow { name: (&app.name).into(), about: (&app.about).into(), icon: page.icon(app), chosen: chosen.as_ref() == Some(&app.id) })
    }
    fn model_tracker(&self) -> &dyn ModelTracker { &self.notify }
}

impl State {
    fn item(&self) -> Option<&Item> { self.keys.0[self.current?].as_ref() }
    /// What the key is set to, if that is an app.
    fn app(&self) -> Option<&Item> { self.item().filter(|i| i.kind == Kind::App) }
    fn find(&self, item: &Item) -> Option<App> { self.apps.as_ref().filter(|_| item.kind == Kind::App)?.iter().find(|a| a.id == item.value).cloned() }
    fn does(&self) -> String {
        let Some(key) = self.current.map(|c| &PAD[c]) else {
            return if self.numlock == Some(false) { "Click a key to choose what it opens." } else { "Click a key, or press it on your numpad, to choose what it opens." }.into();
        };
        match self.item() {
            None if key.usual.is_empty() => "Not set, so it works as usual.".into(),
            None => format!("Not set. With NumLock off it is {}, as usual.", key.usual),
            Some(item) if item.kind == Kind::App => if self.apps.is_none() || self.find(item).is_some() { format!("Opens {}", item.label) } else { format!("{} is no longer installed.", item.label) },
            Some(item) => format!("Runs {}{}", item.value, if item.kind == Kind::Terminal { " in a terminal" } else { "" }),
        }
    }
    /// The line at the top: what it says, whether that is bad, and what can be done about it.
    fn top(&self) -> (String, bool, &'static str) {
        if let Some(notice) = &self.notice { return (notice.text.clone(), notice.bad, if notice.before.is_some() { "Undo" } else { "" }); }
        if !self.on { return ("Your shortcuts are turned off.".into(), false, ""); }
        if self.keys.names().is_empty() { return ("The keys you set here work while NumLock is off.".into(), false, ""); }
        if !self.problem.is_empty() { return (self.problem.clone(), true, ""); }
        if let Some((desktop, _)) = &self.line { return (format!("To start your shortcuts when you log in, add a line to your {desktop} config."), false, "Copy line"); }
        (match self.numlock {
            None => "",
            Some(true) => "NumLock is on, so the numpad types as usual. Turn it off to use your shortcuts.",
            Some(false) => "NumLock is off, so your shortcuts work now.",
        }.into(), false, "")
    }
}

impl State {
    /// What there is to say about versions, and what can be done about it.
    fn version(&self) -> (String, &'static str) {
        match &self.newer {
            _ if self.updated => ("PadCuts was updated".into(), "Reopen"),
            Some(new) if self.getting => (format!("Getting version {}", new.name), ""),
            Some(new) => (format!("Version {} is out", new.name), if system::can_install() && !self.failed { "Update" } else { "Download" }),
            None => Default::default(),
        }
    }
}

fn title(index: usize) -> String { if PAD[index].name == "enter" { "Enter key".into() } else { format!("Key {}", PAD[index].legend) } }

/// The name of a script if none is given: the file's, or the command without its folder.
fn plain(value: &str, picked: &str) -> String {
    let slash = |text: &str| text.rfind(if cfg!(windows) { ['/', '\\'] } else { ['/', '/'] }).map_or(0, |at| at + 1);
    if value == picked { return value[slash(value)..].into(); }
    let first = value.split_whitespace().next().unwrap_or("").trim_start_matches('"');
    let start = value.find(first).unwrap_or(0) + slash(first);
    value[start..].trim_end_matches('"').into()
}

impl Page {
    fn icon(&self, app: &App) -> Image {
        if let Some(icon) = self.icons.borrow().get(&app.id) { return icon.clone(); }
        let icon = system::icon(app, (28.0 * self.ui.window().scale_factor()).round() as i32);
        self.icons.borrow_mut().insert(app.id.clone(), icon.clone());
        icon
    }

    /// Shows everything as it is now.
    fn draw(&self) {
        let (state, host) = (self.state.borrow(), self.ui.global::<Host>());
        for (index, (key, item)) in PAD.iter().zip(&state.keys.0).enumerate() {
            let app = item.as_ref().and_then(|i| state.find(i));
            let symbol = match item { Some(i) if i.kind != Kind::App => Symbol::Terminal, Some(_) if app.is_none() && state.apps.is_some() => Symbol::Help, _ => Symbol::None };
            let new = PadKey {
                legend: key.legend.into(), usual: key.usual.into(), column: key.place.0, row: key.place.1, columns: key.size.0, rows: key.size.1,
                taken: item.is_some(), label: item.as_ref().map_or("", |i| &i.label).into(), icon: app.map(|a| self.icon(&a)).unwrap_or_default(), symbol,
            };
            if self.pad.row_count() <= index { self.pad.push(new); } else if self.pad.row_data(index).as_ref() != Some(&new) { self.pad.set_row_data(index, new); }
        }
        let (status, bad, remedy) = state.top();
        host.set_status(status.into());
        host.set_status_is_bad(bad);
        host.set_remedy(remedy.into());
        let (version, update) = state.version();
        host.set_version(version.into());
        host.set_update(update.into());
        host.set_on(state.on);
        host.set_numlock_on(state.numlock == Some(true));
        host.set_current(state.current.map_or(-1, |c| c as i32));
        host.set_title(state.current.map(title).unwrap_or_default().into());
        host.set_does(state.does().into());
    }

    fn say(self: &Rc<Self>, text: impl Into<String>, before: Option<Keys>, bad: bool) {
        self.state.borrow_mut().notice = Some(Notice { text: text.into(), bad, before });
        let page = self.clone();
        self.hush.start(TimerMode::SingleShot, Duration::from_secs(7), move || { page.state.borrow_mut().notice = None; page.draw(); });
        self.draw();
    }

    fn save(self: &Rc<Self>, new: Keys) -> bool {
        if let Err(error) = keys::save(&new) {
            let path = keys::path().display().to_string();
            self.say(format!("Not saved: {path} cannot be written ({error})."), None, true);
            return false;
        }
        let first = self.state.borrow().on && self.state.borrow().keys.names().is_empty();
        self.state.borrow_mut().keys = new;
        if first { self.turn(true); }
        true
    }

    /// Sets the key that is shown, or clears it.
    fn set(self: &Rc<Self>, item: Option<Item>) {
        let Some(current) = self.state.borrow().current else { return };
        let old = self.state.borrow().keys.clone();
        let mut new = old.clone();
        let text = match &item { None => format!("{} is cleared.", title(current)), Some(i) => format!("{} {} {}.", title(current), if i.kind == Kind::App { "opens" } else { "runs" }, i.label) };
        new.0[current] = item;
        if self.save(new) { self.say(text, Some(old), false); }
        self.rows.notify.reset(); // another app has the check mark
    }

    fn select(self: &Rc<Self>, index: usize) {
        self.state.borrow_mut().current = Some(index);
        let script = self.state.borrow().item().is_some_and(|i| i.kind != Kind::App);
        self.show(script);
    }

    fn show(self: &Rc<Self>, scripts: bool) {
        let host = self.ui.global::<Host>();
        host.set_scripts(scripts);
        self.draw();
        if scripts {
            let item = self.state.borrow().item().filter(|i| i.kind != Kind::App).cloned();
            self.state.borrow_mut().picked.clear();
            let value = item.as_ref().map_or("", |i| &i.value);
            host.set_what(value.into());
            host.set_label(item.as_ref().map_or("", |i| if i.label == plain(value, "") { "" } else { &i.label }).into());
            host.set_in_terminal(item.is_some_and(|i| i.kind == Kind::Terminal));
            self.script_edited();
            // Not into the command: the next numpad key is meant to choose another key, not to change this script.
            self.ui.invoke_leave_fields();
        } else {
            host.set_wanted("".into());
            self.search();
            self.ui.invoke_edit_search();
        }
    }

    fn search(&self) {
        let (host, state) = (self.ui.global::<Host>(), self.state.borrow());
        let wanted = host.get_wanted();
        let Some(apps) = &state.apps else { return };
        let shown = search(apps, &wanted);
        let marked = if !wanted.trim().is_empty() { if shown.is_empty() { -1 } else { 0 } }
            else { state.app().and_then(|i| shown.iter().position(|a| apps[*a].id == i.value)).map_or(-1, |at| at as i32) };
        host.set_marked(marked);
        drop(state);
        *self.rows.shown.borrow_mut() = shown;
        self.rows.notify.reset();
        self.ui.invoke_reveal(marked);
    }

    fn choose(self: &Rc<Self>, row: usize) {
        let app = { let state = self.state.borrow(); self.rows.shown.borrow().get(row).and_then(|at| state.apps.as_ref()?.get(*at).cloned()) };
        let Some(app) = app else { return };
        self.ui.global::<Host>().set_marked(row as i32);
        self.set(Some(Item { kind: Kind::App, value: app.id, label: app.name }));
    }

    /// What the form says now.
    fn script(&self) -> Item {
        let (host, state) = (self.ui.global::<Host>(), self.state.borrow());
        let value = host.get_what().trim().to_string();
        let label = Some(host.get_label().trim().to_string()).filter(|l| !l.is_empty()).unwrap_or_else(|| plain(&value, &state.picked));
        Item { kind: if host.get_in_terminal() { Kind::Terminal } else { Kind::Script }, value, label }
    }
    fn script_edited(&self) {
        let (host, script) = (self.ui.global::<Host>(), self.script());
        let state = self.state.borrow();
        host.set_plain(plain(&script.value, &state.picked).into());
        host.set_ready(!script.value.is_empty() && state.item() != Some(&script));
    }
    fn save_script(self: &Rc<Self>) {
        if !self.ui.global::<Host>().get_ready() { return; }
        self.set(Some(self.script()));
        self.script_edited();
        self.ui.invoke_leave_fields();
    }
    fn choose_file(self: &Rc<Self>) {
        let weak = Shared(Rc::downgrade(self));
        std::thread::spawn(move || {
            let can = system::can_choose_file();
            let file = if can { rfd::FileDialog::new().set_title("Script for the numpad").set_directory(files::home()).pick_file() } else { None };
            let _ = slint::invoke_from_event_loop(move || {
                let weak = weak;
                let Some(page) = weak.0.upgrade() else { return };
                if !can { page.say("Type the path of the script here. To choose it in a window, install zenity.", None, true); }
                let Some(file) = file else { return };
                let path = file.to_string_lossy().into_owned();
                page.state.borrow_mut().picked = path.clone();
                page.ui.global::<Host>().set_what(path.into());
                page.script_edited();
                page.ui.invoke_edit_script();
            });
        });
    }

    /// Turns the shortcuts on or off, also for the next time that someone logs in.
    fn turn(self: &Rc<Self>, on: bool) {
        if let Err(error) = files::turn(on).and_then(|()| system::autostart(on)) { self.say(format!("This did not work: {error}"), None, true); }
        { let mut state = self.state.borrow_mut(); (state.on, state.waits) = (files::is_on(), 0); }
        self.look();
    }

    fn look_for_updates(self: &Rc<Self>) {
        let on = files::looks_for_updates();
        self.ui.global::<Host>().set_looks_for_updates(on);
        if !on { self.state.borrow_mut().newer = None; self.draw(); return; }
        let weak = Shared(Rc::downgrade(self));
        std::thread::spawn(move || {
            let newer = update::newer();
            let _ = slint::invoke_from_event_loop(move || {
                let weak = weak;
                let Some(page) = weak.0.upgrade() else { return };
                if files::looks_for_updates() { page.state.borrow_mut().newer = newer; page.draw(); }
            });
        });
    }
    fn update(self: &Rc<Self>) {
        let (updated, by_hand) = { let state = self.state.borrow(); (state.updated, state.failed || !system::can_install()) };
        if updated { return start(&[]); } // then this window closes
        if by_hand {
            if system::open_page(&update::page()).is_err() { self.say(format!("Open {} in your browser.", update::page()), None, false); }
            return;
        }
        let Some(new) = self.state.borrow().newer.clone() else { return };
        self.state.borrow_mut().getting = true;
        self.draw();
        let weak = Shared(Rc::downgrade(self));
        std::thread::spawn(move || {
            let result = update::installer(&new).and_then(|file| system::install(&file));
            let _ = slint::invoke_from_event_loop(move || {
                let weak = weak;
                let Some(page) = weak.0.upgrade() else { return };
                let Err(why) = result else { let _ = slint::quit_event_loop(); return };
                { let mut state = page.state.borrow_mut(); (state.getting, state.failed) = (false, true); }
                page.say(format!("The update did not work: {why}"), None, true);
            });
        });
    }

    fn remedy(self: &Rc<Self>) {
        let before = self.state.borrow_mut().notice.take().map(|n| n.before);
        match before {
            Some(Some(before)) => { self.save(before); let current = self.state.borrow().current; match current { Some(key) => self.select(key), None => self.draw() } }
            _ => if let Some((desktop, line)) = self.state.borrow_mut().line.take() {
                self.ui.invoke_copy(line.into());
                files::do_not_show_line_again();
                let page = self.clone();
                Timer::single_shot(Duration::ZERO, move || page.say(format!("Copied. Paste it at the end of your {desktop} config and save."), None, false));
            },
        }
    }

    /// Looks at everything that can change while the window is open. This runs every second.
    fn look(self: &Rc<Self>) {
        if files::newest_window().is_some_and(|id| id != self.id) { let _ = slint::quit_event_loop(); return; }
        let on = files::is_on();
        let new = keys::load();
        let has_keys = !new.names().is_empty();
        let status = files::status();
        {
            let mut state = self.state.borrow_mut();
            if new != state.keys { // changed by hand: Undo would drop that change
                state.keys = new;
                if state.notice.as_ref().is_some_and(|n| !n.bad) { state.notice = None; }
            }
            (state.on, state.numlock, state.updated) = (on, system::numlock(), system::updated());
            match status {
                Some(status) => {
                    state.line = if status.by_window && files::may_show_line() { system::login_line() } else { None };
                    (state.problem, state.waits) = (status.problem, 0);
                }
                None if on && has_keys => { // it does not run
                    if state.waits % 10 == 0 { start_background(); }
                    state.waits += 1;
                    state.problem = if state.waits > 3 { "Your shortcuts are off: the part that listens to the numpad does not start.".into() } else { String::new() };
                }
                None => state.problem.clear(),
            }
        }
        let colours = system::colours();
        if colours != self.state.borrow().colours { self.paint(colours.as_deref().unwrap_or("")); self.state.borrow_mut().colours = colours; }
        self.darken();
        self.draw();
    }

    /// Slint gives the title bar the desktop's choice of light or dark, but this window is always dark.
    fn darken(&self) {
        use winit::window::Theme;
        self.ui.window().with_winit_window(|window| if window.theme() != Some(Theme::Dark) { window.set_theme(Some(Theme::Dark)); });
    }

    /// Takes over the colours of the desktop.
    fn paint(&self, scheme: &str) {
        let theme = self.ui.global::<Theme>();
        let colour = |name: &str| {
            let value = scheme.split_once("\"colours\"")?.1.split_once(&format!("\"{name}\""))?.1.split('"').nth(1)?;
            let number = u32::from_str_radix(value, 16).ok().filter(|_| value.len() == 6)?;
            Some(slint::Color::from_argb_encoded(0xff00_0000 | number))
        };
        macro_rules! paint { ($($set:ident $name:literal),*) => { $(if let Some(c) = colour($name) { theme.$set(c); })* } }
        paint!(set_window "surface", set_box "surfaceContainer", set_button "surfaceContainerHigh", set_lit "surfaceContainerHighest", set_ink "onSurface", set_dim "onSurfaceVariant",
            set_line "outline", set_faint "outlineVariant", set_strong "primary", set_strong_ink "onPrimary", set_error "error");
        if colour("primary").is_some() { self.ui.set_font("Rubik".into()); }
    }

    /// Moves what is under the pointer. Tells whether something there can move.
    fn scroll(&self, position: LogicalPosition, by: f32) -> bool {
        matches!(self.ui.window().dispatch_event_with_result(SlintEvent::PointerScrolled { position, delta_x: 0.0, delta_y: by }), Ok(WindowEventDispatchResult::Accepted))
    }

    /// The next step after a swipe, before a picture is drawn.
    fn glide(&self) {
        let mut swipe = self.swipe.get();
        let Some(by) = swipe.glided(Instant::now()) else { return };
        self.swipe.set(if self.scroll(swipe.at, by) { swipe } else { Swipe::default() });
        self.ui.window().with_winit_window(|window| window.request_redraw()); // Slint would think that this picture is meant
    }

    /// Slint looks for what is under the pointer when the pointer moves, but not when the list moves.
    fn point(&self) {
        let scrolled = self.ui.get_scrolled();
        if self.scrolled.replace(scrolled) != scrolled && let Some(position) = self.pointer.get() { self.ui.window().dispatch_event(SlintEvent::PointerMoved { position }); }
    }

    /// Slint paints only what changed. In another size nothing of the last pictures fits, but on Wayland it does not notice that.
    fn repaint(&self) {
        let window = self.ui.window();
        let size = (window.size(), window.scale_factor());
        if self.size.replace(size) != size { self.ui.set_repaint(!self.ui.get_repaint()); }
    }

    /// Key presses that Slint would not tell from others: those of the numpad. And touchpads.
    fn event(self: &Rc<Self>, event: &WindowEvent) -> EventResult {
        if matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { delta: MouseScrollDelta::LineDelta(..), .. }) { self.swipe.take(); }
        match event {
            WindowEvent::RedrawRequested => { self.darken(); self.glide(); self.point(); self.repaint(); EventResult::Propagate }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else { return EventResult::Propagate };
                if code == KeyCode::NumLock && event.state == ElementState::Pressed {
                    let page = self.clone();
                    Timer::single_shot(Duration::from_millis(80), move || page.look());
                }
                let Some(index) = on_numpad(code) else { return EventResult::Propagate };
                if if code == KeyCode::NumpadEnter { self.ui.get_takes_enter() } else { self.ui.get_typing() } { return EventResult::Propagate; }
                if event.state == ElementState::Pressed && !event.repeat { self.select(index); }
                EventResult::PreventDefault
            }
            WindowEvent::CursorMoved { position, .. } => {
                let at = position.to_logical::<f32>(self.ui.window().scale_factor() as f64);
                self.pointer.set(Some(LogicalPosition::new(at.x, at.y)));
                EventResult::Propagate
            }
            WindowEvent::CursorLeft { .. } => { self.pointer.take(); EventResult::Propagate }
            WindowEvent::MouseWheel { delta: MouseScrollDelta::PixelDelta(by), phase, .. } => {
                let mut swipe = if *phase == TouchPhase::Started { Swipe::default() } else { self.swipe.get() };
                match phase {
                    TouchPhase::Started | TouchPhase::Moved => {
                        swipe.at = self.pointer.get().unwrap_or_default();
                        self.scroll(swipe.at, swipe.moved(by.to_logical::<f32>(self.ui.window().scale_factor() as f64).y, Instant::now()));
                    }
                    TouchPhase::Ended => if swipe.lifted(Instant::now()) { self.ui.window().request_redraw(); },
                    TouchPhase::Cancelled => swipe = Swipe::default(),
                }
                self.swipe.set(swipe);
                EventResult::PreventDefault
            }
            _ => EventResult::Propagate,
        }
    }
}

fn on_numpad(code: KeyCode) -> Option<usize> {
    let name = match code {
        KeyCode::NumpadDivide => "divide", KeyCode::NumpadMultiply | KeyCode::NumpadStar => "multiply", KeyCode::NumpadSubtract => "minus", KeyCode::NumpadAdd => "plus", KeyCode::NumpadEnter => "enter",
        KeyCode::Numpad0 => "0", KeyCode::Numpad1 => "1", KeyCode::Numpad2 => "2", KeyCode::Numpad3 => "3", KeyCode::Numpad4 => "4",
        KeyCode::Numpad5 => "5", KeyCode::Numpad6 => "6", KeyCode::Numpad7 => "7", KeyCode::Numpad8 => "8", KeyCode::Numpad9 => "9",
        KeyCode::NumpadDecimal | KeyCode::NumpadComma => "dot",
        _ => return None,
    };
    PAD.iter().position(|k| k.name == name)
}

fn start(words: &[&str]) {
    if let Ok(mut child) = Command::new(files::own()).args(words).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() { std::thread::spawn(move || child.wait()); }
}
/// Starts to listen, now and whenever someone logs in.
fn start_background() { let _ = system::autostart(true); start(&["background", "window"]); }

/// Only the window's own thread uses what is inside. It goes through other threads and back.
struct Shared<T>(T);
unsafe impl<T> Send for Shared<T> {}

pub fn open() -> Result<(), slint::PlatformError> {
    let prepare = |window: winit::window::WindowAttributes| {
        let window = window.with_theme(Some(winit::window::Theme::Dark)); // its title bar
        let Some((x, y)) = system::middle(916, 607) else { return window }; // 900 x 568 and the frame around it
        window.with_position(winit::dpi::PhysicalPosition::new(x, y))
    };
    slint::BackendSelector::new().backend_name("winit".into()).with_winit_window_attributes_hook(prepare).select()?;
    #[cfg(target_os = "linux")]
    slint::set_xdg_app_id("padcuts")?;
    let page = Rc::new(Page {
        ui: MainWindow::new()?, state: RefCell::default(), pad: Rc::default(),
        rows: Rc::new(Rows { page: RefCell::default(), shown: RefCell::default(), notify: ModelNotify::default() }),
        icons: RefCell::default(), hush: Timer::default(), pointer: Cell::default(), swipe: Cell::default(), scrolled: Cell::default(), size: Cell::default(), id: format!("{} {:?}", std::process::id(), std::time::SystemTime::now()),
    });
    *page.rows.page.borrow_mut() = Rc::downgrade(&page);
    files::set_newest_window(&page.id);
    let host = page.ui.global::<Host>();
    host.set_pad(ModelRc::from(page.pad.clone()));
    host.set_apps(ModelRc::from(page.rows.clone()));
    host.set_example(system::EXAMPLE.into());
    macro_rules! on { ($($on:ident $(($arg:ident))? => $do:expr;)*) => { $({ let page = page.clone(); #[allow(clippy::redundant_closure_call)] host.$on(move |$($arg)?| ($do)(&page)); })* } }
    on! {
        on_select(key) => |p: &Rc<Page>| p.select(key as usize);
        on_remedy_clicked => |p: &Rc<Page>| p.remedy();
        on_switch => |p: &Rc<Page>| { let on = !p.state.borrow().on; p.turn(on); };
        on_try_it => |p: &Rc<Page>| if let Some(key) = p.state.borrow().current { start(&["run", PAD[key].name]); };
        on_clear => |p: &Rc<Page>| { p.set(None); let scripts = p.ui.global::<Host>().get_scripts(); p.show(scripts); };
        on_show_apps => |p: &Rc<Page>| p.show(false);
        on_show_script => |p: &Rc<Page>| { p.show(true); p.ui.invoke_edit_script(); };
        on_search => |p: &Rc<Page>| p.search();
        on_choose(row) => |p: &Rc<Page>| p.choose(row as usize);
        on_script_edited => |p: &Rc<Page>| p.script_edited();
        on_save_script => |p: &Rc<Page>| p.save_script();
        on_choose_file => |p: &Rc<Page>| p.choose_file();
        on_update_clicked => |p: &Rc<Page>| p.update();
        on_switch_updates => |p: &Rc<Page>| {
            if let Err(error) = files::look_for_updates(!files::looks_for_updates()) { p.say(format!("This did not work: {error}"), None, true); }
            p.look_for_updates();
        };
        on_quit => |_: &Rc<Page>| { let _ = slint::quit_event_loop(); };
    }
    host.set_own_version(env!("CARGO_PKG_VERSION").into());
    page.look();
    page.look_for_updates();

    let weak = Rc::downgrade(&page);
    page.ui.window().on_winit_window_event(move |_, event| weak.upgrade().map_or(EventResult::Propagate, |page| page.event(event)));
    page.ui.window().on_close_requested(|| { let _ = slint::quit_event_loop(); CloseRequestResponse::HideWindow });
    let (tick, weak) = (Timer::default(), Rc::downgrade(&page));
    tick.start(TimerMode::Repeated, Duration::from_secs(1), move || if let Some(page) = weak.upgrade() { page.look(); });

    let weak = Shared(Rc::downgrade(&page));
    std::thread::spawn(move || {
        let apps = system::apps();
        let _ = slint::invoke_from_event_loop(move || {
            let weak = weak;
            let Some(page) = weak.0.upgrade() else { return };
            page.ui.global::<Host>().set_app_count(apps.iter().filter(|a| !a.hidden).count() as i32);
            page.state.borrow_mut().apps = Some(Rc::new(apps));
            page.draw();
            page.search();
        });
    });
    page.ui.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_gets_a_short_name() {
        assert_eq!(plain("~/scripts/backup.sh", ""), "backup.sh");
        assert_eq!(plain("/usr/bin/notify-send hello /tmp", ""), "notify-send hello /tmp");
        assert_eq!(plain("/home/me/my scripts/a b.sh", "/home/me/my scripts/a b.sh"), "a b.sh");
        assert_eq!(plain("", ""), "");
    }

    #[test]
    fn the_line_at_the_top() {
        let mut state = State { on: true, ..Default::default() };
        assert_eq!(state.top().0, "The keys you set here work while NumLock is off.");
        state.keys = Keys::parse("7\tapp\tfirefox\tFirefox\n");
        state.numlock = Some(false);
        assert_eq!(state.top().0, "NumLock is off, so your shortcuts work now.");
        state.line = Some(("Sway", "exec x".into()));
        assert_eq!(state.top(), ("To start your shortcuts when you log in, add a line to your Sway config.".into(), false, "Copy line"));
        state.problem = "Broken".into();
        assert_eq!(state.top(), ("Broken".into(), true, ""));
        state.notice = Some(Notice { text: "Key 7 is cleared.".into(), bad: false, before: Some(Keys::default()) });
        assert_eq!(state.top(), ("Key 7 is cleared.".into(), false, "Undo"));
        (state.notice, state.on) = (None, false);
        assert_eq!(state.top().0, "Your shortcuts are turned off.");
    }
}
